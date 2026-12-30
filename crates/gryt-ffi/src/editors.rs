use gryt_core::trf;
use gryt_core::lang::{Msg, msg, tr};
use std::sync::Mutex;

use gryt_core::channel_kind::{from_fields, Kind};
use gryt_core::channel_poster as cp;
use gryt_core::forum_tags::{self as ft, Tag};
use gryt_core::session::Command;
use gryt_core::card_icons;
use gryt_session::state::{ChannelRow, ServerState};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};

use crate::moderation_pages::act;
use crate::settings_form::{colour, note, range, section, segment, typed};

const GONE: Msg = msg("That channel isn\u{2019}t there any more.");
const NOT_YOURS: Msg = msg("You need Manage channels for that.");
const ICONS: usize = 60;
// Shown before anything is searched for; the whole library starts with nine aeroplanes.
pub const SUGGESTED: [&str; 47] = [
    "chat-teardrop-text", "speaker-high", "game-controller", "hammer", "megaphone", "music-notes", "camera", "bug", "code", "book-open", "coffee", "fire",
    "flag", "heart", "lightbulb", "moon", "star", "wrench", "trophy", "paw-print", "plant", "rocket", "film-slate", "globe",
    "gift", "headphones", "question", "calendar", "chart-bar", "chats-teardrop", "newspaper", "palette", "pizza", "robot", "sword", "puzzle-piece",
    "tree", "airplane", "bicycle", "cat", "dog", "bird", "ghost", "crown", "lock", "microphone", "tent",
];
const NO_PATTERN: &str = "none";
const TAG_EMOJI: [&str; 5] = ["\u{1f527}", "\u{1f4f7}", "\u{1f41b}", "\u{1f4a1}", "\u{2764}\u{fe0f}"];

// What's being changed on the page that's open, so two quick changes don't undo each other.
#[derive(Default)]
pub struct Drafts {
    look: Option<Look>,
    tag: Option<TagDraft>,
}

static DRAFTS: PerAccount<Mutex<Drafts>> = PerAccount::new();

#[derive(Clone, Default)]
struct Look {
    channel: String,
    poster: Option<Value>,
    colour: Option<String>,
    icon: Option<&'static str>,
    // Only on screen: what's searched for, and a picture not chosen yet.
    search: String,
    picture: bool,
}

#[derive(Clone)]
struct TagDraft {
    channel: String,
    id: Option<String>,
    tag: Tag,
}

pub struct Answer {
    pub page: Value,
    pub send: Option<Command>,
}

impl From<Value> for Answer {
    fn from(page: Value) -> Self {
        Answer { page, send: None }
    }
}

fn channel<'a>(st: &'a ServerState, id: &str) -> Result<&'a ChannelRow, &'static str> {
    st.channels.iter().find(|c| c.id == id).ok_or(tr(GONE))
}

fn kind(c: &ChannelRow) -> Kind {
    from_fields(Some(&c.kind), c.layout.as_deref(), c.automated)
}

// A poster sits at the top of message history, which these two don't have.
fn has_poster(c: &ChannelRow) -> bool {
    !matches!(kind(c), Kind::Forum | Kind::Readme)
}

pub fn event(value: &str, label: &str, page: Value) -> Value {
    let mut page = page;
    (page["value"], page["label"], page["hint"]) = (json!(value), json!(label), json!(""));
    json!({ "type": "settings_page", "page": page })
}

// Every part on a page changes that page, unless it says otherwise.
pub fn own(value: &str, mut sections: Vec<Value>) -> Vec<Value> {
    for part in sections.iter_mut().flat_map(|s| s["parts"].as_array_mut()).flatten() {
        if part["key"].is_string() && part["command"].is_null() {
            part["command"] = json!({ "type": "edit", "page": value, "key": part["key"] });
        }
    }
    sections
}

pub fn on(tab: &str, bare: bool, mut s: Value) -> Value {
    (s["tab"], s["bare"]) = (json!(tab), json!(bare));
    s
}

