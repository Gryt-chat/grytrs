use gryt_core::lang::tr;
use gryt_core::trf;
use std::sync::{Arc, Mutex};

use gryt_core::protocol::{events as ev, Attachment, Message};
use gryt_core::readme::{self as core, Banner, Book, Page, Part};
use gryt_core::session::{Command, Event};
use gryt_core::{collab, invite_scenes, mentions};
use gryt_session::state::{PageEdit, ServerState};
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::picture::Upload;
use crate::{message_json, push, Events, FileUrl};

type Commands = UnboundedSender<Command>;

pub const COMMANDS: &[&str] = &["readme_edit", "readme_save", "readme_cancel", "readme_agree", "readme_banner", "readme_switch", "readme_apply_all", "readme_move", "readme_delete", "readme_file"];
pub const SCENE_URL: &str = "gryt-scene:/";

fn send(commands: &Commands, event: &'static str, data: Value) {
    let _ = commands.send(Command::Readme(event, data));
}

pub fn load(commands: &Commands, channel_id: &str) {
    send(commands, ev::README_GET, json!({ "channelId": channel_id }));
}

// Pages come instead of a history.
pub fn joined(st: &ServerState, id: &str, commands: &Commands) -> bool {
    if st.book(id).is_none() {
        return false;
    }
    // The drawn banners take the server's colour, which comes with its settings.
    if st.overview.filled == 0 {
        let _ = commands.send(Command::GetServerSettings);
    }
    load(commands, id);
    true
}

pub fn changes(event: &Event) -> bool {
    matches!(event, Event::ReadmePages { .. } | Event::Channels(_) | Event::Ready | Event::InfoUpdated | Event::ServerSettings(_) | Event::PollUpdated(_) | Event::AttachmentsSettled(_))
}

// The channel list says a page changed; its text is asked for only while it's open.
pub fn changed(st: &ServerState, was: Option<Book>, commands: &Commands) {
    if let Some(id) = st.open.as_deref().filter(|id| st.book(id).is_some_and(|now| Some(now) != was.as_ref())) {
        load(commands, id);
    }
}

// shortcut: a server with an icon and no colour of its own gets its planet's colour here and its icon's on the desktop. Decode the icon here if somebody minds.
pub fn tint(st: &ServerState) -> u32 {
    let picked = st.overview.banner_colour.as_deref().and_then(gryt_core::links::parse_hex);
    picked.or_else(|| gryt_core::picture_colour::of_svg(&gryt_core::planets::svg(&st.server))).unwrap_or(0x968ff8)
}

pub fn scene_png(url: &str) -> Option<String> {
    let (name, colour) = url.strip_prefix(SCENE_URL)?.split_once('/')?;
    let svg = invite_scenes::svg(name, u32::from_str_radix(colour, 16).ok()?, 1200)?;
    crate::art::png_sized(&svg, 1200, 750)
}

fn banner(st: &ServerState, chosen: Option<&Banner>, url: FileUrl) -> Value {
    if let Some((b, file)) = chosen.and_then(|b| Some((b, b.file.as_deref()?))) {
        return json!({ "url": url(file, false), "video": b.mime.as_deref().is_some_and(|m| m.starts_with("video/")) });
    }
    let known = |name: &&str| invite_scenes::SCENES.iter().any(|s| s.name == *name);
    let scene = chosen.and_then(|b| b.scene.as_deref()).or(st.overview.invite_scene.as_deref()).filter(known).unwrap_or(invite_scenes::DEFAULT);
    json!({ "url": format!("{SCENE_URL}{scene}/{:06x}", tint(st)), "video": false })
}

fn changed_line(st: &ServerState, page: &Page) -> Option<String> {
    let when = crate::forum::when(page.changed_at.as_deref(), crate::now_ms())?;
    let when = if when.starts_with(|c: char| c.is_ascii_digit()) { format!("{when} ago") } else { when };
    let who = page.changed_by.as_deref().and_then(|id| st.members.iter().find(|m| m.id == id)).map(|m| format!(" by {}", m.name)).unwrap_or_default();
    Some(trf!("Changed {when}{who}", when, who))
}

