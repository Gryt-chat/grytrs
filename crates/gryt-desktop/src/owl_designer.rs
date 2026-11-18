//! `AvatarChoiceDialog` and `OwlDesignerDialog`: clicking your avatar asks whether to design
//! an owl or upload a picture, and the designer dresses the owl your name draws.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, SharedString};
use gryt_core::owl::{self, encode_worn, Options, EAR_STYLES, PALETTE_NAMES, SCHEMES};
use gryt_core::owl_designer as od;

use crate::local_store::{get_item, set_item};
use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, ui, Client};

struct Designer {
    tab: String,
    designing: bool,
    look: Options,
    pane: &'static str,
    wardrobe: od::Wardrobe,
    fresh: BTreeSet<String>,
    note: Option<(&'static str, i64)>,
    menu: bool,
    failed: Option<String>,
}

static OPEN: Mutex<Option<Designer>> = Mutex::new(None);
/// The preview's worn code on top, the one it's fading in over, and when it started.
static FADE: Mutex<Option<(String, Option<String>, i64)>> = Mutex::new(None);
/// `OwlPreview`'s `Q`: a new look fades in over the last for 250ms, ease-out.
const FADE_MS: i64 = 250;

/// The preview's two layers and the top one's opacity. The first look shows at once.
// shortcut: a change mid-fade drops what's under the fading one; Gryt keeps the stack until each settles.
fn faded(worn: String, now: i64) -> (String, Option<String>, f32) {
    let mut fade = FADE.lock().expect("owl fade");
    let (top, under, since) = fade.get_or_insert((worn.clone(), None, 0));
    if *top != worn {
        *under = Some(std::mem::replace(top, worn));
        *since = now;
        crate::ANIMATE_UNTIL.fetch_max(now + FADE_MS, std::sync::atomic::Ordering::Relaxed);
    }
    let p = (now - *since) as f32 / FADE_MS as f32;
    if p >= 1.0 {
        *under = None;
    }
    (top.clone(), under.clone(), t::cubic_bezier(0.0, 0.0, 0.58, 1.0, p.clamp(0.0, 1.0)))
}

fn with<R>(f: impl FnOnce(&mut Designer) -> R) -> Option<R> {
    OPEN.lock().expect("owl designer").as_mut().map(f)
}

/// The camera badge: the choice first, as Gryt asks.
pub fn open(tab: String) {
    *FADE.lock().expect("owl fade") = None;
    *OPEN.lock().expect("owl designer") = Some(Designer {
        tab,
        designing: false,
        look: Options::default(),
        pane: "expression",
        wardrobe: od::Wardrobe::default(),
        fresh: BTreeSet::new(),
        note: None,
        menu: false,
        failed: None,
    });
}

pub fn close() {
    *OPEN.lock().expect("owl designer") = None;
}

/// "Design your owl": opens on the last look worn, with what's new read now, since an update
/// can bring cosmetics between two openings.
fn design() {
    with(|d| {
        d.wardrobe = od::Wardrobe::from_json(get_item(od::WARDROBE_KEY).as_deref());
        d.look = od::starting_look(&d.wardrobe);
        d.pane = "expression";
        let (fresh, write) = od::new_cosmetics(get_item(od::SEEN_KEY).as_deref());
        if let Some(all) = write {
            set_item(od::SEEN_KEY, all);
        }
        d.fresh = fresh;
        d.designing = true;
    });
}

/// A `gryt://owl` link: the designer, straight away, on the look it carries. It's only worn on
/// Use this owl.
pub fn open_shared(tab: String, worn: &str) {
    open(tab);
    design();
    if let Some(look) = od::look_from_worn(worn) {
        with(|d| d.look = look);
    }
}

fn wear(slot: &'static str, name: Option<&str>) {
    with(|d| {
        d.look = od::wear(&d.look, slot, name);
        if let Some(name) = name {
            let (stored, fresh) = od::mark_seen(get_item(od::SEEN_KEY).as_deref(), name);
            set_item(od::SEEN_KEY, stored);
            d.fresh = fresh;
        }
    });
}

fn surprise() {
    use std::hash::BuildHasher;
    let state = std::collections::hash_map::RandomState::new();
    let mut n = 0u64;
    let look = od::random_look(move || {
        n += 1;
        (state.hash_one(n) >> 11) as f64 / (1u64 << 53) as f64
    });
    with(|d| d.look = look);
}

fn seed(c: &Client, cx: &gpui::App) -> String {
    owl::avatar_seed(&c.profile_name.read(cx).text()).unwrap_or_default()
}

/// The owl as RGBA at `size`, drawn by GPUI's own SVG renderer.
fn raster(cx: &gpui::App, svg: &str, size: u32) -> Option<image::RgbaImage> {
    let renderer = cx.svg_renderer();
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let side = gpui::DevicePixels(size as i32);
    let drawn = renderer.render_parsed(&parsed, gpui::SvgSize::ExactSize(gpui::size(side, side))).ok()?;
    let mut bytes = drawn.as_bytes(0)?.to_vec();
    for p in bytes.chunks_exact_mut(4) {
        let a = p[3] as u32;
        let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
        let (b, g, r) = (p[0], p[1], p[2]);
        p[0] = un(r);
        p[1] = un(g);
        p[2] = un(b);
    }
    image::RgbaImage::from_raw(size, size, bytes)
}

fn encoded(img: &image::RgbaImage, format: image::ImageFormat) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    let ok = if format == image::ImageFormat::Jpeg {
        image::DynamicImage::ImageRgba8(img.clone()).into_rgb8().write_to(&mut out, format)
    } else {
        img.write_to(&mut out, format)
    };
    ok.ok().map(|_| out.into_inner())
}

