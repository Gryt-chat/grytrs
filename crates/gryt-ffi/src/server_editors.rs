use gryt_core::trn;
use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use gryt_core::http::{boundary, multipart, send, Body};
use gryt_core::invites::Definition;
use gryt_core::session::Command;
use gryt_core::{emoji_files, invite_scenes as scenes, role_grid as rg, role_order as ro, role_settings as rs, server_overview as so};
use gryt_session::state::{Overview, ServerState};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};

use crate::editors::{answered, event, live, own, tiles, Answer};
use crate::moderation_pages::act;
use crate::settings_form::{colour, note, section, typed};

const NO_ROLES: Msg = msg("You need Manage roles for that.");
const NO_EMOJI: Msg = msg("You need Manage emoji for that.");
const BELOW: Msg = msg("You can only change roles below your own.");
const GONE: Msg = msg("That isn\u{2019}t there any more.");
const EMOJI_NAME: Msg = msg("Use 2 to 32 letters, digits or _, that no other emoji here has.");
const BUILT_IN: [&str; 5] = ["owner", "admin", "mod", "member", "guest"];

// The icon keeps its address when it changes, so a phone that has the old one needs a new address.
static ICON: AtomicU32 = AtomicU32::new(0);

#[derive(Default)]
struct Drafts {
    role: Option<(String, Definition)>,
    search: String,
    emoji: Option<EmojiDraft>,
    coming: Vec<Coming>,
}

#[derive(Default)]
struct EmojiDraft {
    old: String,
    name: String,
}

// One picture on its way in, from the gallery, a file or a zip.
struct Coming {
    name: String,
    file: String,
    path: String,
}

static DRAFTS: PerAccount<Mutex<Drafts>> = PerAccount::new();

type Emojis = [(String, String)];

pub fn holds(value: &str) -> bool {
    matches!(value, "roles" | "emoji") || ["role:", "emoji:", "server:"].iter().any(|p| value.starts_with(p))
}

fn root(value: &str, label: &str, sections: Vec<Value>, top: Value) -> Value {
    let mut out = event(value, label, json!({ "sections": own(value, sections) }));
    out["page"]["top"] = top;
    out
}

fn bare(parts: Vec<Value>) -> Value {
    let mut s = section("", parts);
    s["bare"] = json!(true);
    s
}

fn go(kind: &str, value: &str) -> Value {
    json!({ "type": kind, "value": value })
}

fn edit(page: &str, key: &str) -> Value {
    json!({ "type": "edit", "page": page, "key": key })
}

fn may_roles(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && crate::admin::holds(st, "manage_roles"))
}

fn may_emoji(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && crate::admin::holds(st, "manage_emojis"))
}

// Only roles below one's own, and the owner may change anything but its own permissions.
fn below(st: &ServerState, def: &Definition) -> bool {
    st.is_owner || st.role_defs.iter().any(|r| r.id == st.role && r.rank > def.rank)
}

pub fn roles(st: &ServerState) -> Value {
    let mut defs: Vec<&Definition> = st.role_defs.iter().collect();
    defs.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.id.cmp(&b.id)));
    let total = st.role_catalogue.len();
    let rows = defs
        .into_iter()
        .map(|d| {
            let text = if ro::read_only(&d.id) { tr("Every permission").to_string() } else { trn!(total, "{percent} of {count} permission", "{percent} of {count} permissions", percent = d.permissions.len()) };
            json!({ "kind": "link", "label": d.name, "text": text, "dot": d.color, "command": go("page", &format!("role:{}", d.id)) })
        })
        .collect();
    root("roles", tr("Roles"), vec![section("", rows)], act(tr("New role"), false, go("page", "role:"), None))
}

fn role_page(st: &ServerState, value: &str, d: &Definition) -> Value {
    let (new, owner) = (d.id.is_empty(), ro::read_only(&d.id));
    let label = if new { tr("New role") } else { d.name.as_str() };
    if !new && !below(st, d) {
        return root(value, label, vec![bare(vec![note(tr(BELOW))])], Value::Null);
    }
    let mut who = Vec::new();
    if !owner {
        let name = typed("text", "name", tr("Name"), &d.name, tr(ro::NAME_PLACEHOLDER));
        who.push(if new { live(name, ro::MAX_NAME) } else { name });
    }
    who.push(colour("colour", tr("Colour"), d.color.as_deref(), None));
    let mut sections = vec![section("", who)];
    if new {
        let mut page = root(value, label, sections, Value::Null);
        page["page"]["foot"] = json!([act(tr(rs::CREATE), false, edit(value, "create"), None)]);
        return page;
    }
    if owner {
        sections.push(bare(vec![note(tr("Owners can do everything, and that can\u{2019}t be changed."))]));
        sections.push(section(tr(ro::ONLY_OWNERS), ro::owner_only(st.is_main_owner.is_some()).iter().map(|l| note(tr(*l))).collect()));
        return root(value, label, sections, Value::Null);
    }
    let groups = rg::group_permissions(&st.role_catalogue)
        .into_iter()
        .filter(|g| !g.permissions.is_empty())
        .map(|g| {
            let held = g.permissions.iter().filter(|p| d.permissions.contains(&p.id)).count();
            let switches: Vec<Value> = g
                .permissions
                .iter()
                .map(|p| json!({ "kind": "switch", "key": format!("may:{}", p.id), "label": p.label, "text": p.description, "on": d.permissions.contains(&p.id), "command": edit(value, &format!("may:{}", p.id)) }))
                .collect();
            json!({ "kind": "group", "label": g.title, "text": format!("{held} of {}", g.permissions.len()), "parts": switches })
        })
        .collect();
    sections.push(section(tr("Permissions"), groups));
    let switch = |key: &str, label: &str, on: bool| json!({ "kind": "switch", "key": key, "label": label, "on": on });
    let mention = d.mentionable.map(|on| switch("mention", tr(rs::MENTION_LABEL), on));
    let invite = (!BUILT_IN.contains(&d.id.as_str())).then(|| switch("invite", tr(rs::INVITE_LABEL), d.grantable_by_invite));
    let given: Vec<Value> = mention.into_iter().chain(invite).collect();
    if !given.is_empty() {
        sections.push(section(tr("Giving it out"), given));
    }
    root(value, label, sections, Value::Null)
}

