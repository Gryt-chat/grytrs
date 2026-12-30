use gryt_core::trf;
use gryt_core::lang::{Msg, msg, tr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::dm_theme::{self as dt, DmTheme, Mode, ModeLook};
use gryt_core::theme_picture::{self as tp, Seen};
use image::imageops::FilterType;

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, ui, Client, Shared};

const NOT_READ: Msg = msg("That picture couldn\u{2019}t be read.");
const NEEDS_ONE: Msg = msg("Add a picture first");
pub const USE: Msg = msg("Use this theme");
// As sharp as the biggest screens need, and never scaled up.
const MAX_SIDE: u32 = 2560;
// A picture made from the other one is worked out pixel by pixel, so it's kept smaller.
const MADE_SIDE: u32 = 1600;

#[derive(Clone)]
struct Shot {
    pixels: Arc<image::RgbaImage>,
    file: Arc<gpui::Image>,
    seen: Seen,
    made: bool,
}

#[derive(Default)]
struct Pictures {
    shots: [Option<Shot>; 2],
    pick: usize,
    busy: bool,
}

static PICTURES: Mutex<Pictures> = Mutex::new(Pictures { shots: [None, None], pick: 0, busy: false });

fn slot(mode: Mode) -> usize {
    usize::from(mode == Mode::Dark)
}

fn shot(pixels: image::RgbaImage, made: bool) -> Option<Shot> {
    let side = tp::SIDE as u32;
    let seen = tp::see(image::imageops::thumbnail(&pixels, side, side).as_raw())?;
    let mut jpeg = Vec::new();
    let rgb = image::DynamicImage::ImageRgba8(pixels.clone()).to_rgb8();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 92).encode_image(&rgb).ok()?;
    Some(Shot { pixels: Arc::new(pixels), file: Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, jpeg)), seen, made })
}

// Cropped to the middle square, which is all any screen shows.
fn read(path: &Path) -> Option<Shot> {
    let picture = crate::images::upright(&std::fs::read(path).ok()?)?;
    let side = picture.width().min(picture.height());
    let square = picture.crop_imm((picture.width() - side) / 2, (picture.height() - side) / 2, side, side);
    let square = if side > MAX_SIDE { square.resize_exact(MAX_SIDE, MAX_SIDE, FilterType::CatmullRom) } else { square };
    shot(square.to_rgba8(), false)
}

fn turned(from: &Shot, to: Mode) -> Option<Shot> {
    let side = from.pixels.width().min(MADE_SIDE);
    let mut pixels = image::imageops::resize(&*from.pixels, side, side, FilterType::Triangle);
    tp::turn(&mut pixels, to);
    shot(pixels, true)
}

pub fn add(shared: &Arc<Mutex<Shared>>, mode: Mode, path: PathBuf) {
    if std::mem::replace(&mut PICTURES.lock().expect("theme pictures").busy, true) {
        return;
    }
    crate::wake();
    let shared = shared.clone();
    std::thread::spawn(move || {
        let other = if mode == Mode::Dark { Mode::Light } else { Mode::Dark };
        let new = read(&path);
        let missing = PICTURES.lock().expect("theme pictures").shots[slot(other)].as_ref().is_none_or(|s| s.made);
        let made = new.as_ref().filter(|_| missing).and_then(|s| turned(s, other));
        let mut held = PICTURES.lock().expect("theme pictures");
        held.busy = false;
        match new {
            Some(s) => {
                (held.shots[slot(mode)], held.pick) = (Some(s), 0);
                if missing {
                    held.shots[slot(other)] = made;
                }
            }
            None => crate::toasts::push(&mut shared.lock().expect("ui state"), crate::toasts::line("theme", tr(NOT_READ), crate::toasts::Tone::Bad, crate::now_ms())),
        }
        drop(held);
        crate::wake();
    });
}

pub fn clear() {
    let mut held = PICTURES.lock().expect("theme pictures");
    if !held.busy {
        *held = Pictures::default();
    }
}

