use gpui::{
    prelude::*, AnyElement, App, Bounds, Div, ElementId, GlobalElementId, Hitbox, Hsla, InspectorElementId, Interactivity, LayoutId, Pixels,
    Rgba, Stateful, StyleRefinement, Window,
};
use gryt_core::spring::{Spring, QUICK};

pub struct Fade {
    child: Stateful<Div>,
    fill: Option<(Option<Hsla>, Hsla)>,
    text: Option<(Option<Hsla>, Hsla)>,
    border: Option<(Hsla, Hsla)>,
    underline: Option<(Hsla, Hsla)>,
    opacity: Option<(f32, f32)>,
    lit: bool,
    press: Option<crate::press_scale::Scales>,
}

pub fn fill(child: Stateful<Div>, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Fade {
    Fade { child: child.hover(|s| s), fill: Some((Some(rest.into()), hover.into())), text: None, border: None, underline: None, opacity: None, lit: false, press: None }
}

// The resting colours are read off the child at paint, so a caller's later bg or text_color still counts.
pub fn over(child: Stateful<Div>, hover: impl Into<Hsla>, hover_text: Option<Hsla>) -> Fade {
    Fade { child: child.hover(|s| s), fill: Some((None, hover.into())), text: hover_text.map(|h| (None, h)), border: None, underline: None, opacity: None, lit: false, press: None }
}

impl Fade {
    pub fn text(mut self, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Self {
        self.text = Some((Some(rest.into()), hover.into()));
        self
    }

    pub fn press(mut self, scales: crate::press_scale::Scales) -> Self {
        self.press = Some(scales);
        self
    }

    pub fn lit(mut self, on: bool) -> Self {
        self.lit = on;
        self
    }

    pub fn fills(mut self, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Self {
        self.fill = Some((Some(rest.into()), hover.into()));
        self
    }

    pub fn still(mut self, fill: impl Into<Hsla>, text: impl Into<Hsla>) -> Self {
        let (fill, text) = (fill.into(), text.into());
        self.fill = Some((Some(fill), fill));
        self.text = Some((Some(text), text));
        self.press = None;
        self
    }

    pub fn border(mut self, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Self {
        self.border = Some((rest.into(), hover.into()));
        self
    }
}

// Premultiplied, as CSS interpolates: from transparent the hover colour only gains alpha, it doesn't pass through black.
fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let alpha = a.a + (b.a - a.a) * t;
    if alpha <= 0.0 {
        return gpui::transparent_black();
    }
    let l = |x: f32, y: f32| (x * a.a + (y * b.a - x * a.a) * t) / alpha;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: alpha }.into()
}

static MOVING: std::sync::Mutex<Vec<(String, i64, f32)>> = std::sync::Mutex::new(Vec::new());

pub fn samples(prefix: &str) -> serde_json::Value {
    let now = crate::now_ms();
    let held = MOVING.lock().expect("fades");
    held.iter().filter(|(id, at, _)| id.starts_with(prefix) && now - at < 2000).map(|(id, at, t)| serde_json::json!([id, at, t])).collect()
}

fn note(id: String, at: i64, t: f32) {
    let mut held = MOVING.lock().expect("fades");
    if held.len() >= 400 {
        held.drain(..200);
    }
    held.push((id, at, t));
}

struct State {
    spring: Spring,
    at: i64,
}

struct Shown(f32);

struct Pressed {
    down: std::rc::Rc<std::cell::Cell<bool>>,
    from: f32,
    to: f32,
    since: i64,
}

impl Pressed {
    fn at(&self, now: i64) -> f32 {
        let p = (now - self.since) as f32 / crate::theme::DUR_SPRING_MS as f32;
        self.from + (self.to - self.from) * crate::theme::ease_spring(p)
    }
}

// Gryt's `hover:scale` and `active:scale`, on `--gryt-dur-spring` with `ease-spring`.
fn pressed_scale(id: &GlobalElementId, s: crate::press_scale::Scales, hitbox: &Hitbox, now: i64, window: &mut Window) -> f32 {
    let (k, down) = window.with_element_state::<Pressed, _>(id, |state, window| {
        let mut p = state.unwrap_or(Pressed { down: Default::default(), from: s.rest, to: s.rest, since: 0 });
        let target = if p.down.get() { s.press } else if hitbox.is_hovered(window) { s.hover } else { s.rest };
        if gryt_core::spring::reduced() {
            p = Pressed { from: target, to: target, since: 0, ..p };
        } else if target != p.to {
            p = Pressed { from: p.at(now), to: target, since: now, ..p };
        }
        if now - p.since < crate::theme::DUR_SPRING_MS as i64 {
            window.request_animation_frame();
        }
        ((p.at(now), p.down.clone()), p)
    });
    let hit = hitbox.clone();
    let pressing = down.clone();
    window.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, window, _| {
        if phase.bubble() && e.button == gpui::MouseButton::Left && hit.is_hovered(window) {
            pressing.set(true);
            window.refresh();
        }
    });
    window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, window, _| {
        if phase.capture() && e.button == gpui::MouseButton::Left && down.replace(false) {
            window.refresh();
        }
    });
    k
}