fn open_role(st: &ServerState, d: &mut Drafts, value: &str, id: &str) -> Result<Value, &'static str> {
    let def = if id.is_empty() {
        let taken: Vec<Option<String>> = st.role_defs.iter().map(|r| r.color.clone()).collect();
        Definition { rank: ro::NEW_RANK, color: Some(ro::next_unused_preset(&taken).into()), mentionable: Some(false), ..Default::default() }
    } else {
        st.role_defs.iter().find(|r| r.id == id).ok_or(tr(GONE))?.clone()
    };
    Ok(role_page(st, value, &d.role.insert((value.into(), def)).1))
}

fn edit_role(st: &ServerState, d: &mut Drafts, page: &str, key: &str, value: &str, on: bool) -> Result<Answer, String> {
    let def = &mut d.role.as_mut().filter(|(p, _)| p == page).ok_or(tr(GONE))?.1;
    let new = def.id.is_empty();
    if !new && !below(st, def) {
        return Err(tr(BELOW).into());
    }
    if ro::read_only(&def.id) && key != "colour" {
        return Err(tr(GONE).into());
    }
    let was = def.clone();
    match key {
        "name" if !new && value.trim().is_empty() => return Err(tr(rs::NAME_FIRST).into()),
        "name" => def.name = value.chars().take(ro::MAX_NAME).collect(),
        "colour" => def.color = gryt_core::links::parse_hex(value).map(|c| format!("#{c:06x}")),
        "mention" => def.mentionable = Some(on),
        "invite" => def.grantable_by_invite = on,
        "create" => {
            let name = def.name.trim().to_string();
            let id = ro::slugify(&name);
            if id.is_empty() {
                return Err(tr(rs::NAME_FIRST).into());
            }
            if st.role_defs.iter().any(|r| r.id == id) {
                return Err(ro::taken(&name));
            }
            (def.id, def.name) = (id, name);
        }
        _ => {
            let may = key.strip_prefix("may:").filter(|p| st.role_catalogue.iter().any(|c| c == p)).ok_or(tr(GONE))?;
            if !st.is_owner && !crate::admin::holds(st, may) {
                return Err(tr("You can only give what you may do yourself.").into());
            }
            def.permissions = rg::with_permission(&def.permissions, may, on);
        }
    }
    if !new {
        def.name = def.name.trim().into();
    }
    let send = (!def.id.is_empty() && *def != was).then(|| Command::SaveRole(rg::save_payload(def, &def.permissions)));
    Ok(Answer { page: role_page(st, page, def), send })
}

fn emoji_page(list: &Emojis, search: &str) -> Value {
    let query = search.trim().to_lowercase();
    let options: Vec<Value> = list.iter().filter(|(n, _)| n.to_lowercase().contains(&query)).map(|(n, url)| json!({ "value": format!("emoji:{n}"), "label": n, "picture": url })).collect();
    let mut parts = vec![live(typed("text", "search", "", search, tr("Search")), 40)];
    if options.is_empty() {
        parts.push(note(if query.is_empty() { tr("No emoji yet.") } else { tr("Nothing matches that.") }));
    } else {
        let mut grid = tiles("open", tr("Emoji"), "", 4, options);
        grid["command"] = json!({ "type": "sheet" });
        parts.push(grid);
    }
    root("emoji", tr("Emoji"), vec![bare(parts)], act(tr("Add emoji"), false, json!({ "type": "edit", "page": "emoji", "key": "files", "pick": "files" }), None))
}

fn emoji_sheet(list: &Emojis, d: &EmojiDraft) -> Value {
    let value = format!("emoji:{}", d.old);
    let name = live(typed("text", "name", tr("Name"), &d.name, tr("Name the emoji")), 32);
    let gone = (trf!("Delete {name}?", name = format!(":{}:", d.old)), tr("Messages that use it show its name instead.").to_string(), tr("Delete"));
    let mut page = root(&value, tr("Edit emoji"), vec![bare(vec![name])], Value::Null);
    page["page"]["foot"] = json!([act(tr("Save"), false, edit(&value, "save"), None), act(tr("Delete emoji"), true, edit(&value, "delete"), Some(gone))]);
    let url = list.iter().find(|(n, _)| *n == d.old).map(|(_, u)| u);
    page["page"]["preview"] = json!({ "kind": "picture", "picture": url });
    page
}

