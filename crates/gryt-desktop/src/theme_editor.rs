//! `ThemeEditorPanel` and `ThemeEditor`: the theme being edited, floating over the running
//! app and drawn on it as it changes.

use std::collections::BTreeMap;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use gryt_core::theme::create::Appearance;
use gryt_core::theme::document::{gryt_theme, is_hex_color, normalize_hex_color, GrytTheme};
use gryt_core::theme::editor as ed;
use gryt_core::theme::picker::{at_square, at_strip, hex_to_hsv, hsv_to_hex, Hsv, STRIP_STOPS};

use crate::theme::{self as t, rgb};
use crate::{icons, ui, Client};

const POSITION_KEY: &str = "theme.editor.position";
const WIDTH: f32 = 380.0;
/// Enough of the header to grab after a window resize leaves it half off.
const KEEP_VISIBLE: f32 = 96.0;

/// The fields, in the order `Client::theme_fields` holds them.
/// The first 19 follow the draft; the rest are Load one back and the three typed families.
pub const FIELDS: [&str; 23] = [
    "name", "bg", "surface", "surfaceRaised", "surfaceHover", "border", "text", "muted", "accent", "accentLight", "onAccent", "secondary", "secondaryLight", "onSecondary",
    "success", "danger", "dangerLight", "onDanger", "warning", "load", "font:body", "font:display", "font:mono",
];
const DRAFT_FIELDS: usize = 19;

struct Editor {
    draft: GrytTheme,
    opened_with: GrytTheme,
    /// What each field was last filled with, so a value from outside replaces the text.
    seen: BTreeMap<&'static str, String>,
    auto_labels: bool,
    copied_until: i64,
    at: (f32, f32),
    /// Where in the header it was grabbed, while it's being dragged.
    grab: Option<(f32, f32)>,
    load_error: Option<&'static str>,
    /// A typed family per role, kept while the select shows a listed one.
    families: BTreeMap<&'static str, String>,
    fresh: bool,
    /// The bezier Draw one goes back to, and the handle being dragged.
    last_bezier: [f64; 4],
    handle: Option<usize>,
}

static GRAPH: Mutex<Option<gpui::Bounds<gpui::Pixels>>> = Mutex::new(None);

/// The swatch's open picker: which field, the colour as HSV so the hue survives a grey, and
/// which part is being dragged.
struct Pick {
    key: &'static str,
    hsv: Hsv,
    drag: Option<Part>,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Square,
    Strip,
}

static PICK: Mutex<Option<Pick>> = Mutex::new(None);
static PICK_AREAS: Mutex<[Option<gpui::Bounds<gpui::Pixels>>; 2]> = Mutex::new([None, None]);
const SQUARE_W: f32 = 224.0;
/// The strip shares its row with the eyedropper, as Chromium's chooser has it.
const STRIP_W: f32 = SQUARE_W - 36.0;
const SQUARE_H: f32 = 160.0;
const GRAPH_H: f32 = 132.0;
const PAD: f64 = 0.45;

static EDITOR: Mutex<Option<Editor>> = Mutex::new(None);

thread_local! {
    static SCROLL: gpui::ScrollHandle = gpui::ScrollHandle::new();
}

fn with<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.lock().expect("theme editor").as_mut().map(f)
}

pub fn is_open() -> bool {
    EDITOR.lock().expect("theme editor").is_some()
}

fn appearance() -> Appearance {
    if crate::appearance::is_dark() { Appearance::Dark } else { Appearance::Light }
}

fn auto(d: &GrytTheme) -> bool {
    ed::labels_are_auto(&d.hue) && d.light_hue.as_ref().is_none_or(ed::labels_are_auto)
}

fn read_position() -> (f32, f32) {
    let v: Option<serde_json::Value> = crate::local_store::get_item(POSITION_KEY).and_then(|t| serde_json::from_str(&t).ok());
    match v.as_ref().map(|v| (v.get("x").and_then(|x| x.as_f64()), v.get("y").and_then(|y| y.as_f64()))) {
        Some((Some(x), Some(y))) => (x as f32, y as f32),
        _ => (24.0, 72.0),
    }
}

/// `openEditor`: on whatever is being worn, or Gryt's own.
pub fn open() {
    let from = crate::theme_library::saved().active_theme().cloned().unwrap_or_else(|| gryt_theme().clone());
    *EDITOR.lock().expect("theme editor") =
        Some(Editor {
            auto_labels: auto(&from),
            families: gryt_core::theme::fonts::FONT_ROLES
                .iter()
                .map(|(role, ..)| {
                    let stack = gryt_core::theme::fonts::font_for(from.fonts.as_ref(), role);
                    (*role, if gryt_core::theme::fonts::choice_for(&stack).is_none() { gryt_core::theme::fonts::primary_family(&stack) } else { String::new() })
                })
                .collect(),
            draft: from.clone(),
            opened_with: from.clone(),
            seen: BTreeMap::new(),
            copied_until: 0,
            at: read_position(),
            grab: None,
            load_error: None,
            fresh: true,
            last_bezier: match from.motion.map(|m| m.curve) {
                Some(gryt_core::theme::create::Curve::Bezier(b)) => b,
                _ => ed::CUSTOM_START,
            },
            handle: None,
        });
    crate::appearance::set_draft(Some(from));
}

pub fn close() {
    *EDITOR.lock().expect("theme editor") = None;
    crate::appearance::set_draft(None);
}

/// Every edit goes through here, so the automatic labels can't be bypassed.
fn commit(change: impl FnOnce(&mut GrytTheme)) {
    let draft = with(|e| {
        change(&mut e.draft);
        if e.auto_labels {
            e.draft.hue = ed::with_auto_labels(&e.draft.hue);
            e.draft.light_hue = e.draft.light_hue.as_ref().map(ed::with_auto_labels);
        }
        e.draft.clone()
    });
    crate::appearance::set_draft(draft);
}

/// A whole theme from elsewhere: a preset, Generate, Revert.
fn adopt(next: GrytTheme) {
    with(|e| {
        e.auto_labels = auto(&next);
        e.draft = next.clone();
    });
    crate::appearance::set_draft(Some(next));
}

fn value_of(d: &GrytTheme, a: Appearance, key: &str) -> String {
    if key == "name" {
        return d.name.clone().unwrap_or_default();
    }
    let neutrals = if a == Appearance::Light { &d.light } else { &d.dark };
    if let Some(v) = neutrals.get(key) {
        return v.clone();
    }
    gryt_core::theme::document::theme_hues(d, a).get(key).cloned().unwrap_or_default()
}

