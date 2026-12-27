use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::dm::Conversation;
use gryt_core::dm_theme::{self as dt, Background, DmTheme, Fill, Look, Mode};
use gryt_core::dm_theme_art::thumb;
use gryt_core::links::PalettePoint;
use gryt_core::session::Command;

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, Client};

pub const TITLE: &str = "Theme";
const DEFAULT: &str = "Default";
const CUSTOM: &str = "Custom";
const PICTURE: &str = "Picture";
const NOT_READ: &str = "That picture couldn\u{2019}t be read.";
pub const NOT_ENCRYPTED: &str = "Theme pictures aren\u{2019}t end-to-end encrypted.";

struct Picking {
    host: String,
    conversation_id: String,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
    opened_with: Option<DmTheme>,
    draft: Option<DmTheme>,
}

static PICKING: Mutex<Option<Picking>> = Mutex::new(None);
static UPLOADING: Mutex<Option<Vec<PalettePoint>>> = Mutex::new(None);
static PALETTES: Mutex<Option<std::collections::HashMap<String, Vec<PalettePoint>>>> = Mutex::new(None);

// Colours of a picture this device put in a theme, for the placeholder while the server checks it.
pub fn palette_of(file: &str) -> Vec<PalettePoint> {
    PALETTES.lock().expect("theme palettes").as_ref().and_then(|m| m.get(file).cloned()).unwrap_or_default()
}

// Six placed colours for the placeholder, and sixteen to pick bubble colours from.
fn colours_of(path: &std::path::Path) -> Option<(Vec<PalettePoint>, Vec<u32>)> {
    let picture = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let pack = |p: &image::Rgba<u8>| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
    let (cols, rows) = if picture.width() >= picture.height() { (3, 2) } else { (2, 3) };
    let at = |i: u32, n: u32| (2 * i + 1) as f32 / (2 * n) as f32;
    let points = picture.thumbnail_exact(cols, rows).to_rgba8().enumerate_pixels().map(|(x, y, p)| PalettePoint { x: at(x, cols), y: at(y, rows), colour: pack(p) }).collect();
    let colours = picture.thumbnail_exact(4, 4).to_rgba8().pixels().map(pack).collect();
    Some((points, colours))
}

fn choose_picture(c: &mut Client, cx: &mut Context<Client>) {
    if UPLOADING.lock().expect("theme upload").is_some() {
        return;
    }
    let shared = c.shared.clone();
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |_, _| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        if let Some(path) = paths.into_iter().next() {
            use_picture(&shared, path);
        }
    })
    .detach();
}

pub fn use_picture(shared: &std::sync::Arc<std::sync::Mutex<crate::Shared>>, path: std::path::PathBuf) {
    let Some((points, colours)) = colours_of(&path) else {
        let mut st = shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("attach", NOT_READ, crate::toasts::Tone::Bad, crate::now_ms()));
        crate::wake();
        return;
    };
    *UPLOADING.lock().expect("theme upload") = Some(points.clone());
    crate::wake();
    crate::attach_upload::picture(shared, path, move |file| {
        UPLOADING.lock().expect("theme upload").take();
        if let Some(file) = file {
            PALETTES.lock().expect("theme palettes").get_or_insert_with(Default::default).insert(file.clone(), points);
            pick(Some(dt::from_picture(&file, &colours)));
        }
    });
}