// What's wrong with a name, and whether that stops it: one that's taken replaces the old one.
fn problem(list: &Emojis, coming: &[Coming], at: usize) -> Option<(String, bool)> {
    let taken: Vec<String> = list.iter().map(|(n, _)| n.clone()).collect();
    let names: Vec<String> = coming.iter().map(|c| c.name.clone()).collect();
    let check = emoji_files::check_name(&names[at], &taken, &names, at);
    check.error.map(|e| (e, true)).or_else(|| check.warning.map(|w| (w, false)))
}

// Every new one with its picture, to name before they go in.
fn coming_sheet(list: &Emojis, coming: &[Coming]) -> Value {
    let rows = coming
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut row = live(typed("text", &format!("name:{i}"), "", &c.name, tr("Name the emoji")), 32);
            (row["picture"], row["problem"]) = (json!(format!("file://{}", c.path)), json!(problem(list, coming, i).filter(|_| !c.name.is_empty()).map(|p| p.0)));
            row["drop"] = json!({ "type": "edit", "page": "emoji:", "key": format!("drop:{i}") });
            row
        })
        .collect();
    let many = match coming.len() {
        1 => tr("Add emoji").into(),
        n => trn!(n, "Add {count} emoji", "Add {count} emoji"),
    };
    let mut page = root("emoji:", tr("New emoji"), vec![bare(rows)], Value::Null);
    page["page"]["foot"] = json!([act(&many, false, edit("emoji:", "add"), None)]);
    page
}

// A gallery gives a picture no name worth keeping.
fn first_name(file: &str, taken: &[String]) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if stem == "photo" || stem.bytes().all(|b| b.is_ascii_digit()) {
        return String::new();
    }
    let name = emoji_files::derive_name(file);
    let free = |n: &str| !taken.iter().any(|t| t == n);
    if free(&name) {
        return name;
    }
    (2..100).map(|n| format!("{}_{n}", &name[..name.len().min(29)])).find(|n| free(n)).unwrap_or(name)
}

// The pictures among what was picked, with every zip opened, and a line about what wasn't one.
fn take_files(picked: &Value, list: &Emojis) -> Result<(Vec<Coming>, Option<String>), String> {
    let max = emoji_files::DEFAULT_MAX_EMOJI_BYTES;
    let mut files: Vec<(String, String)> = Vec::new();
    let mut left_out = 0;
    for f in picked.as_array().into_iter().flatten() {
        let (Some(path), Some(name)) = (f["path"].as_str(), f["name"].as_str()) else { continue };
        if !emoji_files::is_zip(name) {
            files.push((name.into(), path.into()));
            continue;
        }
        let read = std::fs::File::open(path).map_err(|e| e.to_string()).and_then(|f| gryt_core::zip::Zip::open(Box::new(f)).map_err(|e| e.to_string())).and_then(|z| emoji_files::images_from_zip(&z, max).map_err(|e| e.to_string()));
        let found = read.map_err(|_| trf!("{name} couldn\u{2019}t be opened.", name))?;
        left_out += found.skipped_non_image + found.skipped_too_large + found.skipped_empty;
        let folder = std::path::Path::new(path).with_extension("");
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for (i, image) in found.images.into_iter().enumerate() {
            let short = image.name.rsplit('/').next().unwrap_or("emoji").to_string();
            let at = folder.join(format!("{i}-{short}"));
            if std::fs::write(&at, &image.bytes).is_ok() {
                files.push((short, at.to_string_lossy().into_owned()));
            }
        }
        let _ = std::fs::remove_file(path);
    }
    let sized: Vec<(String, u64)> = files.iter().map(|(name, path)| (name.clone(), std::fs::metadata(path).map_or(0, |m| m.len()))).collect();
    let fits = |(name, size): &(String, u64)| emoji_files::is_image(name) && (1..=max).contains(size);
    left_out += sized.iter().filter(|f| !fits(f)).count();
    let mut taken: Vec<String> = list.iter().map(|(n, _)| n.clone()).collect();
    let coming: Vec<Coming> = files
        .into_iter()
        .zip(&sized)
        .filter(|(_, size)| fits(size))
        .map(|((file, path), _)| {
            let name = first_name(&file, &taken);
            taken.push(name.clone());
            Coming { name, file, path }
        })
        .collect();
    if coming.is_empty() {
        return Err(tr("There were no pictures in that. Emoji can be PNG, JPEG, GIF, WebP or AVIF, up to 5 MB.").into());
    }
    let line = (left_out > 0).then(|| trn!(left_out, "Left out {count} that isn\u{2019}t a picture up to 5 MB.", "Left out {count} that aren\u{2019}t a picture up to 5 MB."));
    Ok((coming, line))
}