fn set_value(d: &mut GrytTheme, a: Appearance, key: &str, value: String) {
    if ["bg", "surface", "surfaceRaised", "surfaceHover", "border", "text", "muted"].contains(&key) {
        if a == Appearance::Light { &mut d.light } else { &mut d.dark }.insert(key.into(), value);
    } else if ed::hue_slot(d, a) == "lightHue" {
        if let Some(h) = d.light_hue.as_mut() {
            h.insert(key.into(), value);
        }
    } else {
        d.hue.insert(key.into(), value);
    }
}

/// The fields and the draft, kept in step: typed hex goes into the draft once it parses, and
/// a value that changed from outside replaces what's in the box.
fn sync(c: &Client, window: &mut Window, cx: &mut Context<Client>) {
    let a = appearance();
    if let Some(hex) = crate::eyedropper::take() {
        let key = with_pick(|p| {
            if let Some(hsv) = hex_to_hsv(&hex) {
                p.hsv = hsv;
            }
            p.key
        });
        if let Some(key) = key {
            commit(move |d| set_value(d, a, key, hex));
        }
    }
    if let Some(families) = with(|e| std::mem::take(&mut e.fresh).then(|| e.families.clone())).flatten() {
        for (i, key) in FIELDS.iter().enumerate().skip(DRAFT_FIELDS) {
            let text = key.strip_prefix("font:").and_then(|r| families.get(r)).cloned().unwrap_or_default();
            with(|e| e.seen.insert(key, text.clone()));
            c.theme_fields[i].update(cx, |f, cx| f.set_text(text, window, cx));
        }
    }
    for (i, key) in FIELDS.iter().enumerate().skip(DRAFT_FIELDS) {
        let Some(role) = key.strip_prefix("font:") else { continue };
        let text = c.theme_fields[i].read(cx).text().to_string();
        if with(|e| e.seen.get(key) != Some(&text)).unwrap_or(false) {
            with(|e| {
                e.seen.insert(key, text.clone());
                e.families.insert(FONT_KEY[role_index(role)], text.clone());
            });
            if let Some(stack) = ed::family_stack(role, &text) {
                set_font(role, stack);
            }
        }
    }
    let Some((draft, seen)) = with(|e| (e.draft.clone(), e.seen.clone())) else { return };
    let mut typed = None;
    for (key, field) in FIELDS.iter().zip(&c.theme_fields).take(DRAFT_FIELDS) {
        let text = field.read(cx).text().to_string();
        if seen.get(key).is_some_and(|s| *s != text) {
            typed = Some((*key, text));
            break;
        }
    }
    let typed_key = typed.as_ref().map(|(k, _)| *k);
    match typed {
        Some(("name", text)) => {
            with(|e| e.seen.insert("name", text.clone()));
            commit(|d| d.name = (!text.is_empty()).then_some(text));
        }
        Some((key, text)) => {
            with(|e| e.seen.insert(key, text.clone()));
            if is_hex_color(&text) {
                let hex = normalize_hex_color(&text);
                commit(|d| set_value(d, a, key, hex));
            }
        }
        None => {}
    }
    let draft = with(|e| e.draft.clone()).unwrap_or(draft);
    for (key, field) in FIELDS.iter().zip(&c.theme_fields).take(DRAFT_FIELDS) {
        let value = value_of(&draft, a, key);
        if seen.get(key) != Some(&value) && typed_key != Some(*key) {
            with(|e| e.seen.insert(key, value.clone()));
            field.update(cx, |f, cx| f.set_text(value, window, cx));
        }
    }
}

const FONT_KEY: [&str; 3] = ["body", "display", "mono"];

fn role_index(role: &str) -> usize {
    FONT_KEY.iter().position(|r| *r == role).unwrap_or(0)
}

/// Fonts aren't per appearance, so this writes one block for both halves.
fn set_font(role: &str, stack: String) {
    commit(|d| {
        d.fonts.get_or_insert_with(gryt_core::theme::document::default_fonts).insert(role.into(), stack);
    });
}

/// `load`: a whole theme from JSON or a link, and the appearance it was made in.
fn load(c: &Client, cx: &mut Context<Client>) {
    let text = c.theme_fields[FIELDS.iter().position(|k| *k == "load").expect("load field")].read(cx).text().to_string();
    match gryt_core::theme::share::import_theme(&text) {
        Ok((theme, appearance)) => {
            adopt(theme);
            crate::appearance::set_mode(if appearance == Appearance::Light { "light" } else { "dark" });
            with(|e| {
                e.load_error = None;
                e.fresh = true;
                e.seen.remove("load");
            });
        }
        Err(why) => {
            with(|e| e.load_error = Some(why));
        }
    }
}

/// `FontField`: the listed faces and Something else, a box for the family once it's that,
/// the face's note, and a line set in it.
fn font_field(c: &Client, role: &'static str, label: &'static str, hint: &'static str, draft: &GrytTheme, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::theme::fonts::{choice_for, font_for, primary_family, FONT_CHOICES};
    let stack = font_for(draft.fonts.as_ref(), role);
    let listed = choice_for(&stack);
    let mut options: Vec<(String, bool, crate::select::Pick)> = FONT_CHOICES
        .iter()
        .map(|choice| {
            let label = if choice.remote { format!("{} \u{b7} fetched", choice.label) } else { choice.label.to_string() };
            let stack = choice.stack.to_string();
            (label, listed.is_some_and(|l| l.label == choice.label), std::rc::Rc::new(move |_: &mut Client| set_font(role, stack.clone())) as crate::select::Pick)
        })
        .collect();
    options.push((
        ed::SOMETHING_ELSE.into(),
        listed.is_none(),
        std::rc::Rc::new(move |_: &mut Client| {
            if let Some(stack) = with(|e| e.families.get(role).cloned()).flatten().and_then(|f| ed::family_stack(role, &f)) {
                set_font(role, stack);
            }
        }),
    ));
    let current = listed.map_or(ed::SOMETHING_ELSE.to_string(), |l| if l.remote { format!("{} \u{b7} fetched", l.label) } else { l.label.to_string() });
    let id: &'static str = Box::leak(format!("theme-font-{role}").into_boxed_str());
    let family = FIELDS.iter().position(|k| *k == format!("font:{role}")).map(|i| c.theme_fields[i].clone());
    let blocked = listed.is_some_and(|l| l.remote) && !crate::appearance::GOOGLE_FONTS.load(std::sync::atomic::Ordering::Relaxed);
    div()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(small_label(label))
        .child(crate::select::select(id, current, options, cx))
        .when(listed.is_none(), |d| d.child(small_label(ed::FAMILY)).children(family))
        .child(div().text_size(px(11.0)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(listed.map_or(hint, |l| l.note)))
        .when(blocked, |d| d.child(div().text_size(px(11.0)).line_height(px(16.0)).text_color(rgb(t::WARNING_11)).child(ed::FETCH_BLOCKED)))
        .child(div().truncate().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).font_family(gpui::SharedString::from(primary_family(&stack))).child(ed::SAMPLE))
        .into_any_element()
}

