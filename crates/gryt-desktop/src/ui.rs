#![allow(dead_code)]

use gpui::{div, prelude::*, px, Div, Stateful};
use crate::theme::{rgb, rgba};

use crate::theme as t;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    Neutral,
    Danger,
    Ghost,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    XSmall,
    Small,
    Medium,
    Large,
}

impl Size {
    pub fn min_h(self) -> f32 {
        if t::cupertino() {
            return match self {
                Size::XSmall => 20.0,
                Size::Small | Size::Medium => 28.0,
                Size::Large => 36.0,
            };
        }
        match self {
            Size::XSmall => 32.0,
            Size::Small => 36.0,
            Size::Medium => 40.0,
            Size::Large => 48.0,
        }
    }

    pub fn px(self) -> f32 {
        if t::cupertino() {
            return match self {
                Size::XSmall => 10.0,
                Size::Small | Size::Medium => 14.0,
                Size::Large => 18.0,
            };
        }
        match self {
            Size::XSmall => 12.0,
            Size::Small => 16.0,
            Size::Medium => 20.0,
            Size::Large => 24.0,
        }
    }

    pub fn text(self) -> f32 {
        if t::cupertino() {
            return match self { Size::XSmall => 11.0, Size::Large => 15.0, _ => 13.0 };
        }
        match self {
            Size::XSmall => t::TEXT_XS,
            Size::Small | Size::Medium => t::TEXT_SM,
            Size::Large => t::TEXT_BASE,
        }
    }

    pub fn line(self) -> f32 {
        match self {
            Size::XSmall => 16.0,
            Size::Small | Size::Medium => 20.0,
            Size::Large => 24.0,
        }
    }
}

fn tone_colours(tone: Tone) -> (Option<u32>, u32) {
    match tone {
        Tone::Primary => (Some(t::ACCENT), t::ON_ACCENT),
        Tone::Secondary => (Some(t::SECONDARY), t::ON_SECONDARY),
        Tone::Neutral => (Some(t::SURFACE_RAISED), t::TEXT),
        Tone::Danger => (Some(t::DANGER), t::ON_DANGER),
        Tone::Ghost => (None, t::MUTED),
    }
}

fn tone_hover(tone: Tone) -> (Option<u32>, Option<u32>) {
    match tone {
        Tone::Primary => (Some(t::ACCENT_LIGHT), None),
        Tone::Secondary => (Some(t::SECONDARY_10), None),
        Tone::Neutral => (Some(t::SURFACE_HOVER), None),
        Tone::Danger => (Some(t::DANGER_10), None),
        Tone::Ghost => (None, Some(t::TEXT)),
    }
}

pub trait Release: StatefulInteractiveElement {
    // GPUI's click: fires on release over the pressed element, and a release elsewhere or a drag cancels it.
    fn on_release(self, f: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static) -> Self {
        self.on_click(move |e, window, cx| {
            if let Some(down) = released_press(e) {
                f(&down, window, cx);
            }
        })
    }

    fn stop_press(self) -> Self {
        self.on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    // A menu item picks on release, as native menus do: the press may start on another item or on the trigger.
    fn on_pick(self, f: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static) -> Self {
        self.on_mouse_down_out(|_, _, _| MENU_PRESS.set(None))
            .on_mouse_down(gpui::MouseButton::Left, |e, _, _| MENU_PRESS.set(Some((e.position, true))))
            .on_mouse_up(gpui::MouseButton::Left, move |e, window, cx| {
                if released_on_item(e.position) {
                    f(&gpui::MouseDownEvent { button: e.button, position: e.position, modifiers: e.modifiers, click_count: 1, ..Default::default() }, window, cx);
                }
            })
    }
}

impl<E: StatefulInteractiveElement> Release for E {}

thread_local!(static MENU_PRESS: std::cell::Cell<Option<(gpui::Point<gpui::Pixels>, bool)>> = const { std::cell::Cell::new(None) });

pub fn menu_pressed(at: gpui::Point<gpui::Pixels>) {
    MENU_PRESS.set(Some((at, false)));
}

// A menu that opens under the pointer would otherwise pick on the release of the press that opened it.
const DRAG_TO_PICK: f64 = 4.0;

fn released_on_item(up: gpui::Point<gpui::Pixels>) -> bool {
    MENU_PRESS.take().is_some_and(|(at, on_item)| on_item || (up - at).magnitude() > DRAG_TO_PICK)
}

fn released_press(e: &gpui::ClickEvent) -> Option<gpui::MouseDownEvent> {
    match e {
        gpui::ClickEvent::Mouse(m) => Some(m.down.clone()),
        gpui::ClickEvent::Touch(t) if !t.long_press => Some(gpui::MouseDownEvent { button: gpui::MouseButton::Left, position: t.position, click_count: t.tap_count, ..Default::default() }),
        _ => None,
    }
}

// AppKit's systemFill: the grey behind push buttons, pop-ups and segmented controls.
pub fn system_fill(hover: bool) -> gpui::Hsla {
    let a = if hover { 0.16 } else { 0.1 };
    if t::is_light() { gpui::black().opacity(a) } else { gpui::white().opacity(a) }
}

// Measured from App Store on macOS 26: capsules, 28pt in content and 36pt for the big action; Primary is semibold.
fn cupertino_button(id: gpui::ElementId, tone: Tone, size: Size) -> crate::fade::Fade {
    let (bg, hover, text): (gpui::Hsla, gpui::Hsla, u32) = match tone {
        Tone::Primary => (rgb(t::ACCENT).into(), rgb(t::ACCENT_LIGHT).into(), t::ON_ACCENT),
        Tone::Danger => (gpui::Hsla::from(rgb(t::DANGER)).opacity(0.15), gpui::Hsla::from(rgb(t::DANGER)).opacity(0.22), t::DANGER_11),
        Tone::Ghost => (gpui::transparent_black(), system_fill(false), t::TEXT),
        Tone::Secondary | Tone::Neutral => (system_fill(false), system_fill(true), t::TEXT),
    };
    let face = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .min_h(px(size.min_h()))
        .px(px(size.px()))
        .rounded_full()
        .text_size(px(size.text()))
        .line_height(px(16.0))
        .map(|d| if tone == Tone::Primary { d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD) } else { d.font_family(t::font_body()) })
        .text_color(rgb(text))
        .bg(bg)
        .cursor_pointer();
    crate::fade::over(face, hover, None)
}

// App Store's Get capsule: accent fill when prominent, otherwise a grey fill with accent text.
pub fn get_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, prominent: bool) -> crate::fade::Fade {
    let (bg, hover, ink): (gpui::Hsla, gpui::Hsla, u32) = if prominent {
        (rgb(t::ACCENT).into(), rgb(t::ACCENT_LIGHT).into(), t::ON_ACCENT)
    } else {
        (system_fill(false), system_fill(true), t::ACCENT)
    };
    let face = div()
        .id(id.into())
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(28.0))
        .px(px(14.0))
        .rounded_full()
        .text_size(px(13.0))
        .line_height(px(16.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(ink))
        .bg(bg)
        .cursor_pointer()
        .child(label.into());
    crate::fade::over(face, hover, None)
}

pub fn button(id: impl Into<gpui::ElementId>, tone: Tone, size: Size) -> crate::fade::Fade {
    if t::cupertino() {
        return cupertino_button(id.into(), tone, size);
    }
    let (fill, text) = tone_colours(tone);
    let (hover_fill, hover_text) = tone_hover(tone);
    let mut d = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .min_h(px(size.min_h()))
        .px(px(size.px()))
        .rounded(px(t::radius_control()))
        .text_size(px(size.text()))
        .line_height(px(size.line()))
        .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(text))
        .cursor_pointer();
    if let Some(fill) = fill {
        d = d.bg(rgb(fill));
    }
    let hover: gpui::Hsla = match hover_fill {
        Some(c) => rgb(c).into(),
        None => rgba(t::NEUTRAL_A4).into(),
    };
    crate::fade::over(d, hover, hover_text.map(|c| rgb(c).into())).press(BUTTON_SCALES)
}