fn pair(pick: Option<usize>) -> Option<([Shot; 2], [ModeLook; 2])> {
    let held = PICTURES.lock().expect("theme pictures");
    let shots = [held.shots[0].clone()?, held.shots[1].clone()?];
    let looks = tp::pair(&shots[0].seen, &shots[1].seen, pick.unwrap_or(held.pick));
    Some((shots, looks))
}

// What the preview wears: the theme without its uploads, the picture for the mode and how much of the ground covers it.
pub fn preview(mode: Mode) -> Option<(DmTheme, Arc<gpui::Image>, f32)> {
    let (shots, looks) = pair(None)?;
    let (file, veil) = (shots[slot(mode)].file.clone(), f32::from(looks[slot(mode)].veil) / 100.0);
    Some((dt::from_pictures("", "", looks), file, veil))
}

pub fn wear(c: &mut Client, cx: &mut Context<Client>) {
    let Some((shots, looks)) = pair(None) else {
        let mut st = c.shared.lock().expect("ui state");
        return crate::toasts::push(&mut st, crate::toasts::line("theme", tr(NEEDS_ONE), crate::toasts::Tone::Plain, crate::now_ms()));
    };
    if std::mem::replace(&mut PICTURES.lock().expect("theme pictures").busy, true) {
        return;
    }
    let (base, token) = { let st = c.shared.lock().expect("ui state"); (st.http_base(), st.token.clone()) };
    let sent = cx.background_executor().spawn(async move {
        let send = |s: &Shot, name: &str| crate::attach_upload::upload_bytes(&base, &token, name, "image/jpeg", s.file.bytes());
        send(&shots[0], "theme-light.jpg").and_then(|light| Ok((light, send(&shots[1], "theme-dark.jpg")?)))
    });
    cx.spawn(async move |this, cx| {
        let sent = sent.await;
        let _ = this.update(cx, |c, cx| {
            PICTURES.lock().expect("theme pictures").busy = false;
            match sent {
                Ok((light, dark)) => crate::dm_theme_custom::wear(c, dt::from_pictures(&light, &dark, looks)),
                Err(why) => crate::toasts::push(&mut c.shared.lock().expect("ui state"), crate::toasts::line("theme", why, crate::toasts::Tone::Bad, crate::now_ms())),
            }
            cx.notify();
        });
    })
    .detach();
}

fn well(mode: Mode, label: &'static str, cx: &mut Context<Client>) -> AnyElement {
    let held = PICTURES.lock().expect("theme pictures").shots[slot(mode)].clone();
    let made = held.as_ref().is_some_and(|s| s.made);
    let cover = |s: Shot| gpui::img(s.file).absolute().inset_0().size_full().rounded(px(13.0)).object_fit(gpui::ObjectFit::Cover);
    div()
        .id(label)
        .role(gpui::Role::Button)
        .aria_label(match mode { Mode::Light => tr("Choose the light picture"), Mode::Dark => tr("Choose the dark picture") })
        .flex()
        .flex_col()
        .flex_1()
        .gap(px(6.0))
        .cursor_pointer()
        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(label))
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h(px(250.0))
                .rounded(px(14.0))
                .border_1()
                .when(held.is_none(), |d| d.border_dashed())
                .border_color(rgb(if held.is_none() { t::MUTED } else { t::BORDER }))
                .bg(rgb(t::SURFACE_RAISED))
                .child(icons::icon(icons::IMAGE_FILL, 24.0, t::MUTED))
                .children(held.map(cover))
                .children(made.then(|| div().absolute().left(px(10.0)).bottom(px(10.0)).px(px(10.0)).py(px(2.0)).rounded_full().bg(gpui::black().opacity(0.7)).text_color(gpui::white()).text_size(px(t::TEXT_XS)).child(tr("Made for you")))),
        )
        .on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, _, _| {
            if let Some(path) = paths.paths().first() {
                add(&this.shared, mode, path.clone());
            }
        }))
        .on_release(cx.listener(move |this, _, _, cx| {
            let shared = this.shared.clone();
            let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
            cx.spawn(async move |_, _| {
                if let Ok(Ok(Some(paths))) = picked.await
                    && let Some(path) = paths.into_iter().next()
                {
                    add(&shared, mode, path);
                }
            })
            .detach();
        }))
        .into_any_element()
}

