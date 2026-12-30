use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use base64::Engine as _;
use gryt_core::card_editor as ce;
use gryt_core::card_style::{CardProfile, CardStyle, Fade, Fill, BIO_MAX, EDGE, PRONOUNS_MAX, P_OPACITY, P_ROTATE, P_SCALE, STATUS_LINE_MAX};
use gryt_core::http::{boundary, multipart, send, Body};
use gryt_core::owl::{self, Options, EAR_STYLES, PALETTE_NAMES, SCHEMES};
use gryt_core::session::Command;
use gryt_core::{card_icons, owl_designer as od, profile_settings as ps};
use gryt_session::state::{MemberRow, ServerState};
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Value};

use crate::editors::{catalogue, event, live, on, own, tiles, SUGGESTED, SWATCH_URL};
use crate::moderation_pages::act;
use crate::settings_form::{choose, colour, range, section, segment, typed};

const NOT_IN: Msg = msg("Join a server first. Your card lives on the servers you\u{2019}re on.");
const GONE: Msg = msg("Open the page again to change that.");
const MARKS: [&str; 5] = ["\u{1f989}", "\u{2728}", "\u{2764}\u{fe0f}", "\u{1f3ae}", "\u{1f3b5}"];
const BOWTIE: &str = "M104 96 44 66a14 14 0 0 0-20 12v100a14 14 0 0 0 20 12l60-30ZM152 96 212 66a14 14 0 0 1 20 12v100a14 14 0 0 1-20 12l-60-30ZM116 96h24a16 16 0 0 1 16 16v32a16 16 0 0 1-16 16h-24a16 16 0 0 1-16-16v-32a16 16 0 0 1 16-16Z";

// The app draws the card again when this moves on.
static TURN: AtomicU32 = AtomicU32::new(0);

#[derive(Clone)]
pub struct Banner {
    pub path: String,
    pub video: bool,
    mime: String,
}

pub struct CardDraft {
    pub card: CardProfile,
    saved: CardProfile,
    // None is unchanged, and Some(None) takes it off.
    pub banner: Option<Option<Banner>>,
    banner_saved: bool,
}

struct OwlDraft {
    look: Options,
    slot: String,
}

#[derive(Default)]
struct Drafts {
    card: Option<CardDraft>,
    owl: Option<OwlDraft>,
}

// One for the whole app: the card and the owl are the same on every server, and each server is sent this one.
static DRAFTS: PerAccount<Mutex<Drafts>> = PerAccount::new();

pub fn holds(value: &str) -> bool {
    matches!(value, "card" | "card:adjust" | "owl")
}

// The card as it'll be, for the preview.
pub fn draft<T>(f: impl FnOnce(&CardDraft) -> T) -> Option<T> {
    DRAFTS.get().lock().expect("drafts").card.as_ref().map(f)
}

fn me(st: &ServerState) -> Result<&MemberRow, &'static str> {
    st.members.iter().find(|m| m.id == st.me).ok_or(tr(NOT_IN))
}

impl CardDraft {
    fn changed(&self) -> bool {
        self.card != self.saved || (self.banner.is_some() && !self.banner_saved)
    }

    fn has_banner(&self, m: &MemberRow) -> bool {
        self.banner.as_ref().map_or(m.banner.is_some(), Option::is_some)
    }
}

fn edit(key: &str) -> Value {
    json!({ "type": "edit", "page": "card", "key": key })
}

fn everywhere(mut command: Value) -> Value {
    command["everywhere"] = json!("true");
    command
}

fn swatch(style: &CardStyle, id: &str, m: &MemberRow) -> String {
    let mut s = style.clone();
    s.pattern = "none".into();
    let part = |t: &str| crate::previews::escape(t);
    format!("{SWATCH_URL}card/{id}/{}/{}/{}/{}", part(&m.name), m.worn.as_deref().map(part).unwrap_or_default(), part(&m.id), part(&gryt_core::card_style::encode(&s)))
}