fn picture_tile(on: bool, cx: &mut Context<Client>) -> AnyElement {
    let uploading = UPLOADING.lock().expect("theme upload").clone();
    let shown = if on { crate::appearance::dm_picture() } else { None };
    let cover = |i: gpui::Img| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover);
    let face = match (&uploading, &shown) {
        (Some(points), _) => crate::images::revealing(Some("dm-theme-uploading"), None, points, Some((16, 9)), cover),
        (None, Some(url)) => crate::images::revealing(Some(url), crate::images::cache().get(url), &palette_of(draft().and_then(|d| d.image).map(|p| p.file).as_deref().unwrap_or("")), Some((16, 9)), cover),
        (None, None) => vec![icons::icon(icons::IMAGE_FILL, 18.0, t::MUTED).into_any_element()],
    };
    div()
        .id("dm-theme-picture")
        .flex()
        .flex_col()
        .gap(px(5.0))
        .min_w(px(0.0))
        .cursor_pointer()
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h(px(TILE_H))
                .rounded(px(12.0))
                .overflow_hidden()
                .border_1()
                .when(shown.is_none() && uploading.is_none(), |d| d.border_dashed())
                .border_color(rgb(t::MUTED))
                .children(face)
                .when(on, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow { color: rgb(t::SURFACE).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false },
                        gpui::BoxShadow { color: rgb(t::TEXT).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(4.0), inset: false },
                    ])
                }),
        )
        .child(div().text_size(px(t::TEXT_XS)).when(on, |d| d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)).child(PICTURE))
        .on_release(cx.listener(|this, _, _, cx| {
            choose_picture(this, cx);
            cx.notify();
        }))
        .into_any_element()
}

pub fn mode() -> Mode {
    if crate::appearance::is_dark() { Mode::Dark } else { Mode::Light }
}

pub fn stored(c: &Conversation) -> Option<DmTheme> {
    c.theme.as_ref().and_then(dt::parse)
}

pub fn open(c: &Client, host: &str, conversation: &Conversation) {
    let theme = stored(conversation);
    *PICKING.lock().expect("dm theme picking") = Some(Picking { host: host.into(), conversation_id: conversation.conversation_id.clone(), commands: c.commands.clone(), opened_with: theme.clone(), draft: theme });
}

pub fn picking() -> bool {
    PICKING.lock().expect("dm theme picking").is_some()
}

pub fn is_open(conversation_id: &str) -> bool {
    PICKING.lock().expect("dm theme picking").as_ref().is_some_and(|p| p.conversation_id == conversation_id)
}

pub fn draft() -> Option<DmTheme> {
    PICKING.lock().expect("dm theme picking").as_ref().and_then(|p| p.draft.clone())
}

pub fn pick(theme: Option<DmTheme>) {
    if let Some(p) = PICKING.lock().expect("dm theme picking").as_mut() {
        p.draft = theme;
    }
}

// Sends the pick once per visit, and holds it locally so the DM doesn't flick back before the server's echo.
pub fn close() {
    let Some(p) = PICKING.lock().expect("dm theme picking").take() else { return };
    if p.draft == p.opened_with {
        return;
    }
    let theme = p.draft.as_ref().and_then(|d| serde_json::to_value(d).ok());
    let store = crate::dm_feeds::store();
    if let Some(mut c) = store.for_host(&p.host).into_iter().find(|c| c.conversation_id == p.conversation_id) {
        c.theme = Some(theme.clone().unwrap_or_default());
        store.apply_opened(&p.host, c);
    }
    let _ = p.commands.send(Command::SetDmTheme { conversation_id: p.conversation_id, theme });
}

// What the open DM wears: the pick while the sheet is open, else its stored theme unless themes are switched off.
pub fn worn(host: &str, open: Option<&str>, stored: Option<DmTheme>) -> Option<DmTheme> {
    let held = PICKING.lock().expect("dm theme picking");
    match held.as_ref() {
        Some(p) if p.host == host && open == Some(p.conversation_id.as_str()) => return p.draft.clone(),
        Some(p) if p.host == host => {
            drop(held);
            close();
        }
        _ => {}
    }
    stored.filter(|_| crate::prefs::get(&crate::prefs::SHOW_DM_THEMES))
}

pub fn name_of(theme: Option<&DmTheme>) -> String {
    match theme {
        None => DEFAULT.into(),
        Some(d) => dt::preset(&d.id).map_or(CUSTOM.into(), |p| p.name.clone()),
    }
}

pub fn colour(hex: &str) -> gpui::Rgba {
    crate::member_card::css_colour(hex).unwrap_or_else(|| rgb(t::ACCENT))
}

