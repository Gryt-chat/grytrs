use gryt_core::lang::{msg, tr};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, App, Context, RenderImage, SvgRenderer, Window};
use gryt_core::app_icon::{self as art, Owl, Pixels, Spec};
use gryt_core::theme::presets;

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, ui, Client};

const KEY: &str = "appIcon";
const CUSTOM: &str = "appIconCustom";
const OS_SIZE: u32 = 256;
const TILE: f32 = 56.0;
const AT_ONCE: usize = 6;

static CHOSEN: Mutex<Option<String>> = Mutex::new(None);
static TAB: Mutex<Option<String>> = Mutex::new(None);
static CUSTOMS: Mutex<Option<Vec<(String, Spec)>>> = Mutex::new(None);

pub fn chosen() -> String {
    let mut c = CHOSEN.lock().expect("app icon");
    c.get_or_insert_with(|| {
        let id = crate::user_store_file::read().get(KEY, "default".into()).as_str().unwrap_or("default").to_string();
        if id == "default" || spec_of(&id).is_some() { id } else { "default".into() }
    })
    .clone()
}

pub fn customs() -> Vec<(String, Spec)> {
    let mut held = CUSTOMS.lock().expect("app icons");
    held.get_or_insert_with(|| {
        let all = crate::user_store_file::read().get(CUSTOM, serde_json::json!([]));
        all.as_array()
            .map(|a| a.iter().filter_map(|e| Some((e["id"].as_str()?.to_string(), Spec::from_json(&e["spec"])?))).collect())
            .unwrap_or_default()
    })
    .clone()
}

fn store_customs(all: Vec<(String, Spec)>) {
    let json: Vec<serde_json::Value> = all.iter().map(|(id, s)| serde_json::json!({ "id": id, "spec": s.to_json() })).collect();
    crate::user_store_file::set(CUSTOM, json.into());
    *CUSTOMS.lock().expect("app icons") = Some(all);
}

pub fn save_custom(id: Option<String>, spec: &Spec) -> String {
    let mut all = customs();
    let id = id.unwrap_or_else(|| format!("custom:{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())));
    match all.iter_mut().find(|(i, _)| *i == id) {
        Some(e) => e.1 = spec.clone(),
        None => all.push((id.clone(), spec.clone())),
    }
    store_customs(all);
    id
}

pub fn delete_custom(id: &str, window: &Window, cx: &App) {
    store_customs(customs().into_iter().filter(|(i, _)| i != id).collect());
    if chosen() == id {
        choose("default", window, cx);
    }
}

pub fn spec_of(id: &str) -> Option<Spec> {
    if let Some((preset, style)) = id.split_once('/') {
        return presets::preset(preset).filter(|_| art::STYLES.iter().any(|(s, _)| *s == style)).map(|p| Spec::from_style(style, p));
    }
    customs().into_iter().find(|(i, _)| i == id).map(|(_, s)| s)
}

pub fn gryt_spec() -> Spec {
    Spec::from_style("night", &presets::presets()[0])
}

fn raster(r: &SvgRenderer, svg: &str, size: u32) -> Option<Pixels> {
    let tree = r.parse_svg(svg.as_bytes()).ok()?;
    let side = gpui::DevicePixels(size as i32);
    let image = r.render_parsed(&tree, gpui::SvgSize::ExactSize(gpui::size(side, side))).ok()?;
    let bgra = image.as_bytes(0)?;
    let rgba = bgra.chunks_exact(4).map(|p| [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0, p[3] as f32 / 255.0]).collect();
    Some(Pixels { size, rgba })
}

fn bytes(p: &Pixels, bgra: bool) -> image::RgbaImage {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let raw = p.rgba.iter().flat_map(|c| if bgra { [b(c[2]), b(c[1]), b(c[0]), b(c[3])] } else { [b(c[0]), b(c[1]), b(c[2]), b(c[3])] }).collect();
    image::RgbaImage::from_raw(p.size, p.size, raw).expect("an icon's pixels")
}

enum Slot {
    Pending,
    Ready(Arc<RenderImage>),
    Failed,
}

static DRAWN: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);
static BUSY: AtomicUsize = AtomicUsize::new(0);

pub fn picture(spec: &Spec, size: u32, backdrop_only: bool, cx: &App) -> Option<Arc<RenderImage>> {
    let key = format!("{size}|{backdrop_only}|{}", spec.key());
    let mut drawn = DRAWN.lock().expect("app icons");
    let drawn = drawn.get_or_insert_with(Default::default);
    match drawn.get(&key) {
        Some(Slot::Ready(i)) => return Some(i.clone()),
        Some(_) => return None,
        None => {}
    }
    if BUSY.load(Ordering::Relaxed) >= AT_ONCE {
        return None;
    }
    if drawn.len() > 900 {
        drawn.retain(|_, s| matches!(s, Slot::Pending));
    }
    drawn.insert(key.clone(), Slot::Pending);
    BUSY.fetch_add(1, Ordering::Relaxed);
    let (r, spec) = (cx.svg_renderer(), spec.clone());
    std::thread::spawn(move || {
        let got = if backdrop_only {
            raster(&r, &art::icon_svg(&Spec { owl: Owl::Glass, ..spec }, size), size)
        } else {
            art::draw(&spec, size, &|svg| raster(&r, svg, size))
        };
        let slot = got.map_or(Slot::Failed, |p| Slot::Ready(Arc::new(RenderImage::new(vec![image::Frame::new(bytes(&p, true))]))));
        DRAWN.lock().expect("app icons").get_or_insert_with(Default::default).insert(key, slot);
        BUSY.fetch_sub(1, Ordering::Relaxed);
        crate::wake();
    });
    None
}

fn os_png(spec: &Spec, cx: &App) -> Option<Arc<Vec<u8>>> {
    static PNGS: Mutex<Option<(String, Arc<Vec<u8>>)>> = Mutex::new(None);
    let key = spec.key();
    if let Some((k, png)) = PNGS.lock().expect("app icon png").as_ref() {
        if *k == key {
            return Some(png.clone());
        }
    }
    // The tile's margin is the macOS icon grid. Elsewhere an icon fills its square, so it is cut to the tile (70..570 at 640).
    let r = cx.svg_renderer();
    let picture = if cfg!(target_os = "macos") {
        bytes(&art::draw(spec, OS_SIZE, &|svg| raster(&r, svg, OS_SIZE))?, false)
    } else {
        let whole = bytes(&art::draw(spec, 640, &|svg| raster(&r, svg, 640))?, false);
        image::imageops::resize(&image::imageops::crop_imm(&whole, 70, 70, 500, 500).to_image(), OS_SIZE, OS_SIZE, image::imageops::FilterType::Lanczos3)
    };
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    let png = Arc::new(png);
    *PNGS.lock().expect("app icon png") = Some((key, png.clone()));
    Some(png)
}

fn bundled() -> Arc<gpui::Image> {
    static ICON: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    ICON.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, include_bytes!("../assets/icon-macos.png").to_vec()))).clone()
}