pub fn live(mut part: Value, limit: usize) -> Value {
    (part["live"], part["limit"]) = (json!(true), json!(limit));
    part
}

pub fn tiles(key: &str, label: &str, value: &str, columns: usize, options: Vec<Value>) -> Value {
    json!({ "kind": "tiles", "key": key, "label": label, "value": value, "columns": columns, "options": options })
}

fn fresh(c: &ChannelRow) -> Look {
    let poster = c.poster.as_ref().map(cp::to_value);
    Look { channel: c.id.clone(), poster, colour: c.colour.clone(), icon: c.icon, ..Default::default() }
}

// A pattern on a colour or a card, drawn when a phone asks for its address: there are over 300 of them.
pub const SWATCH_URL: &str = "gryt-swatch:/";

pub fn swatch_png(url: &str) -> Option<String> {
    let mut parts = url.strip_prefix(SWATCH_URL)?.splitn(3, '/');
    let (on, pattern, rest) = (parts.next()?, parts.next()?, parts.next()?);
    if on == "card" {
        return crate::profile_editors::swatch_png(pattern, rest);
    }
    let style = json!({ "layout": "classic", "fill": "solid", "c1": format!("#{rest}"), "pattern": Some(pattern).filter(|p| *p != NO_PATTERN) });
    let look = cp::look(&cp::parse(Some(&style))?, "swatch", false);
    let drawn = look.pattern.as_deref().and_then(gryt_core::card_pattern::svg_from_url);
    let fill = gryt_core::card_look::parse_gradient(Some(&look.fill))?;
    crate::art::png_sized(&gryt_core::card_look::fill_xml(&fill, drawn.as_deref(), 110.0, 68.0), 220, 136)
}

// One long list with a line and a name between the kinds, and None at the very top.
pub fn catalogue(tab: &str, picked: &str, all: &[(&str, Vec<&str>)], url: impl Fn(&str) -> String) -> Vec<Value> {
    all.iter()
        .enumerate()
        .map(|(i, (family, ids))| {
            let none = (i == 0).then_some(NO_PATTERN);
            let options = none.into_iter().chain(ids.iter().copied().filter(|id| *id != NO_PATTERN)).map(|id| json!({ "value": id, "label": if id == NO_PATTERN { tr("None") } else { gryt_core::card_editor::pattern(id).1 }, "picture": url(id) })).collect();
            let mut s = on(tab, true, section(family, vec![tiles("pattern", family, picked, 3, options)]));
            s["rule"] = json!(true);
            s
        })
        .collect()
}

fn icons(l: &Look, c: &ChannelRow) -> Value {
    let label = |name: &str| {
        let mut words = name.replace('-', " ");
        words[..1].make_ascii_uppercase();
        words
    };
    let tile = |value: &str, name: &str, label: String| json!({ "value": value, "label": label, "glyph": card_icons::path(name) });
    let looking = !l.search.trim().is_empty();
    let own = l.icon.filter(|i| !SUGGESTED.contains(i));
    let names: Vec<&str> = if looking { card_icons::search(&l.search, ICONS) } else { own.into_iter().chain(SUGGESTED).filter(|n| *n != kind(c).icon()).collect() };
    let default = (!looking).then(|| tile("", kind(c).icon(), tr("Default").into()));
    let found: Vec<Value> = default.into_iter().chain(names.into_iter().map(|n| tile(n, n, label(n)))).collect();
    let grid = if found.is_empty() { note(tr("No icon matches that.")) } else { tiles("icon", tr("Icon"), l.icon.unwrap_or_default(), 6, found) };
    section(tr("Icon"), vec![live(typed("text", "search", "", &l.search, tr("Search icons, like robot or megaphone")), 40), grid])
}