// Drawn the way the desktop's tiles are: stronger and smaller than on the card, so they can be told apart.
pub fn swatch_png(pattern: &str, rest: &str) -> Option<String> {
    use gryt_core::card_pattern as cp;
    use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};
    let parts: Vec<String> = rest.split('/').map(gryt_core::md_image::percent_decode).collect::<Option<_>>()?;
    let [name, worn, id, code] = parts.as_slice() else { return None };
    let worn = Some(worn.as_str()).filter(|w| !w.is_empty());
    let mut s = gryt_core::card_style::decode(code).unwrap_or_default();
    let (owl, seed) = (crate::art::owl_colour(name, worn), cp::seed_from_id(id));
    let card = card_vars(&s, &owl, &VarsOptions { appearance: Appearance::Dark, seed, tile: None, mark: None });
    let var = |k: &str| card.vars.get(k).cloned();
    let ground = var("--fc-bg").or_else(|| var("--base")).unwrap_or_else(|| owl.clone());
    let surface = var("--fc-mid").unwrap_or_else(|| owl.clone());
    s.pattern = gryt_core::card_style::pattern_id(&json!(pattern));
    let (tile, mark) = gryt_core::card_marks::pattern_assets_with(&s, name, worn, &|_| None);
    let scatter = ce::pattern(&s.pattern).3 == ce::PatternKind::Scatter;
    let draw = cp::Draw { ink: card.pattern_ink.clone(), alpha: card.pattern_alpha.max(0.35), scale: if scatter { 0.6 } else { 0.9 }, rotate: 0.0, fade: "none", seed, stroke: None, tile, mark: mark.as_ref() };
    let layers = cp::pattern_layers(&s.pattern, &draw, &owl, &card.pattern_ink, &surface);
    let fill = gryt_core::card_look::parse_gradient(Some(layers.base.as_deref().unwrap_or(&ground)))?;
    let over = layers.image.and_then(|url| cp::svg_from_url(&url));
    crate::art::png_sized(&gryt_core::card_look::fill_xml(&fill, over.as_deref(), 110.0, 68.0), 220, 136)
}

