//! `server:join`, `server:verify` and `token:refresh`, from `server/src/socket/handlers/join.ts`
//! and `joinHelpers.ts`.

use rusqlite::Connection;
use serde_json::{Value, json};

use crate::auth::identity::*;
use crate::auth::tokens::{self, TokenPayload};
use crate::card;
use crate::config::Service;
use crate::db::members;
use crate::http::{Client, State};
use crate::time::iso;
use crate::js;
use crate::socket::Conn;

fn error(conn: &Conn, error: &str, message: &str) {
    conn.emit("server:error", json!({ "error": error, "message": message }));
}

/// Hands out the challenge. Nothing here is trusted: it's bound to the nonce so
/// it can't change before `server:verify`, and checked again there.
pub fn join(state: &State, conn: &Conn, p: &Value) {
    // By address alone: a fresh identity costs nothing to make.
    let v = crate::rate::check_as(state, "server:join", None, Some(&conn.ip), &crate::rate::JOIN);
    if !v.allowed {
        return conn.emit("server:error", crate::rate::refusal(&v));
    }
    match &state.cfg.service {
        Service::InService => {}
        Service::Misconfigured { var, value } => return error(conn, "auth_misconfigured", &format!("Unsupported {var} \"{value}\".")),
        Service::Closed => return error(conn, "auth_disabled", "This server has disabled authentication."),
    }
    // `(payload?.nickname || "User").trim()` throws on anything truthy but a string.
    let nickname = match p.get("nickname") {
        Some(Value::String(s)) if !s.is_empty() => js::trim(s),
        n if !js::truthy(n) => "User",
        _ => return error(conn, "join_failed", "Failed to initiate join."),
    };
    if js::len(nickname) > 50 {
        return error(conn, "invalid_nickname", "Nickname too long (max 50).");
    }
    let host = conn.host.as_deref().filter(|h| !h.is_empty()).unwrap_or("unknown");
    let invite = p.get("inviteCode").and_then(Value::as_str).map(|s| js::trim(s).to_string());
    let bot = js::truthy(p.get("bot")).then(|| {
        let b = &p["bot"];
        let text = |k: &str| b.get(k).and_then(Value::as_str).map(String::from);
        BotDeclaration {
            permissions: b["permissions"].as_array().into_iter().flatten().filter_map(Value::as_str).take(64).map(String::from).collect(),
            description: text("description"),
            claim_token: text("claimToken"),
        }
    });
    // No key means no proof either, so a client that checks will refuse to sign.
    let key = state.server_key().ok().map(|k| k.key_id.clone());
    let nonce = state.challenges.create(&conn.id, host, key.clone(), nickname, invite, bot);
    let mut challenge = json!({ "nonce": nonce, "serverHost": host });
    if let Some(key) = key {
        challenge["serverKey"] = key.into();
    }
    challenge["identityTiers"] = json!(state.cfg.identity_tiers);
    conn.emit("server:challenge", challenge);
}

use crate::time::now_ms;

fn refuse(conn: &Conn, data: Value) {
    conn.emit("server:error", data);
}

struct Proved {
    cert: VerifiedCertificate,
    prior_sub: Option<String>,
}

fn prove(state: &State, p: &Value, cert: &str, assertion: &str, ch: &Challenge, now: i64, remote: Option<Result<Vec<crate::auth::jwks::RemoteKey>, String>>) -> Result<Proved, IdentityError> {
    let verifier = Verifier { trusted_issuers: state.cfg.trusted_cert_issuers.clone(), ca_keys: bundled_ca_keys(), remote };
    let cert = verifier.verify_certificate(cert, now / 1000)?;
    let sub = verify_assertion(assertion, &cert.jwk, &ch.server_host, &ch.nonce, now)?;
    if verify_server_key(assertion, ch.server_key.as_deref(), state.cfg.require_server_key)? {
        eprintln!("Legacy join assertion without server_key");
    }
    if sub != cert.sub {
        return Err(IdentityError {
            reason: FailureReason::Unknown,
            message: "Assertion subject does not match certificate subject".into(),
            skew_ms: None,
        });
    }
    // Only an account may claim a prior identity, or two keys would shed a ban.
    let prior_sub = match p.get("link") {
        l if !js::truthy(l) || cert.tier != Tier::Account => None,
        Some(Value::String(link)) => Some(verify_identity_link(link, &ch.server_host, &ch.nonce, &cert.sub, now / 1000)?),
        _ => {
            return Err(IdentityError {
                reason: FailureReason::AssertionRejected,
                message: "Identity link is not a well-formed JWT".into(),
                skew_ms: None,
            });
        }
    };
    Ok(Proved { cert, prior_sub })
}