fn motion_of(d: &GrytTheme) -> gryt_core::theme::create::Motion {
    d.motion.unwrap_or(gryt_core::theme::document::DEFAULT_MOTION)
}

fn set_motion(m: gryt_core::theme::create::Motion) {
    commit(move |d| d.motion = Some(m));
}

/// `CurveEditor` as an SVG: the unit box, the faint reference, and the curve with its handles
/// or the samples of a named one.
fn curve_svg(bezier: Option<[f64; 4]>, samples: &[f64], reference: Option<&[f64]>, handle: Option<usize>, w: u32, h: u32) -> String {
    let (border, muted, accent) = (t::hex(t::BORDER), t::hex(t::MUTED), t::hex(t::ACCENT));
    let points = |s: &[f64]| s.iter().enumerate().map(|(i, v)| format!("{},{}", i as f64 / (s.len() - 1) as f64, 1.0 - v)).collect::<Vec<_>>().join(" ");
    let mut body = format!("<rect x='0' y='0' width='1' height='1' fill='none' stroke='{border}' stroke-width='0.004'/>");
    if let Some(r) = reference {
        body += &format!("<polyline points='{}' fill='none' stroke='{muted}' stroke-width='0.008' opacity='0.35'/>", points(r));
    }
    match bezier {
        Some([x1, y1, x2, y2]) => {
            body += &format!("<line x1='0' y1='1' x2='{x1}' y2='{}' stroke='{muted}' stroke-width='0.005'/>", 1.0 - y1);
            body += &format!("<line x1='1' y1='0' x2='{x2}' y2='{}' stroke='{muted}' stroke-width='0.005'/>", 1.0 - y2);
            body += &format!("<path d='M 0 1 C {x1} {}, {x2} {}, 1 0' fill='none' stroke='{accent}' stroke-width='0.014'/>", 1.0 - y1, 1.0 - y2);
            for (i, (x, y)) in [(x1, y1), (x2, y2)].into_iter().enumerate() {
                body += &format!("<ellipse cx='{x}' cy='{}' rx='{r}' ry='{r}' fill='{accent}'/>", 1.0 - y, r = if handle == Some(i) { 0.035 } else { 0.026 });
            }
        }
        None => body += &format!("<polyline points='{}' fill='none' stroke='{accent}' stroke-width='0.014'/>", points(samples)),
    }
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}' viewBox='{m} {m} {s} {s}' preserveAspectRatio='none'>{body}</svg>", m = -PAD, s = 1.0 + 2.0 * PAD)
}

/// The graph's units at a window point, y up.
fn graph_units(p: gpui::Point<gpui::Pixels>) -> Option<(f64, f64)> {
    let b = (*GRAPH.lock().expect("curve graph"))?;
    let (w, h) = (f32::from(b.size.width) as f64, f32::from(b.size.height) as f64);
    if w == 0.0 {
        return None;
    }
    let x = -PAD + (f32::from(p.x - b.origin.x) as f64 / w) * (1.0 + 2.0 * PAD);
    let y = -PAD + (f32::from(b.bottom() - p.y) as f64 / h) * (1.0 + 2.0 * PAD);
    Some((x, y))
}

fn graph(bezier: Option<[f64; 4]>, samples: &[f64], reference: Option<&[f64]>, handle: Option<usize>, cx: &mut Context<Client>) -> AnyElement {
    let w = (WIDTH - 26.0).round() as u32;
    let svg = curve_svg(bezier, samples, reference, handle, w * 2, GRAPH_H as u32 * 2);
    let drawn = cx.svg_renderer().render_single_frame(svg.as_bytes(), 1.0).ok();
    let base = div()
        .id("theme-curve")
        .relative()
        .w_full()
        .h(px(GRAPH_H))
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .child(gpui::canvas(|bounds, _, _| *GRAPH.lock().expect("curve graph") = Some(bounds), |_, _, _, _| {}).absolute().inset_0())
        .children(drawn.map(|d| gpui::img(gpui::ImageSource::Render(d)).absolute().inset_0().size_full()));
    let Some([x1, y1, x2, y2]) = bezier else { return base.into_any_element() };
    base.on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
        let Some((x, y)) = graph_units(e.position) else { return };
        let near = |hx: f64, hy: f64| (x - hx).powi(2) + (y - hy).powi(2);
        with(|ed| ed.handle = Some(if near(x1, y1) <= near(x2, y2) { 0 } else { 1 }));
        cx.notify();
    }))
    .on_mouse_move(cx.listener(|_, e: &gpui::MouseMoveEvent, _, cx| {
        let Some((handle, draft)) = with(|ed| ed.handle.map(|h| (h, ed.draft.clone()))).flatten() else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            with(|ed| ed.handle = None);
            return cx.notify();
        }
        let Some((x, y)) = graph_units(e.position) else { return };
        let m = motion_of(&draft);
        if let gryt_core::theme::create::Curve::Bezier(b) = m.curve {
            let next = ed::drag_handle(b, handle, x, y);
            with(|ed| ed.last_bezier = next);
            set_motion(gryt_core::theme::create::Motion { curve: gryt_core::theme::create::Curve::Bezier(next), ..m });
        }
        cx.notify();
    }))
    .on_mouse_up(MouseButton::Left, cx.listener(|_, _, _, cx| {
        with(|ed| ed.handle = None);
        cx.notify();
    }))
    .into_any_element()
}

