//! Gryt's `transition: background 0.15s` on rows and buttons. GPUI's `hover()` styles switch at
//! once, so this wraps a `Stateful<Div>` and springs its fill and text colour on `QUICK`.

use gpui::{
    prelude::*, AnyElement, App, Bounds, Div, ElementId, GlobalElementId, Hitbox, Hsla, InspectorElementId, Interactivity, LayoutId, Pixels,
    Rgba, Stateful, StyleRefinement, Window,
};
use gryt_core::spring::{Spring, QUICK};

pub struct Fade {
    child: Stateful<Div>,
    fill: (Hsla, Hsla),
    text: Option<(Hsla, Hsla)>,
}

/// `child` at `rest`, fading to `hover` under the pointer. `child` mustn't have a `hover()` of its own.
pub fn fill(child: Stateful<Div>, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Fade {
    // An empty hover style is what makes GPUI redraw when the pointer comes and goes.
    Fade { child: child.hover(|s| s), fill: (rest.into(), hover.into()), text: None }
}

impl Fade {
    pub fn text(mut self, rest: impl Into<Hsla>, hover: impl Into<Hsla>) -> Self {
        self.text = Some((rest.into(), hover.into()));
        self
    }
}

fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b): (Rgba, Rgba) = (a.into(), b.into());
    let l = |x: f32, y: f32| x + (y - x) * t;
    Rgba { r: l(a.r, b.r), g: l(a.g, b.g), b: l(a.b, b.b), a: l(a.a, b.a) }.into()
}

struct State {
    spring: Spring,
    at: i64,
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

    fn request_layout(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        self.child.request_layout(id, inspector, window, cx)
    }

    fn prepaint(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Option<Hitbox> {
        self.child.prepaint(id, inspector, bounds, layout, window, cx)
    }

    fn paint(&mut self, id: Option<&GlobalElementId>, inspector: Option<&InspectorElementId>, bounds: Bounds<Pixels>, layout: &mut Self::RequestLayoutState, hitbox: &mut Option<Hitbox>, window: &mut Window, cx: &mut App) {
        let on = hitbox.as_ref().is_some_and(|h| h.is_hovered(window));
        let now = crate::now_ms();
        let t = match id {
            Some(id) => window.with_element_state::<State, _>(id, |state, window| {
                let mut s = state.unwrap_or(State { spring: Spring::new(if on { 1.0 } else { 0.0 }, QUICK), at: now });
                s.spring.set_target(if on { 1.0 } else { 0.0 });
                s.spring.step((now - s.at).max(0) as f64 / 1000.0);
                s.at = now;
                if !s.spring.is_settled() {
                    window.request_animation_frame();
                }
                (s.spring.value as f32, s)
            }),
            None => if on { 1.0 } else { 0.0 },
        };
        self.child.style().background = Some(mix(self.fill.0, self.fill.1, t).into());
        if let Some((rest, hover)) = self.text {
            self.child.text_style().color = Some(mix(rest, hover, t));
        }
        self.child.paint(id, inspector, bounds, layout, hitbox, window, cx);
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
    fn mixes_through_rgb_including_alpha() {
        let (a, b): (Hsla, Hsla) = (gpui::rgba(0x00000000).into(), gpui::rgba(0xffffff14).into());
        let m: Rgba = mix(a, b, 0.5).into();
        assert!((m.a - 0x14 as f32 / 255.0 / 2.0).abs() < 1e-3 && (m.r - 0.5).abs() < 1e-3);
    }
}
