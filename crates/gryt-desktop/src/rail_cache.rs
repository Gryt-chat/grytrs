use std::cell::RefCell;
use std::hash::{Hash, Hasher};

use gpui::{prelude::*, px, AnyElement, App, Context, Entity, StyleRefinement, Window};

use crate::RailItem;

const PROBE: &str = "rail-top";

struct Held {
    view: Entity<RailTop>,
    key: u64,
}

thread_local! {
    static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct RailTop {
    slot: Option<AnyElement>,
}

impl Render for RailTop {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.slot.take().unwrap_or_else(|| gpui::div().into_any_element())
    }
}

pub struct Inputs<'a> {
    pub items: &'a [RailItem],
    pub active: usize,
    pub dms_open: bool,
    pub discovery: (bool, usize),
    pub zoom: f32,
    pub dragging: bool,
}

pub fn key(i: &Inputs) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for item in i.items {
        (&item.host, &item.name, item.unread, item.mentions, item.failed, item.awaiting, item.link as u8, item.starting, item.call).hash(&mut h);
    }
    (i.items.len(), i.active, i.dms_open, i.discovery, i.zoom.to_bits(), i.dragging, crate::theme::generation(), crate::theme::is_light()).hash(&mut h);
    h.finish()
}

pub fn wrap(content: AnyElement, key: u64, live: bool, cx: &mut App) -> AnyElement {
    let (view, steady) = HELD.with_borrow_mut(|held| {
        if let Some(h) = held.as_ref().filter(|h| !live && h.key == key) {
            return (h.view.clone(), true);
        }
        let view = cx.new(|_| RailTop { slot: None });
        *held = Some(Held { view: view.clone(), key });
        (view, false)
    });
    view.update(cx, |v, _| v.slot = Some(content));
    let size = crate::probe::bounds(PROBE).map(|b| (f32::from(b.size.width), f32::from(b.size.height)));
    match size {
        Some((w, h)) if steady => view.cached(StyleRefinement::default().w(px(w)).h(px(h)).flex_none()).into_any_element(),
        _ => view.into_any_element(),
    }
}

pub fn probe() -> AnyElement {
    crate::probe::probe(PROBE)
}

#[cfg(test)]
mod tests {
    use super::{key, Inputs};
    use crate::RailItem;

    fn item(host: &str, unread: usize) -> RailItem {
        RailItem {
            host: host.into(),
            name: host.into(),
            unread,
            mentions: 0,
            failed: false,
            awaiting: false,
            link: Default::default(),
            starting: false,
            call: None,
        }
    }

    fn inputs(items: &[RailItem]) -> Inputs<'_> {
        Inputs { items, active: 0, dms_open: false, discovery: (false, 0), zoom: 1.0, dragging: false }
    }

    #[test]
    fn the_key_follows_what_the_rail_shows() {
        let a = [item("a", 0), item("b", 0)];
        assert_eq!(key(&inputs(&a)), key(&inputs(&a)));
        let unread = [item("a", 0), item("b", 3)];
        assert_ne!(key(&inputs(&a)), key(&inputs(&unread)));
        let swapped = [item("b", 0), item("a", 0)];
        assert_ne!(key(&inputs(&a)), key(&inputs(&swapped)));
        assert_ne!(key(&inputs(&a)), key(&Inputs { active: 1, ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { dragging: true, ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { discovery: (false, 2), ..inputs(&a) }));
    }
}