fn poster(l: &Look, takes_icon: bool) -> Vec<Value> {
    let layout = l.poster.as_ref().and_then(|p| p["layout"].as_str()).unwrap_or("none");
    let mut top = vec![segment("layout", tr("Layout"), layout, &cp::LAYOUTS)];
    let Some(p) = l.poster.as_ref() else { return vec![on("poster", false, section("", top))] };
    let text = |key: &str| p[key].as_str();
    let c1 = text("c1").unwrap_or(cp::default_c1());
    if layout == "quiet" {
        return vec![on("poster", false, section("", top)), on("poster", false, section(tr("Mark"), vec![colour("c1", "", Some(c1), None)]))];
    }
    let words = p["words"] != false;
    if takes_icon {
        top.push(json!({ "kind": "switch", "key": "words", "label": tr("Text on the banner"), "on": words }));
    }
    let (media, gradient) = (text("image").is_some(), text("fill") == Some("gradient"));
    let fill = if media || l.picture { "media" } else if gradient { "gradient" } else { "solid" };
    let fills: &[(Msg, &str)] = if takes_icon { &[(msg("Solid"), "solid"), (msg("Gradient"), "gradient"), (msg("Picture"), "media")] } else { &cp::FILLS[..2] };
    let mut back = vec![segment("fill", "", fill, fills)];
    if fill == "media" {
        back.push(json!({ "kind": "button", "label": if media { tr("Choose another file") } else { tr("Choose a picture or video") }, "command": { "type": "edit", "page": format!("look:{}", l.channel), "key": "media", "pick": "media" } }));
        if media && words {
            back.push(range("shade", tr("Shade"), p["shade"].as_i64().unwrap_or(100), (0, 100, 5), "%"));
        }
    } else {
        back.push(colour("c1", if gradient { tr("First colour") } else { tr("Colour") }, Some(c1), None));
        if gradient {
            back.extend([colour("c2", tr("Second colour"), text("c2"), None), range("angle", tr("Angle"), p["angle"].as_i64().unwrap_or(0), (0, 360, 15), "\u{b0}")]);
        }
    }
    let mut out = vec![on("poster", false, section("", top)), on("poster", false, section(tr("Background"), back))];
    if fill != "media" {
        out.extend(catalogue("poster", text("pattern").unwrap_or(NO_PATTERN), &cp::swatch_patterns(), |id| format!("{SWATCH_URL}poster/{id}/{}", c1.trim_start_matches('#'))));
    }
    out
}

fn look_page(st: &ServerState, l: &Look) -> Result<Value, &'static str> {
    let c = channel(st, &l.channel)?;
    let value = format!("look:{}", c.id);
    let mut sections = vec![on("icon", false, section(tr("Colour"), vec![colour("colour", "", l.colour.as_deref(), Some(tr("No colour"))), note(tr("For the icon in the list and the channel\u{2019}s header."))]))];
    if c.takes_icon {
        sections.push(on("icon", true, icons(l, c)));
    }
    let mut tabs = vec![json!({ "value": "icon", "label": tr("Icon"), "preview": { "kind": "channels", "id": c.id } })];
    if has_poster(c) {
        sections.extend(poster(l, c.takes_icon));
        let jump: Vec<&Value> = sections.iter().filter(|s| s["rule"] == true).map(|s| &s["title"]).collect();
        let jump = json!(jump);
        tabs.push(json!({ "value": "poster", "label": tr("Poster"), "preview": { "kind": "poster", "id": c.id, "text": tr("No poster. The channel starts with its name.") }, "jump": jump }));
    }
    Ok(event(&value, &c.name, json!({ "tabs": tabs, "sections": own(&value, sections) })))
}

