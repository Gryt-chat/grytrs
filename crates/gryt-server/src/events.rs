use serde_json::{Value, json};

use crate::http::State;
use crate::{join, session};
use crate::socket::{Conn, Handler};

impl Handler for State {
    async fn connected(&self, conn: &Conn, auth: Option<Value>) {
        crate::metrics::socket_opened();
        self.sockets.lock().unwrap().insert(conn.id.clone(), conn.clone());
        session::send_info(self, conn);
        if let Some(token) = session::token_of(auth.as_ref()) {
            session::restore(self, conn, token);
        }
    }

    async fn event(&self, conn: &Conn, name: &str, args: Vec<Value>, ack: Option<u64>) {
        let payload = args.into_iter().next().unwrap_or(Value::Null);
        if !matches!(name, "server:info" | "server:identify" | "session:restore") && crate::details::refused_by_plan(self, conn, name, &payload) {
            return;
        }
        if crate::rate::refused(self, conn, name, &payload, ack) {
            return;
        }
        match name {
            "server:join" => join::join(self, conn, &payload),
            "server:verify" => join::verify(self, conn, &payload).await,
            "token:refresh" => join::refresh(self, conn, &payload),
            "server:info" => session::send_info(self, conn),
            "server:identify" => identify(self, conn, &payload),
            "server:details" => crate::details::send_details(self, conn),
            "members:fetch" => crate::members::fetch(self, conn, &payload),
            "chat:fetch" => crate::chat::fetch(self, conn, &payload),
            "chat:send" => crate::send::send(self, conn, &payload),
            "chat:react" => crate::edits::react(self, conn, &payload),
            "chat:delete" => crate::edits::delete(self, conn, &payload),
            "chat:edit" => crate::edits::edit(self, conn, &payload),
            "poll:vote" => crate::edits::vote(self, conn, &payload),
            "chat:pin" => crate::edits::pin(self, conn, &payload),
            "chat:pins" => crate::edits::pins(self, conn, &payload),
            "dm:open" => crate::dm::open(self, conn, &payload),
            "dm:group:create" => crate::dm::group_create(self, conn, &payload),
            "dm:group:add" => crate::dm::group_add(self, conn, &payload),
            "dm:group:leave" => crate::dm::group_leave(self, conn, &payload),
            "dm:group:update" => crate::dm::group_update(self, conn, &payload),
            "dm:theme:set" => crate::dm::theme_set(self, conn, &payload),
            "dm:list" => crate::dm::list(self, conn, &payload),
            "dm:requests" => crate::message_requests::list(self, conn, &payload),
            "dm:request:accept" => crate::message_requests::answer(self, conn, &payload, true),
            "dm:request:delete" => crate::message_requests::answer(self, conn, &payload, false),
            "dm:history:ask" => crate::dm::history_ask(self, conn, &payload, ack),
            "friend:list" => crate::friends::list(self, conn, &payload),
            "friend:request" => crate::friends::request(self, conn, &payload),
            "friend:accept" => crate::friends::accept(self, conn, &payload),
            "friend:decline" => crate::friends::decline(self, conn, &payload),
            "friend:cancel" => crate::friends::cancel(self, conn, &payload),
            "friend:remove" => crate::friends::remove(self, conn, &payload),
            "user:block" => crate::friends::block(self, conn, &payload),
            "user:unblock" => crate::friends::unblock(self, conn, &payload),
            "user:blocks:list" => crate::friends::blocks_list(self, conn, &payload),
            "contact:prefs:get" => crate::friends::prefs_get(self, conn, &payload),
            "contact:prefs:set" => crate::friends::prefs_set(self, conn, &payload),
            "tips:get" => crate::tips::get(self, conn, &payload),
            "tips:set" => crate::tips::set(self, conn, &payload),
            "contact:reachable" => crate::friends::reachable(self, conn, &payload),
            "dm:key:publish" => crate::keys::dm_publish(self, conn, &payload, ack),
            "mls:person:publish" => crate::keys::person_publish(self, conn, &payload, ack),
            "device:approve:ask" => crate::keys::approve_ask(self, conn, &payload),
            "device:approve:pending" => crate::keys::approve_pending(self, conn, ack),
            "device:approve:deny" => crate::keys::approve_deny(self, conn, &payload),
            "presence:activity" => crate::presence::activity(self, conn, &payload),
            "profile:update" => crate::presence::profile_update(self, conn, &payload),
            "avatar:updated" => crate::presence::avatar_updated(self, conn),
            "session:revoke_others" => session::revoke_others(self, conn, &payload),
            "chat:report" => crate::reports::report_message(self, conn, &payload),
            "user:report" => crate::reports::report_user(self, conn, &payload),
            "reports:list" => crate::reports::list(self, conn, &payload),
            "reports:resolve" => crate::reports::resolve(self, conn, &payload),
            "reports:resolve_user" => crate::reports::resolve_user(self, conn, &payload),
            "server:invites:list" => crate::invites::list(self, conn, &payload),
            "server:members:invites" => crate::invites::members_invites(self, conn, &payload),
            "server:invites:create" => crate::invites::create(self, conn, &payload),
            "server:invites:revoke" => crate::invites::revoke(self, conn, &payload),
            "server:joinRequests:list" => crate::join_requests::list(self, conn, &payload),
            "server:joinRequests:decide" => crate::join_requests::decide(self, conn, &payload),
            "server:roles:list" => crate::roles_admin::list(self, conn, &payload),
            "server:roles:set" => crate::roles_admin::change(self, conn, &payload, "set"),
            "server:roles:add" => crate::roles_admin::change(self, conn, &payload, "add"),
            "server:roles:remove" => crate::roles_admin::change(self, conn, &payload, "remove"),
            "server:roles:definitions:list" => crate::roles_admin::definitions(self, conn, &payload),
            "server:roles:definitions:save" => crate::roles_admin::save(self, conn, &payload),
            "server:roles:definitions:delete" => crate::roles_admin::delete(self, conn, &payload),
            "server:roles:defaults:set" => crate::roles_admin::defaults(self, conn, &payload),
            "server:bots:list" => crate::bots::list(self, conn, &payload),
            "server:bots:decide" => crate::bots::decide(self, conn, &payload),
            "server:bots:register" => crate::bots::register(self, conn, &payload),
            "server:bots:update" => crate::bots::update(self, conn, &payload),
            "server:bots:revoke" => crate::bots::revoke(self, conn, &payload),
            "server:bots:policy:set" => crate::bots::policy(self, conn, &payload),
            "server:emojiQueue:get" => crate::emoji_queue::get(self, conn, &payload),
            "server:settings:get" => crate::settings::get(self, conn),
            "server:settings:update" => crate::settings::update(self, conn, &payload),
            "server:version:check" => crate::diagnostics::version_check(self, conn, &payload),
            "server:diagnostics" => crate::diagnostics::diagnostics(self, conn, &payload),
            "voice:latency:report" => crate::diagnostics::latency(self, conn, &payload),
            "storage:overview" => crate::storage_admin::overview(self, conn, &payload),
            "storage:files" => crate::storage_admin::files(self, conn, &payload),
            "storage:delete" => crate::storage_admin::delete(self, conn, &payload),
            "storage:purge" => crate::storage_admin::purge(self, conn, &payload),
            "server:channels:list" => crate::channels_admin::list(self, conn, &payload),
            "server:channels:upsert" => crate::channels_admin::upsert(self, conn, &payload),
            "server:channels:look" => crate::channels_admin::look(self, conn, &payload),
            "server:channels:delete" => crate::channels_admin::delete(self, conn, &payload),
            "server:channels:reorder" => crate::channels_admin::reorder(self, conn, &payload),
            "server:sidebar:list" => crate::channels_admin::sidebar(self, conn, &payload),
            "server:sidebar:item:upsert" => crate::channels_admin::item_upsert(self, conn, &payload),
            "server:sidebar:item:delete" => crate::channels_admin::item_delete(self, conn, &payload),
            "server:sidebar:reorder" => crate::channels_admin::sidebar_reorder(self, conn, &payload),
            "server:permissions:templates:list" => crate::channels_admin::templates(self, conn, &payload),
            "server:permissions:template:save" => crate::channels_admin::template_save(self, conn, &payload),
            "server:permissions:template:delete" => crate::channels_admin::template_delete(self, conn, &payload),
            "server:channels:scope:get" => crate::channels_admin::scope_get(self, conn, &payload),
            "server:channels:scope:set" => crate::channels_admin::scope_set(self, conn, &payload),
            "server:channels:scope:follow" => crate::channels_admin::scope_follow(self, conn, &payload),
            "server:folders:scope:get" => crate::channels_admin::folder_scope_get(self, conn, &payload),
            "server:folders:scope:set" => crate::channels_admin::folder_scope_set(self, conn, &payload),
            "server:leave" => join::leave(self, conn),
            "plugin:message" => crate::plugins::messaging::from_client(self, conn, &payload),
            "server:user:replace" => crate::admin::user_replace(self, conn, &payload),
            "diagnostics:ping" => crate::diagnostics::ping(conn, &payload),
            "presence:heartbeat" => crate::diagnostics::heartbeat(self, conn),
            "push:register" => crate::push::register(self, conn, &payload, ack),
            "push:unregister" => crate::push::unregister(self, conn, &payload, ack),
            "push:presence" => crate::push::presence(self, conn, &payload),
            "server:kick" => crate::admin::kick(self, conn, &payload),
            "server:member:invite" => crate::admin::member_invite(self, conn, &payload),
            "server:ban" => crate::admin::ban(self, conn, &payload),
            "server:unban" => crate::admin::unban(self, conn, &payload),
            "server:bans:list" => crate::admin::bans_list(self, conn, &payload),
            "server:mute" => crate::admin::mute(self, conn, &payload),
            "server:deafen" => crate::admin::deafen(self, conn, &payload),
            "server:audit:list" => crate::admin::audit_list(self, conn, &payload),
            "call:ring" => crate::calls::ring(self, conn, &payload),
            "call:decline" => crate::calls::decline(self, conn, &payload),
            "call:cancel" => crate::calls::cancel(self, conn, &payload),
            "voice:camera:state" => crate::voice::camera(self, conn, &payload),
            "voice:screen:state" => crate::voice::screen(self, conn, &payload),
            "voice:state:update" => crate::voice::state_update(self, conn, &payload),
            "browser:open" => crate::browser::open(self, conn, &payload),
            "browser:show" => crate::browser::show(self, conn, &payload),
            "browser:ask" => crate::browser::ask(self, conn, &payload),
            "browser:close" => crate::browser::close(self, conn, &payload),
            "browser:here" => crate::browser::here(self, conn, &payload),
            "browser:backgrounds:remove" => crate::backgrounds::remove(self, conn, &payload),
            "voice:framing:set" => crate::voice::framing(self, conn, &payload),
            "voice:stream:set" => crate::voice::stream_set(self, conn, &payload),
            "voice:doctor:request" => crate::voice::doctor(self, conn),
            "voice:room:request" => crate::voice::room_request(self, conn, &payload),
            "voice:channel:joined" => crate::voice::channel_joined(self, conn, &payload),
            "voice:disconnect:user" => crate::voice::disconnect_member(self, conn, &payload),
            "voice:peer:connected" => crate::voice::peer_connected(self, &conn.id, &payload, true),
            "voice:peer:disconnected" => crate::voice::peer_connected(self, &conn.id, &payload, false),
            "mls:keypackages:publish" => crate::mls::publish(self, conn, &payload, ack),
            "mls:devices" => crate::mls::devices(self, conn, &payload, ack),
            "mls:device:remove" => crate::mls::device_remove(self, conn, &payload, ack),
            "mls:keypackages:claim" => crate::mls::claim(self, conn, &payload, ack),
            "mls:group:create" => crate::mls::group_create(self, conn, &payload, ack),
            "mls:group:replace" => crate::mls::group_replace(self, conn, &payload, ack),
            "mls:commit" => crate::mls::commit(self, conn, &payload, ack),
            "mls:send" => crate::mls::send(self, conn, &payload, ack),
            "mls:log:fetch" => crate::mls::log_fetch(self, conn, &payload, ack),
            "mls:sync" => crate::mls::sync(self, conn, &payload, ack),
            "mls:add:request" => crate::mls::add_request(self, conn, &payload, ack),
            "mls:groupinfo:put" => crate::mls::group_info_put(self, conn, &payload, ack),
            "mls:groupinfo:get" => crate::mls::group_info_get(self, conn, &payload, ack),
            "mls:welcome:ack" => crate::mls::welcome_ack(self, conn, &payload, ack),
            "chat:search" => crate::search::search_messages(self, conn, &payload),
            "chat:typing" => crate::typing::typing(self, conn, &payload),
            "chat:stop_typing" => crate::typing::stop_typing(self, conn, &payload),
            "read:list" => crate::unread::read_list(self, conn),
            "read:set" => crate::unread::read_set(self, conn, &payload),
            "mentions:list" => crate::unread::mentions_list(self, conn),
            "mentions:seen" => crate::unread::mentions_seen(self, conn, &payload),
            "thread:create" => crate::threads::create(self, conn, &payload),
            "thread:fetch" => crate::threads::fetch(self, conn, &payload),
            "thread:status:set" => crate::threads::set_status(self, conn, &payload),
            "thread:tags:set" => crate::threads::set_tags(self, conn, &payload),
            "readme:get" => crate::readme::get(self, conn, &payload),
            "readme:save" => crate::readme::save(self, conn, &payload),
            "readme:set" => crate::readme::set(self, conn, &payload),
            "readme:delete" => crate::readme::delete(self, conn, &payload),
            "readme:agree" => crate::readme::agree_event(self, conn, &payload),
            "readme:draft:join" => crate::readme_draft::join(self, conn, &payload),
            "readme:draft:op" => crate::readme_draft::op(self, conn, &payload),
            "readme:draft:cursor" => crate::readme_draft::cursor(self, conn, &payload),
            "readme:draft:title" => crate::readme_draft::title(self, conn, &payload),
            "readme:draft:files" => crate::readme_draft::files(self, conn, &payload),
            "readme:draft:leave" => crate::readme_draft::leave(self, conn, &payload),
            "forum:topics" => crate::forum::topics(self, conn, &payload),
            "forum:topic:create" => crate::forum::create_topic(self, conn, &payload),
            "session:restore" => {
                let restored = self.clients.lock().unwrap().get(&conn.id).is_some_and(|c| c.access_token.is_some());
                if let Some(token) = session::token_of(Some(&payload)).filter(|_| !restored) {
                    session::restore(self, conn, token);
                }
            }
            _ => {}
        }
    }