fn swatches(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (shots, _) = pair(None)?;
    let now = PICTURES.lock().expect("theme pictures").pick;
    let dots = (0..shots[0].seen.hues.len()).filter_map(|i| {
        let (_, [day, night]) = pair(Some(i))?;
        let half = |c: &str| crate::dm_theme_sheet::colour(c);
        Some(
            div()
                .id(("theme-lead", i))
                .role(gpui::Role::Button)
                .aria_label(trf!("Colour {number}", number = i + 1))
                .size(px(40.0))
                .p(px(3.0))
                .rounded_full()
                .border_2()
                .border_color(if i == now { rgb(t::TEXT) } else { gpui::transparent_black().into() })
                .cursor_pointer()
                .child(div().size_full().rounded_full().bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(half(day.sent.last()?), 0.5), gpui::linear_color_stop(half(night.sent.last()?), 0.5))))
                .on_release(cx.listener(move |_, _, _, cx| {
                    PICTURES.lock().expect("theme pictures").pick = i;
                    cx.notify();
                })),
        )
    });
    let dots: Vec<_> = dots.collect();
    Some(div().flex().gap(px(6.0)).children(dots).into_any_element())
}

pub fn pane(server: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let busy = PICTURES.lock().expect("theme pictures").busy;
    let small = |s: &'static str| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(s);
    let go = ui::button("theme-pictures-use", ui::Tone::Primary, ui::Size::Medium).child(if busy { tr("One moment\u{2026}") } else { tr(USE) }).on_release(cx.listener(|this, _, _, cx| {
        wear(this, cx);
        cx.notify();
    }));
    let prompt = ui::button("theme-prompt", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::COPY_FILL, 14.0, t::TEXT)).child(tr("Copy prompt")).on_release(cx.listener(|this, _, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(tp::PROMPT.into()));
        crate::toasts::push(&mut this.shared.lock().expect("ui state"), crate::toasts::line("theme", tr("Copied"), crate::toasts::Tone::Good, crate::now_ms()));
    }));
    let mut out = vec![
        div().flex().gap_4().child(well(Mode::Light, tr("Light picture"), cx)).child(well(Mode::Dark, tr("Dark picture"), cx)).into_any_element(),
        div().flex().items_center().justify_between().gap_4().child(swatches(cx).unwrap_or_else(|| small(tr("One picture is enough. The other one is made from it.")).into_any_element())).child(go).into_any_element(),
        div()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(div().flex().items_center().justify_between().child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(tr("Let an AI draw them"))).child(prompt))
            .child(small(tr("Paste the prompt into an image generator and add what it should show. You get a day and a night picture to put here.")))
            .into_any_element(),
    ];
    if !server {
        out.push(small(tr(crate::dm_theme_sheet::NOT_ENCRYPTED)).into_any_element());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_picture_becomes_a_pair_that_reads() {
        let dir = std::env::temp_dir().join(format!("gryt-theme-picture-{}.png", std::process::id()));
        image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba([(x / 2) as u8, 120, (y / 2) as u8 + 90, 255])).save(&dir).unwrap();
        let day = read(&dir).unwrap();
        assert_eq!(day.pixels.dimensions(), (200, 200));
        let night = turned(&day, Mode::Dark).unwrap();
        assert!(night.made && night.seen.l < day.seen.l);
        let looks = tp::pair(&day.seen, &night.seen, 0);
        assert!(tp::reads(&looks[0], Mode::Light) && tp::reads(&looks[1], Mode::Dark));
        assert!(read(Path::new("/nope")).is_none());
        let _ = std::fs::remove_file(dir);
    }
}