// Each part is a message of its own, so the apps draw a page with what already draws a message.
fn parts(st: &ServerState, m: &Message, rules: bool, url: FileUrl) -> Vec<Value> {
    let one = |text: &str, files: Vec<Attachment>, links: bool| {
        let mut o = m.clone();
        (o.text, o.poll, o.enriched_attachments) = (Some(text.to_string()), None, Some(files));
        let mut out = message_json(st, &o, url);
        if !links {
            out["links"] = json!([]);
        }
        out
    };
    let part = |kind: &str, message: Value| json!({ "kind": kind, "message": message });
    let (mut out, mut placed): (Vec<Value>, Vec<String>) = (Vec::new(), Vec::new());
    for p in core::parts(m.body(), rules) {
        match p {
            Part::Text(text) => {
                let mut drawn = one(&text, vec![], false);
                let first = out.is_empty();
                for (i, b) in drawn["blocks"].as_array_mut().into_iter().flatten().enumerate() {
                    if b["kind"].as_str().is_some_and(|k| k.starts_with('h')) && !(first && i == 0) {
                        b["top"] = json!(b["top"].as_f64().unwrap_or(0.0).max(1.6));
                    }
                }
                out.push(part("text", drawn));
            }
            Part::Link(link) => out.push(part("link", one(&link, vec![], true))),
            Part::File(id) => {
                if let Some(f) = m.files().iter().find(|f| f.file_id == id) {
                    out.push(part("files", one("", vec![f.clone()], false)));
                }
                placed.push(id);
            }
            Part::Rules(list) => {
                let rules: Vec<Value> = list
                    .iter()
                    .map(|(title, about)| json!({ "title": one(&format!("**{}**", title.replace("**", "")), vec![], false), "about": (!about.is_empty()).then(|| one(about, vec![], false)) }))
                    .collect();
                out.push(json!({ "kind": "rules", "rules": rules }));
            }
        }
    }
    let rest: Vec<Attachment> = m.files().iter().filter(|f| !placed.contains(&f.file_id)).cloned().collect();
    if !rest.is_empty() {
        out.push(part("files", one("", rest, false)));
    }
    if m.poll.is_some() {
        out.push(part("poll", message_json(st, m, url)));
    }
    out
}

pub fn view(st: &ServerState, url: FileUrl) -> Option<Value> {
    let id = st.open.as_deref()?;
    let channel = st.channels.iter().find(|c| c.id == id)?;
    let book = channel.readme.as_ref()?;
    let name = |s: &str| gryt_core::emoji::shortcodes(s).into_owned();
    let words = |text: &str| name(&mentions::plain_text(text, &|id, _| st.channels.iter().find(|c| c.id == id).map(|c| c.name.clone())));
    let to = |i: Option<usize>| i.and_then(|i| book.pages.get(i)).map_or(json!({ "title": name(&channel.name) }), |p| json!({ "id": p.id, "title": name(&p.title) }));
    let pages: Vec<Value> = book
        .pages
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let message = st.readme.messages.iter().find(|m| m.message_id == p.id);
            let on = |key: &str| book.on(Some(p), key);
            let turn = (on("next") && book.pages.len() > 1).then(|| book.turn(i));
            json!({
                "id": p.id, "title": name(&p.title), "rules": p.is_rules(), "loading": message.is_none(), "unpublished": p.draft == Some(true),
                "about": message.map(|m| words(&core::summary(m.body()))).filter(|a| !a.is_empty()),
                "must": st.agree_first.as_ref().is_some_and(|g| g.page_id == p.id),
                "banner": on("pic").then(|| banner(st, book.banner_of(Some(p)), url)),
                "by": on("by").then(|| changed_line(st, p)).flatten(),
                "parts": message.map(|m| parts(st, m, p.is_rules(), url)).unwrap_or_default(),
                "before": turn.and_then(|t| t.0).map(to), "after": turn.map(|t| to(t.1)), "last": i + 1 == book.pages.len(), "settings": st.can("manage_channels").then(|| switches(book, Some(p), &name(&channel.name))),
            })
        })
        .collect();
    Some(json!({
        "type": "readme", "conversation_id": id, "front": book.has_front(), "may_edit": st.can("manage_channels"),
        "banner": book.on(None, "cover").then(|| banner(st, book.banner.as_ref(), url)), "pages": pages, "settings": st.can("manage_channels").then(|| switches(book, None, &name(&channel.name))),
    }))
}