impl IntoElement for Fade {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Fade {
    type RequestLayoutState = <Stateful<Div> as Element>::RequestLayoutState;
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.child)
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        self.child.source_location()
    }

    fn a11y_role(&self) -> Option<gpui::accesskit::Role> {
        self.child.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.child.write_a11y_info(node);
    }

    fn a11y_synthetic_children(&mut self, prepaint: &mut Option<Hitbox>, builder: &mut gpui::A11ySubtreeBuilder) {
        Element::a11y_synthetic_children(&mut self.child, prepaint, builder);
    }

    // Text is shaped at layout with its colours baked in, so text and underline take last frame's value here.
    fn request_layout(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        if let Some(id) = id.filter(|_| self.text.is_some() || self.underline.is_some()) {
            let t = window.with_element_state::<Shown, _>(id, |s, _| {
                let s = s.unwrap_or(Shown(0.0));
                (s.0, s)
            });
            if let Some((rest, hover)) = self.text {
                let rest = rest.or(self.child.text_style().color).unwrap_or(hover);
                self.child.text_style().color = Some(mix(rest, hover, t));
            }
            if let Some((rest, hover)) = self.underline {
                self.child.text_style().underline.get_or_insert_with(Default::default).color = Some(mix(rest, hover, t));
            }
        }
        self.child.request_layout(id, inspector, window, cx)
    }

    fn prepaint(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Option<Hitbox> {
        self.child.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState, hitbox: &mut Option<Hitbox>, window: &mut Window, cx: &mut App) {
        let on = self.lit || hitbox.as_ref().is_some_and(|h| h.is_hovered(window));
        let now = crate::now_ms();
        let t = match id {
            Some(id) => window.with_element_state::<State, _>(id, |state, window| {
                let mut s = state.unwrap_or(State { spring: Spring::new(if on { 1.0 } else { 0.0 }, QUICK), at: now });
                // A settled fade paints only when something else does, so its clock is stale and would skip the start.
                if s.spring.is_settled() {
                    s.at = now;
                }
                s.spring.preset = crate::theme::timed(QUICK);
                s.spring.set_target(if on { 1.0 } else { 0.0 });
                s.spring.step((now - s.at).max(0) as f64 / 1000.0);
                s.at = now;
                let moving = !s.spring.is_settled();
                if moving {
                    window.request_animation_frame();
                }
                ((s.spring.value as f32, moving), s)
            }),
            None => (if on { 1.0 } else { 0.0 }, false),
        };
        let (t, moving) = t;
        if moving {
            if let Some(name) = Element::id(&self.child) {
                note(name.to_string(), now, t);
            }
        }
        if let Some((rest, hover)) = self.fill {
            let base = self.child.style().background.as_ref().and_then(|f| f.color()).and_then(|b| b.as_solid());
            let rest = rest.or(base).unwrap_or(gpui::transparent_black());
            self.child.style().background = Some(mix(rest, hover, t).into());
        }
        if let Some(id) = id.filter(|_| self.text.is_some() || self.underline.is_some()) {
            window.with_element_state::<Shown, _>(id, |_, _| ((), Shown(t)));
        }
        if let Some((rest, hover)) = self.border {
            self.child.style().border_color = Some(mix(rest, hover, t));
        }
        if let Some((rest, hover)) = self.opacity {
            self.child.style().opacity = Some(rest + (hover - rest) * t);
        }
        let k = match (id, self.press, hitbox.as_ref()) {
            (Some(id), Some(s), Some(hit)) => pressed_scale(id, s, hit, now, window),
            _ => 1.0,
        };
        if (k - 1.0).abs() < 1e-4 {
            self.child.paint(id, inspector, bounds, layout, hitbox, window, cx);
        } else {
            window.with_element_scale(k, bounds.center(), |window| self.child.paint(id, inspector, bounds, layout, hitbox, window, cx));
        }
    }
}

impl Styled for Fade {
    fn style(&mut self) -> &mut StyleRefinement {
        self.child.style()
    }
}

impl InteractiveElement for Fade {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.child.interactivity()
    }
}

impl StatefulInteractiveElement for Fade {}

impl ParentElement for Fade {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.child.extend(elements);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_from_transparent_without_darkening() {
        let (a, b): (Hsla, Hsla) = (gpui::rgba(0x00000000).into(), gpui::rgba(0xffffff14).into());
        let m: Rgba = mix(a, b, 0.5).into();
        assert!((m.a - 0x14 as f32 / 255.0 / 2.0).abs() < 1e-3 && (m.r - 1.0).abs() < 1e-3);
    }

    #[test]
    fn mixes_opaque_colours_straight() {
        let (a, b): (Hsla, Hsla) = (gpui::rgb(0x000000).into(), gpui::rgb(0xffffff).into());
        let m: Rgba = mix(a, b, 0.25).into();
        assert!((m.a - 1.0).abs() < 1e-3 && (m.g - 0.25).abs() < 1e-3);
    }
}