/// The second half of the join: the certificate and the assertion, then admission.
pub async fn verify(state: &State, conn: &Conn, p: &Value) {
    let Some(ch) = state.challenges.consume(&conn.id) else {
        return refuse(conn, json!({ "error": "challenge_expired", "message": "Challenge expired or not found. Please try joining again.", "canReapply": true }));
    };
    let text = |k: &str| p.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let Some(cert) = text("certificate") else {
        return refuse(conn, json!({ "error": "auth_required", "message": "Identity certificate is required. Please sign in.", "canReapply": true }));
    };
    let Some(assertion) = text("assertion") else {
        return refuse(conn, json!({ "error": "auth_required", "message": "Signed assertion is required.", "canReapply": true }));
    };
    // After the challenge, as in TS: a socket that never asked for one can't make us fetch.
    let remote = crate::auth::jwks::prepare(&state.cfg.trusted_cert_issuers, cert).await;
    let now = now_ms();
    let proved = match prove(state, p, cert, assertion, &ch, now, remote) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("Identity verification failed for {}: {}", conn.id, e.message);
            let message = if e.reason == FailureReason::NonceMismatch {
                "This join attempt expired before it completed. Try again."
            } else {
                "The server could not verify your identity."
            };
            let mut data = json!({ "error": "identity_verification_failed", "reason": e.reason.as_str() });
            if let Some(skew) = e.skew_ms {
                data["skewMs"] = skew.into();
            }
            data["message"] = message.into();
            data["canReapply"] = true.into();
            return refuse(conn, data);
        }
    };
    let gryt_user_id = proved.cert.gryt_user_id.clone();
    // A socket proving somebody else stops being who it was, even if refused below.
    if let Some(c) = state.clients.lock().unwrap().get_mut(&conn.id)
        && c.gryt_user_id.as_ref().is_some_and(|g| *g != gryt_user_id)
    {
        *c = Client::default();
    }
    let mut bot_name = None;
    if proved.cert.tier == Tier::Bot {
        let Some(db) = &state.db else { return refuse(conn, json!({ "error": "join_failed", "message": "Failed to join server." })) };
        let declared = if ch.nickname.is_empty() { "Bot" } else { js::trim(&ch.nickname) };
        let outcome = crate::bots::admit(&db.lock().unwrap(), &gryt_user_id, ch.bot.as_ref(), declared);
        let (admitted, broadcast) = match outcome {
            Ok(o) => o,
            Err(e) => {
                eprintln!("server:verify failed: {e}");
                return refuse(conn, json!({ "error": "join_failed", "message": "Failed to join server." }));
            }
        };
        if broadcast {
            crate::details::broadcast_ui_update(state);
        }
        match admitted {
            Ok(name) => bot_name = Some(name),
            Err(refusal) => {
                eprintln!("Bot join refused for {gryt_user_id}: {}", refusal["error"].as_str().unwrap_or_default());
                return refuse(conn, refusal);
            }
        }
    } else if !state.cfg.identity_tiers.contains(&proved.cert.tier.as_str()) {
        return refuse(conn, json!({ "error": "identity_tier_refused", "tier": proved.cert.tier.as_str(), "message": "This server requires a Gryt account to join." }));
    }
    // Whatever was approved, not what the bot sent this time: it's the label people trust.
    let nickname = bot_name.as_deref().unwrap_or_else(|| {
        [Some(ch.nickname.as_str()), proved.cert.preferred_username.as_deref()].into_iter().flatten().find(|n| !n.is_empty()).map_or("User", js::trim)
    });
    if bot_name.is_none() && looks_like_a_bot_name(nickname) {
        return refuse(conn, json!({ "error": "nickname_reserved", "message": "Names that start with \"bot\" are reserved. Pick another.", "canReapply": true }));
    }
    let newcomer = std::cell::Cell::new(false);
    let merged = std::cell::RefCell::new(None);
    let admitted = state.db.as_ref().ok_or(()).and_then(|db| {
        let db = db.lock().unwrap();
        admit(state, conn, &db, &proved, nickname, bot_name.is_some(), ch.invite_code.as_deref().unwrap_or(""), p.get("note").and_then(Value::as_str), now, &newcomer, &merged).map_err(|e| eprintln!("server:verify failed: {e}"))
    });
    // Another tab still on the guest: no message, so it rejoins quietly as whoever this device is now.
    // Whatever the join's outcome: the guest's row is gone once the merge commits.
    let merged = merged.into_inner();
    if let Some(m) = &merged {
        let guests: Vec<String> = state.clients.lock().unwrap().iter().filter(|(id, c)| **id != conn.id && c.server_user_id.as_deref() == Some(m.guest_server_user_id.as_str())).map(|(id, _)| id.clone()).collect();
        for id in guests {
            crate::admin::forget_identity(state, &id, json!({ "reason": "identity_merged" }));
        }
    }
    match admitted {
        Ok(false) => {}
        Ok(true) => {
            // As TS does: details, the info again now it's a member, then everyone else hears.
            crate::details::send_details(state, conn);
            crate::session::send_info(state, conn);
            crate::members::announce(state);
            if let Some(m) = &merged {
                announce_merge(state, m);
            }
            let me = state.clients.lock().unwrap().get(&conn.id).map(|c| (c.nickname.clone().unwrap_or_default(), c.server_user_id.clone().unwrap_or_default()));
            if let Some((nickname, sid)) = me.filter(|_| newcomer.get()) {
                crate::system_messages::post(state, &crate::system_messages::joined(&nickname, &sid));
            }
            let sid = state.clients.lock().unwrap().get(&conn.id).and_then(|c| c.server_user_id.clone());
            if let Some(sid) = sid {
                crate::notices::remind_outdated_windows_client(state, conn.user_agent.as_deref(), &sid);
            }
        }
        Err(()) => refuse(conn, json!({ "error": "join_failed", "message": "Failed to join server." })),
    }
}