pub fn knob_shadow() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color: gpui::black().opacity(0.25),
        offset: gpui::point(px(0.0), px(0.5)),
        blur_radius: px(2.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

const BUTTON_SCALES: crate::press_scale::Scales = crate::press_scale::Scales { rest: 1.0, hover: 1.03, press: 0.96 };
const ICON_SCALES: crate::press_scale::Scales = crate::press_scale::Scales { rest: 1.0, hover: 1.06, press: 0.94 };

// Gryt's disabled Button drops the fill to surface-raised, mutes the text and stops hovering.
pub fn off(b: crate::fade::Fade) -> crate::fade::Fade {
    b.still(rgb(t::SURFACE_RAISED), rgb(t::MUTED)).cursor_not_allowed()
}

pub fn icon_button(id: impl Into<gpui::ElementId>, tone: Tone, size: Size) -> crate::fade::Fade {
    let side = match size {
        Size::XSmall => t::ICON_XS,
        Size::Small => t::ICON_SM,
        Size::Medium => t::ICON_MD,
        Size::Large => t::ICON_LG,
    };
    let (fill, text) = match tone {
        Tone::Primary => (None, t::ACCENT_11),
        Tone::Secondary => (None, t::SECONDARY_11),
        Tone::Danger => (None, t::DANGER_11),
        Tone::Neutral | Tone::Ghost => (None, t::MUTED),
    };
    let hover_fill = match tone {
        Tone::Primary => Some(t::ACCENT_3),
        Tone::Secondary => Some(t::SECONDARY_3),
        Tone::Danger => Some(t::DANGER_3),
        Tone::Neutral | Tone::Ghost => None,
    };
    let mut d = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(t::radius_control()))
        .text_color(rgb(text))
        .cursor_pointer();
    if let Some(fill) = fill {
        d = d.bg(rgb(fill));
    }
    match hover_fill {
        Some(c) => crate::fade::over(d, rgb(c), None),
        None => crate::fade::over(d, rgba(t::NEUTRAL_A4), Some(rgb(t::TEXT).into())),
    }
    .press(ICON_SCALES)
}

pub fn bold_in((text, mut bold): (String, Vec<std::ops::Range<usize>>), colour: u32) -> gpui::StyledText {
    bold.sort_by_key(|r| r.start);
    let style = gpui::HighlightStyle { color: Some(rgb(colour).into()), font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() };
    gpui::StyledText::new(text)
        .with_highlights(bold.iter().map(|r| (r.clone(), style)).collect::<Vec<_>>())
        .with_font_family_overrides(bold.into_iter().map(|r| (r, gpui::SharedString::from(t::font_body_bold()))).collect::<Vec<_>>())
}

// A wrapping sentence with an element of its own in each gap, such as a link.
pub fn line_with((text, at): (String, Vec<std::ops::Range<usize>>), parts: impl IntoIterator<Item = gpui::AnyElement>) -> gpui::Div {
    let mut parts: Vec<_> = at.into_iter().zip(parts).collect();
    parts.sort_by_key(|p| p.0.start);
    let words = |s: &str| s.split_inclusive(' ').map(String::from).collect::<Vec<_>>();
    let mut line = div().flex().flex_wrap();
    let mut from = 0;
    for (r, part) in parts {
        line = line.children(words(&text[from..r.start])).child(part);
        from = r.end;
    }
    line.children(words(&text[from..]))
}

pub fn italic_in((text, at): (String, Vec<std::ops::Range<usize>>)) -> gpui::StyledText {
    let range = at[0].clone();
    gpui::StyledText::new(text)
        .with_highlights(vec![(
            range.clone(),
            gpui::HighlightStyle { font_style: Some(gpui::FontStyle::Italic), ..Default::default() },
        )])
        .with_font_family_overrides(vec![(range, gpui::SharedString::from(t::font_body_italic()))])
}

pub fn spinner(id: &'static str, size: f32) -> gpui::AnyElement {
    spinner_of(id, size)
}

pub fn spinner_of(id: impl Into<gpui::ElementId>, size: f32) -> gpui::AnyElement {
    use gpui::{percentage, Animation, AnimationExt, Transformation};
    gpui::svg()
        .path(crate::icons::CIRCLE_NOTCH_BOLD)
        .size(px(size))
        .flex_none()
        .text_color(rgb(t::ACCENT_11))
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_secs(1)).repeat(),
            |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
}

pub fn switch(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    let id = id.into();
    let key = gpui::SharedString::from(format!("switch:{id}"));
    let k = crate::transition::css(&key, if on { 1.0 } else { 0.0 }, t::DUR_SPRING_MS as f32, crate::transition::SPRING);
    let shade = k.clamp(0.0, 1.0);
    let fill = t::mix(t::ACCENT_9, t::SURFACE_RAISED, shade);
    let scale = crate::press_scale::now(&key, crate::press_scale::Scales { rest: 1.0, hover: 1.05, press: 0.95 });
    let track = div()
        .flex()
        .items_center()
        .size_full()
        .p(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(gpui::Hsla::from(rgb(t::BORDER)).opacity(1.0 - shade))
        .bg(gpui::rgb(fill))
        .child(div().size(px(18.0)).rounded_full().bg(rgb(if on { t::BG } else { t::TEXT })).ml(px(16.0 * k)));
    if t::cupertino() {
        let knob = if t::is_light() { 0xffffff } else { t::mix(0xdaeaff, 0xe1e1e1, shade) };
        let (w, h) = (t::size("switchWidth", 36.0), t::size("switchHeight", 15.0));
        let (kw, kh) = (t::size("knobWidth", 21.0), t::size("knobHeight", 13.0));
        let track_fill = t::mix(t::ACCENT, t::SURFACE_HOVER, shade);
        let track = div()
            .size_full()
            .flex()
            .items_center()
            .px(px((h - kh) / 2.0))
            .rounded_full()
            .bg(gpui::rgb(track_fill))
            .child(knob_glass(div().w(px(kw)).h(px(kh)).rounded_full(), knob, false).ml(px((w - kw - (h - kh)).max(0.0) * k)));
        return div().id(id).flex_none().w(px(w)).h(px(h)).cursor_pointer().child(track);
    }
    let face = div().id(id).flex_none().w(px(40.0)).h(px(24.0)).cursor_pointer().group("switch");
    crate::press_scale::listen(key, face)
        .child(scaled(scale, track.when(!on, |d| d.group_hover("switch", |h| h.border_color(rgb(t::ACCENT_LIGHT))))))
}

const PICK_SCALES: crate::press_scale::Scales = crate::press_scale::Scales { rest: 1.0, hover: 1.08, press: 0.92 };

pub fn checkbox(id: impl Into<gpui::ElementId>, checked: bool) -> Stateful<Div> {
    pick_box(id.into(), checked, true)
}

pub fn radio(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    pick_box(id.into(), on, false)
}

// Gryt's Checkbox and Radio: the mark springs in from scale 0, the box grows on hover and dips on press.
fn pick_box(id: gpui::ElementId, on: bool, square: bool) -> Stateful<Div> {
    let kind = if square { "checkbox" } else { "radio" };
    let key = gpui::SharedString::from(format!("{kind}:{id}"));
    let k = crate::transition::css(&key, if on { 1.0 } else { 0.0 }, t::DUR_SPRING_MS as f32, crate::transition::SPRING);
    let shade = k.clamp(0.0, 1.0);
    let scale = crate::press_scale::now(&key, PICK_SCALES);
    let (filled, ringed) = (t::mix(t::ACCENT, t::SURFACE_RAISED, shade), t::mix(t::ACCENT, t::BORDER, shade));
    let (fill, border): (gpui::Hsla, gpui::Hsla) = if square {
        (gpui::rgb(filled).into(), gpui::Hsla::from(rgb(t::BORDER)).opacity(1.0 - shade))
    } else {
        (rgb(t::SURFACE_RAISED).into(), gpui::rgb(ringed).into())
    };
    let mark = if square {
        crate::icons::icon(crate::icons::CHECK_BOLD, 12.0, t::ON_ACCENT).into_any_element()
    } else {
        div().size(px(10.0)).rounded_full().bg(rgb(t::ACCENT)).into_any_element()
    };
    let face = div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .rounded(px(if square { t::radius_sm() } else { t::radius_full() }))
        .border_1()
        .border_color(border)
        .bg(fill)
        .when(k > 0.0, |d| d.child(div().flex().opacity(shade).child(scaled(k, mark))))
        .when(!on, |d| d.group_hover(kind, |h| h.border_color(rgb(t::ACCENT_LIGHT))));
    crate::press_scale::listen(key, div().id(id).flex_none().size(px(20.0)).group(kind)).child(scaled(scale, face))
}

pub fn toggle_group() -> Div {
    if t::cupertino() {
        return div().flex().flex_wrap().items_center().self_start().rounded_full().bg(system_fill(false));
    }
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .p_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
}

pub fn toggle(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, pressed: bool, disabled: bool) -> crate::fade::Fade {
    if t::cupertino() {
        let face = div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(28.0))
            .px(px(14.0))
            .rounded_full()
            .text_size(px(13.0))
            .font_family(t::font_body())
            .text_color(rgb(if pressed { t::ON_ACCENT } else { t::TEXT }))
            .when(pressed, |d| d.bg(rgb(t::ACCENT)))
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| d.cursor_pointer())
            .child(label.into());
        let fill: gpui::Hsla = if pressed { rgb(t::ACCENT).into() } else { gpui::transparent_black() };
        return crate::fade::over(face, fill, None);
    }
    let face = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(36.0))
        .min_w(px(36.0))
        .px(px(10.0))
        .rounded(px(t::radius_control()))
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(if pressed { t::ON_ACCENT } else { t::MUTED }))
        .when(pressed, |d| d.bg(rgb(t::ACCENT)))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.cursor_pointer())
        .child(label.into());
    match (pressed, disabled) {
        (true, true) => crate::fade::over(face, rgb(t::ACCENT), None).still(rgb(t::ACCENT), rgb(t::ON_ACCENT)),
        (false, true) => crate::fade::over(face, gpui::transparent_black(), None).still(gpui::transparent_black(), rgb(t::MUTED)),
        (true, false) => crate::fade::over(face, rgb(t::ACCENT), None).press(TOGGLE_SCALES),
        (false, false) => crate::fade::over(face, rgba(t::NEUTRAL_A4), None).press(TOGGLE_SCALES),
    }
}