pub fn paint(fill: &Fill) -> gpui::Background {
    match fill {
        Fill::Solid { color } => colour(color).into(),
        Fill::Gradient { from, to } => gpui::linear_gradient(135.0, gpui::linear_color_stop(colour(from), 0.0), gpui::linear_color_stop(colour(to), 1.0)),
        Fill::Screen { colors } => {
            let at = |t: f64| colour(&dt::screen_at(colors, t));
            gpui::linear_gradient(180.0, gpui::linear_color_stop(at(0.0), 0.0), gpui::linear_color_stop(at(1.0), 1.0))
        }
    }
}

pub fn ground(bg: &Background) -> Option<gpui::Background> {
    match bg {
        Background::None => None,
        Background::Solid { color } => Some(paint(&Fill::Solid { color: color.clone() })),
        Background::Gradient { from, to } => Some(paint(&Fill::Gradient { from: from.clone(), to: to.clone() })),
    }
}

pub fn row(conversation: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let worn = if is_open(&conversation.conversation_id) { draft() } else { stored(conversation) };
    let swatch: gpui::Background = worn.as_ref().map_or_else(|| rgb(t::ACCENT).into(), |d| paint(&dt::look(d, mode()).sent));
    let c = conversation.clone();
    div()
        .id("dm-info-theme")
        .flex()
        .w_full()
        .items_center()
        .gap(px(10.0))
        .h(px(38.0))
        .px(px(10.0))
        .rounded(px(t::radius_full()))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::NEUTRAL_11))
        .cursor_pointer()
        .hover(|h| h.bg(rgb(t::NEUTRAL_3)).text_color(rgb(t::TEXT)))
        .child(icons::icon(icons::PALETTE_FILL, 16.0, t::MUTED))
        .child(div().flex_1().min_w(px(0.0)).child(TITLE))
        .child(div().flex_none().size(px(14.0)).rounded_full().bg(swatch))
        .child(div().flex_none().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(name_of(worn.as_ref())))
        .on_release(cx.listener(move |this, _, _, cx| {
            let host = this.shared.lock().expect("ui state").host.clone();
            open(this, &host, &c);
            cx.notify();
        }))
        .into_any_element()
}

pub fn header(title: &'static str, back: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(6.0))
        .pt(px(6.0))
        .pb(px(2.0))
        .child(
            crate::ui::icon_button("dm-theme-back", crate::ui::Tone::Neutral, crate::ui::Size::Small)
                .bg(rgb(t::SURFACE_RAISED))
                .child(icons::icon(icons::CARET_LEFT_BOLD, 16.0, t::TEXT))
                .on_release(cx.listener(move |this, _, _, cx| {
                    back(this);
                    cx.notify();
                })),
        )
        .child(div().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(title))
        .into_any_element()
}

struct Tile {
    key: String,
    name: String,
    look: Option<Look>,
    theme: Option<DmTheme>,
    credit: Option<String>,
}

// Tall like a phone. A picture speaks for itself; a theme that's only colours needs bubbles to show them.
const TILE_H: f32 = 180.0;

// A small chat without words: whose bubble, how wide, and whether it starts a new group. The phones draw the same one.
const CHAT: [(bool, f32, bool); 9] =
    [(false, 0.58, false), (false, 0.4, false), (true, 0.62, true), (true, 0.46, false), (false, 0.5, true), (true, 0.66, true), (true, 0.52, false), (true, 0.36, false), (false, 0.44, true)];