/// `announceMerge`: clients hold the guest's id on messages and conversations, so they're told it changed.
fn announce_merge(state: &State, m: &crate::identity_carry::Merge) {
    crate::roles_admin::to_verified(state, "chat:merge_user", json!({ "from_server_user_id": m.guest_server_user_id, "to_server_user_id": m.account_server_user_id }));
    let Some(db) = &state.db else { return };
    let db = db.lock().unwrap();
    for id in &m.conversation_ids {
        match crate::dm::member_ids(&db, id) {
            Ok(members) => crate::send::announce_conversation(state, &db, id, &members),
            Err(e) => eprintln!("Sending {id} after a merge failed: {e}"),
        }
    }
}

/// Once per process: a server set up this way hits it on every connection.
static WARNED_LAN_PROXY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[allow(clippy::too_many_arguments)]
fn admit(state: &State, conn: &Conn, db: &Connection, proved: &Proved, nickname: &str, bot: bool, invite: &str, note: Option<&str>, now: i64, newcomer: &std::cell::Cell<bool>, merged: &std::cell::RefCell<Option<crate::identity_carry::Merge>>) -> rusqlite::Result<bool> {
    let gryt_user_id = proved.cert.gryt_user_id.as_str();
    let cfg = members::server_config(db).ok().flatten();
    let refused = || refuse(conn, json!({ "error": "join_refused", "message": "Sorry, you can't join this server." }));
    // Ahead of any invite, so a banned user doesn't burn one. The prior identity too,
    // or signing up and linking back would shed every ban.
    if members::is_banned(db, gryt_user_id, now)? {
        refused();
        return Ok(false);
    }
    if let Some(prior) = &proved.prior_sub
        && members::is_banned(db, prior, now)?
    {
        refused();
        return Ok(false);
    }
    // Before anything reads the member, so the join continues as who they already were.
    let mut identity_claim = None;
    let mut cfg = cfg;
    if let Some(prior) = &proved.prior_sub {
        match crate::identity_carry::carry_forward(db, prior, gryt_user_id) {
            Ok(carry) => {
                identity_claim = Some(carry.status());
                match &carry {
                    crate::identity_carry::Carry::Carried => eprintln!("Linked {prior} to {gryt_user_id} on join"),
                    crate::identity_carry::Carry::Merged(m) => eprintln!(
                        "Merged {prior} into {gryt_user_id}: {} is now {}{}",
                        m.guest_server_user_id,
                        m.account_server_user_id,
                        if m.owner_moved { ", and ownership moved with it" } else { "" }
                    ),
                    crate::identity_carry::Carry::NoPriorMembership => {}
                }
                // The carry-over can change who owns the server, and a stale row says `isOwner: false`.
                if !matches!(carry, crate::identity_carry::Carry::NoPriorMembership) {
                    cfg = members::server_config(db).unwrap_or(cfg);
                }
                if let crate::identity_carry::Carry::Merged(m) = carry {
                    *merged.borrow_mut() = Some(m);
                }
            }
            // Not fatal: the join stands on its own, and they arrive as a new member.
            Err(e) => {
                identity_claim = Some("failed");
                eprintln!("Identity carry-over failed: {e}");
            }
        }
    }
    let active = members::user_by_gryt_id(db, gryt_user_id)?.is_some_and(|u| u.is_active);
    let mut claimed_owner: Option<Option<String>> = None;
    let mut used_invite = None;
    let key = format!("{}::{gryt_user_id}", conn.ip);
    let cooldowns = &state.invite_cooldowns;
    let too_many = |wait: Option<i64>| {
        let mut r = json!({ "error": "invite_rate_limited", "message": "Too many incorrect invite attempts. Please wait." });
        if let Some(w) = wait {
            r["retryAfterMs"] = w.into();
        }
        r["canReapply"] = true.into();
        refuse(conn, r);
    };
    // A bot's admission is its registration; an invite as well would lock it out by default.
    let gate = !active && !bot;
    if gate && let Some(wait) = cooldowns.lock().unwrap().locked(&key, &conn.ip, now) {
        too_many(Some(wait));
        return Ok(false);
    }
    if gate && !invite.is_empty() {
        // Before spending a use, and keyed on the code so it holds across every machine with the link.
        let arrivals = crate::rate::check_as(state, "invite:arrivals", Some(invite), None, &crate::rate::invite_arrivals());
        if !arrivals.allowed {
            eprintln!("An invite hit its hourly arrival limit");
            let mut r = json!({ "error": "invite_rate_limited", "message": "This invite has been used too many times recently. Try again later." });
            if let Some(w) = arrivals.retry_after_ms {
                r["retryAfterMs"] = w.into();
            }
            r["canReapply"] = true.into();
            refuse(conn, r);
            return Ok(false);
        }
        if let Err(reason) = crate::invites::consume(db, invite, now)? {
            let (locked, wait) = cooldowns.lock().unwrap().failed(&key, &conn.ip, now);
            if locked {
                too_many(Some(wait).filter(|w| *w != 0));
                return Ok(false);
            }
            let message = match reason {
                "expired" => "That invite code has expired.",
                "revoked" => "That invite code has been revoked.",
                "used_up" => "No uses remaining.",
                _ => "Invalid invite code.",
            };
            refuse(conn, json!({ "error": "invalid_invite", "message": message, "canReapply": true }));
            return Ok(false);
        }
        // Kept as typed, so another case spends a use but grants no role, as in TS (GRYT-2306).
        used_invite = Some(invite);
        cooldowns.lock().unwrap().clear(&key, &conn.ip);
    } else if gate {
        let lan = cfg.as_ref().is_some_and(|c| c.lan_open) && crate::address::is_private(&conn.ip);
        if lan && !conn.own_address && !WARNED_LAN_PROXY.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("\"Allow anyone on LAN to join\" is on, but this request came through a proxy and GRYT_TRUSTED_PROXY_HOPS is 0, so {} is the proxy's address. The invite requirement still applies. Set GRYT_TRUSTED_PROXY_HOPS to the number of proxies in front of this server.", conn.ip);
        }
        if lan && conn.own_address {
            cooldowns.lock().unwrap().clear(&key, &conn.ip);
        } else {
            // Ahead of the policy: the first person in arrives without an invite.
            let owner = members::claim_server_owner(db, gryt_user_id, now)?;
            let claiming = owner.as_deref() == Some(gryt_user_id);
            claimed_owner = Some(owner);
            let policy = cfg.as_ref().map_or("invite", |c| c.join_policy);
            if !claiming && policy == "request" {
                // Per address: the row is keyed on identity, and a fresh one costs nothing.
                let asks = crate::rate::check_as(state, "join:requests", None, Some(&conn.ip), &crate::rate::JOIN_REQUEST);
                if !asks.allowed {
                    let mut r = json!({ "error": "rate_limited", "message": "Too many requests to join. Please wait." });
                    if let Some(w) = asks.retry_after_ms {
                        r["retryAfterMs"] = w.into();
                    }
                    r["canReapply"] = true.into();
                    refuse(conn, r);
                    return Ok(false);
                }
                // A denial hears what a pending ask hears, or it confirms a moderator looked.
                if crate::join_requests::ask(db, gryt_user_id, nickname, note, now)?.status != "approved" {
                    refuse(conn, json!({ "error": "approval_pending", "message": "This server admits people by request. Yours is with the moderators.", "canReapply": true }));
                    return Ok(false);
                }
                crate::join_requests::clear(db, gryt_user_id)?;
            } else if !claiming && policy != "open" {
                refuse(conn, json!({ "error": "invite_required", "message": "Invite required to join this server.", "canReapply": true }));
                return Ok(false);
            }
            cooldowns.lock().unwrap().clear(&key, &conn.ip);
        }
    }
    let cfg = match cfg {
        Some(c) => c,
        None => members::create_server_config_if_not_exists(db, now)?,
    };
    let user = members::upsert_user(db, gryt_user_id, js::trim(nickname), used_invite, now)?;
    // `active` was read first, so a reconnect isn't a join.
    if !active {
        crate::plugins::emit("member:joined", json!({ "userId": user.server_user_id, "nickname": user.nickname, "inviteCode": used_invite, "at": crate::time::iso_now() }));
    }
    let owner = claimed_owner.unwrap_or_else(|| cfg.owner_gryt_user_id.clone());
    let is_owner = owner.as_deref() == Some(gryt_user_id);
    let setup_required = is_owner && !cfg.is_configured;
    // A bot's permissions live on its registration, so a roles row would be a second place to widen them.
    if !bot && let Err(e) = ensure_role(db, &user, &cfg, is_owner, used_invite, now) {
        eprintln!("Failed to ensure role row: {e}");
    }
    let host = conn.host.as_deref().filter(|h| !h.is_empty()).unwrap_or("unknown");
    let payload = TokenPayload {
        gryt_user_id: user.gryt_user_id.clone(),
        server_user_id: user.server_user_id.clone(),
        nickname: user.nickname.clone(),
        server_host: host.into(),
        token_version: cfg.token_version,
        user_token_version: Some(user.token_version),
    };
    let secret = &state.cfg.jwt_secret;
    let access = tokens::access_token(&payload, secret, now / 1000);
    let file = tokens::file_token(&payload, secret, now / 1000);
    let refresh = members::create_refresh_token(db, &user.gryt_user_id, &user.server_user_id, state.cfg.refresh_token_ttl_days, now)?;
    let (muted, deafened) = user.moderation(crate::time::now_ms());
    state.clients.lock().unwrap().insert(
        conn.id.clone(),
        Client {
            gryt_user_id: Some(user.gryt_user_id.clone()),
            server_user_id: Some(user.server_user_id.clone()),
            nickname: Some(user.nickname.clone()),
            access_token: Some(access.clone()),
            is_server_muted: muted,
            is_server_deafened: deafened,
            seq: conn.seq,
            permissions: Some(crate::permissions::effective_standing(db, &user.server_user_id, Some(&user.gryt_user_id)).permissions),
            color: crate::members::random_color(),
            ..Client::default()
        },
    );
    if let Some(key) = &proved.cert.account_key {
        members::set_user_account_key(db, &user.server_user_id, key)?;
    }
    let mut joined = json!({
        "accessToken": access,
        "fileToken": file,
        "fileKey": tokens::file_url_key(&payload, secret, now),
        "refreshToken": refresh,
        "nickname": user.nickname,
        "avatarFileId": user.avatar_file_id,
        "avatarWorn": user.avatar_worn,
    });
    let card = card::fields(user.card_style.as_deref(), user.bio.as_deref(), user.pronouns.as_deref(), user.status_line.as_deref());
    joined.as_object_mut().unwrap().extend(card.as_object().unwrap().clone());
    joined["isOwner"] = is_owner.into();
    joined["setupRequired"] = setup_required.into();
    if let Some(claim) = identity_claim {
        joined["identityClaim"] = claim.into();
    }
    conn.emit("server:joined", joined);
    if setup_required {
        let c = &state.cfg;
        let or = |a: &Option<String>, b: &Option<String>, d: &str| a.clone().filter(|s| !s.is_empty()).or(b.clone()).unwrap_or(d.into());
        conn.emit("server:setup_required", json!({
            "serverId": c.server_id,
            "settings": {
                "displayName": or(&cfg.display_name, &c.server_name, "Unknown Server"),
                "description": or(&cfg.description, &c.description, "A Gryt server"),
                "iconUrl": cfg.icon_url.clone().filter(|s| !s.is_empty()),
                "isConfigured": cfg.is_configured,
            },
        }));
    }
    newcomer.set(!active);
    Ok(true)
}