const TOGGLE_SCALES: crate::press_scale::Scales = crate::press_scale::Scales { rest: 1.0, hover: 1.06, press: 0.94 };

#[track_caller]
pub fn tab_list() -> TabList {
    let at = std::panic::Location::caller();
    let id = gpui::ElementId::Name(format!("tab-list:{}:{}", at.file(), at.line()).into());
    let div = if t::cupertino() { div().flex().items_center().bg(system_fill(false)) } else { div().flex().items_center().gap_1().p_1().rounded(px(t::radius_full())).bg(rgb(t::SURFACE_RAISED)) };
    TabList { id, div, active: None }
}

thread_local! {
    static ACTIVE_TAB: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { std::cell::Cell::new(None) };
}

fn active_mark() -> gpui::AnyElement {
    gpui::canvas(|bounds, _, _| ACTIVE_TAB.set(Some(bounds)), |_, _, _, _| {}).absolute().inset_0().into_any_element()
}

// Gryt's Tabs.Indicator: one accent pill that slides to the chosen tab, rather than a fill per tab.
pub struct TabList {
    id: gpui::ElementId,
    div: Div,
    active: Option<gpui::Bounds<gpui::Pixels>>,
}

struct Slide {
    from: gpui::Bounds<gpui::Pixels>,
    to: gpui::Bounds<gpui::Pixels>,
    since: i64,
}

impl Slide {
    fn at(&self, now: i64) -> gpui::Bounds<gpui::Pixels> {
        let k = t::ease_spring((now - self.since) as f32 / t::DUR_SPRING_MS as f32);
        let l = |a: gpui::Pixels, b: gpui::Pixels| a + (b - a) * k;
        gpui::Bounds::new(
            gpui::point(l(self.from.origin.x, self.to.origin.x), l(self.from.origin.y, self.to.origin.y)),
            gpui::size(l(self.from.size.width, self.to.size.width), l(self.from.size.height, self.to.size.height)),
        )
    }
}

impl IntoElement for TabList {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for TabList {
    type RequestLayoutState = <Div as gpui::Element>::RequestLayoutState;
    type PrepaintState = <Div as gpui::Element>::PrepaintState;

    fn id(&self) -> Option<gpui::ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, id: Option<&gpui::GlobalElementId>, inspector: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, Self::RequestLayoutState) {
        self.div.request_layout(id, inspector, window, cx)
    }

    fn prepaint(&mut self, id: Option<&gpui::GlobalElementId>, inspector: Option<&gpui::InspectorElementId>, bounds: gpui::Bounds<gpui::Pixels>, layout: &mut Self::RequestLayoutState, window: &mut gpui::Window, cx: &mut gpui::App) -> Self::PrepaintState {
        ACTIVE_TAB.set(None);
        let out = self.div.prepaint(id, inspector, bounds, layout, window, cx);
        self.active = ACTIVE_TAB.take().map(|b| gpui::Bounds::new(gpui::point(b.origin.x - bounds.origin.x, b.origin.y - bounds.origin.y), b.size));
        out
    }

    fn paint(&mut self, id: Option<&gpui::GlobalElementId>, inspector: Option<&gpui::InspectorElementId>, bounds: gpui::Bounds<gpui::Pixels>, layout: &mut Self::RequestLayoutState, prepaint: &mut Self::PrepaintState, window: &mut gpui::Window, cx: &mut gpui::App) {
        let round = px(t::radius_full());
        let bg = self.div.style().background.take().and_then(|f| f.color());
        if glassy() {
            window.paint_backdrop_glass(bounds, gpui::Corners::all(round).clamp_radii_for_quad_size(bounds.size), small_glass());
        } else if let Some(bg) = bg {
            window.paint_quad(gpui::fill(bounds, bg).corner_radii(gpui::Corners::all(round).clamp_radii_for_quad_size(bounds.size)));
        }
        if let (Some(id), Some(to)) = (id, self.active) {
            let now = crate::now_ms();
            let at = window.with_element_state::<Slide, _>(id, |slide, window| {
                let mut slide = slide.unwrap_or(Slide { from: to, to, since: 0 });
                if slide.to != to {
                    let from = if gryt_core::spring::reduced() { to } else { slide.at(now) };
                    slide = Slide { from, to, since: now };
                }
                if now - slide.since < t::DUR_SPRING_MS as i64 {
                    window.request_animation_frame();
                }
                (slide.at(now), slide)
            });
            let pill = gpui::Bounds::new(gpui::point(bounds.origin.x + at.origin.x, bounds.origin.y + at.origin.y), at.size);
            window.paint_quad(gpui::fill(pill, rgb(t::ACCENT_9)).corner_radii(gpui::Corners::all(round).clamp_radii_for_quad_size(pill.size)));
        }
        self.div.paint(id, inspector, bounds, layout, prepaint, window, cx);
    }
}

impl Styled for TabList {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.div.style()
    }
}

impl ParentElement for TabList {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.div.extend(elements);
    }
}

pub fn tab(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, on: bool) -> crate::fade::Fade {
    tab_base(id, on).child(lift(label.into()))
}

// The label fades with the pill, on the same spring, as Gryt's `transition-[color]` does.
fn tab_ink(id: &gpui::ElementId, on: bool) -> u32 {
    let k = crate::transition::css(&format!("tab:{id}"), if on { 1.0 } else { 0.0 }, t::DUR_SPRING_MS as f32, crate::transition::SPRING);
    t::mix(t::ON_ACCENT, if t::cupertino() { t::TEXT } else { t::MUTED }, k.clamp(0.0, 1.0))
}

