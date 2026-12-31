use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use gpui::{prelude::*, px, AnyElement, App, StyleRefinement};
use gryt_core::sidebar::{Rollup, Row};

use crate::view_cache::Cache;
use crate::ChannelRow;

thread_local! {
    static ROWS: RefCell<HashMap<String, Cache>> = RefCell::new(HashMap::new());
}

pub struct Inputs<'a> {
    pub n: usize,
    pub row: &'a Row,
    pub channel: Option<&'a ChannelRow>,
    pub selected: bool,
    pub unread: usize,
    pub thread_unread: usize,
    pub mentions: usize,
    pub muted: bool,
    pub connected: bool,
    pub tint: f32,
    pub collapsed: bool,
    pub rollup: Option<&'a Rollup>,
    pub session: Option<&'a str>,
    pub width: f32,
}

pub fn key(i: &Inputs) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}", (i.row, i.channel)).hash(&mut h);
    let rollup = i.rollup.map(|r| (r.children, r.unread, r.mentions, r.holds_selected));
    (i.n, i.selected, i.unread, i.thread_unread, i.mentions, i.muted, i.connected, i.collapsed, rollup, i.width.to_bits(), i.tint.to_bits()).hash(&mut h);
    i.session.hash(&mut h);
    (crate::display::ui_scale().to_bits(), crate::theme::generation(), crate::theme::is_light()).hash(&mut h);
    h.finish()
}

pub fn wrap(id: &str, content: AnyElement, key: u64, live: bool, cx: &mut App) -> AnyElement {
    let probe = format!("channel-row:{id}");
    let height = crate::probe::bounds(&probe).map(|b| f32::from(b.size.height)).filter(|h| *h > 0.0);
    let fixed = height.map(|h| StyleRefinement::default().w_full().h(px(h)).flex_none());
    let wrapped = gpui::div().relative().w_full().child(content).child(crate::probe::probe(probe)).into_any_element();
    ROWS.with_borrow_mut(|rows| rows.entry(id.to_string()).or_insert_with(|| Cache::new("")).wrap(wrapped, key, live, fixed, cx))
}

pub fn retain(ids: &std::collections::HashSet<String>) {
    ROWS.with_borrow_mut(|rows| rows.retain(|id, _| ids.contains(id)));
}

#[cfg(test)]
mod tests {
    use super::{key, Inputs};
    use gryt_core::sidebar::{Item, Kind, Rollup, Row};

    fn row(id: &str, label: &str, depth: u8) -> Row {
        Row {
            item: Item { id: id.into(), kind: Kind::Folder, position: None, channel_id: None, spacer_height: None, label: Some(label.into()), parent_item_id: None },
            depth,
        }
    }

    fn inputs(row: &Row) -> Inputs<'_> {
        Inputs { n: 0, row, channel: None, selected: false, unread: 0, thread_unread: 0, mentions: 0, muted: false, connected: false, tint: 0.0, collapsed: false, rollup: None, session: None, width: 240.0 }
    }

    #[test]
    fn the_key_follows_what_a_row_shows() {
        let a = row("f", "Games", 0);
        let base = key(&inputs(&a));
        assert_eq!(base, key(&inputs(&a)));
        assert_ne!(base, key(&inputs(&row("f", "Music", 0))));
        assert_ne!(base, key(&inputs(&row("f", "Games", 1))));
        assert_ne!(base, key(&Inputs { unread: 2, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { mentions: 1, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { selected: true, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { muted: true, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { connected: true, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { collapsed: true, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { n: 3, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { width: 64.0, ..inputs(&a) }));
        assert_ne!(base, key(&Inputs { session: Some("4:07"), ..inputs(&a) }));
        let inside = Rollup { children: 2, unread: 1, mentions: 0, holds_selected: false };
        assert_ne!(base, key(&Inputs { rollup: Some(&inside), ..inputs(&a) }));
    }
}
