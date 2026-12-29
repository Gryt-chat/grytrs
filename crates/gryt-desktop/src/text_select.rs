use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;

use gpui::{px, AnyElement, Bounds, DispatchPhase, FocusHandle, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Panel {
    Main,
    Thread,
}

#[derive(Clone)]
struct Pos {
    message: String,
    id: u64,
    at: usize,
}

struct Sel {
    panel: Panel,
    anchor: Pos,
    head: Pos,
    down: bool,
    mouse: Option<gpui::Point<gpui::Pixels>>,
}

struct Entry {
    layout: gpui::TextLayout,
    frame: u64,
}

type Order = (usize, Option<String>, Option<String>);

thread_local! {
    static SEL: RefCell<Option<Sel>> = const { RefCell::new(None) };
    static LINES: RefCell<HashMap<(Panel, String, u64), Entry>> = RefCell::new(HashMap::new());
    static ORDER: RefCell<HashMap<Panel, (Order, HashMap<String, usize>)>> = RefCell::new(HashMap::new());
    static FOCUS: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static PANEL: Cell<Panel> = const { Cell::new(Panel::Main) };
}

pub struct PanelGuard(Panel);

pub fn in_panel(panel: Panel) -> PanelGuard {
    PanelGuard(PANEL.with(|p| p.replace(panel)))
}

impl Drop for PanelGuard {
    fn drop(&mut self) {
        PANEL.with(|p| p.set(self.0));
    }
}

pub fn current_panel() -> Panel {
    PANEL.with(Cell::get)
}

pub fn root_focus() -> Option<FocusHandle> {
    FOCUS.with(|f| f.borrow().clone())
}

pub fn focus_handle(cx: &mut gpui::App) -> FocusHandle {
    FOCUS.with(|f| f.borrow_mut().get_or_insert_with(|| cx.focus_handle()).clone())
}

pub fn sync_order(panel: Panel, messages: &[gryt_core::protocol::Message]) {
    let sig: Order = (messages.len(), messages.first().map(|m| m.message_id.clone()), messages.last().map(|m| m.message_id.clone()));
    ORDER.with(|o| {
        let mut o = o.borrow_mut();
        if o.get(&panel).is_some_and(|(held, _)| *held == sig) {
            return;
        }
        let ranks = messages.iter().enumerate().map(|(i, m)| (m.message_id.clone(), i)).collect();
        o.insert(panel, (sig, ranks));
    });
}

pub fn new_frame() {
    FRAME.with(|f| f.set(f.get() + 1));
}

const TABLE: u64 = 1 << 40;

fn place(id: u64) -> (u64, u64) {
    if id >= TABLE { (((id - TABLE) >> 16) + 1, id & 0xffff) } else { (id + 1, 0) }
}

fn rank(panel: Panel, p: &Pos) -> (usize, u64, usize) {
    let order = ORDER.with(|o| o.borrow().get(&panel).and_then(|(_, r)| r.get(&p.message).copied())).unwrap_or(usize::MAX);
    let (base, sub) = place(p.id);
    (order, base << 24 | sub, p.at)
}

fn bounds_of(s: &Sel) -> ((usize, u64, usize), (usize, u64, usize)) {
    let (a, b) = (rank(s.panel, &s.anchor), rank(s.panel, &s.head));
    if a <= b { (a, b) } else { (b, a) }
}

fn range_of(panel: Panel, message: &str, id: u64, len: usize) -> Option<Range<usize>> {
    let (lo, hi) = SEL.with(|s| s.borrow().as_ref().filter(|s| s.panel == panel).map(bounds_of))?;
    let here = rank(panel, &Pos { message: message.to_string(), id, at: 0 });
    let key = (here.0, here.1);
    if key < (lo.0, lo.1) || key > (hi.0, hi.1) {
        return None;
    }
    let start = if key == (lo.0, lo.1) { lo.2 } else { 0 };
    let end = if key == (hi.0, hi.1) { hi.2.min(len) } else { len };
    (start < end).then_some(start..end)
}

fn selected_lines() -> Vec<(String, u64, gpui::TextLayout)> {
    let Some((panel, lo, hi)) = SEL.with(|s| s.borrow().as_ref().map(|s| (s.panel, bounds_of(s).0, bounds_of(s).1))) else { return Vec::new() };
    let mut found: Vec<((usize, u64), String, u64, gpui::TextLayout)> = LINES.with(|l| {
        l.borrow()
            .iter()
            .filter(|((p, _, _), _)| *p == panel)
            .map(|((_, m, id), e)| {
                let r = rank(panel, &Pos { message: m.clone(), id: *id, at: 0 });
                ((r.0, r.1), m.clone(), *id, e.layout.clone())
            })
            .filter(|(k, _, _, _)| *k >= (lo.0, lo.1) && *k <= (hi.0, hi.1))
            .collect()
    });
    found.sort_by_key(|(k, _, _, _)| *k);
    found.into_iter().map(|(_, m, id, l)| (m, id, l)).collect()
}

fn join(parts: &[(u64, String)]) -> String {
    let mut joined = String::new();
    for (n, (id, text)) in parts.iter().enumerate() {
        if let Some((before, _)) = n.checked_sub(1).map(|p| &parts[p]) {
            let same_row = *id >= TABLE && *before >= TABLE && (id - TABLE) >> 16 == (before - TABLE) >> 16 && (id >> 8) & 0xff == (before >> 8) & 0xff;
            joined.push(if same_row { '\t' } else { '\n' });
        }
        joined.push_str(text);
    }
    joined
}

pub fn copied() -> Option<String> {
    let panel = SEL.with(|s| s.borrow().as_ref().map(|s| s.panel))?;
    let parts: Vec<(u64, String)> = selected_lines()
        .iter()
        .filter_map(|(m, id, layout)| {
            let text = layout.text();
            let range = range_of(panel, m, *id, text.len())?;
            let slice = text.get(range)?;
            Some((*id, if slice.trim() == "\u{a0}" { String::new() } else { slice.to_string() }))
        })
        .collect();
    let joined = join(&parts);
    (!joined.trim().is_empty()).then_some(joined)
}

pub fn copied_in(message: &str) -> Option<String> {
    selected_lines().iter().any(|(m, _, _)| m == message).then(copied).flatten()
}

fn nearest(panel: Panel, position: gpui::Point<gpui::Pixels>) -> Option<Pos> {
    let y = f32::from(position.y);
    let frame = FRAME.with(Cell::get);
    LINES.with(|l| {
        l.borrow()
            .iter()
            .filter(|((p, _, _), e)| *p == panel && e.frame == frame)
            .map(|((_, m, id), e)| {
                let b = e.layout.bounds();
                let off = if y < f32::from(b.top()) { f32::from(b.top()) - y } else if y > f32::from(b.bottom()) { y - f32::from(b.bottom()) } else { 0.0 };
                (off, m.clone(), *id, e.layout.index_for_position(position).unwrap_or_else(|i| i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)))
            .map(|(_, message, id, at)| Pos { message, id, at })
    })
}

pub fn retarget() {
    let Some((panel, mouse)) = SEL.with(|s| s.borrow().as_ref().filter(|s| s.down).and_then(|s| s.mouse.map(|m| (s.panel, m)))) else { return };
    if let Some(head) = nearest(panel, mouse) {
        SEL.with(|s| {
            if let Some(s) = s.borrow_mut().as_mut() {
                s.head = head;
            }
        });
    }
}

pub fn edge_scroll(panel: Panel, viewport: Bounds<gpui::Pixels>) -> Option<f32> {
    let (top, bottom) = (f32::from(viewport.top()), f32::from(viewport.bottom()));
    let mouse = SEL.with(|s| s.borrow().as_ref().filter(|s| s.down && s.panel == panel).and_then(|s| s.mouse))?;
    let (x, y) = (f32::from(mouse.x), f32::from(mouse.y));
    if x < f32::from(viewport.left()) || x > f32::from(viewport.right()) {
        return None;
    }
    const BAND: f32 = 40.0;
    if y < top + BAND {
        Some(-((top + BAND - y).min(BAND * 2.0) / BAND) * 14.0)
    } else if y > bottom - BAND {
        Some(((y - (bottom - BAND)).min(BAND * 2.0) / BAND) * 14.0)
    } else {
        None
    }
}

fn word(text: &str, i: usize) -> (usize, usize) {
    let w = |c: char| c.is_alphanumeric() || c == '_';
    let i = i.min(text.len());
    let start = text[..i].char_indices().rev().take_while(|(_, c)| w(*c)).last().map_or(i, |(k, _)| k);
    let end = text[i..].char_indices().find(|(_, c)| !w(*c)).map_or(text.len(), |(k, _)| i + k);
    (start, end)
}

pub fn selecting_in(message: &str) -> bool {
    copied_in(message).is_some()
}

const CARD: u64 = 1 << 39;
const CARD_STRIDE: u64 = 1024;
pub const CARD_TITLE: u64 = 0;
pub const CARD_BODY: u64 = 64;
pub const CARD_FIELDS: u64 = 512;

pub fn card_line(card: usize, slot: u64) -> u64 {
    CARD + card as u64 * CARD_STRIDE + slot
}

pub struct Selectable {
    child: AnyElement,
    layout: gpui::TextLayout,
    panel: Panel,
    message: String,
    line: u64,
}

pub fn selectable(child: AnyElement, layout: gpui::TextLayout, message: &str, line: u64) -> AnyElement {
    Selectable { child, layout, panel: current_panel(), message: message.to_string(), line }.into_any_element()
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
        let frame = FRAME.with(Cell::get);
        LINES.with(|l| {
            let mut l = l.borrow_mut();
            if l.len() > 4000 {
                l.clear();
            }
            l.insert((self.panel, self.message.clone(), self.line), Entry { layout: self.layout.clone(), frame });
        });
        let text = self.layout.text();
        if let Some(range) = range_of(self.panel, &self.message, self.line, text.len()) {
            let layout = &self.layout;
            let left = f32::from(layout.bounds().left());
            let height = layout.line_height();
            let stops: Vec<(usize, f32, f32)> = (range.start..=range.end.min(text.len()))
                .filter(|&i| text.is_char_boundary(i))
                .filter_map(|i| layout.position_for_index(i).map(|p| (i, f32::from(p.x), f32::from(p.y))))
                .collect();
            for (x0, x1, y) in crate::chat::pill_rows(&stops, left) {
                let bounds = Bounds::new(gpui::point(px(x0), px(y)), gpui::size(px(x1 - x0), height));
                window.paint_quad(gpui::fill(bounds, crate::theme::selection()));
            }
        }
        self.child.paint(window, cx);

        let (panel, message, line) = (self.panel, self.message.clone(), self.line);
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
                    let at = |at| Pos { message: message.clone(), id: line, at };
                    SEL.with(|s| *s.borrow_mut() = Some(Sel { panel, anchor: at(a), head: at(b), down: e.click_count == 1, mouse: Some(e.position) }));
                    window.focus(&focus_handle(cx), cx);
                    window.refresh();
                } else if SEL.with(|s| s.borrow().as_ref().is_some_and(|s| s.panel == panel && s.anchor.message == message && s.anchor.id == line)) {
                    SEL.with(|s| *s.borrow_mut() = None);
                    window.refresh();
                }
            }
        });
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, _| {
            if phase != DispatchPhase::Bubble || !e.dragging() {
                return;
            }
            let down = SEL.with(|s| match s.borrow_mut().as_mut() {
                Some(s) if s.down && s.panel == panel => {
                    s.mouse = Some(e.position);
                    true
                }
                _ => false,
            });
            let Some(head) = down.then(|| nearest(panel, e.position)).flatten() else { return };
            let moved = SEL.with(|s| match s.borrow_mut().as_mut() {
                Some(s) if s.head.message != head.message || s.head.id != head.id || s.head.at != head.at => {
                    s.head = head;
                    true
                }
                _ => false,
            });
            if moved {
                window.refresh();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(base: u64, r: u64, c: u64) -> u64 {
        TABLE + (base << 16) + (r << 8) + c
    }

    fn order(panel: Panel, ids: &[&str]) {
        let ranks = ids.iter().enumerate().map(|(i, m)| (m.to_string(), i)).collect();
        ORDER.with(|o| o.borrow_mut().insert(panel, ((ids.len(), None, None), ranks)));
    }

    fn at(m: &str, id: u64, at: usize) -> Pos {
        Pos { message: m.into(), id, at }
    }

    #[test]
    fn messages_then_blocks_then_table_cells_sort_in_reading_order() {
        order(Panel::Main, &["a", "b"]);
        let r = |m: &str, id: u64| rank(Panel::Main, &at(m, id, 0));
        assert!(r("a", 64 * 9 + 7) < r("b", 64 * 9));
        assert!(r("a", 64 * 5) < r("a", 64 * 5 + 1));
        let table = 64 * 5 + 1;
        assert!(r("a", 64 * 5) < r("a", cell(table, 0, 0)) && r("a", cell(table, 0, 0)) < r("a", 64 * 5 + 2));
        assert!(r("a", cell(table, 0, 2)) < r("a", cell(table, 1, 0)));
        assert!(r("a", cell(table, 1, 0)) < r("a", cell(table, 1, 1)));
    }

    #[test]
    fn a_table_copies_with_tabs_in_a_row_and_a_line_per_row() {
        let t = 64 * 3 + 1;
        let parts = vec![
            (64 * 3, "before".to_string()),
            (cell(t, 0, 0), "a".to_string()),
            (cell(t, 0, 1), "b".to_string()),
            (cell(t, 1, 0), "c".to_string()),
            (cell(t, 1, 1), String::new()),
            (64 * 3 + 2, "after".to_string()),
        ];
        assert_eq!(join(&parts), "before\na\tb\nc\t\nafter");
    }

    #[test]
    fn a_selection_keeps_its_ends_when_older_messages_are_prepended() {
        order(Panel::Main, &["a", "b", "c"]);
        SEL.with(|s| *s.borrow_mut() = Some(Sel { panel: Panel::Main, anchor: at("a", 64, 2), head: at("c", 128, 3), down: false, mouse: None }));
        let held = |m: &str| range_of(Panel::Main, m, if m == "a" { 64 } else if m == "c" { 128 } else { 192 }, 10);
        assert_eq!((held("a"), held("c")), (Some(2..10), Some(0..3)));
        order(Panel::Main, &["x", "y", "a", "b", "c"]);
        assert_eq!((held("a"), held("c")), (Some(2..10), Some(0..3)));
        assert_eq!(range_of(Panel::Main, "y", 64, 10), None);
    }

    #[test]
    fn a_cards_lines_read_title_body_fields_after_the_messages_own_text() {
        let body = |b: u64| 7 * 64 + b;
        let table = |b: u64| TABLE + ((card_line(0, CARD_BODY) / 64 * 64 + b) << 16);
        let ids = [
            body(3),
            card_line(0, CARD_TITLE),
            card_line(0, CARD_BODY),
            table(2),
            card_line(0, CARD_BODY + 3),
            card_line(0, CARD_FIELDS),
            card_line(0, CARD_FIELDS + 1),
            card_line(1, CARD_TITLE),
        ];
        let places: Vec<_> = ids.iter().map(|id| place(*id)).collect();
        assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
    }
}