fn open_emoji(d: &mut Drafts, list: &Emojis, value: &str) -> Result<Value, &'static str> {
    let Some(name) = value.strip_prefix("emoji:") else {
        d.search.clear();
        return Ok(emoji_page(list, ""));
    };
    if name.is_empty() {
        return if d.coming.is_empty() { Err(tr(GONE)) } else { Ok(coming_sheet(list, &d.coming)) };
    }
    if !list.iter().any(|(n, _)| n == name) {
        return Err(tr(GONE));
    }
    Ok(emoji_sheet(list, d.emoji.insert(EmojiDraft { old: name.into(), name: name.into() })))
}

// What an emoji's own sheet asks the server for.
#[derive(Debug)]
enum Ask {
    Nothing,
    Close,
    Rename(String, String),
    Delete(String),
    Add(Vec<(String, String, String)>),
}

fn edit_emoji(d: &mut Drafts, list: &Emojis, page: &str, key: &str, value: &str) -> Result<(Value, Ask), &'static str> {
    if page == "emoji" {
        d.search = value.chars().take(40).collect();
        return Ok((emoji_page(list, &d.search), Ask::Nothing));
    }
    if page == "emoji:" {
        let at = |prefix: &str| key.strip_prefix(prefix).and_then(|i| i.parse::<usize>().ok()).filter(|i| *i < d.coming.len());
        let ask = if let Some(i) = at("name:") {
            d.coming[i].name = value.chars().take(32).collect();
            Ask::Nothing
        } else if let Some(i) = at("drop:") {
            d.coming.remove(i);
            if d.coming.is_empty() { Ask::Close } else { Ask::Nothing }
        } else if key == "add" && !d.coming.is_empty() {
            if d.coming.iter().any(|c| c.name.is_empty()) {
                return Err(tr("Give every emoji a name."));
            }
            if (0..d.coming.len()).any(|i| problem(list, &d.coming, i).is_some_and(|p| p.1)) {
                return Err(tr(EMOJI_NAME));
            }
            Ask::Add(d.coming.iter().map(|c| (c.name.clone(), c.file.clone(), c.path.clone())).collect())
        } else {
            return Err(tr(GONE));
        };
        return Ok((coming_sheet(list, &d.coming), ask));
    }
    let draft = d.emoji.as_mut().filter(|e| page.strip_prefix("emoji:") == Some(&e.old)).ok_or(tr(GONE))?;
    let name = draft.name.trim().to_string();
    let ask = match key {
        "name" => {
            draft.name = value.chars().take(32).collect();
            Ask::Nothing
        }
        "delete" => Ask::Delete(draft.old.clone()),
        "save" if name == draft.old => Ask::Close,
        "save" if !emoji_files::valid_name(&name) || list.iter().any(|(n, _)| *n == name) => return Err(tr(EMOJI_NAME)),
        "save" => Ask::Rename(draft.old.clone(), name),
        _ => return Err(tr(GONE)),
    };
    Ok((emoji_sheet(list, draft), ask))
}

fn add_all(rt: &tokio::runtime::Runtime, base: &str, token: &str, all: Vec<(String, String, String)>) -> Result<String, String> {
    let (total, mut failed, mut why) = (all.len(), 0, String::new());
    for (name, file, path) in all {
        let edge = boundary();
        let sent = std::fs::read(&path).map_err(|e| e.to_string()).and_then(|bytes| {
            let form = multipart(&[("name", &name)], "file", &file, emoji_files::mime_of(&file), &bytes, &edge);
            said(rt.block_on(send("POST", &format!("{base}/api/emojis/stage"), 64 * 1024, Some(token), Some(&Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form }))))
        });
        match sent {
            Ok(()) => drop(std::fs::remove_file(&path)),
            Err(e) => (failed, why) = (failed + 1, e),
        }
    }
    match failed {
        0 if total == 1 => Ok(tr("It shows up here when the server has made it ready.").into()),
        0 => Ok(trn!(total, "{count} on its way. It shows up here as the server gets it ready.", "{count} on their way. They show up here as the server gets them ready.")),
        n if n == total => Err(why),
        n => Ok(trf!("{failed} of {total} couldn\u{2019}t be added: {why}", failed = n, total, why)),
    }
}

// The server's icon, banner and colour, for its Details page.
pub fn look(st: &ServerState, root: &str) -> Value {
    let o = &st.overview;
    let link = |label: &str, value: &str, picture: Option<String>| json!({ "kind": "link", "label": label, "text": if picture.is_some() { Value::Null } else { json!(tr("None yet")) }, "picture": picture, "command": go("sheet", value) });
    let banner = o.banner.clone().flatten().map(|v| format!("{root}/banner?v={v}"));
    let covered = banner.is_some();
    let mut tint = colour("colour", tr("Colour"), o.banner_colour.as_deref(), Some(tr(so::AUTOMATIC_COLOUR)));
    tint["command"] = edit("server:look", "colour");
    let invite = o.invite_background.is_some().then(|| {
        let mut row = link(tr("Invite background"), "server:invite", Some(invite_picture(st, root)));
        row["command"] = go("page", "server:invite");
        row["text"] = json!(tr("What people see when they open an invite"));
        row
    });
    let rows = [Some(link(tr("Icon"), "server:icon", o.has_icon.then(|| format!("{root}/icon?v={}", ICON.load(Ordering::Relaxed))))), Some(link(tr("Banner"), "server:banner", banner)), invite, Some(if covered { note(tr("The banner covers the colour. Remove it to pick one.")) } else { tint })];
    section(tr("Look"), rows.into_iter().flatten().collect())
}