// What the desktop has in its page settings, for this page and for all of them.
fn switches(book: &Book, page: Option<&Page>, channel: &str) -> Value {
    let one = |key: &str, label: &str, on: bool| json!({ "kind": "switch", "key": key, "label": label, "on": on });
    let parts: Vec<Value> = match page {
        Some(p) => p.is_rules().then(|| one("gate", tr("Agree before writing"), p.gate)).into_iter().chain(core::PAGE_SWITCHES.map(|(k, l)| one(k, tr(l), book.on(Some(p), k)))).collect(),
        None => core::channel_switches().map(|(k, l)| one(k, l, book.on(None, k))).chain([crate::settings_form::note(&trf!("Only in {channel}. Pages with their own choice keep it.", channel))]).collect(),
    };
    crate::settings_form::section(if page.is_some() { tr("This page") } else { tr("All pages") }, parts)
}

fn set(st: &ServerState, commands: &Commands, command: &Value) -> Option<Value> {
    let channel_id = st.open.clone()?;
    let book = st.book(&channel_id)?;
    let page = command["page_id"].as_str().and_then(|id| book.pages.iter().find(|p| p.id == id));
    let mut change = match (command["type"].as_str(), command["key"].as_str(), page) {
        (Some("readme_delete"), _, Some(p)) => {
            send(commands, ev::README_DELETE, json!({ "channelId": channel_id, "pageId": p.id }));
            return None;
        }
        (Some("readme_move"), _, Some(p)) => {
            let order = book.moved(&p.id, command["up"] == true)?;
            json!({ "order": order.iter().map(|(id, nested)| json!({ "id": id, "nested": nested })).collect::<Vec<_>>() })
        }
        (Some("readme_apply_all"), _, Some(p)) => json!({ "own": book.apply_to_all(p).0 }),
        (_, Some("gate"), Some(p)) if p.is_rules() => json!({ "gate": { "pageId": p.id, "on": command["on"] == true } }),
        (_, Some(key), Some(p)) if core::PAGE_SWITCHES.iter().any(|(k, _)| *k == key) => {
            let mut own = p.own.clone();
            own.insert(key.into(), command["on"] == true);
            json!({ "own": { &p.id: own } })
        }
        (_, Some(key), None) if core::channel_switches().any(|(k, _)| k == key) => {
            let mut defaults = book.defaults.clone();
            defaults.insert(key.into(), command["on"] == true);
            json!({ "defaults": defaults })
        }
        _ => return refused(tr("That setting isn\u{2019}t on this page.")),
    };
    change["channelId"] = json!(channel_id);
    send(commands, ev::README_SET, change);
    None
}

fn refused(message: &str) -> Option<Value> {
    Some(json!({ "type": "readme_refused", "message": message }))
}

fn others(edit: &PageEdit) -> Value {
    json!({ "type": "readme_others", "names": edit.others.values().collect::<Vec<_>>() })
}

// Mentions are shown by name while writing, as in an edited message.
fn editor(st: &ServerState, edit: &PageEdit) -> Value {
    json!({ "type": "readme_editor", "page_id": edit.page_id, "title": edit.base.0, "text": crate::markdown::edit_draft(st, &edit.base.1).text, "others": edit.others.values().collect::<Vec<_>>(), "rules": edit.rules, "may_change_kind": !together(st, edit) })
}

fn body(st: &ServerState, page_id: &str) -> Option<String> {
    st.readme.messages.iter().find(|m| m.message_id == page_id).map(|m| m.body().to_string())
}

// Rules, a new page and a server that can't edit together have no draft to share.
fn together(st: &ServerState, edit: &PageEdit) -> bool {
    !edit.rules && edit.page_id.as_ref().is_some_and(|id| st.book(&edit.channel_id).is_some_and(|b| b.pages.iter().any(|p| p.id == *id && p.draft.is_some())))
}

fn draft(commands: &Commands, event: &'static str, edit: &PageEdit, mut data: Value) {
    (data["channelId"], data["pageId"]) = (json!(edit.channel_id), json!(edit.page_id));
    send(commands, event, data);
}