/// "Use this owl": a 512px PNG and the worn code, to the servers the tab covers.
fn use_owl(c: &mut Client, cx: &mut Context<Client>) {
    let Some((tab, look)) = with(|d| (d.tab.clone(), d.look.clone())) else { return };
    let seed = seed(c, cx);
    if seed.is_empty() {
        return;
    }
    let worn = encode_worn(&look);
    let mut wardrobe = od::Wardrobe::from_json(get_item(od::WARDROBE_KEY).as_deref());
    wardrobe.remember(&worn, crate::now_ms() as f64);
    set_item(od::WARDROBE_KEY, wardrobe.to_json());
    let png = raster(cx, &owl::svg_with(&seed, od::AVATAR_SIZE, &look), od::AVATAR_SIZE).and_then(|img| encoded(&img, image::ImageFormat::Png));
    close();
    match png {
        Some(png) => crate::avatar_change::upload_owl(c, &tab, png, worn),
        None => c.say_not_ported("Drawing the owl"),
    }
}

fn copy_link(c: &Client, cx: &mut Context<Client>) {
    let Some(look) = with(|d| d.look.clone()) else { return };
    let link = od::share_link(&c.profile_name.read(cx).text(), &look);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
    with(|d| d.note = Some((od::COPIED, crate::now_ms() + 1600)));
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(1600)).await;
        let _ = this.update(cx, |_, cx| cx.notify());
    })
    .detach();
}

/// `SaveAs`: the owl as a file, SVG at any size and the rasters at 1024px.
fn save_as(c: &Client, id: &'static str, to: Option<std::path::PathBuf>, cx: &mut Context<Client>) {
    let Some(look) = with(|d| {
        d.menu = false;
        d.failed = None;
        d.look.clone()
    }) else {
        return;
    };
    let seed = seed(c, cx);
    let Some(&(_, label, _, ext)) = od::EXPORT_FORMATS.iter().find(|f| f.0 == id) else { return };
    if seed.is_empty() {
        return;
    }
    let svg = owl::svg_with(&seed, od::EXPORT_SIZE, &look);
    let bytes = if id == "svg" {
        Some(svg.into_bytes())
    } else {
        let format = match id {
            "png" => image::ImageFormat::Png,
            "webp" => image::ImageFormat::WebP,
            _ => image::ImageFormat::Jpeg,
        };
        raster(cx, &svg, od::EXPORT_SIZE).and_then(|img| encoded(&img, format))
    };
    let Some(bytes) = bytes else {
        with(|d| d.failed = Some(format!("this build cannot write {label}")));
        return;
    };
    let name = od::export_filename(&c.profile_name.read(cx).text(), ext);
    let write = move |path: std::path::PathBuf| match std::fs::write(&path, &bytes) {
        Ok(()) => println!("owl      saved {}", path.display()),
        Err(_) => {
            with(|d| d.failed = Some(od::SAVE_FAILED.into()));
        }
    };
    if let Some(path) = to {
        return write(path);
    }
    let dir = dirs_download();
    let picked = cx.prompt_for_new_path(&dir, Some(&name));
    cx.spawn(async move |this, cx| {
        if let Ok(Ok(Some(path))) = picked.await {
            write(path);
            let _ = this.update(cx, |_, cx| cx.notify());
        }
    })
    .detach();
}