/// `MotionField`: Speed, Curve, the graph, and a square that moves on the draft's own curve.
fn motion_field(draft: &GrytTheme, window: &mut Window, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::theme::create::{Curve, Motion};
    use gryt_core::theme::motion::{SPRING_SAMPLES, SPRING_TIGHT_SAMPLES};
    let m = motion_of(draft);
    let stopped = m.scale == 0.0;
    let (last, handle) = with(|e| (e.last_bezier, e.handle)).unwrap_or((ed::CUSTOM_START, None));
    let speed = div()
        .min_w(px(0.0))
        .child(
            div()
                .mb_1()
                .flex()
                .items_baseline()
                .justify_between()
                .gap_2()
                .child(small_label(ed::SPEED))
                .child(div().text_size(px(11.0)).font_family(t::font_mono()).text_color(rgb(t::MUTED)).child(ed::speed_value(m.scale))),
        )
        .child(crate::display::slider("theme-motion-speed", (m.scale * 100.0).round() as u32, 0, (gryt_core::theme::document::MOTION_SCALE_MAX * 100.0) as u32, 5, move |_: &mut Client, v| {
            set_motion(Motion { scale: v as f64 / 100.0, ..m });
        }, cx))
        .child(div().pt_1().text_size(px(11.0)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(if stopped { ed::SPEED_OFF } else { ed::SPEED_ON }))
        .into_any_element();
    let current = match m.curve {
        Curve::Spring => "spring",
        Curve::Smooth => "smooth",
        Curve::Linear => "linear",
        Curve::Bezier(_) => "custom",
    };
    let options = ed::CURVES
        .iter()
        .map(|&(value, label)| {
            let curve = match value {
                "spring" => Curve::Spring,
                "smooth" => Curve::Smooth,
                "linear" => Curve::Linear,
                _ => Curve::Bezier(last),
            };
            (label.to_string(), value == current, std::rc::Rc::new(move |_: &mut Client| set_motion(Motion { curve, ..m })) as crate::select::Pick)
        })
        .collect();
    let label = ed::CURVES.iter().find(|(v, _)| *v == current).map_or("", |(_, l)| *l);
    let curve = div().min_w(px(0.0)).flex().flex_col().gap_1().child(small_label(ed::CURVE)).child(crate::select::select("theme-motion-curve", label, options, cx)).into_any_element();
    let shown = match m.curve {
        Curve::Bezier(b) => div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(graph(Some(b), &[], Some(&SPRING_SAMPLES), handle, cx))
            .child(div().text_size(px(11.0)).font_family(t::font_mono()).text_color(rgb(t::MUTED)).child(ed::bezier_text(b)))
            .child(div().text_size(px(11.0)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(ed::CURVE_NOTE))
            .into_any_element(),
        Curve::Smooth => graph(None, &SPRING_TIGHT_SAMPLES, None, None, cx),
        Curve::Linear => graph(None, &[0.0, 1.0], None, None, cx),
        Curve::Spring => graph(None, &SPRING_SAMPLES, None, None, cx),
    };
    // `springSoft` scaled, there and back, as the keyframes' `infinite alternate` runs it.
    let length = 700.0 * m.scale;
    let at = if stopped {
        0.0
    } else {
        window.request_animation_frame();
        let phase = (crate::now_ms() as f64 % (2.0 * length)) / length;
        gryt_core::theme::motion::ease(m.curve, if phase > 1.0 { 2.0 - phase } else { phase })
    };
    let preview = div()
        .min_w(px(0.0))
        .child(small_label(ed::MOTION_PREVIEW))
        .child(
            div()
                .mt_1()
                .overflow_hidden()
                .rounded(px(t::radius_sm()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .bg(rgb(t::SURFACE_RAISED))
                .p_2()
                .child(div().relative().h(px(16.0)).child(div().absolute().left(px((at * 128.0) as f32)).top_0().size(px(16.0)).rounded(px(t::radius_sm())).bg(rgb(t::ACCENT)))),
        )
        .into_any_element();
    vec![speed, curve, shown, preview]
}

/// `ContrastReport`: every check's ratio against its minimum, and the repair when any fail.
fn contrast_report(checks: &[ed::ContrastCheck], cx: &mut Context<Client>) -> AnyElement {
    let (count, failing) = ed::contrast_count(checks);
    let rows = checks.iter().map(|c| {
        let level = ed::shown_level(c);
        let (glyph, tone) = match level {
            ed::Level::Pass => (icons::CHECK_REGULAR, t::SUCCESS_11),
            ed::Level::Tight => (icons::WARNING_REGULAR, t::WARNING_11),
            ed::Level::Fail => (icons::X_REGULAR, t::DANGER_11),
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .text_size(px(t::TEXT_XS))
            .child(div().flex().min_w(px(0.0)).items_center().gap(px(6.0)).child(icons::icon(glyph, 12.0, tone)).child(div().truncate().text_color(rgb(t::MUTED)).child(c.label.clone())))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_baseline()
                    .text_size(px(11.0))
                    .font_family(t::font_mono())
                    .text_color(rgb(t::MUTED))
                    .child(div().text_color(rgb(if level == ed::Level::Pass { t::TEXT } else { tone })).child(format!("{:.1}", c.ratio)))
                    .child(format!(" / {}", gryt_core::js::number_to_string(c.min)))
                    .children((!c.advisory && c.ratio >= 7.0).then(|| div().pl(px(6.0)).text_size(px(10.0)).text_color(rgb(t::SUCCESS_11)).child("AAA"))),
            )
    });
    div()
        .min_w(px(0.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .pb_2()
                .child(div().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(ed::CONTRAST.to_uppercase()))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(if failing { t::DANGER_11 } else { t::MUTED })).child(count)),
        )
        .child(div().flex().flex_col().gap_1().children(rows))
        .when(failing, |d| {
            d.child(div().pt_3().child(ui::button("theme-editor-fix", ui::Tone::Neutral, ui::Size::Small).child(ed::FIX_TEXT).on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                if let Some(d) = with(|e| e.draft.clone()) {
                    let fixed = ed::repair_draft(&d);
                    commit(move |d| *d = fixed);
                }
                cx.refresh_windows();
            }))))
        })
        .into_any_element()
}

fn open_pick(key: &'static str, value: &str) {
    let mut held = PICK.lock().expect("colour picker");
    if held.as_ref().is_some_and(|p| p.key == key) {
        *held = None;
        return;
    }
    let hsv = hex_to_hsv(value).unwrap_or(Hsv { h: 0.0, s: 0.0, v: 0.0 });
    *held = Some(Pick { key, hsv, drag: None });
}