fn words(list: &[(&'static str, Msg)]) -> Vec<(Msg, &'static str)> {
    list.iter().map(|(v, l)| (*l, *v)).collect()
}

fn colours(d: &CardDraft, m: &MemberRow) -> Vec<Value> {
    let s = &d.card.card_style;
    let fill = match s.fill { Fill::Owl => "owl", Fill::Solid => "solid", Fill::Gradient => "gradient" };
    let mut first = vec![segment("fill", "", fill, &[(msg("Owl colour"), "owl"), (msg("Solid"), "solid"), (msg("Gradient"), "gradient")])];
    let two = s.fill == Fill::Gradient;
    if s.fill != Fill::Owl {
        first.push(colour("c1", if two { tr("First colour") } else { tr("Colour") }, s.c1.as_deref(), None));
    }
    if two {
        first.extend([colour("c2", tr("Second colour"), s.c2.as_deref(), None), range("angle", tr("Angle"), s.angle, (0, 360, 15), "\u{b0}")]);
    }
    first.push(segment("fills", tr(ce::FILLS.0), if s.colours_banner { "banner" } else { "card" }, &words(&ce::FILL_CHOICES)));
    first.push(range("edge", tr(ce::OUTLINE.0), s.edge.unwrap_or(EDGE.2), (EDGE.0, EDGE.1, 1), " px"));
    let has = d.has_banner(m);
    let mut pick = edit("banner");
    pick["pick"] = json!("media");
    let mut banner = vec![json!({ "kind": "button", "label": if has { tr(ce::CHANGE_BANNER) } else { tr(ce::UPLOAD_BANNER) }, "command": pick })];
    if has {
        banner.push(segment("fade", tr(ce::FADE.0), ce::fade_value(s.fade), &words(&ce::FADES)));
    }
    banner.push(segment("height", tr("Height"), if s.banner_short { "short" } else { "tall" }, &words(&ce::HEIGHTS)));
    if has {
        banner.push(json!({ "kind": "button", "label": tr(ce::REMOVE_BANNER), "danger": true, "command": edit("no_banner") }));
    }
    vec![section(tr(ce::CARD_COLOUR.0), first), section(tr(ce::BANNER), banner)]
}

fn patterns(d: &CardDraft, m: &MemberRow) -> Vec<Value> {
    let s = &d.card.card_style;
    let (_, name, _, _) = ce::pattern(&s.pattern);
    let mut chosen = Vec::new();
    if s.pattern != "none" {
        if ce::is_tunable(&s.pattern) {
            chosen.push(json!({ "kind": "link", "label": name, "text": tr("Size, rotation and strength"), "picture": swatch(s, &s.pattern, m), "command": { "type": "sheet", "value": "card:adjust" } }));
        }
        if !s.colours_banner {
            chosen.push(segment("covers", tr(ce::PATTERN_COVERS.0), if s.cover_card { "card" } else { "banner" }, &words(&ce::COVERS)));
        }
        if d.has_banner(m) {
            chosen.push(segment("sits", tr(ce::PATTERN_SITS.0), if s.p_layer_front { "front" } else { "behind" }, &[(msg("Behind the banner"), "behind"), (msg("In front"), "front")]));
        }
    }
    let all = ce::patterns();
    let kinds: Vec<(&str, Vec<&str>)> = ce::PATTERN_GROUPS.iter().map(|g| (tr(*g), all.iter().filter(|p| *g == p.2).map(|p| p.0).collect())).collect();
    let list = catalogue("pattern", &s.pattern, &kinds, |id| swatch(s, id, m));
    (!chosen.is_empty()).then(|| on("pattern", false, section("", chosen))).into_iter().chain(list).collect()
}

fn about(d: &CardDraft) -> Vec<Value> {
    let text = |v: &Option<String>| v.clone().unwrap_or_default();
    vec![section("", vec![
        live(typed("text", "pronouns", tr(ce::PRONOUNS.0), &text(&d.card.pronouns), tr(ce::PRONOUNS.2)), PRONOUNS_MAX),
        live(typed("text", "status", tr(ce::STATUS.0), &text(&d.card.status_line), tr(ce::STATUS.2)), STATUS_LINE_MAX),
        live(typed("lines", "bio", tr("Bio"), &text(&d.card.bio), tr(ce::BIO_PLACEHOLDER)), BIO_MAX),
    ])]
}

fn card_page(d: &CardDraft, m: &MemberRow) -> Value {
    let under = |tab: &str, s: Vec<Value>| -> Vec<Value> { s.into_iter().map(|s| { let bare = s["bare"] == true; on(tab, bare, s) }).collect() };
    let sections = [under("colour", colours(d, m)), patterns(d, m), under("about", about(d))].concat();
    let tabs: Vec<Value> = [("colour", tr(ce::COLOUR_PANE)), ("pattern", tr(ce::PATTERN_PANE)), ("about", tr(ce::ABOUT_PANE))].map(|(v, l)| json!({ "value": v, "label": l, "jump": (v == "pattern").then_some(ce::PATTERN_GROUPS.map(tr)) })).to_vec();
    let mut menu = vec![
        act(tr(ce::SURPRISE), false, edit("surprise"), None),
        act(tr(ce::COPY_LINK), false, json!({ "type": "copy", "text": ce::link(&d.card.card_style), "toast": tr("Card link copied") }), None),
        act(tr(ce::PASTE_LINK), false, json!({ "type": "edit", "page": "card", "key": "link", "paste": "true" }), None),
    ];
    if d.changed() {
        menu.push(act(tr(ce::UNDO), false, edit("undo"), None));
    }
    let top = d.changed().then(|| act(tr(ce::SAVE), false, everywhere(edit("save")), None));
    let preview = json!({ "kind": "card", "id": m.id, "text": TURN.fetch_add(1, Ordering::Relaxed).to_string() });
    event("card", tr(ce::TITLE), json!({ "preview": preview, "tabs": tabs, "sections": own("card", sections), "top": top, "menu": menu }))
}

fn adjust_page(d: &CardDraft) -> Value {
    let s = &d.card.card_style;
    let mut parts = Vec::new();
    if s.pattern == "icon" {
        let picked = s.p_icon.as_deref().unwrap_or(card_icons::DEFAULT_ICON);
        parts.push(tiles("mark_icon", tr("Icon"), picked, 6, SUGGESTED.iter().map(|n| json!({ "value": n, "label": n.replace('-', " "), "glyph": card_icons::path(n) })).collect()));
    }
    if s.pattern == "emoji" {
        let picked = s.p_emoji.as_deref().map(|e| e.strip_prefix("unicode:").map_or_else(|| format!(":{}:", e.trim_start_matches("server:")), String::from)).unwrap_or_else(|| MARKS[0].into());
        let shown = Some(picked.as_str()).filter(|p| !MARKS.contains(p)).into_iter().chain(MARKS).take(5);
        let mut grid = tiles("mark_emoji", tr("Emoji"), &picked, 6, shown.map(|e| json!({ "value": e, "label": e, "emoji": e })).collect());
        grid["more"] = json!("emoji");
        parts.push(grid);
    }
    parts.extend([
        range("scale", tr("Size"), s.p_scale, (P_SCALE.0, P_SCALE.1, 1), "%"),
        range("rotate", tr("Rotation"), s.p_rotate, (P_ROTATE.0, P_ROTATE.1, 1), "\u{b0}"),
        range("strength", tr("Strength"), s.p_opacity.unwrap_or(20), (P_OPACITY.0, P_OPACITY.1, 1), "%"),
    ]);
    parts.push(json!({ "kind": "button", "label": tr(ce::RESET), "command": { "type": "edit", "page": "card:adjust", "key": "reset" } }));
    let mut body = section("", parts);
    body["bare"] = json!(true);
    event("card:adjust", ce::pattern(&s.pattern).1, json!({ "sections": own("card:adjust", vec![body]) }))
}

fn number(value: &str, (min, max): (i64, i64)) -> Result<i64, &'static str> {
    value.parse::<i64>().map(|v| v.clamp(min, max)).map_err(|_| tr("That isn\u{2019}t a number."))
}

fn change_card(d: &mut CardDraft, key: &str, value: &str, random: &mut dyn FnMut() -> f64) -> Result<(), &'static str> {
    let hex = || gryt_core::links::parse_hex(value).map(|c| format!("#{c:06x}")).ok_or(tr("That isn\u{2019}t a colour."));
    let text = |max: usize| gryt_core::card_style::card_text(&json!(value), max);
    let s = &mut d.card.card_style;
    match key {
        "fill" => {
            let picks = (s.c1.clone().unwrap_or_else(|| ce::START.0.into()), s.c2.clone().filter(|_| s.fill == Fill::Gradient).unwrap_or_else(|| ce::START.1.into()), if s.fill == Fill::Gradient { s.angle } else { ce::START.2 });
            *s = ce::with_fill(s, match value { "solid" => Fill::Solid, "gradient" => Fill::Gradient, _ => Fill::Owl }, &picks);
        }
        "c1" => {
            s.c1 = Some(hex()?);
            if s.fill == Fill::Solid {
                s.c2.clone_from(&s.c1);
            }
        }
        "c2" => s.c2 = Some(hex()?),
        "angle" => s.angle = number(value, (0, 360))?,
        "fills" => {
            s.colours_banner = value == "banner";
            s.p_layer_front |= s.colours_banner && s.pattern != "none";
        }
        "edge" => s.edge = Some(number(value, (EDGE.0, EDGE.1))?).filter(|v| *v != EDGE.2),
        "height" => s.banner_short = value == "short",
        "fade" => s.fade = match value { "banner" => Fade::Banner, "none" => Fade::None, _ => Fade::Bottom },
        "pattern" => s.pattern = gryt_core::card_style::pattern_id(&json!(value)),
        "covers" => s.cover_card = value == "card",
        "sits" => s.p_layer_front = value == "front",
        "scale" => s.p_scale = number(value, (P_SCALE.0, P_SCALE.1))?,
        "rotate" => s.p_rotate = number(value, (P_ROTATE.0, P_ROTATE.1))?,
        "strength" => s.p_opacity = Some(number(value, P_OPACITY)?),
        "reset" => (s.p_scale, s.p_rotate, s.p_opacity) = (P_SCALE.2, P_ROTATE.2, None),
        "mark_icon" => s.p_icon = card_icons::known(value).map(String::from),
        "mark_emoji" => s.p_emoji = Some(value.strip_prefix(':').and_then(|v| v.strip_suffix(':')).map_or_else(|| format!("unicode:{value}"), |n| format!("server:{n}"))),
        "pronouns" => d.card.pronouns = text(PRONOUNS_MAX),
        "status" => d.card.status_line = text(STATUS_LINE_MAX),
        "bio" => d.card.bio = text(BIO_MAX),
        "no_banner" => (d.banner, d.banner_saved) = (Some(None), false),
        "undo" => (d.card, d.banner, d.banner_saved) = (d.saved.clone(), None, false),
        "surprise" => *s = gryt_core::card_builtins::random_card_style(random),
        "link" => *s = gryt_core::card_style::decode(value).ok_or(tr(ce::NO_CARD_COPIED))?,
        _ => return Err(tr("That setting isn\u{2019}t known.")),
    }
    // Read back the way the server would, so the preview is what everybody gets.
    d.card.card_style = gryt_core::card_style::for_wire(&d.card.card_style).map_or_else(CardStyle::default, |v| gryt_core::card_style::normalize(&v));
    Ok(())
}