fn dirs_download() -> std::path::PathBuf {
    std::env::var_os("USERPROFILE").map(|h| std::path::PathBuf::from(h).join("Downloads")).unwrap_or_default()
}

/// `owl <verb>` on the debug socket.
pub fn verb(c: &mut Client, verb: &str, cx: &mut Context<Client>) {
    let (head, rest) = verb.split_once(' ').unwrap_or((verb, ""));
    match head {
        "open" => open(crate::profile::current_tab()),
        "design" => design(),
        "close" => close(),
        "pane" => {
            with(|d| d.pane = od::PANES.iter().map(|p| p.0).chain([od::COLOUR]).find(|p| *p == rest).unwrap_or(d.pane));
        }
        "wear" => {
            let (slot, name) = rest.split_once(' ').unwrap_or((rest, ""));
            if let Some(&(slot, _)) = od::PANES.iter().find(|p| p.0 == slot) {
                wear(slot, (!name.is_empty() && name != "none").then_some(name));
            }
        }
        "palette" => {
            with(|d| d.look.palette = Some(rest.into()));
        }
        "scheme" => {
            with(|d| d.look.scheme = Some(rest.into()));
        }
        "ears" => {
            with(|d| d.look.ears = Some(rest.into()));
        }
        "surprise" => surprise(),
        "use" => use_owl(c, cx),
        "link" => copy_link(c, cx),
        "save" => {
            let (id, path) = rest.split_once(' ').unwrap_or((rest, ""));
            if let Some(id) = od::EXPORT_FORMATS.iter().map(|f| f.0).find(|f| *f == id) {
                save_as(c, id, (!path.is_empty()).then(|| path.into()), cx);
            }
        }
        "upload" => {
            choose_upload(c, cx);
        }
        _ => {}
    }
    if let Some(line) = with(|d| (d.designing, d.pane, encode_worn(&d.look), d.wardrobe.entries.len(), d.fresh.len(), d.failed.clone())) {
        println!("owl      designing {} pane {} worn {} wardrobe {} new {} failed {:?}", line.0, line.1, line.2, line.3, line.4, line.5);
    } else {
        println!("owl      closed");
    }
}

/// "Upload a picture": refused out loud when no server the tab covers takes one.
fn choose_upload(c: &mut Client, cx: &mut Context<Client>) {
    let Some(tab) = with(|d| d.tab.clone()) else { return };
    let hosts: Vec<bool> = crate::avatar_change::permitted(c, &tab);
    if !hosts.is_empty() && !hosts.iter().any(|p| *p) {
        crate::avatar_change::say_bad(c, od::upload_refused(hosts.len()));
        return;
    }
    close();
    crate::avatar_change::choose(c, tab, cx);
}

fn label(text: &'static str) -> gpui::Div {
    div().text_size(px(10.4)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(text.to_uppercase())
}

fn backdrop(id: &'static str, popup: impl IntoElement, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000099))
        .backdrop_blur(px(t::BACKDROP_BLUR))
        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
            close();
            cx.notify();
        }))
        .child(popup)
        .into_any_element()
}