/// First-time joiners land on their tier's default; existing members keep what they have.
fn ensure_role(db: &Connection, user: &members::User, cfg: &members::ServerConfig, is_owner: bool, invite: Option<&str>, now: i64) -> rusqlite::Result<()> {
    let roles = members::member_roles(db, &user.server_user_id)?;
    let join_role = if tier_of(&user.gryt_user_id) == Tier::Local { &cfg.default_role_local } else { &cfg.default_role_account };
    if roles.is_empty() {
        members::set_member_roles(db, &user.server_user_id, &[if is_owner { "owner" } else { join_role }], now)?;
        // First join only, and added, so an invite can only raise somebody.
        if let Some(code) = invite.filter(|_| !is_owner) {
            crate::invites::apply_role(db, code, &user.server_user_id, now)?;
        }
    } else if is_owner && !roles.iter().any(|r| r == "owner") {
        members::add_member_role(db, &user.server_user_id, "owner", now)?;
    }
    crate::auto_roles::apply(db, &user.server_user_id, Some(&user.gryt_user_id), now);
    Ok(())
}

fn token_error(conn: &Conn, data: Value) {
    conn.emit("token:error", data);
}

/// `token:refresh`, from a refresh token or a still-valid access token. Both
/// re-read the member, so a ban or a kick ends the session at the next refresh.
pub fn refresh(state: &State, conn: &Conn, p: &Value) {
    let Some(db) = state.db.as_ref() else { return token_error(conn, "Failed to refresh token".into()) };
    let db = db.lock().unwrap();
    match refresh_with(state, conn, &db, p, now_ms()) {
        Ok(true) => {
            drop(db);
            crate::members::sync_all_clients(state);
            crate::members::broadcast_member_list(state);
        }
        Ok(false) => {}
        Err(e) => {
            eprintln!("token:refresh failed: {e}");
            token_error(conn, "Failed to refresh token".into());
        }
    }
}