fn tile(tile: Tile, on: bool, base: &std::collections::BTreeMap<String, String>, light: bool, cx: &mut Context<Client>) -> AnyElement {
    let preview = t::scoped(base, light, || {
        let (bg, recv, sent): (gpui::Background, gpui::Background, gpui::Background) = match &tile.look {
            Some(l) => (ground(&l.background).unwrap_or_else(|| rgb(t::BG).into()), colour(&l.received).into(), paint(&l.sent)),
            None => (rgb(t::BG).into(), rgb(t::NEUTRAL_4).into(), rgb(t::ACCENT_4).into()),
        };
        let screen = tile.look.as_ref().and_then(|l| match &l.sent {
            Fill::Screen { colors } => Some(colors.clone()),
            _ => None,
        });
        let mut y = 0.06;
        let chat: Vec<_> = CHAT
            .iter()
            .map(|&(mine, wide, apart)| {
                y += if apart { 0.04 } else { 0.018 };
                let (top, end) = (y, y + 0.07);
                y = end;
                // One gradient runs down the whole chat, so each bubble shows the part it sits on.
                let slice = screen.as_ref().map(|c| gpui::linear_gradient(180.0, gpui::linear_color_stop(colour(&dt::screen_at(c, top)), 0.0), gpui::linear_color_stop(colour(&dt::screen_at(c, end)), 1.0)));
                let fill = if mine { slice.unwrap_or(sent) } else { recv };
                let d = div().absolute().top(px(TILE_H * top as f32)).h(px(TILE_H * 0.07)).w(gpui::relative(wide * 0.88)).rounded_full().bg(fill);
                if mine { d.right(gpui::relative(0.06)) } else { d.left(gpui::relative(0.06)) }
            })
            .collect();
        let surface = match tile.look.as_ref().map(|l| &l.background) {
            Some(Background::Solid { color } | Background::Gradient { to: color, .. }) => color.clone(),
            _ => t::hex(t::SURFACE),
        };
        let pattern = tile.theme.as_ref().and_then(|d| d.pattern.as_ref()).map(|p| crate::dm_pattern::fill("dm-theme-tile", p, &surface, mode(), gryt_core::card_pattern::seed_from_id(&tile.key)));
        let art = tile.look.as_ref().and_then(|l| l.art.as_deref()).map(thumb);
        let pictured = art.is_some();
        let cover = |i: gpui::Img| i.absolute().inset_0().size_full().rounded(px(11.0)).object_fit(gpui::ObjectFit::Cover);
        let art = art.map(|a| crate::images::revealing(Some(&a), crate::images::cache().get(&a), &[], None, cover)).unwrap_or_default();
        div()
            .relative()
            .h(px(TILE_H))
            .rounded(px(12.0))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(bg)
            .overflow_hidden()
            .children(pattern)
            .children(art)
            .children((!pictured).then_some(chat).into_iter().flatten())
    });
    let picked = tile.theme;
    div()
        .id(gpui::SharedString::from(format!("dm-theme-{}", tile.key)))
        .flex()
        .flex_col()
        .gap(px(5.0))
        .min_w(px(0.0))
        .cursor_pointer()
        .when_some(tile.credit, |d, c| d.tooltip(crate::ui::tip(c)))
        .child(
            preview
                .when(on, |d| {
                    d.shadow(vec![
                        gpui::BoxShadow { color: rgb(t::SURFACE).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false },
                        gpui::BoxShadow { color: rgb(t::TEXT).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(4.0), inset: false },
                    ])
                    .child(div().absolute().top(px(5.0)).right(px(5.0)).flex().items_center().justify_center().size(px(18.0)).rounded_full().bg(rgb(t::TEXT)).child(icons::icon(icons::CHECK_BOLD, 11.0, t::BG)))
                }),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .when(on, |d| d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD))
                .child(tile.name),
        )
        .on_release(cx.listener(move |_, _, _, cx| {
            pick(picked.clone());
            cx.notify();
        }))
        .into_any_element()
}