fn scene(o: &Overview) -> &str {
    o.invite_scene.as_deref().filter(|s| scenes::SCENES.iter().any(|x| x.name == *s)).unwrap_or(scenes::DEFAULT)
}

fn scene_url(st: &ServerState, name: &str) -> String {
    let own = st.overview.invite_colour.clone().flatten().as_deref().and_then(gryt_core::links::parse_hex);
    format!("{}{name}/{:06x}", crate::readme::SCENE_URL, own.unwrap_or_else(|| crate::readme::tint(st)))
}

fn invite_picture(st: &ServerState, root: &str) -> String {
    match st.overview.invite_background.clone().flatten() {
        Some(v) => format!("{root}/invite-background?v={v}"),
        None => scene_url(st, scene(&st.overview)),
    }
}

// A drawn scene in the server's colour, or a picture of their own over it.
fn invite_page(st: &ServerState, root_url: &str) -> Result<Value, &'static str> {
    let o = &st.overview;
    let own = o.invite_background.clone().ok_or(tr("This server is too old for that."))?.is_some();
    let mut pick = edit("server:invite-background", "picture");
    pick["pick"] = json!("media");
    let mut mine = vec![json!({ "kind": "button", "label": if own { tr("Choose another") } else { tr("Choose a picture or video") }, "command": pick })];
    if own {
        mine.push(json!({ "kind": "button", "label": tr("Remove picture"), "danger": true, "command": edit("server:invite-background", "remove") }));
    }
    mine.push(note(tr("Best at 4096 \u{d7} 1440. Narrow screens cut off the sides.")));
    // A scene or a colour takes the place of their picture on the server, so those come back when it's gone.
    let mut sections = Vec::new();
    if !own {
        let options = scenes::SCENES.iter().map(|s| json!({ "value": s.name, "label": tr(s.label), "picture": scene_url(st, s.name) })).collect();
        let mut grid = tiles("scene", tr("Drawn"), scene(o), 3, options);
        grid["command"] = edit("server:invite-background", "scene");
        let mut tint = colour("colour", "", o.invite_colour.clone().flatten().as_deref(), Some(tr(so::BANNER_COLOUR)));
        tint["command"] = edit("server:invite-background", "colour");
        let mut drawn = section(tr("Drawn"), vec![grid]);
        drawn["bare"] = json!(true);
        sections.extend([drawn, section(tr("Colour"), vec![tint])]);
    }
    sections.push(section(tr("Your own"), mine));
    let mut page = root("server:invite", tr("Invite background"), sections, Value::Null);
    page["page"]["preview"] = json!({ "kind": "wide", "picture": invite_picture(st, root_url) });
    Ok(page)
}

fn picture_sheet(o: &Overview, value: &str) -> Result<Value, &'static str> {
    let (label, remove, has, hint) = match value {
        "server:icon" => (tr("Icon"), tr("Remove icon"), o.has_icon, tr("Best square. PNG, JPEG, WebP, GIF or AVIF.")),
        "server:banner" => (tr("Banner"), tr("Remove banner"), o.banner.clone().flatten().is_some(), tr(so::BANNER_NOTE)),
        _ => return Err(tr(GONE)),
    };
    let mut pick = edit(value, "picture");
    pick["pick"] = json!("media");
    let mut foot = vec![act(if has { tr("Choose another") } else { tr("Choose a picture or video") }, false, pick, None)];
    if has {
        foot.push(act(remove, true, edit(value, "remove"), None));
    }
    let mut page = root(value, label, vec![bare(vec![note(hint)])], Value::Null);
    page["page"]["foot"] = json!(foot);
    Ok(page)
}

fn open(st: &ServerState, d: &mut Drafts, list: &Emojis, value: &str, base: &str) -> Result<Value, &'static str> {
    if value.starts_with("server:") {
        if !st.is_owner {
            return Err(tr(so::OWNER_ONLY));
        }
        return if value == "server:invite" { invite_page(st, base) } else { picture_sheet(&st.overview, value) };
    }
    if value.starts_with("emoji") {
        return if may_emoji(st) { open_emoji(d, list, value) } else { Err(tr(NO_EMOJI)) };
    }
    if !may_roles(st) {
        return Err(tr(NO_ROLES));
    }
    value.strip_prefix("role:").map_or_else(|| Ok(roles(st)), |id| open_role(st, d, value, id))
}

fn refused(message: &str) -> Value {
    json!({ "type": "refused", "message": message, "fatal": false })
}