fn edit(st: &mut ServerState, commands: &Commands, page_id: Option<String>) -> Option<Value> {
    cancel(st, commands);
    let channel_id = st.open.clone()?;
    let book = st.book(&channel_id)?;
    let page = page_id.as_ref().and_then(|id| book.pages.iter().find(|p| p.id == *id).cloned()).unwrap_or_default();
    let message = page_id.as_ref().and_then(|id| st.readme.messages.iter().find(|m| m.message_id == *id));
    // Saving without the text it came with would empty the page.
    if page_id.is_some() && message.is_none() {
        load(commands, &channel_id);
        return refused(tr("The page is still loading. Try again."));
    }
    let edit = PageEdit {
        channel_id,
        page_id,
        rules: page.is_rules(),
        files: message.map(|m| m.files().to_vec()).unwrap_or_default(),
        base: (page.title, message.map(|m| m.body().to_string()).unwrap_or_default()),
        ..Default::default()
    };
    let shared = together(st, &edit);
    if shared {
        draft(commands, ev::README_DRAFT_JOIN, &edit, json!({}));
    }
    let out = (!shared).then(|| editor(st, &edit));
    st.readme.edit = Some(edit);
    out
}

fn cancel(st: &mut ServerState, commands: &Commands) {
    if let Some(edit) = st.readme.edit.take().filter(|e| together(st, e)) {
        draft(commands, ev::README_DRAFT_LEAVE, &edit, json!({}));
    }
}

// The draft is read again right before saving, and what changed here goes in as an edit of it. So nobody's work is written over, however long this took.
fn save(st: &mut ServerState, commands: &Commands, title: &str, text: &str, rules: Option<bool>) -> Option<Value> {
    let mut edit = st.readme.edit.clone().filter(|e| !e.saving)?;
    if edit.uploading > 0 {
        return refused(tr("Wait until the file is up."));
    }
    if let Some(rules) = rules.filter(|_| !together(st, &edit)) {
        edit.rules = rules;
    }
    if title.trim().is_empty() {
        return refused(tr("Give the page a title first."));
    }
    edit.saving = true;
    // The server trims what it publishes, and a draft with a space more would count as unpublished.
    let text = gryt_core::edit_draft::restore(text.trim(), &crate::markdown::edit_draft(st, &edit.base.1));
    edit.wanted = Some((title.trim().to_string(), text.clone()));
    if together(st, &edit) {
        draft(commands, ev::README_DRAFT_JOIN, &edit, json!({}));
    } else {
        let now = edit.page_id.as_deref().and_then(|id| body(st, id)).unwrap_or_default();
        let text = collab::merge(&edit.base.1, &text, &now).and_then(|op| op.apply(&now)).unwrap_or(text);
        publish(st, commands, &edit, title.trim(), &text);
    }
    st.readme.edit = Some(edit);
    None
}

fn publish(st: &ServerState, commands: &Commands, edit: &PageEdit, title: &str, text: &str) {
    let used = core::files_in(text);
    let old = edit.page_id.as_deref().and_then(|id| st.readme.messages.iter().find(|m| m.message_id == id));
    let marked = old.map(|m| core::files_in(m.body())).unwrap_or_default();
    // Files without a mark sit after the text and stay; one we don't know was added to the draft by somebody else.
    let unmarked = |id: &String| old.is_some_and(|m| m.files().iter().any(|f| f.file_id == *id)) && !marked.contains(id);
    let mut files: Vec<String> = edit.files.iter().map(|f| f.file_id.clone()).filter(|id| used.contains(id) || unmarked(id)).collect();
    files.extend(used.into_iter().filter(|id| !edit.files.iter().any(|f| f.file_id == *id) && !marked.contains(id)));
    let kind = if edit.rules { "rules" } else { "page" };
    send(commands, ev::README_SAVE, json!({ "channelId": edit.channel_id, "id": edit.page_id, "title": title, "kind": kind, "text": text, "attachments": files }));
}