/// A point in the square or strip, as fractions of it, into the picker and the draft.
fn pick_at(part: Part, x: f64, y: f64) {
    let hex = {
        let mut held = PICK.lock().expect("colour picker");
        let Some(p) = held.as_mut() else { return };
        p.hsv = match part {
            Part::Square => at_square(p.hsv.h, x, y),
            Part::Strip => Hsv { h: at_strip(x), ..p.hsv },
        };
        (p.key, hsv_to_hex(p.hsv))
    };
    let a = appearance();
    commit(move |d| set_value(d, a, hex.0, hex.1));
}

fn pick_from(part: Part, at: gpui::Point<gpui::Pixels>) {
    let Some(b) = PICK_AREAS.lock().expect("picker areas")[part as usize] else { return };
    let x = f32::from(at.x - b.origin.x) / f32::from(b.size.width);
    let y = f32::from(at.y - b.origin.y) / f32::from(b.size.height);
    pick_at(part, x as f64, y as f64);
}

fn area(part: Part) -> gpui::Canvas<()> {
    gpui::canvas(move |b, _, _| PICK_AREAS.lock().expect("picker areas")[part as usize] = Some(b), |_, _, _, _| {})
}

fn colour_of(hex: &str) -> gpui::Rgba {
    crate::member_card::css_colour(hex).unwrap_or_else(|| gpui::rgb(0x000000))
}

/// Chromium's chooser, which Electron opens for `<input type="color">`: saturation and value
/// across a square, hue along a strip. The hex box beside the swatch stays the way to type one.
fn picker_popup(value: &str) -> Option<AnyElement> {
    let mut held = PICK.lock().expect("colour picker");
    let p = held.as_mut()?;
    if hsv_to_hex(p.hsv) != value {
        if let Some(mut next) = hex_to_hsv(value) {
            if next.s == 0.0 || next.v == 0.0 {
                next.h = p.hsv.h;
            }
            p.hsv = next;
        }
    }
    let Hsv { h, s, v } = p.hsv;
    drop(held);
    let white = gpui::Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
    let black = gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    let clear = |c: gpui::Rgba| gpui::Rgba { a: 0.0, ..c };
    let ring = |d: gpui::Div| d.rounded_full().border_2().border_color(gpui::white()).shadow_sm();
    let square = div()
        .id("theme-pick-square")
        .relative()
        .w(px(SQUARE_W))
        .h(px(SQUARE_H))
        .rounded(px(t::radius_sm()))
        .overflow_hidden()
        .cursor_crosshair()
        .bg(colour_of(&hsv_to_hex(Hsv { h, s: 1.0, v: 1.0 })))
        .child(area(Part::Square).absolute().inset_0())
        .child(div().absolute().inset_0().bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(white, 0.0), gpui::linear_color_stop(clear(white), 1.0))))
        .child(div().absolute().inset_0().bg(gpui::linear_gradient(180.0, gpui::linear_color_stop(clear(black), 0.0), gpui::linear_color_stop(black, 1.0))))
        .child(ring(div().absolute().size(px(12.0))).left(px(s as f32 * SQUARE_W - 6.0)).top(px((1.0 - v as f32) * SQUARE_H - 6.0)))
        .on_mouse_down(MouseButton::Left, |e: &gpui::MouseDownEvent, window, _| {
            with_pick(|p| p.drag = Some(Part::Square));
            pick_from(Part::Square, e.position);
            window.refresh();
        });
    let pieces = STRIP_STOPS.windows(2).map(|w| {
        div().flex_1().h_full().bg(gpui::linear_gradient(90.0, gpui::linear_color_stop(colour_of(w[0]), 0.0), gpui::linear_color_stop(colour_of(w[1]), 1.0)))
    });
    let strip = div()
        .id("theme-pick-strip")
        .relative()
        .w(px(STRIP_W))
        .h(px(12.0))
        .cursor_pointer()
        .child(div().flex().size_full().rounded_full().overflow_hidden().children(pieces))
        .child(area(Part::Strip).absolute().inset_0())
        .child(ring(div().absolute().top(px(-2.0)).size(px(16.0))).left(px(h as f32 / 360.0 * STRIP_W - 8.0)).bg(colour_of(&hsv_to_hex(Hsv { h, s: 1.0, v: 1.0 }))))
        .on_mouse_down(MouseButton::Left, |e: &gpui::MouseDownEvent, window, _| {
            with_pick(|p| p.drag = Some(Part::Strip));
            pick_from(Part::Strip, e.position);
            window.refresh();
        });
    Some(
        gpui::deferred(
            gpui::anchored().snap_to_window_with_margin(px(8.0)).child(
                div()
                    .id("theme-pick")
                    .mt_1()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .p_3()
                    .rounded(px(t::radius_popup()))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .shadow_lg()
                    .occlude()
                    .child(square)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .id("theme-pick-eyedropper")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(28.0))
                                    .rounded(px(t::radius_sm()))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                                    .tooltip(ui::tip(ed::EYEDROPPER))
                                    .child(icons::icon(icons::EYEDROPPER_BOLD, 16.0, t::TEXT))
                                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                                        cx.stop_propagation();
                                        crate::eyedropper::start(window.scale_factor(), cx);
                                    }),
                            )
                            .child(strip),
                    )
                    .on_mouse_move(|e: &gpui::MouseMoveEvent, window, _| {
                        let Some(part) = with_pick(|p| p.drag).flatten() else { return };
                        if e.pressed_button != Some(MouseButton::Left) {
                            with_pick(|p| p.drag = None);
                            return;
                        }
                        pick_from(part, e.position);
                        window.refresh();
                    })
                    .on_mouse_up(MouseButton::Left, |_, _, _| {
                        with_pick(|p| p.drag = None);
                    })
                    .on_mouse_down_out(|_, window, _| {
                        *PICK.lock().expect("colour picker") = None;
                        window.refresh();
                    }),
            ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

fn with_pick<R>(f: impl FnOnce(&mut Pick) -> R) -> Option<R> {
    PICK.lock().expect("colour picker").as_mut().map(f)
}