pub fn choose(id: &str, window: &Window, cx: &App) {
    *CHOSEN.lock().expect("app icon") = Some(id.to_string());
    crate::user_store_file::set(KEY, id.into());
    apply(window, cx);
}

pub fn apply(window: &Window, cx: &App) {
    let id = chosen();
    let png = (id != "default").then(|| spec_of(&id)).flatten().and_then(|s| os_png(&s, cx));
    platform::set(window, png.as_deref().map(|p| p.as_slice()));
    crate::tray::set_idle(png);
}

pub fn supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

#[cfg(windows)]
mod platform {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, LoadImageW, SendMessageW, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, WM_SETICON};
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // None puts back the exe's own icon (resource 1), since a null WM_SETICON leaves the old one showing.
    pub fn set(window: &gpui::Window, png: Option<&[u8]>) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
        let RawWindowHandle::Win32(h) = handle.as_raw() else { return };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        for (which, size) in [(ICON_BIG, 256), (ICON_SMALL, 32)] {
            // SAFETY: the bytes are a whole PNG, which Windows accepts as icon resource data since Vista.
            let icon = match png {
                Some(png) => unsafe { CreateIconFromResourceEx(png, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }.ok(),
                // SAFETY: this exe's module handle and its own icon resource; a copy we own, freed when replaced.
                None => unsafe { GetModuleHandleW(None).ok().and_then(|m| LoadImageW(Some(m.into()), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR).ok()) }.map(|h| HICON(h.0)),
            };
            // SAFETY: this window's own handle; the old icon is one this function made, or null.
            let old = unsafe { SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.map_or(0, |i| i.0 as isize)))) };
            if old.0 != 0 {
                // SAFETY: only this function sets WM_SETICON, so a non-null old icon is ours to free.
                let _ = unsafe { DestroyIcon(HICON(old.0 as *mut _)) };
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    // Sets the Dock icon; None hands it back to the bundle's.
    pub fn set(_window: &gpui::Window, png: Option<&[u8]>) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let image = png.and_then(|png| NSImage::initWithData(mtm.alloc(), &NSData::with_bytes(png)));
        // SAFETY: AppKit documents nil as "use the bundle's icon".
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(image.as_deref()) };
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub fn set(_window: &gpui::Window, _png: Option<&[u8]>) {}
}