fn choice_card(id: &'static str, art: AnyElement, title: &'static str, text: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_1()
        // `grid-cols-2`: equal halves, however long either card's line is.
        .min_w(px(0.0))
        .flex_col()
        .items_center()
        .justify_center()
        .gap_3()
        .p_5()
        .cursor_pointer()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .hover(|s| s.bg(rgb(t::SURFACE_HOVER)))
        .child(art)
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)).child(title))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).text_center().child(text))
}

/// `AvatarChoiceDialog`.
fn choice(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let name = c.profile_name.read(cx).text().to_string();
    let owl_art = div().size(px(64.0)).rounded_full().overflow_hidden().child(ui::owl_fill(&name)).into_any_element();
    let camera = div()
        .flex()
        .items_center()
        .justify_center()
        .size(px(64.0))
        .rounded_full()
        .bg(rgb(t::SURFACE_RAISED))
        .child(icons::icon(icons::CAMERA_FILL, 24.0, t::TEXT))
        .into_any_element();
    let popup = div()
        .id("avatar-choice")
        .flex()
        .flex_col()
        .p_6()
        .w(px(480.0))
        .max_w_full()
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(od::CHOICE_TITLE))
        .child(div().mt_2().mb_4().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(od::CHOICE_TEXT))
        .child(
            div()
                .flex()
                .gap_3()
                .child(choice_card("avatar-choice-design", owl_art, od::DESIGN, od::DESIGN_TEXT).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        design();
                        cx.notify();
                    }),
                ))
                .child(choice_card("avatar-choice-upload", camera, od::UPLOAD, od::UPLOAD_TEXT).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        choose_upload(this, cx);
                        cx.notify();
                    }),
                )),
        );
    backdrop("avatar-choice-backdrop", popup, cx)
}

fn pane_icon(pane: &str) -> &'static str {
    match pane {
        "expression" => icons::EYES_FILL,
        "eyewear" => icons::EYEGLASSES_FILL,
        "head" => icons::BASEBALL_CAP_FILL,
        "neck" => icons::BOWTIE,
        "body" => icons::HOODIE_FILL,
        _ => icons::PALETTE_FILL,
    }
}

/// A tab on the rail: a dot when something's worn there, then `+n` new or the total.
fn rail_tab(pane: &'static str, shown: &'static str, d: &Designer, cx: &mut Context<Client>) -> AnyElement {
    let on = d.pane == pane;
    let colour = pane == od::COLOUR;
    let worn = !colour && od::worn_in(&d.look, pane).is_some();
    let new = if colour { 0 } else { od::new_in(pane, &d.fresh) };
    let total = if colour { PALETTE_NAMES.len() } else { od::accessories_in(pane).len() };
    let ink = if on { t::TEXT } else { t::MUTED };
    let tail = if new > 0 {
        div()
            .ml_auto()
            .px(px(6.0))
            .rounded_full()
            .bg(rgb(t::ACCENT))
            .font_family(t::font_mono())
            .text_size(px(10.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(format!("+{new}"))
    } else {
        div().ml_auto().pl_2().font_family(t::font_mono()).text_size(px(10.4)).opacity(0.7).child(total.to_string())
    };
    div()
        .id(SharedString::from(format!("owl-pane-{pane}")))
        .flex()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(6.0))
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(ink))
        .when(on, |s| s.bg(rgb(t::SURFACE_RAISED)))
        .when(!on, |s| s.hover(|s| s.text_color(rgb(t::TEXT))))
        .child(icons::icon(pane_icon(pane), 18.0, ink))
        .child(shown)
        .when(worn && !on, |s| s.child(div().size(px(6.0)).rounded_full().bg(rgb(t::ACCENT))))
        .child(tail)
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            with(|d| d.pane = pane);
            cx.notify();
        }))
        .into_any_element()
}

fn picture(seed: &str, look: &Options) -> Option<Arc<gpui::Image>> {
    if seed.is_empty() {
        return None;
    }
    crate::owls::designed(seed, &encode_worn(look))
}