pub fn draft_event(st: &mut ServerState, commands: &Commands, event: &str, data: &Value) -> Option<Value> {
    let mut edit = st.readme.edit.take().filter(|e| e.page_id.as_deref() == data["pageId"].as_str() && e.page_id.is_some())?;
    let text = |key: &str| data[key].as_str().unwrap_or("").to_string();
    let mut out = None;
    match event.strip_prefix("readme:draft:").unwrap_or("") {
        "state" => {
            let editors = data["editors"].as_array().into_iter().flatten().filter(|e| e["connId"] != data["you"]);
            edit.others = editors.filter_map(|e| Some((e["connId"].as_str()?.to_string(), e["name"].as_str()?.to_string()))).collect();
            let theirs = text("text");
            match edit.wanted.clone() {
                Some((title, mine)) if edit.saving => {
                    if title != edit.base.0 {
                        draft(commands, ev::README_DRAFT_TITLE, &edit, json!({ "title": title }));
                    }
                    let title = if title == edit.base.0 { text("title") } else { title };
                    match collab::merge(&edit.base.1, &mine, &theirs).filter(|op| !op.is_noop()) {
                        Some(op) => {
                            let merged = op.apply(&theirs).unwrap_or(mine);
                            draft(commands, ev::README_DRAFT_OP, &edit, json!({ "rev": data["rev"], "op": op.to_json() }));
                            edit.merged = Some((title, merged));
                        }
                        None => publish(st, commands, &edit, &title, &theirs),
                    }
                }
                _ => {
                    edit.base = (text("title"), theirs);
                    out = Some(editor(st, &edit));
                }
            }
        }
        "ack" if edit.saving => {
            if let Some((title, text)) = edit.merged.take() {
                publish(st, commands, &edit, &title, &text);
                // The draft holds it now, so another try starts from here.
                (edit.base, edit.wanted) = ((title, text), None);
            }
        }
        "resync" if edit.saving => draft(commands, ev::README_DRAFT_JOIN, &edit, json!({})),
        "files" => edit.files.extend(data["files"].as_array().into_iter().flatten().filter_map(|f| serde_json::from_value::<Attachment>(f.clone()).ok())),
        "joined" => {
            edit.others.insert(text("connId"), text("name"));
            out = Some(others(&edit));
        }
        "left" => {
            edit.others.remove(&text("connId"));
            out = Some(others(&edit));
        }
        "published" => {
            let who = edit.others.get(&text("connId")).cloned().unwrap_or_else(|| "Somebody".into());
            out = Some(json!({ "type": "readme_note", "message": trf!("{who} published this page.", who) }));
        }
        "closed" => return Some(json!({ "type": "readme_closed", "message": tr("Somebody deleted this page.") })),
        _ => {}
    }
    st.readme.edit = Some(edit);
    out
}

// The editor stays open to try again, with the others' changes in it if ours are in the draft already.
pub fn save_failed(st: &mut ServerState, why: Option<&str>) -> Option<Value> {
    let mut edit = st.readme.edit.clone().filter(|e| e.saving)?;
    (edit.saving, edit.merged) = (false, None);
    let mut out = if edit.wanted.take().is_none() { editor(st, &edit) } else { json!({}) };
    (out["type"], out["message"]) = (json!("readme_refused"), json!(why));
    st.readme.edit = Some(edit);
    Some(out)
}

pub fn saved(st: &mut ServerState, commands: &Commands, page_id: String) -> Value {
    cancel(st, commands);
    json!({ "type": "readme_saved", "page_id": page_id })
}

fn set_banner(st: &ServerState, commands: &Commands, upload: &Upload, events: &Events, command: &Value) -> Option<Value> {
    let channel_id = st.open.clone()?;
    let book = st.book(&channel_id)?;
    let page = command["page_id"].as_str().and_then(|id| book.pages.iter().find(|p| p.id == id));
    let mut change = json!({ "channelId": channel_id, "banner": { "pageId": page.map(|p| &p.id), "value": null } });
    let picked = !command["path"].is_null();
    // A picture picked for a page is meant to be seen, and a page without its picture would get a drawn one.
    let (mut own, key) = page.map_or((book.defaults.clone(), "cover"), |p| (p.own.clone(), "pic"));
    own.insert(key.into(), picked);
    match page {
        Some(p) => change["own"] = json!({ &p.id: own }),
        None => change["defaults"] = json!(own),
    }
    if !picked {
        send(commands, ev::README_SET, change);
        return None;
    }
    let Some((base, token)) = upload.lock().expect("upload").clone() else { return refused(tr("Wait until you\u{2019}re connected to change the picture.")) };
    let (commands, events, file) = (commands.clone(), events.clone(), command.clone());
    std::thread::spawn(move || match crate::attach::one(&base, &token, &file) {
        Ok(id) => {
            change["banner"]["value"] = json!({ "file": id });
            send(&commands, ev::README_SET, change);
        }
        Err(why) => push(&events, json!({ "type": "readme_refused", "message": why })),
    });
    None
}