/// `ColorField`: the label, a warning when a check blames this colour, the swatch and the hex.
fn colour_field(c: &Client, key: &'static str, label: &str, value: &str, warning: Option<&String>, disabled: bool) -> AnyElement {
    let field = FIELDS.iter().position(|k| *k == key).map(|i| c.theme_fields[i].clone());
    div()
        .min_w(px(0.0))
        .child(
            div()
                .mb_1()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(t::TEXT_XS))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::MUTED))
                .child(div().truncate().child(label.to_string()))
                .children(warning.map(|w| div().id(gpui::SharedString::from(format!("theme-warn-{key}"))).flex_none().tooltip(ui::tip(w.clone())).child(icons::icon(icons::WARNING_REGULAR, 13.0, t::WARNING_11)))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(disabled, |d| d.opacity(0.6))
                .child({
                    let shown = value.to_string();
                    let open = PICK.lock().expect("colour picker").as_ref().is_some_and(|p| p.key == key);
                    div()
                        .flex_none()
                        .child(
                            div()
                                .id(gpui::SharedString::from(format!("theme-swatch-{key}")))
                                .size(px(32.0))
                                .rounded(px(t::radius_sm()))
                                .border_1()
                                .border_color(rgb(if open { t::ACCENT } else { t::BORDER }))
                                .bg(crate::member_card::css_colour(value).unwrap_or_else(|| rgb(t::SURFACE)))
                                .when(!disabled, |d| {
                                    d.cursor_pointer().on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                        cx.stop_propagation();
                                        open_pick(key, &shown);
                                        window.refresh();
                                    })
                                }),
                        )
                        .children(open.then(|| picker_popup(value)).flatten())
                })
                .child(div().flex_1().min_w(px(0.0)).font_family(t::font_mono()).children(field)),
        )
        .into_any_element()
}

/// `ScaleStrip`: the twelve steps a family generated.
fn scale_strip(label: &str, steps: Vec<String>) -> AnyElement {
    div()
        .min_w(px(0.0))
        .child(div().mb_1().text_size(px(11.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::MUTED)).child(label.to_string()))
        .child(
            div()
                .flex()
                .gap(px(1.0))
                .overflow_hidden()
                .rounded(px(t::radius_sm()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .children(steps.iter().map(|s| div().h(px(24.0)).flex_1().min_w(px(0.0)).bg(crate::member_card::css_colour(s).unwrap_or_else(|| rgb(t::SURFACE))))),
        )
        .into_any_element()
}

fn group(title: &str, children: Vec<AnyElement>) -> AnyElement {
    div()
        .min_w(px(0.0))
        .child(div().pb_2().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(title.to_uppercase()))
        .child(div().flex().flex_col().gap_3().children(children))
        .into_any_element()
}

fn checkbox_row(id: &'static str, on: bool, label: &'static str, toggle: fn(bool), cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::MUTED))
        .child(crate::bug_report::checkbox(on))
        .child(label)
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            toggle(!on);
            cx.notify();
        }))
        .into_any_element()
}

fn body(c: &Client, draft: &GrytTheme, auto_labels: bool, window: &mut Window, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let a = appearance();
    let light = a == Appearance::Light;
    let theme = ed::theme_style(draft, a);
    let warnings = ed::warnings(&ed::contrast_checks(draft, &theme, a));
    let half = if light { "light" } else { "dark" };
    let slot = ed::hue_slot(draft, a);
    let label = |key: &'static str| -> &'static str { ed::NEUTRAL_LABELS.iter().chain(ed::HUE_LABELS.iter()).find(|(k, _)| *k == key).map_or(key, |(_, l)| *l) };
    let neutral_field = |key: &'static str| colour_field(c, key, label(key), &value_of(draft, a, key), warnings.get(&format!("{half}.{key}")), false);
    let hue_field = |key: &'static str| colour_field(c, key, label(key), &value_of(draft, a, key), warnings.get(&format!("{slot}.{key}")), auto_labels && ed::AUTO_LABEL_KEYS.contains(&key));

    let presets = gryt_core::theme::presets::presets();
    let active = presets.iter().find(|p| p.theme.hue == draft.hue && p.theme.light_hue == draft.light_hue && p.theme.dark == draft.dark && p.theme.light == draft.light && p.theme.radius == draft.radius);
    let mut options: Vec<(String, bool, crate::select::Pick)> = presets
        .iter()
        .map(|p| {
            let theme = p.theme.clone();
            (p.name.clone(), active.is_some_and(|a| a.id == p.id), std::rc::Rc::new(move |_: &mut Client| adopt(theme.clone())) as crate::select::Pick)
        })
        .collect();
    if active.is_none() {
        options.push(("Custom".into(), true, std::rc::Rc::new(|_: &mut Client| {})));
    }
    let current = active.map_or("Custom".to_string(), |p| p.name.clone());
    let mode = |id: &'static str, label: &'static str, to: &'static str, on: bool, cx: &mut Context<Client>| {
        ui::toggle(id, label, on, false).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| {
            crate::appearance::set_mode(to);
            cx.refresh_windows();
        }))
    };
    let top = div()
        .flex()
        .flex_wrap()
        .items_end()
        .gap_3()
        .py_3()
        .border_t_1()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().w(px(208.0)).flex().flex_col().gap_1().child(small_label("Preset")).child(crate::select::select("theme-editor-preset", current, options, cx)))
        .child(div().w(px(192.0)).flex().flex_col().gap_1().child(small_label("Name")).child(c.theme_fields[0].clone()))
        .child(ui::button("theme-editor-generate", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::ARROWS_CLOCKWISE_REGULAR, 15.0, t::TEXT)).child(ed::GENERATE).on_mouse_down(
            MouseButton::Left,
            cx.listener(|_, _, _, cx| {
                let mut seed = crate::now_ms() as u64 | 1;
                let mut random = move || {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    (seed >> 11) as f64 / (1u64 << 53) as f64
                };
                adopt(ed::generate_draft(&mut random));
                cx.refresh_windows();
            }),
        ))
        .child(div().ml_auto().child(ui::toggle_group().child(mode("theme-editor-dark", "Dark", "dark", !light, cx)).child(mode("theme-editor-light", "Light", "light", light, cx))));
    let mut boxes = Vec::new();
    if light {
        boxes.push(checkbox_row("theme-editor-split", draft.light_hue.is_some(), ed::OWN_HUES, |on| commit(|d| d.light_hue = on.then(|| d.hue.clone())), cx));
    }
    boxes.push(checkbox_row(
        "theme-editor-auto",
        auto_labels,
        ed::AUTO_LABELS,
        |on| {
            with(|e| e.auto_labels = on);
            if on {
                commit(|_| {});
            }
        },
        cx,
    ));
    let strip = |family: &str| scale_strip(family, ed::scale_from(&theme, family));
    let mut groups = vec![
        group("Surfaces", ed::SURFACE_KEYS.iter().map(|k| neutral_field(k)).chain([strip("neutral")]).collect()),
        group("Text", ed::TEXT_KEYS.iter().map(|k| neutral_field(k)).collect()),
    ];
    for (title, keys, strips) in ed::HUE_GROUPS {
        groups.push(group(title, keys.iter().map(|k| hue_field(k)).chain(strips.iter().map(|f| strip(f))).collect()));
    }
    let radius = ed::RADIUS_LABELS
        .iter()
        .map(|&(key, label, hint)| {
            let value = draft.radius.get(key).copied().unwrap_or(0.0);
            let max = ed::RADIUS_MAX.iter().find(|(k, _)| *k == key).map_or(40.0, |(_, m)| *m) as u32;
            let id: &'static str = Box::leak(format!("theme-radius-{key}").into_boxed_str());
            div()
                .min_w(px(0.0))
                .child(
                    div()
                        .mb_1()
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap_2()
                        .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::MUTED)).child(label))
                        .child(div().text_size(px(11.0)).font_family(t::font_mono()).text_color(rgb(t::MUTED)).child(if value >= ed::PILL { "pill".to_string() } else { format!("{}px", gryt_core::js::number_to_string(value)) })),
                )
                .child(crate::display::slider(id, ed::radius_position(key, value) as u32, 0, max, 1, move |_: &mut Client, v| commit(|d| {
                    d.radius.insert(key.into(), ed::radius_value(key, v as f64));
                }), cx))
                .child(div().pt_1().text_size(px(11.0)).text_color(rgb(t::MUTED)).child(hint))
                .into_any_element()
        })
        .collect();
    groups.insert(
        groups.len(),
        group("Type", gryt_core::theme::fonts::FONT_ROLES.iter().map(|&(role, label, hint)| font_field(c, role, label, hint, draft, cx)).collect()),
    );
    groups.push(group("Motion", motion_field(draft, window, cx)));
    groups.push(group("Radius", radius));
    let checks = ed::contrast_checks(draft, &theme, a);
    groups.push(contrast_report(&checks, cx));
    let load_error = with(|e| e.load_error).flatten();
    groups.push(
        div()
            .min_w(px(0.0))
            .child(div().pb_2().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(ed::LOAD_TITLE.to_uppercase()))
            .child(div().pb_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ed::LOAD_TEXT))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).font_family(t::font_mono()).child(c.theme_fields[FIELDS.iter().position(|k| *k == "load").expect("load field")].clone()))
                    .child(div().flex().child(ui::button("theme-editor-load", ui::Tone::Neutral, ui::Size::Medium).child(ed::LOAD).on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        load(this, cx);
                        cx.refresh_windows();
                    })))),
            )
            .children(load_error.map(|why| div().pt_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::DANGER_11)).child(why)))
            .into_any_element(),
    );
    vec![
        top.into_any_element(),
        div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ed::editing_line(a, draft.light_hue.is_some())).into_any_element(),
        div().flex().flex_col().gap_2().children(boxes).into_any_element(),
        div().flex().flex_col().gap(px(24.0)).children(groups).into_any_element(),
    ]
}