/// An option tile: the owl with that one thing swapped in, outlined when it's the one worn.
fn tile(id: String, art: Option<Arc<gpui::Image>>, on: bool, new: bool, tip: String, pick: impl Fn() + 'static, cx: &mut Context<Client>) -> AnyElement {
    let id = SharedString::from(id);
    let face = div()
        .id(id.clone())
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .cursor_pointer()
        .tooltip(ui::tip(tip))
        .when(on, |s| s.border_2().border_color(rgb(t::ACCENT)).bg(rgb(t::SURFACE_RAISED)))
        .when(!on, |s| s.hover(|s| s.bg(rgb(t::SURFACE_HOVER))))
        .children(art.map(|a| gpui::img(a).size_full().rounded(px(t::radius_md()))))
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pick();
            cx.notify();
        }));
    crate::press_scale::wrap(id, 68.0, crate::press_scale::tile(on), face)
        .when(new, |s| {
            s.child(div().absolute().top(px(-2.0)).right(px(-2.0)).size(px(10.0)).rounded_full().bg(rgb(t::ACCENT)).border_2().border_color(rgb(t::SURFACE)))
        })
        .into_any_element()
}

fn pill(id: String, on: bool, text: &'static str, pick: impl Fn() + 'static, cx: &mut Context<Client>) -> AnyElement {
    let mut cap = text.to_string();
    cap[..1].make_ascii_uppercase();
    div()
        .id(SharedString::from(id))
        .px_3()
        .py_1()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(t::TEXT_XS))
        .when(on, |s| s.bg(rgb(t::ACCENT)).text_color(rgb(t::ON_ACCENT)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
        .when(!on, |s| s.border_1().border_color(rgb(t::BORDER)).text_color(rgb(t::MUTED)).hover(|s| s.bg(rgb(t::SURFACE_HOVER))))
        .child(cap)
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            pick();
            cx.notify();
        }))
        .into_any_element()
}

/// The grid for the pane, with Nothing first in a slot's.
fn grid(seed: &str, d: &Designer, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut tiles = Vec::new();
    if d.pane == od::COLOUR {
        for name in PALETTE_NAMES {
            let look = Options { palette: Some(name.into()), ..d.look.clone() };
            let on = d.look.palette.as_deref() == Some(name);
            tiles.push(tile(format!("owl-palette-{name}"), picture(seed, &look), on, false, name.to_string(), move || {
                with(|d| d.look.palette = Some(name.into()));
            }, cx));
        }
        return tiles;
    }
    let slot = d.pane;
    let bare = od::worn_in(&d.look, slot).is_none();
    let nothing = div()
            .id("owl-nothing")
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .text_size(px(10.4))
            .when(bare, |s| s.border_2().border_color(rgb(t::ACCENT)).bg(rgb(t::SURFACE_RAISED)).text_color(rgb(t::TEXT)))
            .when(!bare, |s| s.border_1().border_dashed().border_color(rgb(t::BORDER)).text_color(rgb(t::MUTED)).hover(|s| s.bg(rgb(t::SURFACE_HOVER))))
            .child(od::NOTHING)
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                wear(slot, None);
                cx.notify();
            }));
    tiles.push(crate::press_scale::wrap("owl-nothing".into(), 68.0, crate::press_scale::tile(bare), nothing).into_any_element());
    for a in od::accessories_in(slot) {
        let name = a.name;
        let on = od::worn_in(&d.look, slot) == Some(name);
        let new = d.fresh.contains(name);
        let look = od::wear(&d.look, slot, Some(name));
        tiles.push(tile(format!("owl-{name}"), picture(seed, &look), on, new, od::option_tip(name, new), move || wear(slot, Some(name)), cx));
    }
    tiles
}

