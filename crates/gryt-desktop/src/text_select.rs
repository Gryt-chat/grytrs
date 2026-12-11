use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use gpui::{px, AnyElement, Bounds, DispatchPhase, FocusHandle, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

type Pos = (u64, usize);

struct Sel {
    message: String,
    anchor: Pos,
    head: Pos,
    down: bool,
}

thread_local! {
    static SEL: RefCell<Option<Sel>> = const { RefCell::new(None) };
    static LINES: RefCell<HashMap<(String, u64), gpui::TextLayout>> = RefCell::new(HashMap::new());
    static FOCUS: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
}

pub fn focus_handle(cx: &mut gpui::App) -> FocusHandle {
    FOCUS.with(|f| f.borrow_mut().get_or_insert_with(|| cx.focus_handle()).clone())
}

fn span(s: &Sel) -> (Pos, Pos) {
    if s.anchor <= s.head { (s.anchor, s.head) } else { (s.head, s.anchor) }
}

fn range_of(message: &str, line: u64, len: usize) -> Option<Range<usize>> {
    SEL.with(|s| {
        let s = s.borrow();
        let s = s.as_ref().filter(|s| s.message == message)?;
        let (a, b) = span(s);
        if line < a.0 || line > b.0 {
            return None;
        }
        let start = if line == a.0 { a.1 } else { 0 };
        let end = if line == b.0 { b.1.min(len) } else { len };
        (start < end).then_some(start..end)
    })
}

pub fn copied_in(message: &str) -> Option<String> {
    let (a, b) = SEL.with(|s| s.borrow().as_ref().filter(|s| s.message == message).map(span))?;
    let mut lines: Vec<(u64, gpui::TextLayout)> = LINES.with(|l| l.borrow().iter().filter(|((m, id), _)| m == message && *id >= a.0 && *id <= b.0).map(|((_, id), t)| (*id, t.clone())).collect());
    lines.sort_by_key(|(id, _)| *id);
    let parts: Vec<String> = lines
        .iter()
        .filter_map(|(id, layout)| {
            let text = layout.text();
            let range = range_of(message, *id, text.len())?;
            text.get(range).map(str::to_string)
        })
        .collect();
    let joined = parts.join("\n");
    (!joined.is_empty()).then_some(joined)
}

pub fn copied() -> Option<String> {
    let message = SEL.with(|s| s.borrow().as_ref().map(|s| s.message.clone()))?;
    copied_in(&message)
}

fn nearest(message: &str, position: gpui::Point<gpui::Pixels>) -> Option<Pos> {
    let y = f32::from(position.y);
    LINES.with(|l| {
        l.borrow()
            .iter()
            .filter(|((m, _), _)| m == message)
            .map(|((_, id), layout)| {
                let b = layout.bounds();
                let off = if y < f32::from(b.top()) { f32::from(b.top()) - y } else if y > f32::from(b.bottom()) { y - f32::from(b.bottom()) } else { 0.0 };
                (off, *id, layout.index_for_position(position).unwrap_or_else(|i| i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id, at)| (id, at))
    })
}

fn word(text: &str, i: usize) -> (usize, usize) {
    let w = |c: char| c.is_alphanumeric() || c == '_';
    let i = i.min(text.len());
    let start = text[..i].char_indices().rev().take_while(|(_, c)| w(*c)).last().map_or(i, |(k, _)| k);
    let end = text[i..].char_indices().find(|(_, c)| !w(*c)).map_or(text.len(), |(k, _)| i + k);
    (start, end)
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
        LINES.with(|l| {
            let mut l = l.borrow_mut();
            if l.len() > 4000 {
                l.clear();
            }
            l.insert((self.message.clone(), self.line), self.layout.clone());
        });
        let text = self.layout.text();
        if let Some(range) = range_of(&self.message, self.line, text.len()) {
            let layout = &self.layout;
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
        window.on_mouse_event({
            let (message, layout) = (message.clone(), layout.clone());
            move |e: &MouseDownEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                    return;
                }
                if layout.bounds().contains(&e.position) {
                    let text = layout.text();
                    let i = layout.index_for_position(e.position).unwrap_or_else(|i| i);
                    let (a, b) = match e.click_count {
                        1 => (i, i),
                        2 => word(&text, i),
                        _ => (0, text.len()),
                    };
                    LINES.with(|l| l.borrow_mut().retain(|(m, _), _| *m == message));
                    SEL.with(|s| *s.borrow_mut() = Some(Sel { message: message.clone(), anchor: (line, a), head: (line, b), down: e.click_count == 1 }));
                    window.focus(&focus_handle(cx), cx);
                    window.refresh();
                } else if SEL.with(|s| s.borrow().as_ref().is_some_and(|s| s.message == message && s.anchor.0 == line)) {
                    SEL.with(|s| *s.borrow_mut() = None);
                    window.refresh();
                }
            }
        });
        window.on_mouse_event({
            let message = message.clone();
            move |e: &MouseMoveEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble || !e.dragging() {
                    return;
                }
                let down = SEL.with(|s| s.borrow().as_ref().is_some_and(|s| s.down && s.message == message));
                let Some(head) = down.then(|| nearest(&message, e.position)).flatten() else { return };
                let moved = SEL.with(|s| match s.borrow_mut().as_mut() {
                    Some(s) if s.head != head => {
                        s.head = head;
                        true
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