fn change_look(l: &mut Look, key: &str, value: &str, on: bool) -> Result<(), &'static str> {
    let hex = || gryt_core::links::parse_hex(value).map(|c| format!("#{c:06x}"));
    let number = || value.parse::<i64>().map_err(|_| "That isn\u{2019}t a number.");
    let patch = match key {
        "search" => return Ok(l.search = value.chars().take(40).collect()),
        "colour" => return Ok(l.colour = hex()),
        "icon" => return Ok(l.icon = card_icons::known(value)),
        "layout" if value == "none" => return Ok(l.poster = None),
        "layout" => json!({ "layout": value }),
        "fill" if value == "media" => return Ok(l.picture = true),
        "fill" => {
            l.picture = false;
            let now = cp::patched(l.poster.as_ref(), json!({}));
            return Ok(l.poster = Some(cp::with_fill(&now, value == "gradient")));
        }
        "words" => json!({ "words": if on { Value::Null } else { json!(false) } }),
        "c1" | "c2" => json!({ key: hex().ok_or(tr("That isn\u{2019}t a colour."))? }),
        "angle" | "shade" => json!({ key: number()? }),
        "pattern" => json!({ "pattern": Some(value).filter(|v| *v != NO_PATTERN) }),
        _ => return Err(tr("That setting isn\u{2019}t known.")),
    };
    // Read back, so only what a poster can hold goes out.
    l.poster = cp::parse(Some(&cp::patched(l.poster.as_ref(), patch))).as_ref().map(cp::to_value);
    Ok(())
}

fn save_look(l: &Look) -> Command {
    Command::SaveChannelLook { channel_id: l.channel.clone(), poster: l.poster.clone(), color: l.colour.clone(), icon: l.icon.map(String::from) }
}

// A picture or video that's on the server now.
pub fn with_media(st: &ServerState, d: &mut Drafts, id: &str, file: &str, video: bool) -> Result<Answer, &'static str> {
    let l = d.look.as_mut().filter(|l| l.channel == id).ok_or(tr(GONE))?;
    (l.poster, l.picture) = (Some(cp::with_media(l.poster.as_ref(), file, video, &[])), false);
    Ok(Answer { page: look_page(st, l)?, send: Some(save_look(l)) })
}

fn tags_page(c: &ChannelRow) -> Value {
    let value = format!("tags:{}", c.id);
    let rows: Vec<Value> = c
        .forum_tags
        .iter()
        .map(|t| json!({ "kind": "link", "label": t.name, "emoji": t.emoji, "dot": t.color, "command": { "type": "sheet", "value": format!("tag:{}:{}", c.id, t.id) } }))
        .collect();
    let mut about = section("", vec![note(tr("People pick from these when they post a topic."))]);
    about["bare"] = json!(true);
    let sections: Vec<Value> = (!rows.is_empty()).then(|| section("", rows)).into_iter().chain([about]).collect();
    let top = act(tr("New tag"), false, json!({ "type": "sheet", "value": format!("tag:{}:", c.id) }), None);
    event(&value, tr("Tags"), json!({ "top": top, "sections": sections }))
}

fn tag_page(d: &TagDraft) -> Value {
    let value = format!("tag:{}:{}", d.channel, d.id.as_deref().unwrap_or_default());
    let picked = d.tag.emoji.as_deref().unwrap_or_default();
    // One chosen from the picker takes the first place, so it shows as chosen.
    let shown: Vec<&str> = Some(picked).filter(|p| !p.is_empty() && !TAG_EMOJI.contains(p)).into_iter().chain(TAG_EMOJI).take(5).collect();
    let mut emoji = tiles("emoji", tr("Emoji"), picked, 6, shown.iter().map(|e| json!({ "value": e, "label": e, "emoji": e })).collect());
    emoji["more"] = json!("emoji");
    let parts = vec![live(typed("text", "name", tr("Name"), &d.tag.name, tr("Name the tag")), ft::MAX_NAME), emoji, colour("colour", tr("Colour"), d.tag.color.as_deref(), Some(tr("No colour")))];
    let edit = |key: &str| json!({ "type": "edit", "page": value, "key": key });
    let mut foot = vec![act(if d.id.is_some() { tr("Save") } else { tr("Add tag") }, false, edit("save"), None)];
    if d.id.is_some() {
        foot.push(act(tr("Delete tag"), true, edit("delete"), Some((trf!("Delete {name}?", name = d.tag.name), tr("Topics that have it lose it.").into(), tr("Delete")))));
    }
    let mut body = section("", parts);
    body["bare"] = json!(true);
    event(&value, if d.id.is_some() { tr("Edit tag") } else { tr("New tag") }, json!({ "sections": own(&value, vec![body]), "foot": foot }))
}