fn tab_base(id: impl Into<gpui::ElementId>, on: bool) -> crate::fade::Fade {
    let id = id.into();
    let ink = tab_ink(&id, on);
    let face = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px_4()
        .py(px(6.0))
        .rounded(px(t::radius_full()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .when(on, |d| d.child(active_mark()))
        .when(t::cupertino(), |d| d.min_h(px(28.0)).px(px(14.0)).py(px(6.0)).text_size(px(13.0)).line_height(px(16.0)).font_family(t::font_body()).font_weight(gpui::FontWeight::NORMAL));
    let hover = if on { ink } else { t::TEXT };
    crate::fade::over(face, gpui::transparent_black(), None).text(gpui::rgb(ink), rgb(hover)).press(BUTTON_SCALES)
}

pub fn tab_with_icon(id: impl Into<gpui::ElementId>, icon: &'static str, label: impl Into<gpui::SharedString>, on: bool) -> crate::fade::Fade {
    let id = id.into();
    let ink = tab_ink(&id, on);
    tab_base(id, on).gap_2().child(crate::icons::icon(icon, 16.0, ink)).child(lift(label.into()))
}

// `@gryt/ui`'s `popupMotion` and the dialog's: scale 0.98 to 1 about the popup's centre.
const SETTLE_SCALE: f32 = 0.98;

pub fn appear(id: &'static str, overlay: gpui::AnyElement) -> gpui::AnyElement {
    let spring = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    use gpui::AnimationExt;
    settle(overlay).with_animation(id, spring, |s, v| s.at(v)).into_any_element()
}

fn settle(overlay: gpui::AnyElement) -> Settle {
    Settle { v: 1.0, inner: div().size_full().absolute().inset_0().child(overlay) }
}

thread_local! {
    static LAYERS: std::cell::RefCell<Vec<gpui::Bounds<gpui::Pixels>>> = const { std::cell::RefCell::new(Vec::new()) };
    static SETTLING: std::cell::RefCell<Vec<(f32, gpui::Point<gpui::Pixels>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

// An overlay's root marks its popup, its last child, so the overlay can scale about it.
fn mark_popup(children: &[gpui::Bounds<gpui::Pixels>]) {
    if let Some(popup) = children.last() {
        LAYERS.with(|l| l.borrow_mut().push(*popup));
    }
}

// The full-window layer under a dialog or menu that draws its own; it scales about its last child.
pub fn backdrop(id: &'static str) -> Stateful<Div> {
    div().on_children_prepainted(|b, _, _| mark_popup(&b)).id(id).absolute().inset_0()
}

// For a popup placed by `anchored`, which its parent sees at the wrong place: marks where it's drawn.
pub fn popup_mark() -> gpui::AnyElement {
    gpui::canvas(|b, _, _| LAYERS.with(|l| l.borrow_mut().push(b)), |_, _, _, _| {}).absolute().inset_0().into_any_element()
}

pub const COLLISION_PADDING: f32 = 8.0;

// GPUI's snap margin only moves a popup that's already off the window, so this snaps a transparent 8px pad instead.
pub fn edge_padded(at: gpui::Point<gpui::Pixels>, anchor: gpui::Anchor, popup: impl IntoElement) -> gpui::Anchored {
    use gpui::Anchor::*;
    let pad = px(COLLISION_PADDING);
    let x = match anchor {
        TopLeft | BottomLeft | LeftCenter => -pad,
        TopRight | BottomRight | RightCenter => pad,
        TopCenter | BottomCenter => px(0.0),
    };
    let y = match anchor {
        TopLeft | TopRight | TopCenter => -pad,
        BottomLeft | BottomRight | BottomCenter => pad,
        LeftCenter | RightCenter => px(0.0),
    };
    gpui::anchored().position(at + gpui::point(x, y)).anchor(anchor).snap_to_window().child(div().p(pad).child(popup))
}

pub struct Settle {
    v: f32,
    inner: Div,
}

impl Settle {
    fn at(self, v: f32) -> Self {
        Settle { v, inner: self.inner.opacity(v.clamp(0.0, 1.0)) }
    }
}

impl IntoElement for Settle {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Settle {
    type RequestLayoutState = gpui::AnyElement;
    type PrepaintState = Option<gpui::Bounds<gpui::Pixels>>;

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, gpui::AnyElement) {
        let mut inner = std::mem::replace(&mut self.inner, div()).into_any_element();
        (inner.request_layout(window, cx), inner)
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, inner: &mut gpui::AnyElement, window: &mut gpui::Window, cx: &mut gpui::App) -> Option<gpui::Bounds<gpui::Pixels>> {
        let first = LAYERS.with(|l| l.borrow().len());
        inner.prepaint(window, cx);
        LAYERS.with(|l| l.borrow().get(first).copied())
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, inner: &mut gpui::AnyElement, popup: &mut Option<gpui::Bounds<gpui::Pixels>>, window: &mut gpui::Window, cx: &mut gpui::App) {
        let scale = settled(SETTLE_SCALE + (1.0 - SETTLE_SCALE) * self.v);
        let Some(popup) = popup.filter(|_| scale != 1.0) else { return inner.paint(window, cx) };
        let origin = popup.center();
        window.with_element_scale(scale, origin, |window| {
            SETTLING.with(|s| s.borrow_mut().push((scale, origin)));
            inner.paint(window, cx);
            SETTLING.with(|s| s.borrow_mut().pop());
        });
    }
}

// A scrim fades with its dialog but stays full-window: Gryt's backdrop doesn't scale.
pub struct Unsettle(gpui::AnyElement);

impl IntoElement for Unsettle {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Unsettle {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, ()) {
        (self.0.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.0.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        match SETTLING.with(|s| s.borrow().last().copied()) {
            Some((scale, origin)) => window.with_element_scale(1.0 / scale, origin, |window| self.0.paint(window, cx)),
            None => self.0.paint(window, cx),
        }
    }
}

// CSS's `scale` about the element's centre. Only what is drawn: layout and the mouse see it unscaled.
pub fn scaled(scale: f32, child: impl IntoElement) -> Scaled {
    Scaled { scale: settled(scale), origin: (0.5, 0.5), child: child.into_any_element() }
}

pub fn scaled_from(scale: f32, origin: (f32, f32), child: impl IntoElement) -> Scaled {
    Scaled { scale: settled(scale), origin, child: child.into_any_element() }
}

// A spring that has come to rest a hair off 1 would leave the element scaled for good.
fn settled(scale: f32) -> f32 {
    if (scale - 1.0).abs() < 1e-4 { 1.0 } else { scale }
}

pub struct Scaled {
    scale: f32,
    origin: (f32, f32),
    child: gpui::AnyElement,
}

impl IntoElement for Scaled {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Scaled {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: gpui::Bounds<gpui::Pixels>, _: &mut (), _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        let origin = bounds.origin + gpui::point(bounds.size.width * self.origin.0, bounds.size.height * self.origin.1);
        window.with_element_scale(self.scale, origin, |window| self.child.paint(window, cx));
    }
}

pub const DISAPPEAR: std::time::Duration = std::time::Duration::from_millis(t::DUR_SPRING_MS * 7 / 26 + 1);

pub fn disappear(id: &'static str, overlay: gpui::AnyElement) -> gpui::AnyElement {
    let spring = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    use gpui::AnimationExt;
    settle(overlay).with_animation(gpui::ElementId::Name(format!("{id}-out").into()), spring, |s, v| s.at(1.0 - v)).into_any_element()
}

#[derive(Default)]
struct Messages {
    conversation: String,
    opened_on: u64,
    seen: std::collections::HashSet<String>,
    entering: std::collections::HashMap<String, std::time::Instant>,
}

static MESSAGES: std::sync::Mutex<Option<Messages>> = std::sync::Mutex::new(None);

impl Messages {
    fn opened<'a>(&mut self, frame: u64, conversation: &str, keys: impl Iterator<Item = &'a str>) {
        if self.conversation != conversation {
            *self = Messages { conversation: conversation.to_string(), opened_on: frame, ..Default::default() };
            self.seen.extend(keys.map(str::to_string));
        }
    }

    fn entering(&mut self, frame: u64, conversation: &str, key: &str, from_end: usize, fade: std::time::Duration) -> Option<std::time::Instant> {
        if self.conversation != conversation {
            *self = Messages { conversation: conversation.to_string(), opened_on: frame, ..Default::default() };
        }
        if self.seen.insert(key.to_string()) && frame != self.opened_on && from_end <= 10 {
            self.entering.insert(key.to_string(), std::time::Instant::now());
        }
        let since = *self.entering.get(key)?;
        if since.elapsed() < fade {
            return Some(since);
        }
        self.entering.remove(key);
        None
    }
}

pub fn messages_shown<'a>(conversation: &str, keys: impl Iterator<Item = &'a str>) {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    MESSAGES.lock().unwrap().get_or_insert_with(Messages::default).opened(frame, conversation, keys);
}

pub fn message_enters(conversation: &str, key: &str, from_end: usize, row: gpui::AnyElement) -> gpui::AnyElement {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    let fade = std::time::Duration::from_millis(t::MESSAGE_FADE_MS);
    let entering = MESSAGES.lock().unwrap().get_or_insert_with(Messages::default).entering(frame, conversation, key, from_end, fade);
    if entering.is_none() {
        return row;
    }
    use gpui::AnimationExt;
    div()
        .w_full()
        .child(row)
        .with_animation(
            gpui::ElementId::Name(format!("message-enter-{key}").into()),
            gpui::Animation::new(t::once(fade)).with_easing(t::message_fade_ease),
            |d, v| d.opacity(v),
        )
        .into_any_element()
}

#[cfg(test)]
mod message_enter_tests {
    use super::Messages;

    #[test]
    fn only_messages_new_since_the_conversation_opened_fade() {
        let fade = std::time::Duration::from_millis(160);
        let mut m = Messages::default();
        assert!(m.entering(1, "general", "a", 2, fade).is_none(), "there when it opened");
        assert!(m.entering(1, "general", "b", 1, fade).is_none(), "there when it opened");
        assert!(m.entering(2, "general", "a", 3, fade).is_none(), "seen already");
        assert!(m.entering(2, "general", "c", 1, fade).is_some(), "arrived after");
        assert!(m.entering(3, "general", "c", 1, fade).is_some(), "still fading on the next frame");
        assert!(m.entering(3, "general", "old", 40, fade).is_none(), "loaded further up, not new");
        assert!(m.entering(4, "random", "c", 1, fade).is_none(), "another conversation starts seen");
    }

    #[test]
    fn a_message_off_screen_when_the_conversation_opened_is_not_new() {
        let fade = std::time::Duration::from_millis(160);
        let mut m = Messages::default();
        m.opened(1, "general", ["tall", "a", "b"].into_iter());
        assert!(m.entering(1, "general", "b", 1, fade).is_none());
        assert!(m.entering(5, "general", "tall", 3, fade).is_none(), "scrolled to later, was there all along");
        assert!(m.entering(6, "general", "new", 1, fade).is_some());
    }
}

pub fn lift(child: impl IntoElement) -> Lift {
    Lift { child: child.into_any_element() }
}

pub struct Lift {
    child: gpui::AnyElement,
}

impl IntoElement for Lift {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Lift {
    type RequestLayoutState = gpui::Pixels;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, gpui::Pixels) {
        let size = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
        (self.child.request_layout(window, cx), px(size * t::TEXT_LIFT_EM))
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, lift: &mut gpui::Pixels, window: &mut gpui::Window, cx: &mut gpui::App) {
        window.with_element_offset(gpui::point(px(0.0), -*lift), |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut gpui::Pixels, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.paint(window, cx);
    }
}

pub const SCROLLBAR: f32 = 6.0;

pub fn overflows(handle: &gpui::ScrollHandle) -> bool {
    handle.max_offset().y > px(0.5)
}

struct ThumbDrag;

type Scroll = std::rc::Rc<dyn Fn(f32)>;

struct Grab {
    set: Scroll,
    press_y: f32,
    start: f32,
    ratio: f32,
}

thread_local! {
    static GRAB: std::cell::RefCell<Option<Grab>> = const { std::cell::RefCell::new(None) };
    static PULL: std::cell::RefCell<std::collections::HashMap<&'static str, (f32, i64)>> = std::cell::RefCell::new(Default::default());
}

const PULL_SETTLE_MS: f32 = 140.0;

fn pull_at(pulled: f32, since: i64, now: i64) -> f32 {
    pulled * (-((now - since).max(0) as f32) / PULL_SETTLE_MS).exp()
}

// Wheel past an end, in px: positive past the bottom, negative past the top.
fn pull_now(id: &'static str) -> f32 {
    let now = crate::now_ms();
    let p = PULL.with_borrow(|m| m.get(id).map_or(0.0, |&(p, at)| pull_at(p, at, now)));
    if p.abs() > 0.5 {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
    p
}

fn pull(id: &'static str, by: f32) {
    let now = crate::now_ms();
    PULL.with_borrow_mut(|m| {
        let was = m.get(id).map_or(0.0, |&(p, at)| pull_at(p, at, now));
        let kept = if was.signum() == by.signum() { was } else { 0.0 };
        m.insert(id, ((kept + by).clamp(-400.0, 400.0), now));
    });
}

fn squashed(thumb: f32, pulled: f32) -> f32 {
    thumb * 0.5 * (1.0 - (-pulled.abs() / 120.0).exp())
}

struct Bar {
    id: &'static str,
    top: f32,
    view: f32,
    max: f32,
    scrolled: f32,
    set: Scroll,
    live: std::rc::Rc<dyn Fn() -> f32>,
}

fn bar(b: Bar) -> gpui::AnyElement {
    bar_in(b, rgba(t::NEUTRAL_A5), rgba(t::NEUTRAL_A7))
}

fn bar_in(b: Bar, rest: gpui::Rgba, over: gpui::Rgba) -> gpui::AnyElement {
    let Bar { id, top: track_top, view, max, scrolled, set, live } = b;
    let thumb = (view * view / (view + max)).max(SCROLLBAR * 2.0);
    let pulled = if gryt_core::spring::reduced() { 0.0 } else { pull_now(id) };
    let pulled = if (pulled > 0.0 && scrolled < max - 0.5) || (pulled < 0.0 && scrolled > 0.5) { 0.0 } else { pulled };
    let shown = thumb - squashed(thumb, pulled);
    let top = if pulled > 0.0 { view - shown } else if pulled < 0.0 { 0.0 } else { scrolled / max * (view - thumb) };
    let ratio = max / (view - thumb).max(1.0);
    let (on_thumb, on_track) = (set.clone(), set);
    let page = move |ev_y: f32, window: &mut gpui::Window| {
        let thumb_top = scrolled / max * (view - thumb);
        let at = ev_y - track_top;
        on_track(if at < thumb_top { scrolled - view } else { scrolled + view });
        window.refresh();
    };
    let past_end = div().absolute().inset_0().on_scroll(move |ev, window, _| {
        let by = -f32::from(ev.delta.pixel_delta(window.line_height()).y);
        let at = live();
        if (by > 0.0 && at >= max - 0.5) || (by < 0.0 && at <= 0.5) {
            pull(id, by);
            window.refresh();
        } else if by != 0.0 {
            PULL.with_borrow_mut(|m| m.remove(id));
        }
    });
    let track = div()
        .id((gpui::ElementId::from(id), "track"))
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(px(SCROLLBAR + 4.0))
        .block_mouse_except_scroll()
        .on_mouse_down(gpui::MouseButton::Left, move |ev, window, cx| {
            cx.stop_propagation();
            page(f32::from(ev.position.y), window);
        })
        .on_drag_move::<ThumbDrag>(move |ev, window, _| {
            GRAB.with_borrow(|g| {
                if let Some(g) = g {
                    let moved = f32::from(ev.event.position.y) - g.press_y;
                    (g.set)(g.start + moved * g.ratio);
                }
            });
            window.refresh();
        })
        .child(
            div()
                .id((gpui::ElementId::from(id), "thumb"))
                .absolute()
                .top(px(top))
                .right_0()
                .w(px(SCROLLBAR))
                .h(px(shown))
                .rounded(px(SCROLLBAR / 2.0))
                .bg(rest)
                .hover(move |d| d.bg(over))
                .on_mouse_down(gpui::MouseButton::Left, move |ev, _, cx| {
                    cx.stop_propagation();
                    GRAB.with_borrow_mut(|g| {
                        *g = Some(Grab { set: on_thumb.clone(), press_y: f32::from(ev.position.y), start: scrolled, ratio });
                    });
                })
                .on_drag(ThumbDrag, |_, _, _, cx| cx.new(|_| crate::drag_list::NoGhost)),
        );
    div().absolute().inset_0().child(past_end).child(track).into_any_element()
}

// Over something with colours of its own, so it's a grey that's seen on white and on black. All in pixels.
pub fn page_scrollbar(id: &'static str, top: f32, view: f32, max: f32, live: std::rc::Rc<dyn Fn() -> f32>, set: std::rc::Rc<dyn Fn(f32)>) -> Option<gpui::AnyElement> {
    let scrolled = live().clamp(0.0, max.max(0.0));
    (max > 0.5 && view > 0.0).then(|| bar_in(Bar { id, top, view, max, scrolled, live, set }, gpui::rgba(0x7a7a7ad9), gpui::rgba(0x7a7a7aff)))
}

pub fn scrollbar(id: &'static str, handle: &gpui::ScrollHandle) -> Option<gpui::AnyElement> {
    scrollbar_inset(id, handle, 0.0)
}

// GPUI clips to a square, so a bar against a rounded edge stays `inset` clear of the corners and 4px in from the side.
pub fn scrollbar_inset(id: &'static str, handle: &gpui::ScrollHandle, inset: f32) -> Option<gpui::AnyElement> {
    if !overflows(handle) {
        return None;
    }
    let view = f32::from(handle.bounds().size.height) - inset * 2.0;
    let max = f32::from(handle.max_offset().y);
    if view <= 0.0 {
        return None;
    }
    let owned = handle.clone();
    let shown = bar(Bar {
        id,
        top: f32::from(handle.bounds().origin.y) + inset,
        view,
        max,
        scrolled: (-f32::from(handle.offset().y)).clamp(0.0, max),
        live: {
            let h = handle.clone();
            std::rc::Rc::new(move || -f32::from(h.offset().y))
        },
        set: std::rc::Rc::new(move |y| {
            let max = f32::from(owned.max_offset().y);
            owned.set_offset(gpui::point(owned.offset().x, px(-y.clamp(0.0, max))));
        }),
    });
    Some(if inset > 0.0 { div().absolute().top(px(inset)).bottom(px(inset)).left_0().right(px(4.0)).child(shown).into_any_element() } else { shown })
}

// Wraps a scroll area so it shows the shared bar; the handle is kept per id, so callers hold no field for it.
pub fn with_bar(id: &'static str, area: gpui::Stateful<gpui::Div>) -> gpui::Div {
    thread_local!(static HANDLES: std::cell::RefCell<std::collections::HashMap<&'static str, gpui::ScrollHandle>> = Default::default());
    let handle = HANDLES.with_borrow_mut(|m| m.entry(id).or_insert_with(gpui::ScrollHandle::new).clone());
    div().relative().flex().flex_col().min_h_0().child(area.track_scroll(&handle)).children(scrollbar_inset(id, &handle, t::radius_surface()))
}

// `end` keeps the track clear of something floating over the list's bottom.
pub fn list_scrollbar(id: &'static str, state: &gpui::ListState, end: f32) -> Option<gpui::AnyElement> {
    let max = f32::from(state.max_offset_for_scrollbar().y);
    let view = f32::from(state.viewport_bounds().size.height) - end;
    if max <= 0.5 || view <= 0.0 {
        return None;
    }
    let owned = state.clone();
    Some(bar(Bar {
        id,
        top: f32::from(state.viewport_bounds().origin.y),
        view,
        max,
        scrolled: f32::from(state.scroll_px_offset_for_scrollbar().y).abs().clamp(0.0, max),
        live: {
            let s = state.clone();
            std::rc::Rc::new(move || f32::from(s.scroll_px_offset_for_scrollbar().y).abs())
        },
        set: std::rc::Rc::new(move |y| owned.set_offset_from_scrollbar(gpui::point(px(0.0), px(-y)))),
    }))
}

pub fn surface(elevated: bool) -> Div {
    div()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .p_4()
        .text_color(rgb(t::TEXT))
        .bg(rgb(if elevated { t::SURFACE_RAISED } else { t::SURFACE }))
}

// Linux's wgpu renderer skips backdrop blurs, so glass there would draw nothing and leave dialogs see-through.
pub fn glassy() -> bool {
    t::glass_on() && !crate::reduced_motion::solid() && !cfg!(target_os = "linux")
}

// Liquid glass for anything floating over content, when the theme has it and the OS allows transparency.
pub fn glass<E: gpui::Styled>(e: E) -> E {
    if !glassy() {
        e.bg(rgb(t::SURFACE)).border_1().border_color(rgb(t::BORDER))
    } else {
        e.backdrop_glass(t::dialog_glass())
    }
}

// A chat background picture fills the window, and the panes over it turn to glass.
pub fn over_picture() -> bool {
    glassy() && crate::display::background_picture().is_some()
}

pub fn picture_layer() -> Option<gpui::AnyElement> {
    crate::display::background_picture().filter(|_| glassy()).map(|(path, opacity)| {
        gpui::img(path).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover).opacity(opacity).into_any_element()
    })
}

// A pane over the picture: its own colour, see-through, with no lens at the edge.
pub fn pane<E: gpui::Styled>(e: E, fill: u32) -> E {
    if !over_picture() {
        return e.bg(rgb(fill));
    }
    let mut g = t::dialog_glass().tinted(rgb(fill).into(), 0.45);
    g.bezel_width = 0.0;
    g.specular_opacity = 0.0;
    g.shadow_opacity = 0.0;
    e.backdrop_glass(g)
}

// A pane's glass over anything that scrolls behind it; where nothing can blur, it's nearly solid.
pub fn frosted<E: gpui::Styled>(e: E, fill: u32, strength: f32) -> E {
    if !cfg!(any(windows, target_os = "macos")) {
        return e.bg(gpui::Hsla::from(rgb(fill)).opacity(0.94));
    }
    let mut g = gpui::BackdropGlass { blur: 48.0, ..t::dialog_glass() }.tinted(rgb(fill).into(), strength);
    g.thickness = 0.0;
    g.bezel_width = 0.0;
    g.specular_opacity = 0.0;
    g.shadow_opacity = 0.0;
    e.backdrop_glass(g)
}

pub fn bubble_glass(fill: gpui::Rgba, strength: f32) -> gpui::BackdropGlass {
    let mut g = t::dialog_glass().tinted(fill.into(), strength);
    // No rim: the tail is painted beside the bubble, and a rim would draw a line where they meet.
    g.bezel_width = 0.0;
    g.specular_opacity *= 0.5;
    g.shadow_opacity = 0.0;
    g
}

// Glass under a glass theme; otherwise the caller's own fill and border.
pub fn glass_or<E: gpui::Styled>(e: E, fill: u32, border: u32) -> E {
    if glassy() { glass(e) } else { e.bg(rgb(fill)).border_1().border_color(rgb(border)) }
}

pub fn bar_glass_or<E: gpui::Styled>(e: E, fill: u32, border: u32) -> E {
    if glassy() { bar_glass(e) } else { e.bg(rgb(fill)).border_1().border_color(rgb(border)) }
}

// macOS 26 knobs: white glass at rest, clear glass while held.
pub fn knob_glass<E: gpui::Styled>(e: E, fill: u32, held: bool) -> E {
    if !glassy() {
        return e.bg(rgb(fill)).shadow(knob_shadow());
    }
    let mut g = t::dialog_glass().tinted(rgb(fill).into(), if held { 0.15 } else { 0.9 });
    g.bezel_width = g.bezel_width.min(4.0);
    e.backdrop_glass(g)
}

// Toolbar-sized glass: a dialog's wide bezel would turn a 30pt capsule into all rim.
pub fn bar_glass<E: gpui::Styled>(e: E) -> E {
    if !glassy() {
        return glass(e);
    }
    e.backdrop_glass(small_glass())
}

fn small_glass() -> gpui::BackdropGlass {
    let mut g = t::dialog_glass();
    g.bezel_width = g.bezel_width.min(8.0);
    g.specular_opacity *= 0.5;
    g
}

// A full-height sheet: Apple turns these more opaque so the task holds focus.
pub fn sheet<E: gpui::Styled>(e: E) -> E {
    if !glassy() {
        return glass(e);
    }
    e.backdrop_glass(sheet_glass())
}

// What a dialog is made of. In a phone-sized window it's a sheet at the bottom.
pub fn dialog<E: gpui::Styled + ParentElement>(e: E) -> E {
    crate::phone_sheet::shape(glass(e))
}

pub fn sheet_dialog<E: gpui::Styled + ParentElement>(e: E) -> E {
    crate::phone_sheet::shape(sheet(e))
}

// The colour a sheet reads as, for solid strips pinned on top of it.
pub fn sheet_fill() -> gpui::Hsla {
    if !glassy() { rgb(t::SURFACE).into() } else { gpui::Hsla { a: 1.0, ..sheet_glass().tint } }
}

fn sheet_glass() -> gpui::BackdropGlass {
    let mut g = t::dialog_glass();
    g.tint.a = g.tint.a.max(0.85);
    // macOS 26 sheets (Music, System Settings) are the sidebar's colour and nearly opaque.
    if t::cupertino() {
        g = g.tinted(rgb(t::SURFACE_RAISED).into(), 0.97);
    }
    g
}

// `@gryt/ui`'s Popover popup. The caller places it and closes it on a click outside.
pub fn popover(id: &'static str) -> Stateful<Div> {
    glass(div().id(id).max_w(px(320.0)).p_4().flex().flex_col().rounded(px(t::radius_popup())))
        .text_color(rgb(t::TEXT))
        .cursor_default()
}

pub fn popover_title(text: impl Into<gpui::SharedString>) -> Div {
    div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::SEMIBOLD).child(text.into())
}

pub fn popover_description(text: impl Into<gpui::SharedString>) -> Div {
    div().mt_1().text_size(px(t::TEXT_SM)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(text.into())
}

pub fn avatar_ring() -> Vec<gpui::BoxShadow> {
    vec![gpui::BoxShadow {
        color: rgb(t::BORDER).into(),
        offset: gpui::point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(1.0),
        inset: false,
    }]
}

pub fn avatar_frame(side: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .size(px(side))
        .rounded(px(t::radius_full()))
        .bg(rgb(t::SURFACE_RAISED))
        .shadow(avatar_ring())
        .text_color(rgb(t::TEXT))
        .font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM)
}

pub fn avatar(name: &str, picture: Option<std::sync::Arc<gpui::Image>>, side: f32) -> Div {
    avatar_for(name, None, picture, side)
}

pub fn face(name: &str, worn: Option<&str>, picture: Option<std::sync::Arc<gpui::Image>>) -> Option<std::sync::Arc<gpui::Image>> {
    use gryt_core::owl_avatar::Face;
    match gryt_core::owl_avatar::face(picture, name, worn)? {
        Face::Designed { seed, worn } => crate::owls::designed(&seed, &worn),
        Face::Uploaded(image) => Some(image),
        Face::Named(_) => crate::owls::for_name(name),
    }
}

pub fn avatar_for(name: &str, worn: Option<&str>, picture: Option<std::sync::Arc<gpui::Image>>, side: f32) -> Div {
    let frame = avatar_frame(side);
    match face(name, worn, picture) {
        Some(image) => frame.child(gpui::img(image).size(px(side)).rounded(px(t::radius_full()))),
        None => frame.child(t::initial(name)),
    }
}

pub fn owl_fill(name: &str) -> gpui::AnyElement {
    owl_fill_for(name, None)
}

pub fn owl_fill_for(name: &str, worn: Option<&str>) -> gpui::AnyElement {
    match face(name, worn, None) {
        Some(image) => gpui::img(image).size_full().rounded(px(t::radius_full())).into_any_element(),
        None => div().child(t::initial(name)).into_any_element(),
    }
}

pub fn badge(count: usize, mentions: bool) -> Div {
    let mention = if t::cupertino() { (t::DANGER, t::ON_DANGER) } else { (t::ACCENT, t::ON_ACCENT) };
    pill(count, if mentions { mention } else { (t::UNREAD, t::ON_UNREAD) })
}

pub fn server_badge(count: usize, mentions: bool) -> Div {
    let tone = if mentions { (t::ACCENT, t::ON_ACCENT) } else { (t::SURFACE_HOVER, t::TEXT) };
    // Cupertino: a mention is a red count, anything else only a dot, as on Apple's sidebars.
    let face = match (t::cupertino(), mentions) {
        (true, true) => pill(count, (t::DANGER, t::ON_DANGER)),
        (true, false) => div().size(px(10.0)).rounded_full().bg(rgb(t::ACCENT)),
        _ => pill(count, tone),
    };
    face.shadow(vec![gpui::BoxShadow {
        color: rgb(t::BG).into(),
        offset: gpui::point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: px(2.0),
        inset: false,
    }])
}

fn pill(count: usize, (fill, ink): (u32, u32)) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .map(|d| if t::cupertino() {
            d.h(px(16.0)).min_w(px(16.0)).px(px(4.5)).text_size(px(10.0)).line_height(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
        } else {
            d.when(count < 10, |d| d.size(px(14.4)))
                .when(count >= 10, |d| d.min_w(px(20.0)).px(px(6.0)).py(px(2.0)))
                .text_size(px(10.4))
                .line_height(px(10.4))
                .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .rounded(px(t::radius_full()))
        .bg(rgb(fill))
        .font_features(gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])))
        .text_color(rgb(ink))
        .child(if count > 99 { "99+".to_string() } else { count.to_string() })
}

pub struct Tip(gpui::SharedString);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        div()
            .max_w(px(320.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(t::radius_md()))
            .map(|d| crate::ui::bar_glass_or(d, t::SURFACE_RAISED, t::BORDER))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::TEXT))
            .font_family(t::font_body())
            .child(self.0.clone())
    }
}