pub fn tile_face(image: Option<Arc<RenderImage>>, side: f32) -> gpui::Div {
    let d = div().flex_none().size(px(side));
    match image {
        Some(i) => d.child(gpui::img(gpui::ImageSource::Render(i)).size(px(side)).object_fit(gpui::ObjectFit::Contain)),
        None => d.p(px(side * 0.11)).child(div().size_full().rounded(px(side * 0.17)).bg(rgb(t::SURFACE_RAISED))),
    }
}

fn icon_tile(id: String, spec: Option<Spec>, tip: String, on: bool, cx: &mut Context<Client>) -> AnyElement {
    let face = match &spec {
        Some(s) => tile_face(picture(s, (TILE * 2.0) as u32, false, cx), TILE),
        None => div().flex_none().size(px(TILE)).child(gpui::img(bundled()).size(px(TILE)).object_fit(gpui::ObjectFit::Contain)),
    };
    div()
        .id(gpui::SharedString::from(format!("app-icon-{id}")))
        .p_1()
        .rounded(px(16.0))
        .border_2()
        .border_color(gpui::transparent_black())
        .when(on, |d| d.border_color(rgb(t::ACCENT_9)).bg(rgb(t::SURFACE_RAISED)))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        .tooltip(ui::tip(tip))
        .child(face)
        .on_release(cx.listener(move |_, _, window, cx| {
            choose(&id, window, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn tab_of(id: &str) -> String {
    match id.split_once('/') {
        _ if id == "default" => "gryt".into(),
        Some((_, style)) => style.into(),
        None => "yours".into(),
    }
}

pub fn section(cx: &mut Context<Client>) -> Option<AnyElement> {
    if !supported() {
        return None;
    }
    let current = chosen();
    let tab = TAB.lock().expect("app icon tab").clone().unwrap_or_else(|| tab_of(&current));
    let tabs = std::iter::once(("gryt", msg("Gryt"))).chain(art::STYLES).chain(std::iter::once(("yours", msg("Yours"))));
    let chips = ui::toggle_group().children(tabs.map(|(key, label)| {
        ui::toggle(gpui::SharedString::from(format!("app-icon-tab-{key}")), tr(label), tab == key, false).on_release(move |_, window, _| {
            *TAB.lock().expect("app icon tab") = Some(key.to_string());
            window.refresh();
        })
    }));
    let mut tiles: Vec<AnyElement> = match tab.as_str() {
        "gryt" => vec![icon_tile("default".into(), None, "Gryt".into(), current == "default", cx)],
        "yours" => customs().into_iter().map(|(id, s)| icon_tile(id.clone(), Some(s), tr("Yours").into(), current == id, cx)).collect(),
        style => presets::presets()
            .iter()
            .map(|p| {
                let id = format!("{}/{style}", p.id);
                icon_tile(id.clone(), Some(Spec::from_style(style, p)), p.name.clone(), current == id, cx)
            })
            .collect(),
    };
    if tab == "yours" {
        tiles.push(
            div()
                .id("app-icon-new")
                .flex()
                .items_center()
                .justify_center()
                .size(px(TILE + 12.0))
                .rounded(px(16.0))
                .border_1()
                .border_color(rgb(t::BORDER))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                .tooltip(ui::tip(tr("Make your own")))
                .child(crate::icons::icon(crate::icons::PLUS, 20.0, t::MUTED))
                .on_release(|_, window, _| {
                    crate::icon_builder::open(None, spec_of(&chosen()).unwrap_or_else(gryt_spec));
                    window.refresh();
                })
                .into_any_element(),
        );
    }
    // Gryt and Yours hold far fewer tiles than a style, so empty slots keep the page from jumping on a tab switch.
    let slots = presets::presets().len();
    tiles.extend((tiles.len()..slots).map(|_| div().flex_none().size(px(TILE + 12.0)).into_any_element()));
    let where_shown = if cfg!(target_os = "macos") { tr("Shown in the Dock.") } else { tr("Shown on the taskbar and the window.") };
    let customise = ui::button("app-icon-customise", ui::Tone::Neutral, ui::Size::Small).child(tr("Customise")).on_release(|_, window, _| {
        let id = chosen();
        let editing = id.starts_with("custom:").then(|| id.clone());
        crate::icon_builder::open(editing, spec_of(&id).unwrap_or_else(gryt_spec));
        window.refresh();
    });
    Some(
        crate::user_settings::anchored(msg("App icon"), div().flex().flex_col().gap_3())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr("App icon")))
                            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(where_shown)),
                    )
                    .child(customise),
            )
            .child(chips)
            .child(div().flex().flex_wrap().gap_1().children(tiles))
            .children(crate::icon_builder::panel(cx))
            .into_any_element(),
    )
}