// Uploads a file for the page being edited, and gives back the mark that shows it there.
pub fn add_file(state: &Arc<Mutex<ServerState>>, commands: &Commands, upload: &Upload, events: &Events, command: &Value) -> Option<Value> {
    let page_id = {
        let mut st = state.lock().expect("state");
        let edit = st.readme.edit.as_mut()?;
        edit.uploading += 1;
        edit.page_id.clone()
    };
    let (state, commands, upload, events, file) = (state.clone(), commands.clone(), upload.clone(), events.clone(), command.clone());
    std::thread::spawn(move || {
        let size = file["path"].as_str().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
        let access = upload.lock().expect("upload").clone();
        let sent = access.ok_or_else(|| tr("Wait until you\u{2019}re connected to add a file.").to_string()).and_then(|(base, token)| crate::attach::one(&base, &token, &file));
        let mut st = state.lock().expect("state");
        let shared = st.readme.edit.as_ref().is_some_and(|e| together(&st, e));
        let Some(edit) = st.readme.edit.as_mut().filter(|e| e.page_id == page_id) else { return };
        edit.uploading = edit.uploading.saturating_sub(1);
        let event = match sent {
            Ok(id) => {
                let name = file["name"].as_str().unwrap_or("file");
                let one = json!({ "fileId": id, "mime": file["mime"], "size": size, "originalName": name, "width": file["width"], "height": file["height"], "hasThumbnail": false });
                edit.files.extend(serde_json::from_value::<Attachment>(one.clone()).ok());
                if shared {
                    draft(&commands, ev::README_DRAFT_FILES, edit, json!({ "files": [one] }));
                }
                json!({ "type": "readme_mark", "text": core::file_mark(name, &id) })
            }
            Err(why) => json!({ "type": "readme_mark", "message": why }),
        };
        drop(st);
        push(&events, event);
    });
    None
}