fn owl_png(name: &str, look: &Options, px: u32) -> Option<String> {
    crate::art::png(&owl::svg_with(&owl::avatar_seed(name)?, px, look), px)
}

fn owl_page(d: &OwlDraft, m: &MemberRow) -> Value {
    let glyph = |slot: &str| match slot {
        "expression" => card_icons::path("eyes"),
        "eyewear" => card_icons::path("eyeglasses"),
        "head" => card_icons::path("baseball-cap"),
        "neck" => Some(BOWTIE.to_string()),
        "body" => card_icons::path("hoodie"),
        _ => card_icons::path("palette"),
    };
    let slots: Vec<Value> = od::PANES.iter().map(|p| p.0).chain([od::COLOUR]).map(|s| json!({ "value": s, "label": od::pane_label(s), "glyph": glyph(s) })).collect();
    let chips = json!({ "kind": "chips", "key": "slot", "label": "", "value": d.slot, "options": slots });
    let tile = |value: &str, label: String, look: &Options| json!({ "value": value, "label": capital(&label), "png": owl_png(&m.name, look, 160) });
    let mut sections = Vec::new();
    if d.slot == od::COLOUR {
        let owls = PALETTE_NAMES.iter().map(|n| tile(n, od::look_label(n).to_string(), &Options { palette: Some(n.to_string()), ..d.look.clone() })).collect();
        sections.push(section("", vec![chips, tiles("palette", tr("Colour"), d.look.palette.as_deref().unwrap_or_default(), 4, owls)]));
        let row = |key: &str, label: &str, now: &Option<String>, all: &[&'static str]| choose("segment", key, label, now.as_deref().unwrap_or_default(), all.iter().map(|v| (v.to_string(), capital(od::look_label(v)))));
        sections.push(section("", vec![row("scheme", tr(od::TIME_OF_DAY), &d.look.scheme, &SCHEMES), row("ears", tr(od::EARS), &d.look.ears, &EAR_STYLES)]));
    } else {
        let slot = od::PANES.iter().map(|p| p.0).find(|s| *s == d.slot).unwrap_or(od::PANES[0].0);
        let bare = tile("", tr(od::NOTHING).into(), &od::wear(&d.look, slot, None));
        let owls = std::iter::once(bare).chain(od::accessories_in(slot).into_iter().map(|a| tile(a.name, od::option_label(a.name), &od::wear(&d.look, slot, Some(a.name))))).collect();
        sections.push(section("", vec![chips, tiles("wear", od::pane_label(slot), od::worn_in(&d.look, slot).unwrap_or_default(), 4, owls)]));
    }
    sections[0]["bare"] = json!(true);
    let edit = |key: &str| json!({ "type": "edit", "page": "owl", "key": key });
    let mut surprise = act(tr(od::SURPRISE_ME), false, edit("surprise"), None);
    surprise["plain"] = json!(true);
    let foot = [surprise, act(tr(od::USE_THIS_OWL), false, everywhere(edit("use")), None)];
    event("owl", tr(od::DESIGN), json!({ "preview": { "kind": "owl", "png": owl_png(&m.name, &d.look, 480) }, "sections": own("owl", sections), "foot": foot }))
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

fn change_owl(d: &mut OwlDraft, key: &str, value: &str, random: &mut dyn FnMut() -> f64) -> Result<(), &'static str> {
    let of = |all: &[&str]| all.iter().find(|v| **v == value).map(|v| v.to_string()).ok_or(tr("That one isn\u{2019}t known."));
    match key {
        "slot" => d.slot = value.into(),
        "palette" => d.look.palette = Some(of(&PALETTE_NAMES)?),
        "scheme" => d.look.scheme = Some(of(&SCHEMES)?),
        "ears" => d.look.ears = Some(of(&EAR_STYLES)?),
        "surprise" => d.look = od::random_look(random),
        "wear" => {
            let slot = od::PANES.iter().map(|p| p.0).find(|s| *s == d.slot).ok_or(tr(GONE))?;
            let name = od::accessories_in(slot).into_iter().find(|a| a.name == value).map(|a| a.name);
            d.look = od::wear(&d.look, slot, name);
        }
        _ => return Err(tr("That setting isn\u{2019}t known.")),
    }
    Ok(())
}

fn start_card(m: &MemberRow) -> CardDraft {
    CardDraft { card: m.profile.clone(), saved: m.profile.clone(), banner: None, banner_saved: false }
}

fn start_owl(m: &MemberRow) -> OwlDraft {
    let look = m.worn.as_deref().and_then(od::look_from_worn).or_else(|| Some(od::look_from_seed(&owl::avatar_seed(&m.name)?))).unwrap_or_default();
    OwlDraft { look, slot: od::PANES[0].0.into() }
}

fn refused(message: &str) -> Value {
    json!({ "type": "refused", "message": message, "fatal": false })
}

fn dice() -> impl FnMut() -> f64 {
    use std::hash::BuildHasher;
    let (state, mut n) = (std::collections::hash_map::RandomState::new(), 0u64);
    move || {
        n += 1;
        (state.hash_one(n) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn post(base: &str, token: &str, kind: &str, file: Option<(&str, &[u8])>) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let url = format!("{base}/api/uploads/{kind}");
    let sent = match file {
        None => rt.block_on(send("DELETE", &url, 64 * 1024, Some(token), None)),
        Some((mime, bytes)) => {
            let edge = boundary();
            let form = multipart(&[], "file", &format!("{kind}.{}", mime.rsplit('/').next().unwrap_or("bin")), mime, bytes, &edge);
            rt.block_on(send("POST", &url, 64 * 1024, Some(token), Some(&Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form })))
        }
    };
    match sent {
        Ok(r) if (200..300).contains(&r.status) => Ok(()),
        Ok(r) if kind == "banner" => Err(ce::banner_error(r.status, &r.body)),
        Ok(r) => Err(ps::upload_error(&r.body, r.status)),
        Err(e) => Err(e.to_string()),
    }
}

// Every server gets its own call of this, since each one keeps its own copy of the card.
fn save_card(link: &crate::Link, events: &crate::Events, st: &ServerState, d: &mut CardDraft) -> Value {
    let payload = ce::payload(&d.card);
    let banner = d.banner.clone();
    let may = ce::may_upload_banner(&st.catalogue, st.permissions_known.then_some(st.permissions.as_slice()));
    (d.saved, d.banner_saved) = (d.card.clone(), true);
    let to = link.upload.lock().expect("upload").clone();
    if let (Some(banner), true, Some((base, token))) = (banner, may, to) {
        let (commands, events) = (link.commands.clone(), events.clone());
        turn::spawn(move || {
            let done = match &banner {
                None => post(&base, &token, "banner", None),
                Some(b) => std::fs::read(&b.path).map_err(|_| tr(ce::CANT_OPEN).to_string()).and_then(|bytes| post(&base, &token, "banner", Some((&b.mime, &bytes)))),
            };
            match done {
                Ok(()) => drop(commands.send(Command::AvatarUpdated)),
                Err(why) => crate::push(&events, json!({ "type": "chat_error", "message": ce::banner_failed(banner.is_some(), &why) })),
            }
            let _ = commands.send(Command::ProfileUpdate(payload));
        });
    } else {
        let _ = link.commands.send(Command::ProfileUpdate(payload));
    }
    match me(st) {
        Ok(m) => card_page(d, m),
        Err(why) => refused(why),
    }
}

fn use_owl(link: &crate::Link, events: &crate::Events, st: &ServerState, m: &MemberRow, d: &OwlDraft) -> Value {
    let worn = owl::encode_worn(&d.look);
    let may = ps::may_upload_picture(&st.catalogue, st.permissions_known.then_some(st.permissions.as_slice()));
    let png = owl_png(&m.name, &d.look, od::AVATAR_SIZE).and_then(|p| base64::engine::general_purpose::STANDARD.decode(p).ok());
    let to = link.upload.lock().expect("upload").clone();
    let commands = link.commands.clone();
    let tell = move || {
        for c in [Command::AvatarWorn(Some(worn)), Command::AvatarUpdated, Command::FetchMembers] {
            let _ = commands.send(c);
        }
    };
    match (png, to) {
        (Some(png), Some((base, token))) if may => {
            let events = events.clone();
            turn::spawn(move || match post(&base, &token, "avatar", Some(("image/png", &png))) {
                Ok(()) => tell(),
                Err(why) => crate::push(&events, json!({ "type": "chat_error", "message": trf!("Couldn\u{2019}t save your owl: {why}", why) })),
            });
        }
        _ => tell(),
    }
    let mut page = owl_page(d, m);
    page["done"] = json!("owl");
    page
}

pub(super) fn run(link: &crate::Link, events: &crate::Events, command: &Value) -> Option<Value> {
    let text = |key: &str| command[key].as_str().unwrap_or_default();
    let drafts = DRAFTS.get();
    let mut d = drafts.lock().expect("drafts");
    let st = link.state.lock().expect("state");
    let m = match me(&st) {
        Ok(m) => m,
        Err(why) => return Some(refused(why)),
    };
    let (page, key, value) = (text("page"), text("key"), text("value"));
    if command["type"] == "settings_page" {
        return Some(match value {
            "owl" => owl_page(d.owl.insert(start_owl(m)), m),
            // Changes that weren't saved are still there.
            "card" if d.card.as_ref().is_some_and(CardDraft::changed) => card_page(d.card.as_ref().expect("a draft"), m),
            "card" => card_page(d.card.insert(start_card(m)), m),
            _ => d.card.as_ref().map_or_else(|| refused(tr(GONE)), |c| adjust_page(c)),
        });
    }
    if page == "owl" {
        let Some(o) = d.owl.as_mut() else { return Some(refused(tr(GONE))) };
        if key == "use" {
            return Some(use_owl(link, events, &st, m, o));
        }
        return Some(match change_owl(o, key, value, &mut dice()) {
            Ok(()) => owl_page(o, m),
            Err(why) => refused(why),
        });
    }
    let Some(c) = d.card.as_mut() else { return Some(refused(tr(GONE))) };
    match key {
        "save" => return Some(save_card(link, events, &st, c)),
        "banner" => {
            let mime = text("mime");
            if !mime.starts_with("image/") && !mime.starts_with("video/") {
                return Some(refused(tr(ce::CANT_OPEN)));
            }
            c.banner = Some(Some(Banner { path: text("path").into(), video: mime.starts_with("video/"), mime: mime.into() }));
            c.banner_saved = false;
        }
        _ => {
            if let Err(why) = change_card(c, key, value, &mut dice()) {
                return Some(refused(why));
            }
        }
    }
    let shown = card_page(c, m);
    if page == "card:adjust" {
        crate::push(events, shown);
        return Some(adjust_page(c));
    }
    Some(shown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> MemberRow {
        MemberRow { id: "user_1".into(), name: "Finch".into(), presence: "online".into(), ..Default::default() }
    }

    fn part<'a>(event: &'a Value, key: &str) -> Option<&'a Value> {
        event["page"]["sections"].as_array().unwrap().iter().flat_map(|s| s["parts"].as_array().unwrap()).find(|p| p["key"] == key)
    }

    #[test]
    fn save_shows_only_while_something_changed() {
        let (m, mut half) = (row(), || 0.5);
        let mut d = start_card(&m);
        assert!(card_page(&d, &m)["page"]["top"].is_null());
        change_card(&mut d, "fill", "solid", &mut half).unwrap();
        change_card(&mut d, "c1", "#00AEA6", &mut half).unwrap();
        change_card(&mut d, "bio", "Mostly on after nine.", &mut half).unwrap();
        let page = card_page(&d, &m);
        assert_eq!((page["page"]["top"]["command"]["everywhere"].as_str(), part(&page, "c1").unwrap()["value"].as_str()), (Some("true"), Some("#00aea6")));
        assert_eq!(ce::payload(&d.card)["bio"], "Mostly on after nine.");
        change_card(&mut d, "undo", "", &mut half).unwrap();
        assert!(card_page(&d, &m)["page"]["top"].is_null() && !d.changed());
        assert!(change_card(&mut d, "link", "hello", &mut half).is_err());
    }

    #[test]
    fn a_gradient_has_two_colours_and_a_pattern_its_own_sheet() {
        let (m, mut half) = (row(), || 0.5);
        let mut d = start_card(&m);
        change_card(&mut d, "fill", "gradient", &mut half).unwrap();
        change_card(&mut d, "pattern", "waves-1", &mut half).unwrap();
        change_card(&mut d, "scale", "9000", &mut half).unwrap();
        let page = card_page(&d, &m);
        assert!(part(&page, "c2").is_some() && part(&page, "angle").is_some());
        let kinds: Vec<&Value> = page["page"]["sections"].as_array().unwrap().iter().filter(|s| s["rule"] == true).collect();
        assert_eq!(kinds.len(), ce::PATTERN_GROUPS.len());
        for url in kinds.iter().map(|s| s["parts"][0]["options"][1]["picture"].as_str().unwrap()) {
            assert!(crate::editors::swatch_png(url).is_some(), "{url}");
        }
        assert_eq!(part(&adjust_page(&d), "scale").unwrap()["value"], P_SCALE.1.to_string());
    }

    #[test]
    fn a_banner_brings_its_fade_and_a_way_off() {
        let m = row();
        let mut d = start_card(&m);
        assert!(part(&card_page(&d, &m), "fade").is_none());
        d.banner = Some(Some(Banner { path: "/x.jpg".into(), video: false, mime: "image/jpeg".into() }));
        assert!(d.changed() && part(&card_page(&d, &m), "fade").is_some());
        change_card(&mut d, "no_banner", "", &mut || 0.5).unwrap();
        assert!(matches!(d.banner, Some(None)) && part(&card_page(&d, &m), "fade").is_none());
    }

    #[test]
    fn an_owl_wears_one_thing_a_slot_and_can_take_it_off() {
        let m = row();
        let mut d = start_owl(&m);
        let slot = od::PANES[1].0;
        let name = od::accessories_in(slot)[0].name;
        change_owl(&mut d, "slot", slot, &mut || 0.5).unwrap();
        change_owl(&mut d, "wear", name, &mut || 0.5).unwrap();
        let page = owl_page(&d, &m);
        assert_eq!(part(&page, "wear").unwrap()["value"], name);
        assert!(part(&page, "wear").unwrap()["options"].as_array().unwrap().iter().all(|o| o["png"].is_string()));
        assert_eq!(od::look_from_worn(&owl::encode_worn(&d.look)).as_ref().and_then(|l| od::worn_in(l, slot)), Some(name));
        change_owl(&mut d, "wear", "", &mut || 0.5).unwrap();
        assert_eq!(od::worn_in(&d.look, slot), None);
        assert!(change_owl(&mut d, "palette", "plaid", &mut || 0.5).is_err());
    }
}