// Paints the four corners outside a rounded box's curve in the colour behind it, for content that can't round itself.
pub fn corner_caps(radius: f32, behind: gpui::Rgba) -> gpui::Canvas<()> {
    gpui::canvas(|_, _, _| {}, move |b, _, window, _| {
        let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
        let (x1, y1) = (x0 + f32::from(b.size.width), y0 + f32::from(b.size.height));
        let r = radius.min(f32::from(b.size.width).min(f32::from(b.size.height)) / 2.0).max(0.0);
        if r <= 0.0 {
            return;
        }
        let mut path = gpui::PathBuilder::fill();
        for (cx, cy, sx, sy) in [(x0, y0, 1.0, 1.0), (x1, y0, -1.0, 1.0), (x1, y1, -1.0, -1.0), (x0, y1, 1.0, -1.0)] {
            let mut pts = vec![gpui::point(px(cx), px(cy))];
            pts.extend((0..=8).map(|i| {
                let a = std::f32::consts::FRAC_PI_2 * i as f32 / 8.0;
                gpui::point(px(cx + sx * (r - r * a.cos())), px(cy + sy * (r - r * a.sin())))
            }));
            path.add_polygon(&pts, true);
        }
        if let Ok(path) = path.build() {
            window.paint_path(path, behind);
        }
    })
}