fn wardrobe_row(seed: &str, d: &Designer, cx: &mut Context<Client>) -> Option<AnyElement> {
    if d.wardrobe.entries.is_empty() {
        return None;
    }
    let now = encode_worn(&d.look);
    let looks = d.wardrobe.entries.iter().filter_map(|e| Some((e.worn.clone(), owl::decode_worn(Some(&e.worn))?))).enumerate().map(|(i, (worn, past))| {
        let on = worn == now;
        let forget = worn.clone();
        let group = SharedString::from(format!("owl-worn-{i}"));
        div()
            .relative()
            .flex_none()
            .group(group.clone())
            .child(crate::press_scale::wrap(SharedString::from(format!("owl-wear-{i}")), 56.0, crate::press_scale::tile(on),
                div()
                    .id(SharedString::from(format!("owl-wear-{i}")))
                    .rounded(px(t::radius_md()))
                    .overflow_hidden()
                    .cursor_pointer()
                    .tooltip(ui::tip(od::WEAR_AGAIN))
                    .when(on, |s| s.border_2().border_color(rgb(t::ACCENT)))
                    .when(!on, |s| s.border_1().border_color(rgb(t::BORDER)).hover(|s| s.border_color(rgb(t::ACCENT))))
                    .children(picture(seed, &past).map(|a| gpui::img(a).size_full().rounded(px(t::radius_md()))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                        let past = past.clone();
                        with(|d| d.look = past);
                        cx.notify();
                    })),
            ))
            .child(
                div()
                    .id(SharedString::from(format!("owl-forget-{i}")))
                    .absolute()
                    .top(px(-6.0))
                    .right(px(-6.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(20.0))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .bg(rgb(t::SURFACE_RAISED))
                    .cursor_pointer()
                    .invisible()
                    .group_hover(group, |s| s.visible())
                    .tooltip(ui::tip(od::FORGET_LOOK))
                    .child(icons::icon(icons::TRASH_FILL, 10.0, t::MUTED))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        with(|d| {
                            d.wardrobe.forget(&forget);
                            set_item(od::WARDROBE_KEY, d.wardrobe.to_json());
                        });
                        cx.notify();
                    })),
            )
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .pt_3()
            .child(label(od::WORN_BEFORE))
            .child(div().id("owl-wardrobe").flex().gap_2().p(px(6.0)).overflow_x_scroll().children(looks))
            .into_any_element(),
    )
}

fn field(title: &'static str, pills: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_col().gap(px(6.0)).child(label(title)).child(div().flex().gap(px(6.0)).children(pills)).into_any_element()
}

