use std::cell::RefCell;
use std::ops::Range;

use gpui::{px, AnyElement, Bounds, DispatchPhase, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

struct Sel {
    message: String,
    line: u64,
    text: String,
    anchor: usize,
    head: usize,
    down: bool,
}

thread_local! {
    static SEL: RefCell<Option<Sel>> = const { RefCell::new(None) };
}

fn range_of(message: &str, line: u64) -> Option<Range<usize>> {
    SEL.with(|s| {
        let s = s.borrow();
        let s = s.as_ref().filter(|s| s.message == message && s.line == line)?;
        let (a, b) = (s.anchor.min(s.head), s.anchor.max(s.head));
        (a < b).then_some(a..b)
    })
}

pub fn copied() -> Option<String> {
    SEL.with(|s| {
        let s = s.borrow();
        let s = s.as_ref()?;
        let (a, b) = (s.anchor.min(s.head), s.anchor.max(s.head));
        s.text.get(a..b).filter(|t| !t.is_empty()).map(str::to_string)
    })
}

fn owns(message: &str, line: u64) -> bool {
    SEL.with(|s| s.borrow().as_ref().is_some_and(|s| s.message == message && s.line == line))
}

pub struct Selectable {
    child: AnyElement,
    layout: gpui::TextLayout,
    message: String,
    line: u64,
}

pub fn selectable(child: AnyElement, layout: gpui::TextLayout, message: &str, line: u64) -> AnyElement {
    Selectable { child, layout, message: message.to_string(), line }.into_any_element()
}

impl IntoElement for Selectable {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Selectable {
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

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: Bounds<gpui::Pixels>, _: &mut (), _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        if let Some(range) = range_of(&self.message, self.line) {
            let layout = &self.layout;
            let text = layout.text();
            let left = f32::from(layout.bounds().left());
            let height = layout.line_height();
            let stops: Vec<(usize, f32, f32)> = (range.start..=range.end.min(text.len()))
                .filter(|&i| text.is_char_boundary(i))
                .filter_map(|i| layout.position_for_index(i).map(|p| (i, f32::from(p.x), f32::from(p.y))))
                .collect();
            for (x0, x1, y) in crate::chat::pill_rows(&stops, left) {
                let bounds = Bounds::new(gpui::point(px(x0), px(y)), gpui::size(px(x1 - x0), height));
                window.paint_quad(gpui::fill(bounds, gpui::rgb(0x05379b)));
            }
        }
        self.child.paint(window, cx);

        let (message, line) = (self.message.clone(), self.line);
        let layout = self.layout.clone();
        let at = move |layout: &gpui::TextLayout, position| layout.index_for_position(position).unwrap_or_else(|i| i);
        window.on_mouse_event({
            let (message, layout) = (message.clone(), layout.clone());
            move |e: &MouseDownEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                    return;
                }
                if layout.bounds().contains(&e.position) {
                    let i = at(&layout, e.position);
                    SEL.with(|s| *s.borrow_mut() = Some(Sel { message: message.clone(), line, text: layout.text(), anchor: i, head: i, down: true }));
                    window.refresh();
                } else if owns(&message, line) {
                    SEL.with(|s| *s.borrow_mut() = None);
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let (message, layout) = (message.clone(), layout.clone());
            move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || !e.dragging() {
                    return;
                }
                let moved = SEL.with(|s| match s.borrow_mut().as_mut() {
                    Some(s) if s.down && s.message == message && s.line == line => {
                        let i = at(&layout, e.position);
                        let changed = s.head != i;
                        s.head = i;
                        changed
                    }
                    _ => false,
                });
                if moved {
                    window.refresh();
                }
            }
        });
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, _| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                SEL.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        s.down = false;
                    }
                });
            }
        });
    }
}