pub fn tip(text: impl Into<gpui::SharedString>) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

thread_local! {
    static SCRIMS: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
    static POPUPS: std::cell::RefCell<std::collections::HashMap<&'static str, gpui::Bounds<gpui::Pixels>>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

thread_local! {
    static STACK: std::cell::RefCell<(u64, std::collections::HashMap<&'static str, u64>)> = std::cell::RefCell::new((0, std::collections::HashMap::new()));
}

// Closed overlays first in list order, then open ones oldest to newest.
pub fn stack_order(ids: &[&'static str]) -> Vec<&'static str> {
    STACK.with(|s| {
        let s = s.borrow();
        let mut order = ids.to_vec();
        order.sort_by_key(|id| s.1.get(id).copied().unwrap_or(0));
        order
    })
}

pub fn stack_open() -> bool {
    STACK.with(|s| !s.borrow().1.is_empty())
}

pub fn stack_seen(id: &'static str, open: bool) {
    STACK.with(|s| {
        let mut s = s.borrow_mut();
        if !open {
            s.1.remove(id);
        } else if !s.1.contains_key(id) {
            s.0 += 1;
            let at = s.0;
            s.1.insert(id, at);
            // It was built at its list position this frame; draw again so it lands on top.
            crate::wake();
        }
    })
}

pub fn scrims_begin(phone: bool) {
    crate::phone_sheet::set(phone);
    SCRIMS.with(|s| s.borrow_mut().clear());
    LAYERS.with(|l| l.borrow_mut().clear());
}

pub fn scrims_drawn() -> usize {
    SCRIMS.with(|s| s.borrow().len())
}

pub fn popup_of(id: &'static str) -> Option<gpui::Bounds<gpui::Pixels>> {
    POPUPS.with(|p| p.borrow().get(id).copied())
}

pub fn on_top(id: &'static str) -> bool {
    SCRIMS.with(|s| s.borrow().last() == Some(&id))
}

// Blocks clicks to what's behind, and a press outside the dialog closes it the way Escape does.
pub fn scrim(id: &'static str) -> Stateful<Div> {
    scrim_layer(id).occlude().on_mouse_down(gpui::MouseButton::Left, move |e, window, cx| {
        if POPUPS.with(|p| p.borrow().get(id).is_some_and(|b| b.contains(&e.position))) {
            return;
        }
        if crate::confirm_dialog::escape(window, cx) {
            window.refresh();
        }
    })
}

// `gryt-dialog-backdrop`; a dialog opened over another gets none, as Base UI draws no nested Backdrop.
pub fn scrim_layer(id: &'static str) -> Stateful<Div> {
    let nested = SCRIMS.with(|s| {
        let mut s = s.borrow_mut();
        s.push(id);
        s.len() > 1
    });
    let level = SCRIMS.with(|s| s.borrow().len()) - 1;
    let phone = crate::phone_sheet::on();
    let (low, shade) = if phone { crate::phone_sheet::lowered(id) } else { (0.0, 1.0) };
    // A press in the dialog leaves a field, as one outside it does, and Tab can tell what is inside.
    div()
        .when_some(DIALOG_FOCUS.with(|p| p.borrow().get(level).cloned()), |d, f| d.track_focus(&f))
        .on_children_prepainted(move |b, _, _| {
            if let Some(popup) = b.last() {
                POPUPS.with(|p| p.borrow_mut().insert(id, *popup));
            }
            mark_popup(&b);
        })
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .map(|d| if phone { d.top(px(low)).bottom(px(-low)).flex_col().justify_end().child(crate::phone_sheet::pull(id)) } else { d.items_center().justify_center() })
        .when(!nested, |d| d.child(Unsettle(div().absolute().inset_0().top(px(-low)).bottom(px(low)).bg(gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: t::backdrop_opacity() * shade }).backdrop_blur(px(t::backdrop_blur() * shade)).into_any_element())))
}

thread_local!(static DIALOG_FOCUS: std::cell::RefCell<Vec<gpui::FocusHandle>> = const { std::cell::RefCell::new(Vec::new()) });

pub fn dialog_focus_pool(cx: &mut gpui::App) {
    DIALOG_FOCUS.with(|p| {
        let mut p = p.borrow_mut();
        while p.len() < 8 {
            p.push(cx.focus_handle());
        }
    });
}

pub fn top_dialog_focus() -> Option<gpui::FocusHandle> {
    let level = SCRIMS.with(|s| s.borrow().len()).checked_sub(1)?;
    DIALOG_FOCUS.with(|p| p.borrow().get(level).cloned())
}

thread_local! {
    static FIELDS: std::cell::RefCell<Vec<gpui::FocusHandle>> = const { std::cell::RefCell::new(Vec::new()) };
    static OPENED: std::cell::RefCell<Vec<gpui::FocusHandle>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn field_drawn(handle: &gpui::FocusHandle) {
    FIELDS.with(|f| f.borrow_mut().push(handle.clone()));
}

pub fn dialog_opened() {
    if let Some(dialog) = top_dialog_focus() {
        OPENED.with(|o| o.borrow_mut().push(dialog));
        crate::wake();
    }
}

// Runs before this frame's fields draw, so it reads the frame the dialog first appeared in.
pub fn focus_opened(window: &mut gpui::Window, cx: &mut gpui::App) {
    let fields = FIELDS.with(|f| std::mem::take(&mut *f.borrow_mut()));
    for dialog in OPENED.with(|o| std::mem::take(&mut *o.borrow_mut())) {
        if dialog.contains_focused(window, cx) && !dialog.is_focused(window) {
            continue;
        }
        if let Some(field) = fields.iter().find(|f| dialog.contains(f, window)).cloned() {
            window.defer(cx, move |window, cx| window.focus(&field, cx));
        }
    }
}

const NESTED_MS: f32 = 160.0;

// `.gryt-dialog[data-nested-dialog-open]` on the dialog underneath; outside the upper one's spring.
pub fn over_nested(key: &'static str, below: usize, closing: Option<std::time::Duration>, overlay: gpui::AnyElement) -> gpui::AnyElement {
    if below == 0 || scrims_drawn() <= below {
        return overlay;
    }
    let now = crate::now_ms();
    let ease = |p: f32| t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p);
    let k = match closing {
        None => crate::call_motion::tween(crate::call_motion::mounted(key, now), NESTED_MS, now, ease),
        Some(gone) => 1.0 - ease((gone.as_secs_f32() * 1000.0 / NESTED_MS).min(1.0)),
    };
    // The whole window, not just the dialog below: a blur clipped to its box leaves its edges sharp.
    div()
        .absolute()
        .inset_0()
        .child(div().absolute().inset_0().bg(gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: t::backdrop_opacity() * k }).backdrop_blur(px(t::backdrop_blur() * k)))
        .child(overlay)
        .into_any_element()
}

#[cfg(test)]
mod overscroll_tests {
    use super::*;

    #[test]
    fn pushing_past_an_end_squashes_at_most_half_the_thumb_and_springs_back() {
        assert_eq!(squashed(100.0, 0.0), 0.0);
        assert!(squashed(100.0, 60.0) > 15.0 && squashed(100.0, 60.0) < 30.0);
        assert!(squashed(100.0, -400.0) < 50.0);
        assert!(pull_at(100.0, 0, 500) < 3.0);
    }

    #[test]
    fn turning_round_starts_the_pull_over() {
        pull("t", 80.0);
        pull("t", -10.0);
        assert!(PULL.with_borrow(|m| m["t"].0) < 0.0);
    }
}

#[cfg(test)]
mod release_tests {
    use super::released_press;
    use gpui::{point, px, ClickEvent, KeyboardClickEvent, MouseButton, MouseClickEvent, MouseDownEvent, MouseUpEvent, TouchClickEvent};

    #[test]
    fn a_mouse_click_hands_over_the_press_it_started_with() {
        let down = MouseDownEvent { button: MouseButton::Left, position: point(px(10.0), px(20.0)), click_count: 2, ..Default::default() };
        let up = MouseUpEvent { button: MouseButton::Left, position: point(px(12.0), px(21.0)), click_count: 2, ..Default::default() };
        let got = released_press(&ClickEvent::Mouse(MouseClickEvent { down, up })).expect("a mouse click acts");
        assert_eq!(got.position, point(px(10.0), px(20.0)));
        assert_eq!(got.click_count, 2);
    }

    #[test]
    fn enter_and_space_are_left_to_the_key_handlers() {
        assert!(released_press(&ClickEvent::Keyboard(KeyboardClickEvent::default())).is_none());
    }

    #[test]
    fn a_press_on_a_menu_trigger_picks_only_where_it_was_dragged_to() {
        super::menu_pressed(point(px(100.0), px(100.0)));
        assert!(!super::released_on_item(point(px(101.0), px(102.0))), "let go where it was pressed");
        super::menu_pressed(point(px(100.0), px(100.0)));
        assert!(super::released_on_item(point(px(100.0), px(140.0))));
        assert!(!super::released_on_item(point(px(100.0), px(140.0))), "one press picks once");
    }

    #[test]
    fn a_press_on_one_item_picks_the_item_it_is_let_go_on() {
        super::MENU_PRESS.set(Some((point(px(100.0), px(100.0)), true)));
        assert!(super::released_on_item(point(px(100.0), px(101.0))));
        super::MENU_PRESS.set(Some((point(px(100.0), px(100.0)), true)));
        assert!(super::released_on_item(point(px(100.0), px(136.0))));
        assert!(!super::released_on_item(point(px(100.0), px(136.0))));
    }

    #[test]
    fn a_tap_acts_and_a_long_press_does_not() {
        let tap = TouchClickEvent { position: point(px(5.0), px(6.0)), tap_count: 1, long_press: false };
        assert_eq!(released_press(&ClickEvent::Touch(tap.clone())).map(|d| d.position), Some(point(px(5.0), px(6.0))));
        assert!(released_press(&ClickEvent::Touch(TouchClickEvent { long_press: true, ..tap })).is_none());
    }
}