/// `OwlDesigner` in its dialog: the rail, the grid, and the owl with its buttons.
fn designer(c: &Client, d: &Designer, saving: bool, cx: &mut Context<Client>) -> AnyElement {
    let seed = seed(c, cx);
    let nickname = c.profile_name.read(cx).text().to_string();
    let mut rail: Vec<AnyElement> = od::PANES.iter().map(|&(p, l)| rail_tab(p, l, d, cx)).collect();
    rail.push(rail_tab(od::COLOUR, od::COLOUR_LABEL, d, cx));
    let colour_fields = (d.pane == od::COLOUR).then(|| {
        let schemes = SCHEMES.iter().map(|&s| pill(format!("owl-scheme-{s}"), d.look.scheme.as_deref() == Some(s), s, move || {
            with(|d| d.look.scheme = Some(s.into()));
        }, cx)).collect();
        let ears = EAR_STYLES.iter().map(|&e| pill(format!("owl-ears-{e}"), d.look.ears.as_deref() == Some(e), e, move || {
            with(|d| d.look.ears = Some(e.into()));
        }, cx)).collect();
        div().flex().flex_wrap().gap_4().child(field(od::TIME_OF_DAY, schemes)).child(field(od::EARS, ears))
    });
    let middle = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap_3()
        .p_4()
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .gap_4()
                .child(div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(od::pane_label(d.pane)))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(od::pane_count(d.pane))),
        )
        .child(div().id("owl-grid").flex().flex_wrap().gap_2().p(px(6.0)).max_h(px(480.0)).overflow_y_scroll().children(grid(&seed, d, cx)))
        .children(colour_fields)
        .children(wardrobe_row(&seed, d, cx));
    let note = d.note.filter(|(_, until)| crate::now_ms() < *until).map(|(n, _)| n);
    let menu = d.menu.then(|| {
        div()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::radius_md()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .children(od::EXPORT_FORMATS.iter().map(|&(id, label, hint, _)| {
                div()
                    .id(SharedString::from(format!("owl-save-{id}")))
                    .flex()
                    .items_center()
                    .px_2()
                    .py(px(6.0))
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .text_size(px(t::TEXT_SM))
                    .hover(|s| s.bg(rgb(t::SURFACE_HOVER)))
                    .child(div().font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(label))
                    .child(div().ml_auto().pl_4().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(hint))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        save_as(this, id, None, cx);
                        cx.notify();
                    }))
            }))
    });
    let side = div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap_3()
        .w(px(224.0))
        .p_4()
        .border_l_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .child({
            let (top, under, shown) = faded(encode_worn(&d.look), crate::now_ms());
            let layer = |worn: &str| (!seed.is_empty()).then(|| crate::owls::designed(&seed, worn)).flatten().map(|a| gpui::img(a).absolute().inset_0().size_full().rounded_full());
            div()
                .relative()
                .size(px(160.0))
                .children(under.as_deref().and_then(layer))
                .children(layer(&top).map(|img| img.opacity(shown)))
        })
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(nickname))
        .child(
            div()
                .mt_auto()
                .flex()
                .flex_col()
                .gap_2()
                .w_full()
                .child(
                    div()
                        .id("owl-surprise")
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap_2()
                        .px_4()
                        .py_2()
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .cursor_pointer()
                        .text_size(px(t::TEXT_SM))
                        .text_color(rgb(t::TEXT))
                        .hover(|s| s.bg(rgb(t::SURFACE_HOVER)))
                        .child(icons::icon(icons::SHUFFLE_BOLD, 15.0, t::TEXT))
                        .child(od::SURPRISE_ME)
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            surprise();
                            cx.notify();
                        })),
                )
                .child(ui::button("owl-use", ui::Tone::Primary, ui::Size::Small).child(if saving { od::SAVING } else { od::USE_THIS_OWL }).when(!saving, |b| {
                    b.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        use_owl(this, cx);
                        cx.notify();
                    }))
                }))
                .child(ui::button("owl-link", ui::Tone::Neutral, ui::Size::Small).child(note.unwrap_or(od::COPY_LINK)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        copy_link(this, cx);
                        cx.notify();
                    }),
                ))
                .children(d.failed.clone().map(|f| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::WARNING_11)).child(f)))
                .children(menu)
                .child(
                    ui::button("owl-save-as", ui::Tone::Neutral, ui::Size::Small)
                        .child(icons::icon(icons::DOWNLOAD_SIMPLE_BOLD, 15.0, t::TEXT))
                        .child(od::SAVE_AS)
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            with(|d| d.menu = !d.menu);
                            cx.notify();
                        })),
                )
                .child(ui::button("owl-cancel", ui::Tone::Neutral, ui::Size::Small).child(od::CANCEL).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| {
                        close();
                        cx.notify();
                    }),
                )),
        );
    let popup = div()
        .id("owl-designer")
        .flex()
        .w(px(1024.0))
        .max_w_full()
        .max_h(px(736.0))
        .overflow_hidden()
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(div().flex().flex_col().flex_none().w(px(192.0)).gap_1().p_3().border_r_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE)).children(rail))
        .child(middle)
        .child(side);
    backdrop("owl-designer-backdrop", popup, cx)
}

/// Whichever of the two dialogs is open.
pub fn dialog(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let held = OPEN.lock().expect("owl designer");
    let d = held.as_ref()?;
    let designing = d.designing;
    if !designing {
        drop(held);
        return Some(choice(c, cx));
    }
    let saving = crate::avatar_change::UPLOADING.load(std::sync::atomic::Ordering::Relaxed);
    let snapshot = Designer {
        tab: d.tab.clone(),
        designing: true,
        look: d.look.clone(),
        pane: d.pane,
        wardrobe: d.wardrobe.clone(),
        fresh: d.fresh.clone(),
        note: d.note,
        menu: d.menu,
        failed: d.failed.clone(),
    };
    drop(held);
    Some(designer(c, &snapshot, saving, cx))
}