    fn identified(&self, conn: &Conn) -> bool {
        self.clients.lock().unwrap().get(&conn.id).is_some_and(|c| c.server_user_id.is_some())
    }

    fn disconnected(&self, conn: &Conn) {
        crate::metrics::socket_closed();
        self.sockets.lock().unwrap().remove(&conn.id);
        crate::readme_draft::gone(self, &conn.id);
        let gone = self.clients.lock().unwrap().get(&conn.id).cloned();
        let Some(c) = gone else {
            self.rooms.lock().unwrap().remove(&conn.id);
            return;
        };
        let sid = c.server_user_id.clone().filter(|s| !s.is_empty() && !s.starts_with("temp_"));
        if let Some(sid) = &sid
            && !self.clients.lock().unwrap().iter().any(|(id, o)| *id != conn.id && o.server_user_id.as_deref() == Some(sid.as_str()))
        {
            crate::calls::caller_gone(self, sid);
        }
        self.clients.lock().unwrap().remove(&conn.id);
        if crate::voice::socket_gone(self, conn, &c) {
            self.rooms.lock().unwrap().remove(&conn.id);
            return;
        }
        if c.voice.has_joined_channel && !c.voice.voice_channel_id.is_empty() {
            crate::voice::left_on_disconnect(self, conn, &c);
        }
        self.rooms.lock().unwrap().remove(&conn.id);
        if sid.is_some() {
            crate::members::announce(self);
        }
    }
}

const MAX_CLIENT_NONCE_LEN: usize = 256;

fn identify(state: &State, conn: &Conn, payload: &Value) {
    let nonce = payload.get("clientNonce").and_then(Value::as_str).unwrap_or("");
    if nonce.is_empty() || crate::js::len(nonce) > MAX_CLIENT_NONCE_LEN {
        return conn.emit("server:identity", json!({ "error": "invalid_nonce" }));
    }
    match state.server_key() {
        Ok(k) => conn.emit("server:identity", json!({
            "proof": k.proof(nonce, state.cfg.external_host.as_deref(), crate::time::now_ms() / 1000),
            "vouches": k.vouches,
        })),
        Err(e) => {
            eprintln!("Failed to sign server identity proof: {e}");
            conn.emit("server:identity", json!({ "error": "identity_unavailable" }));
        }
    }
}