// Off the caller's thread. Closes the sheet it came from when the server took it.
fn ask(events: &crate::Events, page: Value, job: impl FnOnce(&tokio::runtime::Runtime) -> Result<Option<String>, String> + Send + 'static) {
    let events = events.clone();
    turn::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        crate::push(&events, match job(&rt) {
            Ok(None) if page.is_null() => return,
            Ok(toast) => {
                let mut page = page;
                (page["done"], page["toast"]) = (page["page"]["value"].clone(), json!(toast));
                page
            }
            Err(why) => refused(&why),
        });
    });
}

fn said(r: Result<gryt_core::http::Response, impl std::fmt::Display>) -> Result<(), String> {
    match r {
        Ok(r) if (200..300).contains(&r.status) => Ok(()),
        Ok(r) => Err(so::response_error(r.status, &String::from_utf8_lossy(&r.body))),
        Err(_) => Err(tr("Couldn\u{2019}t reach the server.").into()),
    }
}

fn server_picture(link: &crate::Link, events: &crate::Events, command: &Value) -> Result<(), &'static str> {
    let text = |key: &str| command[key].as_str().unwrap_or_default().to_string();
    let (page, key) = (text("page"), text("key"));
    let shown = {
        let st = link.state.lock().expect("state");
        if !st.is_owner {
            return Err(tr(so::OWNER_ONLY));
        }
        // The settings the server sends back draw the page again, so only a sheet has anything to close.
        if key == "colour" || page == "server:invite-background" { Value::Null } else { picture_sheet(&st.overview, &page)? }
    };
    let (base, token) = link.upload.lock().expect("upload").clone().ok_or(tr("Wait until you\u{2019}re connected."))?;
    let (which, value, path, name) = (page.trim_start_matches("server:").to_string(), text("value"), text("path"), text("name"));
    let commands = link.commands.clone();
    ask(events, shown, move |rt| {
        let at = |rest: &str| format!("{base}/api/server/{rest}");
        let token = Some(token.as_str());
        let sent = match key.as_str() {
            "colour" => {
                let body = json!({ "colour": Some(value).filter(|v| !v.is_empty()) }).to_string();
                let of = if which == "look" { "banner-colour" } else { "invite-colour" };
                rt.block_on(send("PUT", &at(of), 64 * 1024, token, Some(&Body::json(body.as_bytes()))))
            }
            "scene" => {
                rt.block_on(send("PUT", &at("invite-scene"), 64 * 1024, token, Some(&Body::json(json!({ "scene": value }).to_string().as_bytes()))))
            }
            "remove" => rt.block_on(send("DELETE", &at(&which), 64 * 1024, token, None)),
            _ => {
                let bytes = std::fs::read(&path).map_err(|_| tr("That file couldn\u{2019}t be read."))?;
                let _ = std::fs::remove_file(&path);
                let mime = so::icon_mime(&name).ok_or(tr(so::PICTURE_FORMAT))?;
                let edge = boundary();
                let form = multipart(&[], "file", &name, mime, &bytes, &edge);
                rt.block_on(send("POST", &at(&which), 64 * 1024, token, Some(&Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form })))
            }
        };
        said(sent)?;
        ICON.fetch_add(1, Ordering::Relaxed);
        let _ = commands.send(Command::GetServerSettings);
        Ok(None)
    });
    Ok(())
}