fn change_tag(c: &ChannelRow, d: &mut TagDraft, key: &str, value: &str) -> Result<Option<Vec<Tag>>, &'static str> {
    let text = |v: &str| Some(v.to_string()).filter(|v| !v.is_empty());
    match key {
        "name" => d.tag.name = value.chars().take(ft::MAX_NAME).collect(),
        // Drawn as plain text beside the tag's name, where a server's own emoji is only its name.
        "emoji" if value.starts_with(':') => return Err(tr("Pick one that isn\u{2019}t this server\u{2019}s own.")),
        // Tapping the chosen one again takes it off.
        "emoji" => d.tag.emoji = text(value).filter(|v| Some(v) != d.tag.emoji.as_ref()),
        "colour" => d.tag.color = text(value),
        "delete" => return Ok(Some(c.forum_tags.iter().filter(|t| Some(&t.id) != d.id.as_ref()).cloned().collect())),
        "save" => {
            let others: Vec<Tag> = c.forum_tags.iter().filter(|t| Some(&t.id) != d.id.as_ref()).cloned().collect();
            let ft::Added::Tag(made) = ft::add(&others, &d.tag.name) else { return Err(tr("Give the tag a name of its own.")) };
            let tag = Tag { id: d.id.clone().unwrap_or(made.id), name: made.name, ..d.tag.clone() };
            let mut tags = c.forum_tags.clone();
            match tags.iter_mut().find(|t| Some(&t.id) == d.id.as_ref()) {
                Some(old) => *old = tag,
                None => tags.push(tag),
            }
            return Ok(Some(tags));
        }
        _ => return Err(tr("That setting isn\u{2019}t known.")),
    }
    Ok(None)
}

pub fn holds(value: &str) -> bool {
    ["look:", "tags:", "tag:"].iter().any(|p| value.starts_with(p))
}

pub fn open(st: &ServerState, d: &mut Drafts, value: &str) -> Result<Value, &'static str> {
    if !crate::sidebar::can_manage(st) {
        return Err(tr(NOT_YOURS));
    }
    let (page, id) = value.split_once(':').unwrap_or_default();
    if page == "tag" {
        let (id, tag) = id.rsplit_once(':').ok_or(tr(GONE))?;
        let old = channel(st, id)?.forum_tags.iter().find(|t| t.id == tag);
        let blank = Tag { id: String::new(), name: String::new(), emoji: None, color: None };
        let draft = TagDraft { channel: id.into(), id: old.map(|t| t.id.clone()), tag: old.cloned().unwrap_or(blank) };
        return Ok(tag_page(d.tag.insert(draft)));
    }
    let c = channel(st, id)?;
    if page == "tags" { Ok(tags_page(c)) } else { look_page(st, d.look.insert(fresh(c))) }
}

pub fn edit(st: &ServerState, d: &mut Drafts, command: &Value) -> Result<Answer, &'static str> {
    if !crate::sidebar::can_manage(st) {
        return Err(tr(NOT_YOURS));
    }
    let text = |key: &str| command[key].as_str().unwrap_or_default();
    let (page, key) = (text("page"), text("key"));
    if page.starts_with("tag:") {
        let draft = d.tag.as_mut().ok_or(tr(GONE))?;
        let c = channel(st, &draft.channel)?;
        let Some(tags) = change_tag(c, draft, key, text("value"))? else { return Ok(tag_page(draft).into()) };
        let c = ChannelRow { forum_tags: tags, ..c.clone() };
        let mut list = tags_page(&c);
        list["done"] = json!(page);
        return Ok(Answer { page: list, send: Some(crate::channels::saved(&c)) });
    }
    let l = d.look.as_mut().filter(|l| page.strip_prefix("look:") == Some(&l.channel)).ok_or(tr(GONE))?;
    let was = (l.poster.clone(), l.colour.clone(), l.icon);
    change_look(l, key, text("value"), text("on") == "true")?;
    let send = (was != (l.poster.clone(), l.colour.clone(), l.icon)).then(|| save_look(l));
    Ok(Answer { page: look_page(st, l)?, send })
}