fn small_label(text: &'static str) -> AnyElement {
    div().text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::MUTED)).child(text).into_any_element()
}

fn copy_link(cx: &mut Context<Client>) {
    let Some(draft) = with(|e| e.draft.clone()) else { return };
    let query = gryt_core::js::search_string(&gryt_core::theme::document::encode_gryt_theme(&draft, Some(appearance())));
    let link = if query.is_empty() { gryt_core::theme::library::GENERATOR.to_string() } else { format!("{}?{query}", gryt_core::theme::library::GENERATOR) };
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
    with(|e| e.copied_until = crate::now_ms() + 1600);
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(1650));
        crate::wake();
    });
}

/// `saveTheme(draft.name ?? "Custom theme")`, then closed.
pub fn save(cx: &mut Context<Client>) {
    let Some(draft) = with(|e| e.draft.clone()) else { return };
    let now = crate::now_ms() as u64;
    let mut saved = crate::theme_library::saved();
    let name = draft.name.clone().unwrap_or_else(|| ed::CUSTOM_NAME.into());
    saved.save(gryt_core::theme::saved::new_id(now, (now % 9973) as f64 / 9973.0), &name, &draft, now as f64);
    close();
    crate::theme_library::store(&saved);
    cx.refresh_windows();
}

pub fn revert() {
    if let Some(from) = with(|e| e.opened_with.clone()) {
        adopt(from);
    }
}