/// True when the member lists need sending: a socket this admits, or a record it changed.
fn refresh_with(state: &State, conn: &Conn, db: &Connection, p: &Value, now: i64) -> rusqlite::Result<bool> {
    let token_version = members::server_config(db)?.map_or(0, |c| c.token_version);
    let host = conn.host.as_deref();
    let mut moderation = None;
    let renewed = if js::truthy(p.get("refreshToken")) {
        let record = match p["refreshToken"].as_str() {
            Some(id) => members::refresh_token(db, id)?,
            None => None,
        };
        let Some(record) = record.filter(|r| !r.revoked) else {
            token_error(conn, json!({ "error": "refresh_token_invalid", "message": "Refresh token is invalid or revoked. Please rejoin." }));
            return Ok(false);
        };
        // Both sides are toISOString text, so comparing them compares the times.
        if !record.expires_at.is_empty() && record.expires_at < iso(now) {
            token_error(conn, json!({ "error": "refresh_token_expired", "message": "Refresh token expired. Please rejoin." }));
            return Ok(false);
        }
        let user = match members::check_session(db, &record.gryt_user_id, &record.server_user_id, now)? {
            Ok(u) => u,
            Err((error, message)) => {
                token_error(conn, json!({ "error": error, "message": message }));
                return Ok(false);
            }
        };
        moderation = Some(user.moderation(now));
        TokenPayload {
            gryt_user_id: record.gryt_user_id,
            server_user_id: record.server_user_id,
            nickname: user.nickname,
            server_host: host.filter(|h| !h.is_empty()).unwrap_or("unknown").into(),
            token_version,
            user_token_version: Some(user.token_version),
        }
    } else if js::truthy(p.get("accessToken")) {
        let decoded = p["accessToken"].as_str().and_then(|t| tokens::verify_access_token(t, &state.cfg.jwt_secret, now / 1000, false));
        let Some(decoded) = decoded else {
            token_error(conn, "Invalid access token".into());
            return Ok(false);
        };
        if Some(decoded.server_host.as_str()) != host {
            token_error(conn, "Invalid access token for this server".into());
            return Ok(false);
        }
        if decoded.token_version != token_version {
            conn.emit("token:revoked", json!({ "reason": "token_version_mismatch", "message": "Session stale. Please rejoin." }));
            return Ok(false);
        }
        let user = match members::check_session(db, &decoded.gryt_user_id, &decoded.server_user_id, now)? {
            Ok(u) => u,
            Err((error, message)) => {
                token_error(conn, json!({ "error": error, "message": message }));
                return Ok(false);
            }
        };
        // Without this, a client refreshing in time would renew forever.
        if decoded.user_token_version.unwrap_or(0) != user.token_version {
            conn.emit("token:revoked", json!({ "reason": "user_token_version_mismatch", "message": "Your session was ended. Please sign in again." }));
            return Ok(false);
        }
        TokenPayload { token_version, user_token_version: Some(user.token_version), ..decoded }
    } else {
        token_error(conn, "Invalid refresh payload".into());
        return Ok(false);
    };
    let secret = &state.cfg.jwt_secret;
    let access = tokens::access_token(&renewed, secret, now / 1000);
    let mut clients = state.clients.lock().unwrap();
    let c = clients.entry(conn.id.clone()).or_default();
    let fields = |c: &Client| (c.gryt_user_id.clone(), c.server_user_id.clone(), c.nickname.clone(), c.is_server_muted, c.is_server_deafened);
    let (verified, before) = (c.permissions.is_some(), fields(c));
    c.access_token = Some(access.clone());
    c.gryt_user_id = Some(renewed.gryt_user_id.clone());
    c.server_user_id = Some(renewed.server_user_id.clone());
    c.nickname = Some(renewed.nickname.clone());
    if let Some((muted, deafened)) = moderation {
        (c.is_server_muted, c.is_server_deafened) = (muted, deafened);
    }
    // `refreshNeedsBroadcast`: a rotation alone isn't a membership change.
    let changed = !verified || before != fields(c);
    if changed {
        c.permissions = Some(crate::permissions::effective_standing(db, &renewed.server_user_id, Some(&renewed.gryt_user_id)).permissions);
    }
    drop(clients);
    conn.emit("token:refreshed", json!({
        "accessToken": access,
        "fileToken": tokens::file_token(&renewed, secret, now / 1000),
        "fileKey": tokens::file_url_key(&renewed, secret, now),
    }));
    Ok(changed)
}