pub(super) fn run(link: &crate::Link, events: &crate::Events, command: &Value) -> Option<Value> {
    let refused = |message: &str| json!({ "type": "refused", "message": message, "fatal": false });
    let drafts = DRAFTS.get();
    let mut d = drafts.lock().expect("drafts");
    let st = link.state.lock().expect("state");
    if command["type"] == "settings_page" {
        return Some(open(&st, &mut d, command["value"].as_str().unwrap_or_default()).unwrap_or_else(refused));
    }
    if command["key"] == "media" {
        if !crate::sidebar::can_manage(&st) {
            return Some(refused(tr(NOT_YOURS)));
        }
        let Some((base, token)) = link.upload.lock().expect("upload").clone() else { return Some(refused(tr("Wait until you\u{2019}re connected."))) };
        let (state, commands, events, command) = (link.state.clone(), link.commands.clone(), events.clone(), command.clone());
        turn::spawn(move || {
            let sent = crate::attach::one(&base, &token, &command);
            let drafts = DRAFTS.get();
            let mut d = drafts.lock().expect("drafts");
            let id = command["page"].as_str().and_then(|p| p.strip_prefix("look:")).unwrap_or_default();
            let video = command["mime"].as_str().is_some_and(|m| m.starts_with("video/"));
            let done = sent.and_then(|file| with_media(&state.lock().expect("state"), &mut d, id, &file, video).map_err(String::from));
            crate::push(&events, answered(&commands, done).unwrap_or_else(|why| json!({ "type": "refused", "message": why, "fatal": false })));
        });
        return None;
    }
    Some(answered(&link.commands, edit(&st, &mut d, command)).unwrap_or_else(refused))
}