fn custom_tile(custom: Option<DmTheme>, who: String, base: &std::collections::BTreeMap<String, String>, light: bool, cx: &mut Context<Client>) -> AnyElement {
    let look = custom.as_ref().map(|d| dt::look(d, mode()));
    let inner = match custom.clone() {
        Some(d) => tile(Tile { key: "custom".into(), name: CUSTOM.into(), look, theme: Some(d), credit: None }, true, base, light, cx),
        None => div()
            .flex()
            .flex_col()
            .gap(px(5.0))
            .min_w(px(0.0))
            .child(div().flex().items_center().justify_center().h(px(TILE_H)).rounded(px(12.0)).border_1().border_dashed().border_color(rgb(t::MUTED)).child(icons::icon(icons::PLUS, 18.0, t::MUTED)))
            .child(div().text_size(px(t::TEXT_XS)).child(CUSTOM))
            .into_any_element(),
    };
    div()
        .id("dm-theme-custom")
        .cursor_pointer()
        .child(inner)
        .on_mouse_down(gpui::MouseButton::Left, cx.listener(move |_, _, _, cx| {
            cx.stop_propagation();
            crate::dm_theme_custom::open(draft().as_ref(), who.clone());
            cx.notify();
        }))
        .into_any_element()
}

fn section(kicker: Option<&str>, title: Option<&str>, note: Option<&str>, tiles: Vec<AnyElement>) -> AnyElement {
    let label = |s: &str| div().text_size(px(13.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(s.to_string());
    let rows: Vec<AnyElement> = {
        let mut tiles = tiles.into_iter().peekable();
        let mut rows = Vec::new();
        while tiles.peek().is_some() {
            let cells: Vec<AnyElement> = tiles.by_ref().take(3).map(|c| div().flex_1().min_w(px(0.0)).child(c).into_any_element()).collect();
            let pad = 3 - cells.len();
            rows.push(div().flex().gap(px(12.0)).children(cells).children((0..pad).map(|_| div().flex_1())).into_any_element());
        }
        rows
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .children(kicker.map(|k| {
            div()
                .pt(px(6.0))
                .border_t_1()
                .border_color(rgb(t::BORDER))
                .text_size(px(11.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::MUTED))
                .child(k.to_uppercase())
        }))
        .children(title.map(label))
        .children(note.map(|n| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(n.to_string())))
        .child(div().flex().flex_col().gap(px(14.0)).children(rows))
        .into_any_element()
}

pub fn sheet(title: String, cx: &mut Context<Client>) -> AnyElement {
    let current = draft();
    let current_key = current.as_ref().map_or("default".to_string(), |d| if dt::preset(&d.id).is_some() { d.id.clone() } else if d.image.is_some() { "picture".into() } else { "custom".into() });
    let dark = crate::appearance::is_dark();
    let base = crate::appearance::vars(!dark);
    let of_preset = |p: &dt::Preset| Tile { key: p.id.clone(), name: p.name.clone(), look: Some(if dark { p.dark.clone() } else { p.light.clone() }), theme: Some(dt::of_preset(p)), credit: p.credit.clone() };
    let make = |tiles: Vec<Tile>, cx: &mut Context<Client>| -> Vec<AnyElement> { tiles.into_iter().map(|x| { let on = x.key == current_key; tile(x, on, &base, !dark, cx) }).collect() };
    let yours = vec![Tile { key: "default".into(), name: DEFAULT.into(), look: None, theme: None, credit: None }];
    let custom = current.clone().filter(|d| dt::preset(&d.id).is_none() && d.image.is_none());
    let mut first = make(yours, cx);
    first.push(custom_tile(custom, title, &base, !dark, cx));
    first.push(picture_tile(current_key == "picture", cx));
    let mut sections = vec![section(None, None, None, first)];
    if current_key == "picture" {
        sections.push(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(NOT_ENCRYPTED).into_any_element());
    }
    for s in dt::sections() {
        sections.push(section(s.over, Some(s.title), s.note, make(s.presets.into_iter().map(of_preset).collect(), cx)));
    }
    crate::ui::with_bar(
        "dm-theme-grid",
        div().id("dm-theme-grid").flex().flex_col().flex_1().min_h(px(0.0)).gap_3().px(px(6.0)).pt_1().pb_2().overflow_y_scroll().children(sections),
    )
    .flex_1()
    .min_h(px(0.0))
    .into_any_element()
}