/// `server:leave`: the row stays, since their messages are attributed to it; the picture goes.
pub fn leave(state: &State, conn: &Conn) {
    let client = state.clients.lock().unwrap().get(&conn.id).cloned();
    let Some(client) = client.filter(|c| c.server_user_id.as_deref().is_some_and(|s| !s.is_empty() && !s.starts_with("temp_"))) else {
        return error(conn, "not_registered", "You are not a registered member of this server.");
    };
    let sid = client.server_user_id.clone().unwrap_or_default();
    let Some(db) = &state.db else { return };
    let done = (|| -> rusqlite::Result<bool> {
        let db = db.lock().unwrap();
        // Ownership is the config row, not a role somebody else can hold.
        let owner = members::server_config(&db)?.and_then(|c| c.owner_gryt_user_id);
        if client.gryt_user_id.is_some() && owner == client.gryt_user_id {
            error(conn, "owner_cannot_leave", "You own this server, so leaving it would leave nobody able to administer it. Hand ownership to somebody else first, or remove it from your sidebar instead.");
            return Ok(false);
        }
        db.execute("UPDATE users SET is_active = 0 WHERE server_user_id = ?", [&sid])?;
        db.execute("DELETE FROM push_devices WHERE server_user_id = ?", [&sid])?;
        if let Err(e) = db.execute("UPDATE users SET avatar_file_id = NULL WHERE server_user_id = ?", [&sid]) {
            eprintln!("clearing the avatar on leave failed {e}");
        }
        crate::plugins::emit("member:left", json!({ "userId": sid, "nickname": client.nickname, "reason": "left", "at": crate::time::iso_now() }));
        if let Err(e) = crate::dm::purge_orphaned(&db) {
            eprintln!("conversation purge failed {e}");
        }
        if let Some(g) = &client.gryt_user_id
            && let Err(e) = db.execute("UPDATE refresh_tokens SET revoked = 1 WHERE gryt_user_id = ? AND revoked = 0", [g])
        {
            eprintln!("token revocation failed {e}");
        }
        Ok(true)
    })();
    match done {
        Ok(true) => {
            if client.voice.has_joined_channel && let Some(sfu) = state.sfu.get() {
                sfu.untrack(&sid);
            }
            state.clients.lock().unwrap().remove(&conn.id);
            crate::members::sync_all_clients(state);
            crate::members::broadcast_member_list(state);
            conn.emit("server:left", json!({ "message": "Successfully left the server" }));
            crate::system_messages::post(state, &crate::system_messages::left(client.nickname.as_deref().unwrap_or(""), &sid));
        }
        Ok(false) => {}
        Err(e) => {
            eprintln!("server:leave failed {e}");
            error(conn, "leave_failed", "Could not leave this server.");
        }
    }
}