pub fn answered<E>(commands: &tokio::sync::mpsc::UnboundedSender<Command>, a: Result<Answer, E>) -> Result<Value, E> {
    a.map(|a| {
        if let Some(c) = a.send {
            let _ = commands.send(c);
        }
        a.page
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(kind: &str, layout: Option<&str>) -> ServerState {
        let mut st = ServerState { is_owner: true, permissions_known: true, ..Default::default() };
        let tag = Tag { id: "bug".into(), name: "Bug".into(), emoji: Some("\u{1f41b}".into()), color: None };
        st.channels.push(ChannelRow { id: "c1".into(), name: "general".into(), kind: kind.into(), layout: layout.map(String::from), takes_icon: true, forum_tags: vec![tag], ..Default::default() });
        st
    }

    fn act_on(st: &ServerState, d: &mut Drafts, page: &str, key: &str, value: &str) -> Result<Answer, &'static str> {
        edit(st, d, &json!({ "type": "edit", "page": page, "key": key, "value": value }))
    }

    fn part<'a>(event: &'a Value, key: &str) -> Option<&'a Value> {
        event["page"]["sections"].as_array().unwrap().iter().flat_map(|s| s["parts"].as_array().unwrap()).find(|p| p["key"] == key)
    }

    #[test]
    fn two_quick_changes_both_go_out() {
        let (st, mut d) = (state("text", None), Drafts::default());
        open(&st, &mut d, "look:c1").unwrap();
        act_on(&st, &mut d, "look:c1", "layout", "classic").unwrap();
        act_on(&st, &mut d, "look:c1", "c1", "#00AEA6").unwrap();
        let a = act_on(&st, &mut d, "look:c1", "icon", "robot").unwrap();
        let Some(Command::SaveChannelLook { poster, icon, .. }) = a.send else { panic!("nothing went out") };
        assert_eq!((poster.unwrap()["c1"].as_str(), icon.as_deref()), (Some("#00aea6"), Some("robot")));
        assert_eq!(part(&a.page, "icon").unwrap()["value"], "robot");
    }

    #[test]
    fn looking_around_sends_nothing() {
        let (st, mut d) = (state("text", None), Drafts::default());
        open(&st, &mut d, "look:c1").unwrap();
        act_on(&st, &mut d, "look:c1", "layout", "classic").unwrap();
        for (key, value) in [("search", "robot"), ("fill", "media")] {
            assert!(act_on(&st, &mut d, "look:c1", key, value).unwrap().send.is_none(), "{key}");
        }
        let page = with_media(&st, &mut d, "c1", "f1", false).unwrap();
        assert!(page.send.is_some() && part(&page.page, "shade").is_some() && part(&page.page, "pattern").is_none());
        assert!(act_on(&st, &mut d, "look:other", "icon", "robot").is_err());
    }

    #[test]
    fn every_suggested_icon_is_in_the_library() {
        assert_eq!(SUGGESTED.iter().filter(|n| card_icons::known(n).is_none()).count(), 0);
    }

    #[test]
    fn patterns_come_in_one_list_by_kind_and_draw_from_their_address() {
        let (st, mut d) = (state("text", None), Drafts::default());
        open(&st, &mut d, "look:c1").unwrap();
        let page = act_on(&st, &mut d, "look:c1", "layout", "classic").unwrap().page;
        let kinds: Vec<&Value> = page["page"]["sections"].as_array().unwrap().iter().filter(|s| s["rule"] == true).collect();
        assert_eq!(page["page"]["tabs"][1]["jump"].as_array().unwrap().len(), kinds.len());
        let options = |s: &Value| s["parts"][0]["options"].as_array().unwrap().clone();
        assert_eq!(options(kinds[0])[0]["value"], "none");
        assert!(kinds[1..].iter().all(|s| options(s)[0]["value"] != "none"));
        for url in [&options(kinds[0])[0]["picture"], &options(kinds[2])[0]["picture"]] {
            assert!(swatch_png(url.as_str().unwrap()).is_some(), "{url}");
        }
        assert!(swatch_png("gryt-swatch:/poster/waves-1").is_none());
    }

    #[test]
    fn a_forum_has_no_poster_and_only_managers_get_in() {
        let (mut st, mut d) = (state("text", Some("forum")), Drafts::default());
        assert_eq!(open(&st, &mut d, "look:c1").unwrap()["page"]["tabs"].as_array().unwrap().len(), 1);
        st.is_owner = false;
        assert!(open(&st, &mut d, "look:c1").is_err() && act_on(&st, &mut d, "look:c1", "icon", "robot").is_err());
    }

    #[test]
    fn a_tag_goes_out_when_it_is_saved_and_needs_a_name_of_its_own() {
        let (st, mut d) = (state("text", Some("forum")), Drafts::default());
        open(&st, &mut d, "tag:c1:").unwrap();
        assert!(act_on(&st, &mut d, "tag:c1:", "save", "").is_err());
        assert!(act_on(&st, &mut d, "tag:c1:", "name", "bug").unwrap().send.is_none());
        assert!(act_on(&st, &mut d, "tag:c1:", "save", "").is_err());
        act_on(&st, &mut d, "tag:c1:", "name", "Build help").unwrap();
        act_on(&st, &mut d, "tag:c1:", "colour", "#00a1db").unwrap();
        let a = act_on(&st, &mut d, "tag:c1:", "save", "").unwrap();
        let Some(Command::SaveChannel { tags, .. }) = a.send else { panic!("nothing went out") };
        assert_eq!((tags.len(), tags[1].color.as_deref()), (2, Some("#00a1db")));
        assert_eq!((&a.page["done"], &a.page["page"]["value"]), (&json!("tag:c1:"), &json!("tags:c1")));
        open(&st, &mut d, "tag:c1:bug").unwrap();
        let Some(Command::SaveChannel { tags, .. }) = act_on(&st, &mut d, "tag:c1:bug", "delete", "").unwrap().send else { panic!() };
        assert!(tags.is_empty());
    }
}