pub fn panel(c: &Client, window: &mut Window, cx: &mut Context<Client>) -> Option<AnyElement> {
    sync(c, window, cx);
    let (draft, opened_with, auto_labels, copied, at, dragging) = with(|e| (e.draft.clone(), e.opened_with.clone(), e.auto_labels, crate::now_ms() < e.copied_until, e.at, e.grab.is_some()))?;
    let view = window.viewport_size();
    let (vw, vh) = (f32::from(view.width), f32::from(view.height));
    let clamp = move |(x, y): (f32, f32)| (x.clamp(0.0, (vw - KEEP_VISIBLE).max(0.0)), y.clamp(0.0, (vh - KEEP_VISIBLE).max(0.0)));
    let (x, y) = clamp(at);
    let dirty = draft != opened_with;
    let ghost = |id: &'static str| ui::button(id, ui::Tone::Ghost, ui::Size::Small);
    let header = div()
        .id("theme-editor-head")
        .flex()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .px_3()
        .py_2()
        .cursor(if dragging { gpui::CursorStyle::ClosedHand } else { gpui::CursorStyle::OpenHand })
        .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &gpui::MouseDownEvent, _, cx| {
            let (mx, my) = (f32::from(e.position.x), f32::from(e.position.y));
            with(|ed| ed.grab = Some((mx - x, my - y)));
            cx.notify();
        }))
        .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(ed::EDITOR_TITLE.to_uppercase()))
        .child(
            div()
                .ml_auto()
                .flex()
                .items_center()
                .gap_1()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child({
                    let b = ghost("theme-editor-revert").child(icons::icon(icons::ARROW_COUNTER_CLOCKWISE_REGULAR, 14.0, t::TEXT)).child(ed::REVERT);
                    if dirty {
                        b.on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                            revert();
                            cx.refresh_windows();
                        }))
                    } else {
                        b.opacity(0.5).cursor_default()
                    }
                })
                .child(ghost("theme-editor-link").child(icons::icon(icons::LINK_REGULAR, 14.0, t::TEXT)).child(if copied { ed::COPIED } else { ed::LINK }).on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    copy_link(cx);
                    cx.notify();
                })))
                .child(ghost("theme-editor-x").child(icons::icon(icons::X_REGULAR, 14.0, t::TEXT)).on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    close();
                    cx.refresh_windows();
                }))),
        );
    let save_button = ui::button("theme-editor-save", ui::Tone::Primary, ui::Size::Small).child(ed::SAVE_NEW);
    let footer = div()
        .flex()
        .items_center()
        .gap_2()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .px_3()
        .py_2()
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(if dirty { ed::NOT_SAVED } else { ed::SAVED }))
        .child(
            div()
                .ml_auto()
                .flex()
                .gap_2()
                .child(ui::button("theme-editor-close", ui::Tone::Neutral, ui::Size::Small).child("Close").on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| {
                    close();
                    cx.refresh_windows();
                })))
                .child(if dirty { save_button.on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| save(cx))) } else { save_button.opacity(0.5).cursor_default() }),
        );
    let panel = div()
        .id("theme-editor")
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(WIDTH))
        .max_h(px((vh * 0.8).min(736.0)))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .text_color(rgb(t::TEXT))
        .shadow_2xl()
        .occlude()
        .child(header)
        .child(div().id("theme-editor-body").flex_1().min_h(px(0.0)).overflow_y_scroll().track_scroll(&SCROLL.with(|s| s.clone())).px_3().py_3().flex().flex_col().gap(px(16.0)).children(body(c, &draft, auto_labels, window, cx)))
        .child(footer);
    // While dragging, the whole window follows the pointer so a fast drag doesn't drop it.
    let catcher = dragging.then(|| {
        div()
            .id("theme-editor-drag")
            .absolute()
            .inset_0()
            .occlude()
            .cursor(gpui::CursorStyle::ClosedHand)
            .on_mouse_move(cx.listener(move |_, e: &gpui::MouseMoveEvent, _, cx| {
                let (mx, my) = (f32::from(e.position.x), f32::from(e.position.y));
                with(|ed| {
                    if let Some((dx, dy)) = ed.grab {
                        ed.at = clamp((mx - dx, my - dy));
                    }
                });
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|_, _, _, cx| {
                if let Some((x, y)) = with(|ed| {
                    ed.grab = None;
                    ed.at
                }) {
                    crate::local_store::set_item(POSITION_KEY, serde_json::json!({ "x": x, "y": y }).to_string());
                }
                cx.notify();
            }))
    });
    Some(div().absolute().inset_0().child(panel).children(catcher).into_any_element())
}

/// Debug: move it, or set one colour as if typed.
pub fn verb(c: &mut Client, verb: &str, window: &mut Window, cx: &mut Context<Client>) {
    let mut words = verb.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("open"), ..) => open(),
        (Some("pick"), Some(key), None) => {
            if let Some(key) = FIELDS.iter().find(|k| **k == key) {
                let value = with(|e| value_of(&e.draft, appearance(), key)).unwrap_or_default();
                open_pick(key, &value);
            }
        }
        (Some("pick-square"), Some(x), Some(y)) => pick_at(Part::Square, x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0)),
        (Some("pick-strip"), Some(x), None) => pick_at(Part::Strip, x.parse().unwrap_or(0.0), 0.0),
        (Some("eyedropper"), None, None) => {
            crate::eyedropper::start(window.scale_factor(), cx);
        }
        (Some("eyedropper"), Some("cancel"), None) => crate::eyedropper::cancel(cx),
        (Some("eyedropper"), Some(x), Some(y)) => crate::eyedropper::pick_at(x.parse().unwrap_or(0), y.parse().unwrap_or(0), cx),
        (Some("close"), ..) => close(),
        (Some("save"), ..) => save(cx),
        (Some("revert"), ..) => revert(),
        (Some("at"), Some(x), Some(y)) => {
            with(|e| e.at = (x.parse().unwrap_or(24.0), y.parse().unwrap_or(72.0)));
        }
        (Some("set"), Some(key), Some(_)) => {
            if let Some(i) = FIELDS.iter().position(|k| *k == key) {
                let value = verb.splitn(3, ' ').nth(2).unwrap_or_default().to_string();
                c.theme_fields[i].update(cx, |f, cx| f.set_text(value, window, cx));
            }
        }
        (Some("load"), ..) => load(c, cx),
        (Some("curve"), Some(which), _) => {
            use gryt_core::theme::create::Curve;
            if let Some(d) = with(|e| e.draft.clone()) {
                let m = motion_of(&d);
                let last = with(|e| e.last_bezier).unwrap_or(ed::CUSTOM_START);
                let curve = match which {
                    "spring" => Curve::Spring,
                    "smooth" => Curve::Smooth,
                    "linear" => Curve::Linear,
                    _ => Curve::Bezier(last),
                };
                set_motion(gryt_core::theme::create::Motion { curve, ..m });
            }
        }
        (Some("handle"), Some(xy), _) => {
            if let (Some(d), Some((x, y))) = (with(|e| e.draft.clone()), xy.split_once(',')) {
                let m = motion_of(&d);
                if let gryt_core::theme::create::Curve::Bezier(b) = m.curve {
                    let next = ed::drag_handle(b, 0, x.parse().unwrap_or(0.0), y.parse().unwrap_or(0.0));
                    with(|e| e.last_bezier = next);
                    set_motion(gryt_core::theme::create::Motion { curve: gryt_core::theme::create::Curve::Bezier(next), ..m });
                }
            }
        }
        (Some("fix"), ..) => {
            if let Some(d) = with(|e| e.draft.clone()) {
                let fixed = ed::repair_draft(&d);
                commit(move |d| *d = fixed);
            }
        }
        (Some("scroll"), Some(y), _) => SCROLL.with(|s| s.set_offset(gpui::point(px(0.0), px(-y.parse::<f32>().unwrap_or(0.0))))),
        (Some("preset"), Some(id), _) => {
            if let Some(p) = gryt_core::theme::presets::preset(id) {
                adopt(p.theme.clone());
            }
        }
        _ => {}
    }
}