pub(super) fn run(link: &crate::Link, events: &crate::Events, command: &Value) -> Option<Value> {
    let text = |key: &str| command[key].as_str().unwrap_or_default();
    let (page, key) = (text("page"), text("key"));
    let list = link.emojis.lock().expect("emojis").clone();
    let drafts = DRAFTS.get();
    let mut d = drafts.lock().expect("drafts");
    if command["type"] == "settings_page" {
        let st = link.state.lock().expect("state");
        let value = text("value");
        if value == "roles" && may_roles(&st) {
            let _ = link.commands.send(Command::ListRoleDefinitions);
        }
        let base = link.upload.lock().expect("upload").as_ref().map(|(b, _)| b.clone()).unwrap_or_default();
        return Some(open(&st, &mut d, &list, value, &base).unwrap_or_else(refused));
    }
    if page.starts_with("server:") {
        return server_picture(link, events, command).err().map(refused);
    }
    let mut st = link.state.lock().expect("state");
    if page.starts_with("role:") {
        if !may_roles(&st) {
            return Some(refused(tr(NO_ROLES)));
        }
        let done = edit_role(&st, &mut d, page, key, text("value"), text("on") == "true");
        if done.as_ref().is_ok_and(|a| a.send.is_some()) {
            st.role_saves += 1;
        }
        return Some(answered(&link.commands, done).unwrap_or_else(|why| refused(&why)));
    }
    if !may_emoji(&st) {
        return Some(refused(tr(NO_EMOJI)));
    }
    if key == "files" {
        let picked: Value = serde_json::from_str(text("files")).unwrap_or_default();
        return Some(match take_files(&picked, &list) {
            Ok((coming, left_out)) => {
                d.coming = coming;
                let mut page = coming_sheet(&list, &d.coming);
                (page["open"], page["toast"]) = (json!("emoji:"), json!(left_out));
                page
            }
            Err(why) => refused(&why),
        });
    }
    let (shown, wanted) = match edit_emoji(&mut d, &list, page, key, text("value")) {
        Ok(done) => done,
        Err(why) => return Some(refused(why)),
    };
    if matches!(wanted, Ask::Nothing) {
        return Some(shown);
    }
    let Some((base, token)) = link.upload.lock().expect("upload").clone() else { return Some(refused(tr("Wait until you\u{2019}re connected."))) };
    let (emojis, sent_to, commands) = (link.emojis.clone(), events.clone(), link.commands.clone());
    ask(events, shown, move |rt| {
        let at = |name: &str| format!("{base}/api/emojis/{}", crate::previews::escape(name));
        let toast = match wanted {
            Ask::Nothing | Ask::Close => return Ok(None),
            Ask::Rename(old, name) => {
                let body = json!({ "name": name }).to_string();
                said(rt.block_on(send("PATCH", &at(&old), 64 * 1024, Some(&token), Some(&Body::json(body.as_bytes())))))?;
                None
            }
            Ask::Delete(old) => {
                said(rt.block_on(send("DELETE", &at(&old), 64 * 1024, Some(&token), None)))?;
                None
            }
            Ask::Add(all) => Some(add_all(rt, &base, &token, all)?),
        };
        crate::custom_emoji::load(base, emojis, sent_to);
        let _ = commands.send(Command::EmojiQueue);
        Ok(toast)
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> ServerState {
        let role = |id: &str, rank: i64, permissions: &[&str]| Definition { id: id.into(), name: id.into(), rank, permissions: permissions.iter().map(|p| p.to_string()).collect(), mentionable: Some(false), ..Default::default() };
        ServerState {
            permissions_known: true,
            permissions: vec!["manage_roles".into(), "speak".into()],
            role: "mod".into(),
            role_defs: vec![role("member", 40, &["speak"]), role("owner", 100, &[]), role("mod", 60, &["speak"]), role("helper", 20, &[])],
            role_catalogue: vec!["speak".into(), "join_voice".into(), "kick_members".into()],
            ..Default::default()
        }
    }

    fn edited(st: &ServerState, d: &mut Drafts, page: &str, key: &str, value: &str, on: bool) -> Result<Answer, String> {
        edit_role(st, d, page, key, value, on)
    }

    #[test]
    fn roles_run_highest_first_and_only_lower_ones_open_for_changes() {
        let (st, mut d) = (state(), Drafts::default());
        let list = roles(&st);
        let names: Vec<&str> = list["page"]["sections"][0]["parts"].as_array().unwrap().iter().map(|p| p["label"].as_str().unwrap()).collect();
        assert_eq!(names, ["owner", "mod", "member", "helper"]);
        assert_eq!(list["page"]["sections"][0]["parts"][0]["text"], "Every permission");
        for id in ["owner", "mod"] {
            let page = format!("role:{id}");
            assert_eq!(open(&st, &mut d, &[], &page, "").unwrap()["page"]["sections"][0]["parts"][0]["text"], tr(BELOW));
            assert!(edited(&st, &mut d, &page, "colour", "#00aea6", false).is_err());
        }
    }

    #[test]
    fn a_permission_goes_out_with_the_rest_of_the_role_kept() {
        let (st, mut d) = (state(), Drafts::default());
        open(&st, &mut d, &[], "role:helper", "").unwrap();
        edited(&st, &mut d, "role:helper", "mention", "", true).unwrap();
        let Some(Command::SaveRole(sent)) = edited(&st, &mut d, "role:helper", "may:speak", "", true).unwrap().send else { panic!("nothing went out") };
        assert_eq!((&sent["permissions"], &sent["mentionable"], &sent["rank"]), (&json!(["speak"]), &json!(true), &json!(20)));
        assert!(edited(&st, &mut d, "role:helper", "may:kick_members", "", true).is_err(), "not theirs to give");
        assert!(edited(&st, &mut d, "role:helper", "may:made_up", "", true).is_err());
        assert!(edited(&st, &mut d, "role:helper", "name", " ", false).is_err());
    }

    #[test]
    fn a_new_role_goes_out_once_it_has_a_name_of_its_own() {
        let (st, mut d) = (state(), Drafts::default());
        let page = open(&st, &mut d, &[], "role:", "").unwrap();
        assert_eq!(page["page"]["sections"].as_array().unwrap().len(), 1);
        assert!(edited(&st, &mut d, "role:", "create", "", false).is_err());
        assert!(edited(&st, &mut d, "role:", "name", "Member", false).unwrap().send.is_none());
        assert!(edited(&st, &mut d, "role:", "create", "", false).is_err(), "taken");
        edited(&st, &mut d, "role:", "name", "Event crew", false).unwrap();
        let a = edited(&st, &mut d, "role:", "create", "", false).unwrap();
        let Some(Command::SaveRole(sent)) = a.send else { panic!("nothing went out") };
        assert_eq!((&sent["name"], &sent["rank"]), (&json!("Event crew"), &json!(ro::NEW_RANK)));
        assert_eq!(a.page["page"]["label"], "Event crew");
        assert!(a.page["page"]["foot"].is_null() && a.page["page"]["sections"].as_array().unwrap().len() == 3);
    }

    #[test]
    fn nothing_that_would_take_a_picture_away_shows_beside_it() {
        let mut st = ServerState { is_owner: true, ..state() };
        let has = |v: &Value, key: &str| v.to_string().contains(&format!("\"key\":\"{key}\""));
        st.overview.invite_background = Some(None);
        assert!(has(&look(&st, "https://h"), "colour") && has(&invite_page(&st, "https://h").unwrap(), "scene"));
        st.overview.invite_background = Some(Some("v1".into()));
        st.overview.banner = Some(Some("v1".into()));
        let page = invite_page(&st, "https://h").unwrap();
        assert!(!has(&look(&st, "https://h"), "colour") && !has(&page, "scene") && !has(&page, "colour"));
        assert!(page.to_string().contains("Remove picture"));
    }

    #[test]
    fn a_zip_and_loose_pictures_come_in_together_and_get_names_of_their_own() {
        let dir = std::env::temp_dir().join(format!("gryt-emoji-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            json!({ "path": p.to_string_lossy(), "name": name })
        };
        let zip = at("pack.zip", &stored_zip(&[("pack/party owl.png", b"x"), ("pack/wave.gif", b"y"), ("pack/readme.txt", b"z")]));
        let list = [("wave".to_string(), "https://h/w".to_string())];
        let (coming, left_out) = take_files(&json!([at("photo.jpg", b"p"), zip, at("notes.pdf", b"n")]), &list).unwrap();
        let names: Vec<&str> = coming.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["", "party_owl", "wave_2"]);
        assert!(left_out.unwrap().contains('2'));
        assert!(coming.iter().all(|c| std::path::Path::new(&c.path).exists()));
        assert!(take_files(&json!([at("notes.pdf", b"n")]), &list).is_err());
        let mut d = Drafts { coming, ..Default::default() };
        assert!(edit_emoji(&mut d, &list, "emoji:", "add", "").is_err(), "one has no name");
        edit_emoji(&mut d, &list, "emoji:", "name:0", "a b").unwrap();
        assert!(edit_emoji(&mut d, &list, "emoji:", "add", "").is_err(), "not a name");
        let row = edit_emoji(&mut d, &list, "emoji:", "name:0", "wave").unwrap().0["page"]["sections"][0]["parts"][0].clone();
        assert!(row["problem"].as_str().unwrap().contains("replace"));
        edit_emoji(&mut d, &list, "emoji:", "drop:0", "").unwrap();
        let (page, ask) = edit_emoji(&mut d, &list, "emoji:", "add", "").unwrap();
        assert!(matches!(ask, Ask::Add(all) if all.len() == 2));
        assert_eq!(page["page"]["foot"][0]["label"], "Add 2 emoji");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The smallest zip there is: nothing compressed.
    fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ u32::from(*x), |c, _| if c & 1 == 1 { (c >> 1) ^ 0xedb8_8320 } else { c >> 1 }));
        let (mut out, mut index) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let start = out.len() as u32;
            let mut head = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            head.extend(crc(bytes).to_le_bytes());
            head.extend((bytes.len() as u32).to_le_bytes());
            head.extend((bytes.len() as u32).to_le_bytes());
            head.extend((name.len() as u16).to_le_bytes());
            head.extend([0, 0]);
            out.extend([b"PK\x03\x04".as_slice(), &head, name.as_bytes(), bytes].concat());
            index.extend([b"PK\x01\x02\x14\x00".as_slice(), &head, &[0; 10], &start.to_le_bytes(), name.as_bytes()].concat());
        }
        let n = files.len() as u16;
        let at = out.len() as u32;
        out.extend(&index);
        out.extend([b"PK\x05\x06\0\0\0\0".as_slice(), &n.to_le_bytes(), &n.to_le_bytes(), &(index.len() as u32).to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
        out
    }

    #[test]
    fn an_emoji_is_renamed_or_deleted_from_its_own_sheet() {
        let (mut d, list) = (Drafts::default(), [("wave".to_string(), "https://h/w".to_string()), ("owl".to_string(), String::new())]);
        assert_eq!(emoji_page(&list, "WA")["page"]["sections"][0]["parts"][1]["options"][0]["value"], "emoji:wave");
        open_emoji(&mut d, &list, "emoji:wave").unwrap();
        assert!(matches!(edit_emoji(&mut d, &list, "emoji:wave", "save", "").unwrap().1, Ask::Close));
        edit_emoji(&mut d, &list, "emoji:wave", "name", "owl").unwrap();
        assert!(edit_emoji(&mut d, &list, "emoji:wave", "save", "").is_err());
        edit_emoji(&mut d, &list, "emoji:wave", "name", "hello").unwrap();
        assert!(matches!(edit_emoji(&mut d, &list, "emoji:wave", "save", "").unwrap().1, Ask::Rename(old, new) if old == "wave" && new == "hello"));
        assert!(matches!(edit_emoji(&mut d, &list, "emoji:wave", "delete", "").unwrap().1, Ask::Delete(old) if old == "wave"));
        assert!(edit_emoji(&mut d, &list, "emoji:other", "delete", "").is_err());
        assert!(open(&state(), &mut d, &list, "emoji", "").is_err(), "nobody without the permission");
    }
}
