use gpui::{prelude::*, px, AnyElement, ScrollHandle};
use std::cell::RefCell;
use std::collections::HashMap;

struct Item {
    inset: f32,
    height: f32,
    pin: Box<dyn Fn() -> AnyElement>,
}

thread_local! {
    static ITEMS: RefCell<HashMap<&'static str, Vec<Item>>> = RefCell::new(HashMap::new());
    static SPANS: RefCell<HashMap<&'static str, Vec<(f32, f32)>>> = RefCell::new(HashMap::new());
}

pub fn begin(key: &'static str) {
    ITEMS.with(|i| i.borrow_mut().entry(key).or_default().clear());
}

// Put the result first inside a group. `inset` is where its heading starts, `pin` builds the heading copy.
pub fn measure(key: &'static str, scroll: &ScrollHandle, inset: f32, height: f32, pin: impl Fn() -> AnyElement + 'static) -> AnyElement {
    let n = ITEMS.with(|i| {
        let mut i = i.borrow_mut();
        let list = i.entry(key).or_default();
        list.push(Item { inset, height, pin: Box::new(pin) });
        list.len() - 1
    });
    let pane = scroll.clone();
    gpui::canvas(
        move |b, _, _| {
            let top = f32::from(b.origin.y - pane.bounds().origin.y - pane.offset().y);
            SPANS.with(|s| {
                let mut s = s.borrow_mut();
                let spans = s.entry(key).or_default();
                if spans.len() <= n {
                    spans.resize(n + 1, (0.0, 0.0));
                }
                spans[n] = (top, top + f32::from(b.size.height));
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

// Copies of the headings scrolled past the top, each pushed up by the end of its group.
pub fn pinned(key: &'static str, scroll: &ScrollHandle, left: f32, right: f32) -> Vec<AnyElement> {
    let scrolled = -f32::from(scroll.offset().y);
    let spans = SPANS.with(|s| s.borrow().get(key).cloned().unwrap_or_default());
    ITEMS.with(|i| {
        let i = i.borrow();
        i.get(key)
            .into_iter()
            .flatten()
            .zip(spans)
            .filter(|(a, (top, bottom))| top + a.inset < scrolled && *bottom > scrolled)
            .map(|(a, (_, bottom))| {
                let y = scrolled.min(bottom - a.height) - scrolled;
                gpui::div().absolute().left(px(left)).right(px(right)).top(px(y)).child((a.pin)()).into_any_element()
            })
            .collect()
    })
}
