use std::hash::{Hash, Hasher};

use gpui::{AnyElement, App};

use crate::RailItem;

const PROBE: &str = "rail-top";

thread_local! {
    static RAIL: crate::view_cache::Cache = const { crate::view_cache::Cache::new(PROBE) };
}

pub struct Inputs<'a> {
    pub items: &'a [RailItem],
    pub active: usize,
    pub dms_open: bool,
    pub dms_waiting: usize,
    pub discovery: (bool, usize),
    pub zoom: f32,
    pub drawer: bool,
    pub dragging: bool,
}

pub fn key(i: &Inputs) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for item in i.items {
        (&item.host, &item.name, item.unread, item.mentions, item.failed, item.awaiting, item.link as u8, item.starting, item.call, item.others_in_voice, item.icon.as_ref().map(|i| std::sync::Arc::as_ptr(i) as usize), item.video.is_some()).hash(&mut h);
    }
    (i.items.len(), i.active, i.dms_open, i.dms_waiting, i.discovery, i.zoom.to_bits(), i.drawer, i.dragging, crate::theme::generation(), crate::theme::is_light(), crate::dms_later::is_open()).hash(&mut h);
    h.finish()
}

pub fn wrap(content: AnyElement, key: u64, live: bool, cx: &mut App) -> AnyElement {
    RAIL.with(|c| c.wrap(content, key, live, None, cx))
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
            others_in_voice: false,
            icon: None,
            video: None,
            moving: false,
        }
    }

    fn inputs(items: &[RailItem]) -> Inputs<'_> {
        Inputs { items, active: 0, dms_open: false, dms_waiting: 0, discovery: (false, 0), zoom: 1.0, drawer: false, dragging: false }
    }

    #[test]
    fn the_key_follows_what_the_rail_shows() {
        let a = [item("a", 0), item("b", 0)];
        assert_eq!(key(&inputs(&a)), key(&inputs(&a)));
        let unread = [item("a", 0), item("b", 3)];
        assert_ne!(key(&inputs(&a)), key(&inputs(&unread)));
        let mut talking = [item("a", 0), item("b", 0)];
        talking[1].others_in_voice = true;
        assert_ne!(key(&inputs(&a)), key(&inputs(&talking)));
        let swapped = [item("b", 0), item("a", 0)];
        assert_ne!(key(&inputs(&a)), key(&inputs(&swapped)));
        assert_ne!(key(&inputs(&a)), key(&Inputs { active: 1, ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { dragging: true, ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { drawer: true, ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { discovery: (false, 2), ..inputs(&a) }));
        assert_ne!(key(&inputs(&a)), key(&Inputs { dms_waiting: 1, ..inputs(&a) }));
    }
}