pub fn handle(st: &mut ServerState, commands: &Commands, upload: &Upload, events: &Events, command: &Value) -> Option<Value> {
    let text = |key: &str| command[key].as_str().map(str::to_string);
    match command["type"].as_str() {
        Some("readme_edit") => edit(st, commands, text("page_id")),
        Some("readme_save") => save(st, commands, &text("title").unwrap_or_default(), &text("text").unwrap_or_default(), command["rules"].as_bool()),
        Some("readme_switch" | "readme_apply_all" | "readme_move" | "readme_delete") => set(st, commands, command),
        Some("readme_banner") => set_banner(st, commands, upload, events, command),
        Some("readme_agree") => {
            send(commands, ev::README_AGREE, json!({ "pageId": command["page_id"] }));
            None
        }
        _ => {
            cancel(st, commands);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    fn page(id: &str, draft: Option<bool>) -> Page {
        Page { id: id.into(), title: format!("Page {id}"), kind: "page".into(), draft, ..Default::default() }
    }

    fn state(pages: Vec<Page>, texts: &[(&str, &str)]) -> ServerState {
        let mut st = ServerState { open: Some("c".into()), permissions_known: true, permissions: vec!["manage_channels".into()], catalogue: vec!["manage_channels".into()], ..Default::default() };
        st.apply_channels(vec![serde_json::from_value(json!({ "id": "c", "name": "guide", "type": "text" })).unwrap()]);
        st.channels[0].readme = Some(Book { pages, ..Default::default() });
        let message = |(id, text): &(&str, &str)| serde_json::from_value(json!({ "conversation_id": "c", "message_id": id, "text": text, "enriched_attachments": [{ "file_id": "f1", "mime": "image/png", "original_name": "a.png" }] })).unwrap();
        st.apply_readme("c", texts.iter().map(message).collect());
        st
    }

    fn sent(rx: &mut UnboundedReceiver<Command>) -> Vec<(&'static str, Value)> {
        std::iter::from_fn(|| rx.try_recv().ok()).filter_map(|c| if let Command::Readme(e, v) = c { Some((e, v)) } else { None }).collect()
    }

    fn url(id: &str, _: bool) -> String {
        format!("https://x/{id}")
    }

    #[test]
    fn a_book_opens_on_its_front_and_every_page_knows_its_neighbours() {
        let st = state(vec![page("a", Some(true)), page("b", None)], &[("a", "# Hi\n\n[a.png](file:f1)\nThen this\n\nhttps://gryt.chat\n"), ("b", "")]);
        let v = view(&st, &url).unwrap();
        assert_eq!((v["front"].clone(), v["may_edit"].clone(), v["banner"]["url"].as_str().unwrap().starts_with("gryt-scene:/hills/")), (json!(true), json!(true), true));
        let a = &v["pages"][0];
        let kinds: Vec<&str> = a["parts"].as_array().unwrap().iter().map(|p| p["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["text", "files", "text", "link"]);
        assert_eq!((a["parts"][1]["message"]["files"][0]["id"].clone(), a["about"].clone(), a["unpublished"].clone(), a["banner"].clone()), (json!("f1"), json!("Then this"), json!(true), Value::Null));
        assert_eq!((a["before"].clone(), a["after"].clone(), a["last"].clone()), (json!({ "title": "guide" }), json!({ "id": "b", "title": "Page b" }), json!(false)));
        assert_eq!((v["pages"][1]["after"].clone(), v["pages"][1]["parts"][0]["kind"].clone()), (json!({ "title": "guide" }), json!("files")));
        assert!(scene_png(v["banner"]["url"].as_str().unwrap()).is_some());
    }

    #[test]
    fn a_switch_changes_one_page_or_every_page_that_has_no_choice_of_its_own() {
        let (tx, mut rx) = unbounded_channel();
        let mut st = state(vec![page("a", None), page("b", None)], &[]);
        st.channels[0].readme.as_mut().unwrap().pages[0].own.insert("toc".into(), false);
        let v = view(&st, &url).unwrap();
        let on = |s: &Value, key: &str| s["parts"].as_array().unwrap().iter().find(|p| p["key"] == key).map(|p| p["on"] == true);
        assert_eq!((on(&v["pages"][0]["settings"], "toc"), on(&v["pages"][1]["settings"], "toc"), on(&v["settings"], "cover")), (Some(false), Some(true), Some(true)));
        let mut ask = |c: Value| {
            let refused = set(&st, &tx, &c).is_some();
            (refused, sent(&mut rx).pop().map(|(_, v)| v))
        };
        assert_eq!(ask(json!({ "type": "readme_switch", "page_id": "a", "key": "by", "on": false })).1.unwrap()["own"]["a"], json!({ "by": false, "toc": false }));
        assert_eq!(ask(json!({ "type": "readme_switch", "key": "front", "on": false })).1.unwrap()["defaults"], json!({ "front": false }));
        assert_eq!(ask(json!({ "type": "readme_apply_all", "page_id": "a" })).1.unwrap()["own"]["b"]["toc"], false);
        assert_eq!(ask(json!({ "type": "readme_switch", "page_id": "a", "key": "gate", "on": true })), (true, None));
        assert_eq!(ask(json!({ "type": "readme_move", "page_id": "b", "up": true })).1.unwrap()["order"], json!([{ "id": "b", "nested": false }, { "id": "a", "nested": false }]));
        assert_eq!(ask(json!({ "type": "readme_move", "page_id": "a", "up": true })), (false, None));
        assert_eq!(ask(json!({ "type": "readme_delete", "page_id": "b" })).1.unwrap()["pageId"], "b");
    }

    #[test]
    fn a_shared_page_is_saved_into_what_the_others_wrote() {
        let (tx, mut rx) = unbounded_channel();
        let mut st = state(vec![page("a", Some(false))], &[("a", "one\ntwo\nthree")]);
        assert!(edit(&mut st, &tx, Some("a".into())).is_none());
        let event = |st: &mut ServerState, e: &str, mut v: Value| {
            v["pageId"] = json!("a");
            draft_event(st, &tx, &format!("readme:draft:{e}"), &v)
        };
        let opened = event(&mut st, "state", json!({ "text": "one\ntwo\nthree", "title": "Page a", "rev": 0, "you": "me", "editors": [{ "connId": "me", "name": "Me" }, { "connId": "k", "name": "Kari" }] })).unwrap();
        assert_eq!((opened["text"].clone(), opened["others"].clone()), (json!("one\ntwo\nthree"), json!(["Kari"])));
        assert_eq!(save(&mut st, &tx, " ", "x", None).unwrap()["message"], "Give the page a title first.");
        assert!(save(&mut st, &tx, "Page a", "1\ntwo\nthree \n", None).is_none());
        event(&mut st, "state", json!({ "text": "one\ntwo\nthree\n[b.png](file:f2)", "title": "New name", "rev": 4, "you": "me" }));
        event(&mut st, "ack", json!({ "rev": 5 }));
        let out = sent(&mut rx);
        assert_eq!(out.iter().map(|(e, _)| *e).collect::<Vec<_>>(), [ev::README_DRAFT_JOIN, ev::README_DRAFT_JOIN, ev::README_DRAFT_OP, ev::README_SAVE]);
        assert_eq!(out[2].1["rev"], 4);
        assert_eq!((out[3].1["text"].clone(), out[3].1["title"].clone(), out[3].1["attachments"].clone()), (json!("1\ntwo\nthree\n[b.png](file:f2)"), json!("New name"), json!(["f1", "f2"])));
        let again = save_failed(&mut st, None).unwrap();
        assert_eq!(again["text"], "1\ntwo\nthree\n[b.png](file:f2)");
        assert_eq!(saved(&mut st, &tx, "a".into())["page_id"], "a");
        assert_eq!(sent(&mut rx)[0].0, ev::README_DRAFT_LEAVE);
        assert!(st.readme.edit.is_none());
    }

    #[test]
    fn without_a_draft_a_page_changed_meanwhile_keeps_both() {
        let (tx, mut rx) = unbounded_channel();
        let mut st = state(vec![page("a", None)], &[("a", "one\ntwo\nthree")]);
        st.readme.messages[0].text = Some("See [#channel](channel:c)".into());
        assert_eq!(edit(&mut st, &tx, Some("a".into())).unwrap()["text"], "See #guide");
        save(&mut st, &tx, "Page a", "Now see #guide", None);
        assert_eq!(sent(&mut rx)[0].1["text"], "Now see [#channel](channel:c)");
        st.readme.messages[0].text = Some("one\ntwo\nthree".into());
        assert_eq!(edit(&mut st, &tx, Some("a".into())).unwrap()["text"], "one\ntwo\nthree");
        st.readme.messages[0].text = Some("one\ntwo\n3".into());
        save(&mut st, &tx, "Page a", "1\ntwo\nthree", None);
        assert_eq!(sent(&mut rx)[0].1["text"], "1\ntwo\n3");
        assert!(save(&mut st, &tx, "Page a", "again", None).is_none(), "one save at a time");
        assert!(save_failed(&mut st, None).unwrap()["text"].is_null());
        assert_eq!(edit(&mut st, &tx, None).unwrap()["title"], "");
        let events = Events::default();
        handle(&mut st, &tx, &Upload::default(), &events, &json!({ "type": "readme_banner", "page_id": "a" }));
        assert_eq!(sent(&mut rx)[0].1, json!({ "channelId": "c", "banner": { "pageId": "a", "value": null }, "own": { "a": { "pic": false } } }));
        st.readme.edit.as_mut().unwrap().uploading = 1;
        assert!(save(&mut st, &tx, "New", "text", Some(true)).is_some(), "a file is still going up");
        st.readme.edit.as_mut().unwrap().uploading = 0;
        save(&mut st, &tx, "New", "text", Some(true));
        assert_eq!(sent(&mut rx)[0].1["id"], Value::Null);
    }
}
