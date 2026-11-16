//! `sidebarTree.ts`: the sidebar is stored flat and drawn as one level of
//! nesting, and this turns one into the other.
//!
//! All of it is here, not only what the list draws today, because the drag
//! and the reorder are the same arithmetic and splitting them would mean two
//! copies of `effectiveParent`.

use serde::Deserialize;

/// How far right a channel has to travel before it drops into the folder
/// above.
pub const NEST_THRESHOLD_PX: f32 = 24.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Channel,
    Separator,
    Spacer,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    #[serde(default)]
    pub position: Option<i64>,
    /// `kind = channel`.
    #[serde(default, rename = "channelId")]
    pub channel_id: Option<String>,
    /// `kind = spacer`.
    #[serde(default, rename = "spacerHeight")]
    pub spacer_height: Option<i64>,
    /// `kind = separator` and `kind = folder`.
    #[serde(default)]
    pub label: Option<String>,
    /// The folder this channel sits in. Only a channel ever has one, so a
    /// folder inside a folder never comes back.
    #[serde(default, rename = "parentItemId")]
    pub parent_item_id: Option<String>,
}

/// One drawn row. There is no depth 2.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub item: Item,
    pub depth: u8,
}

/// `byPosition`: the position, then the id, so the order is total.
fn by_position(a: &Item, b: &Item) -> std::cmp::Ordering {
    a.position
        .unwrap_or(0)
        .cmp(&b.position.unwrap_or(0))
        .then_with(|| a.id.cmp(&b.id))
}

/// Which items are real folders, so a `parentItemId` can be checked against
/// something rather than believed.
fn folder_ids(items: &[Item]) -> Vec<&str> {
    items
        .iter()
        .filter(|i| i.kind == Kind::Folder)
        .map(|i| i.id.as_str())
        .collect()
}

/// The parent an item actually has, which is not always the one it claims.
/// An orphan goes to the top level rather than vanishing with a stale folder.
fn effective_parent<'a>(item: &'a Item, folders: &[&str]) -> Option<&'a str> {
    if item.kind != Kind::Channel {
        return None;
    }
    let parent = item.parent_item_id.as_deref()?;
    folders.contains(&parent).then_some(parent)
}

/// `flattenSidebar`. `collapsed` drops a folder's children from the output;
/// `reorder_payload` puts them back, so collapsing does not empty it.
///
/// `hide_empty` leaves out a folder with nothing under it: servers before
/// GRYT-1306 send every folder, so one whose channels are all hidden arrives
/// empty.
pub fn flatten(items: &[Item], collapsed: &[String], hide_empty: bool) -> Vec<Row> {
    let folders = folder_ids(items);
    let mut top: Vec<&Item> = Vec::new();
    let mut children: Vec<(&str, Vec<&Item>)> = Vec::new();

    for item in items {
        match effective_parent(item, &folders) {
            Some(parent) => match children.iter_mut().find(|(id, _)| *id == parent) {
                Some((_, list)) => list.push(item),
                None => children.push((parent, vec![item])),
            },
            None => top.push(item),
        }
    }

    top.sort_by(|a, b| by_position(a, b));
    let mut rows = Vec::new();
    for item in top {
        let inside = children
            .iter_mut()
            .find(|(id, _)| *id == item.id.as_str())
            .map(|(_, list)| {
                list.sort_by(|a, b| by_position(a, b));
                &*list
            });
        let count = inside.map_or(0, |l| l.len());
        if item.kind == Kind::Folder && hide_empty && count == 0 {
            continue;
        }
        rows.push(Row { item: item.clone(), depth: 0 });
        if item.kind != Kind::Folder || collapsed.iter().any(|c| c == &item.id) {
            continue;
        }
        if let Some(list) = inside {
            for child in list {
                rows.push(Row { item: (*child).clone(), depth: 1 });
            }
        }
    }
    rows
}

/// `resolveDropParent`: the folder a dragged item lands in, from where it was
/// dropped and how far right it travelled. Between the thresholds is "no
/// opinion", which keeps the membership it had.
pub fn drop_parent(
    order: &[Item],
    moved_id: &str,
    offset_x: f32,
    all: &[Item],
) -> Option<String> {
    let moved = all.iter().find(|i| i.id == moved_id)?;
    if moved.kind != Kind::Channel {
        return None;
    }
    let at = order.iter().position(|i| i.id == moved_id)?;
    let folders = folder_ids(all);

    // The nearest folder above the drop, which is the only one it could join.
    let mut above: Option<&str> = None;
    for candidate in order[..at].iter().rev() {
        if candidate.kind == Kind::Folder {
            above = Some(&candidate.id);
            break;
        }
        // A top-level item that is not a folder ends the run: anything below
        // it is outside whatever folder came before.
        if effective_parent(candidate, &folders).is_none() {
            break;
        }
    }
    let above = above?;

    if offset_x >= NEST_THRESHOLD_PX {
        return Some(above.to_string());
    }
    if offset_x <= -NEST_THRESHOLD_PX {
        return None;
    }
    (effective_parent(moved, &folders) == Some(above)).then(|| above.to_string())
}

/// One line of a reorder, in the object form the drag sends.
#[derive(Debug, Clone, PartialEq)]
pub struct ReorderEntry {
    pub item_id: String,
    pub parent_item_id: Option<String>,
}

/// `buildReorderPayload`: the full order with every item's folder stated
/// outright. Children of a collapsed folder go back directly after it so the
/// positions still match.
pub fn reorder_payload(
    visible: &[Item],
    all: &[Item],
    moved_id: &str,
    moved_parent: Option<&str>,
) -> Vec<ReorderEntry> {
    let folders = folder_ids(all);
    let parent_of = |item: &Item| -> Option<String> {
        if item.id == moved_id {
            moved_parent.map(str::to_string)
        } else {
            effective_parent(item, &folders).map(str::to_string)
        }
    };

    let shown: Vec<&str> = visible.iter().map(|i| i.id.as_str()).collect();
    let mut hidden: Vec<(String, Vec<&Item>)> = Vec::new();
    for item in all {
        if shown.contains(&item.id.as_str()) {
            continue;
        }
        let Some(parent) = parent_of(item) else { continue };
        match hidden.iter_mut().find(|(id, _)| *id == parent) {
            Some((_, list)) => list.push(item),
            None => hidden.push((parent, vec![item])),
        }
    }

    let mut out = Vec::new();
    for item in visible {
        out.push(ReorderEntry {
            item_id: item.id.clone(),
            parent_item_id: parent_of(item),
        });
        if let Some((_, list)) = hidden.iter_mut().find(|(id, _)| *id == item.id) {
            list.sort_by(|a, b| by_position(a, b));
            for child in list.iter() {
                out.push(ReorderEntry {
                    item_id: child.id.clone(),
                    parent_item_id: Some(item.id.clone()),
                });
            }
        }
    }
    out
}

/// One folder's share of `folderRollup`: what a shut folder wears for the channels inside it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rollup {
    pub children: usize,
    pub unread: usize,
    pub mentions: usize,
    pub holds_selected: bool,
}

/// `folderRollup`, over the items drawn. It reads `parentItemId` as given, and a muted channel
/// adds nothing but its place in the count. The open channel's unread doesn't count.
pub fn folder_rollup(
    shown: &[Item],
    selected: Option<&str>,
    unread: &dyn Fn(&str) -> usize,
    mentions: &dyn Fn(&str) -> usize,
    muted: &dyn Fn(&str) -> bool,
) -> Vec<(String, Rollup)> {
    let mut out: Vec<(String, Rollup)> = Vec::new();
    for item in shown {
        let Some(parent) = item.parent_item_id.as_deref().filter(|p| !p.is_empty()) else { continue };
        let at = match out.iter().position(|(id, _)| id == parent) {
            Some(at) => at,
            None => {
                out.push((parent.to_string(), Rollup::default()));
                out.len() - 1
            }
        };
        let entry = &mut out[at].1;
        entry.children += 1;
        let channel = item.channel_id.as_deref().unwrap_or(&item.id);
        let open = selected == Some(channel);
        entry.holds_selected |= open;
        if !muted(channel) {
            if !open {
                entry.unread += unread(channel);
            }
            entry.mentions += mentions(channel);
        }
    }
    out
}

/// `restoreHiddenRows`: puts each hidden row back after the row it followed before the move,
/// or at the start of its folder. The moved row is no anchor, so what followed it stays put.
pub fn restore_hidden_rows(order: &[Item], before: &[Item], hidden: &[String], moved_id: &str) -> Vec<Item> {
    let folders = folder_ids(before);
    let start_of = |parent: Option<&str>| format!("start:{}", parent.unwrap_or(""));
    let mut anchored: Vec<(String, Vec<Item>)> = Vec::new();
    let mut last_shown: Vec<(Option<String>, String)> = Vec::new();
    for item in before {
        let parent = effective_parent(item, &folders).map(str::to_string);
        if hidden.iter().any(|h| h == &item.id) {
            let key = last_shown.iter().find(|(p, _)| *p == parent).map_or_else(|| start_of(parent.as_deref()), |(_, id)| id.clone());
            match anchored.iter_mut().find(|(k, _)| *k == key) {
                Some((_, list)) => list.push(item.clone()),
                None => anchored.push((key, vec![item.clone()])),
            }
        } else if item.id != moved_id {
            match last_shown.iter_mut().find(|(p, _)| *p == parent) {
                Some((_, id)) => *id = item.id.clone(),
                None => last_shown.push((parent, item.id.clone())),
            }
        }
    }
    fn place(item: &Item, anchored: &[(String, Vec<Item>)], out: &mut Vec<Item>, start_of: &dyn Fn(Option<&str>) -> String) {
        out.push(item.clone());
        if item.kind == Kind::Folder {
            place_after(&start_of(Some(&item.id)), anchored, out, start_of);
        }
        place_after(&item.id, anchored, out, start_of);
    }
    fn place_after(key: &str, anchored: &[(String, Vec<Item>)], out: &mut Vec<Item>, start_of: &dyn Fn(Option<&str>) -> String) {
        if let Some((_, list)) = anchored.iter().find(|(k, _)| k == key) {
            for item in list {
                place(item, anchored, out, start_of);
            }
        }
    }
    let mut out = Vec::new();
    place_after(&start_of(None), &anchored, &mut out, &start_of);
    for item in order {
        place(item, &anchored, &mut out, &start_of);
    }
    out
}

/// `moveAmongDrawn`: the drawn order after Move up or Move down, swapping
/// with the next drawn sibling so hidden rows are stepped over. None when
/// there is none that way.
pub fn move_among_drawn(rows: &[Row], item_id: &str, up: bool) -> Option<Vec<Item>> {
    let mut blocks: Vec<(Item, Vec<Item>)> = Vec::new();
    for row in rows {
        if row.depth == 0 || blocks.is_empty() {
            blocks.push((row.item.clone(), Vec::new()));
        } else {
            blocks.last_mut().expect("a block").1.push(row.item.clone());
        }
    }

    let step: isize = if up { -1 } else { 1 };
    fn swap<T>(list: &mut [T], at: usize, step: isize) -> bool {
        let to = at as isize + step;
        if to < 0 || to as usize >= list.len() {
            return false;
        }
        list.swap(at, to as usize);
        true
    }

    let moved = match blocks.iter().position(|(item, _)| item.id == item_id) {
        Some(at) => swap(&mut blocks, at, step),
        None => blocks.iter_mut().any(|(_, children)| {
            match children.iter().position(|c| c.id == item_id) {
                Some(at) => swap(children, at, step),
                None => false,
            }
        }),
    };
    moved.then(|| {
        blocks
            .into_iter()
            .flat_map(|(item, children)| std::iter::once(item).chain(children))
            .collect()
    })
}

/// `folderChildrenInRows`: the rows drawn under a folder, which is what goes
/// with it when it is dragged. None while it is collapsed.
pub fn folder_children(rows: &[Row], folder_id: &str) -> Vec<Item> {
    let Some(at) = rows
        .iter()
        .position(|r| r.item.id == folder_id && r.item.kind == Kind::Folder)
    else {
        return Vec::new();
    };
    rows[at + 1..]
        .iter()
        .take_while(|r| r.depth == 1)
        .map(|r| r.item.clone())
        .collect()
}

/// `regroupFolder`: `order` with `children` put back right under their
/// folder, wherever the folder ended up.
pub fn regroup_folder(order: &[Item], folder_id: &str, children: &[Item]) -> Vec<Item> {
    let ids: Vec<&str> = children.iter().map(|c| c.id.as_str()).collect();
    let mut out = Vec::new();
    for item in order {
        if ids.contains(&item.id.as_str()) {
            continue;
        }
        let is_folder = item.id == folder_id;
        out.push(item.clone());
        if is_folder {
            out.extend(children.iter().cloned());
        }
    }
    out
}

/// `orderChanged`: whether an order differs from another, by id and by
/// folder.
pub fn order_changed(
    before: &[Row],
    after_ids: &[String],
    moved_id: &str,
    moved_parent: Option<&str>,
) -> bool {
    let before_ids: Vec<&str> = before.iter().map(|r| r.item.id.as_str()).collect();
    if before_ids.len() != after_ids.len()
        || before_ids
            .iter()
            .zip(after_ids)
            .any(|(a, b)| *a != b.as_str())
    {
        return true;
    }
    let was = before
        .iter()
        .find(|r| r.item.id == moved_id)
        .and_then(|r| r.item.parent_item_id.as_deref());
    was != moved_parent
}

/// `folderOf`: the folder a row is drawn in, or None for the top level and
/// for a row that is not there.
pub fn folder_of(items: &[Item], item_id: &str) -> Option<String> {
    let folders = folder_ids(items);
    let item = items.iter().find(|i| i.id == item_id)?;
    effective_parent(item, &folders).map(str::to_string)
}

/// `ChannelPlacement`: where a new channel goes. Neither field set means last
/// at the top level.
#[derive(Debug, Clone, Default)]
pub struct Placement {
    pub folder_id: Option<String>,
    /// The row to put it under. Ignored unless that row is in `folder_id`.
    pub after_item_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewSpot {
    pub position: i64,
    pub parent_item_id: Option<String>,
    /// Set when there was no room under that row: it goes in beside it, and
    /// `order_below` moves it.
    pub reorder_below: Option<String>,
}

/// `placeNewChannel`. Only siblings share an order, so "under a row" is the
/// gap before its next sibling, and a gap of one has no whole number in it.
pub fn place_new_channel(items: &[Item], placement: &Placement) -> NewSpot {
    let folders = folder_ids(items);
    let folder = placement
        .folder_id
        .as_deref()
        .filter(|id| folders.contains(id))
        .map(str::to_string);
    let after = placement
        .after_item_id
        .as_deref()
        .and_then(|id| items.iter().find(|i| i.id == id));

    if let Some(after) = after {
        if effective_parent(after, &folders).map(str::to_string) == folder {
            let mut siblings: Vec<&Item> = items
                .iter()
                .filter(|i| effective_parent(i, &folders).map(str::to_string) == folder)
                .collect();
            siblings.sort_by(|a, b| by_position(a, b));
            let at = after.position.unwrap_or(0);
            let next = siblings
                .iter()
                .position(|i| i.id == after.id)
                .and_then(|p| siblings.get(p + 1));
            let Some(next) = next else {
                return NewSpot {
                    position: at + 10,
                    parent_item_id: folder,
                    reorder_below: None,
                };
            };
            let room = next.position.unwrap_or(0) - at;
            if room >= 2 {
                return NewSpot {
                    position: at + room / 2,
                    parent_item_id: folder,
                    reorder_below: None,
                };
            }
            return NewSpot {
                position: at,
                parent_item_id: folder,
                reorder_below: Some(after.id.clone()),
            };
        }
    }

    let last = items.iter().map(|i| i.position.unwrap_or(0)).max().unwrap_or(0).max(0);
    NewSpot {
        position: last + 10,
        parent_item_id: folder,
        reorder_below: None,
    }
}

/// `orderBelow`: the whole sidebar with `new_id` moved to sit right under
/// `after_id`, in that row's folder.
pub fn order_below(items: &[Item], new_id: &str, after_id: &str) -> Option<Vec<ReorderEntry>> {
    if new_id == after_id {
        return None;
    }
    items.iter().find(|i| i.id == new_id)?;
    let after = items.iter().find(|i| i.id == after_id)?;
    let folders = folder_ids(items);
    let parent = effective_parent(after, &folders).map(str::to_string);

    let mut order: Vec<Item> = flatten(items, &[], false)
        .into_iter()
        .map(|r| r.item)
        .filter(|i| i.id != new_id)
        .collect();
    let at = order.iter().position(|i| i.id == after_id)?;
    let moved = items.iter().find(|i| i.id == new_id)?.clone();
    order.insert(at + 1, moved);
    Some(reorder_payload(&order, items, new_id, parent.as_deref()))
}

/// `settingsTitle`: the edit dialog's title for a row of this kind.
pub fn settings_title(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::Channel) => "Channel settings",
        Some(Kind::Folder) => "Folder settings",
        Some(Kind::Separator) => "Separator settings",
        Some(Kind::Spacer) => "Spacer settings",
        None => "Settings",
    }
}

/// `getInsertPosition` in `useSidebarEditor`, for a separator, spacer or folder
/// added from the palette at `index` in the list as stored, not as sorted.
pub fn palette_position(items: &[Item], index: usize) -> i64 {
    let prev_pos = match index.checked_sub(1).and_then(|i| items.get(i)) {
        Some(prev) => prev.position.unwrap_or(index as i64 * 10),
        None => index as i64 * 10,
    };
    let next_pos = items.get(index).and_then(|n| n.position).unwrap_or(prev_pos + 20);
    if next_pos - prev_pos > 1 {
        let mid = (prev_pos + next_pos).div_euclid(2);
        if mid > prev_pos && mid < next_pos {
            return mid;
        }
        return prev_pos + 1;
    }
    items.iter().map(|i| i.position.unwrap_or(0)).fold(0, i64::max) + 10
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shut_folder_wears_what_its_channels_hold() {
        let items = [
            item("f1", Kind::Folder, 0, None),
            item("a", Kind::Channel, 1, Some("f1")),
            item("b", Kind::Channel, 2, Some("f1")),
            item("m", Kind::Channel, 3, Some("f1")),
            item("top", Kind::Channel, 4, None),
        ];
        let unread = |c: &str| match c { "a" => 3, "b" => 2, "m" => 9, "top" => 1, _ => 0 };
        let mentions = |c: &str| usize::from(c == "a" || c == "m");
        let muted = |c: &str| c == "m";
        let got = folder_rollup(&items, Some("b"), &unread, &mentions, &muted);
        assert_eq!(got, vec![("f1".to_string(), Rollup { children: 3, unread: 3, mentions: 1, holds_selected: true })]);
        let got = folder_rollup(&items, None, &unread, &mentions, &muted);
        assert_eq!(got[0].1.unread, 5);
        assert!(!got[0].1.holds_selected);
    }

    #[test]
    fn a_palette_item_goes_after_the_last_one_as_stored() {
        let items = [item("a", Kind::Channel, 30, None), item("b", Kind::Channel, 10, None)];
        // The last stored is at 10, with nothing after it, so 20.
        assert_eq!(palette_position(&items, 2), 20);
        assert_eq!(palette_position(&[], 0), 10);
        // A next that sits below the previous one falls back to the highest plus 10.
        assert_eq!(palette_position(&items, 1), 40);
        let tight = [item("a", Kind::Channel, 5, None), item("b", Kind::Channel, 6, None)];
        assert_eq!(palette_position(&tight, 1), 16);
    }

    fn item(id: &str, kind: Kind, position: i64, parent: Option<&str>) -> Item {
        Item {
            id: id.into(),
            kind,
            position: Some(position),
            channel_id: None,
            spacer_height: None,
            label: None,
            parent_item_id: parent.map(str::to_string),
        }
    }

    fn sample() -> Vec<Item> {
        vec![
            item("f1", Kind::Folder, 20, None),
            item("c1", Kind::Channel, 10, None),
            item("c2", Kind::Channel, 30, Some("f1")),
            item("c3", Kind::Channel, 40, Some("f1")),
            item("c4", Kind::Channel, 50, None),
        ]
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.item.id.as_str()).collect()
    }

    #[test]
    fn a_flat_list_becomes_one_level_of_nesting() {
        let rows = flatten(&sample(), &[], false);
        assert_eq!(ids(&rows), ["c1", "f1", "c2", "c3", "c4"]);
        assert_eq!(rows[2].depth, 1);
        assert_eq!(rows[4].depth, 0, "after the folder, not inside it");
    }

    #[test]
    fn a_collapsed_folder_drops_its_children_from_the_rows() {
        let rows = flatten(&sample(), &["f1".to_string()], false);
        assert_eq!(ids(&rows), ["c1", "f1", "c4"]);
    }

    #[test]
    fn an_orphan_goes_to_the_top_rather_than_vanishing() {
        let mut items = sample();
        items.push(item("c9", Kind::Channel, 60, Some("gone")));
        let rows = flatten(&items, &[], false);
        assert!(ids(&rows).contains(&"c9"));
        assert_eq!(rows.last().expect("a row").depth, 0);
    }

    #[test]
    fn an_empty_folder_can_be_left_out() {
        let items = vec![item("f1", Kind::Folder, 10, None), item("c1", Kind::Channel, 20, None)];
        assert_eq!(ids(&flatten(&items, &[], false)), ["f1", "c1"]);
        assert_eq!(ids(&flatten(&items, &[], true)), ["c1"]);
    }

    #[test]
    fn only_a_channel_has_a_parent() {
        // A folder claiming a parent is still top level, since a folder in a
        // folder never comes back.
        let mut items = sample();
        items[0].parent_item_id = Some("f1".into());
        let rows = flatten(&items, &[], false);
        assert_eq!(rows.iter().find(|r| r.item.id == "f1").expect("f1").depth, 0);
    }

    #[test]
    fn a_folder_holding_only_a_separator_is_empty() {
        // A separator is not a channel, so it never has a parent, and the
        // folder it claimed has nothing to see into.
        let mut rule = item("s", Kind::Separator, 20, None);
        rule.parent_item_id = Some("f".into());
        let items = vec![item("f", Kind::Folder, 10, None), rule];
        assert_eq!(ids(&flatten(&items, &[], true)), ["s"]);
        assert_eq!(ids(&flatten(&items, &[], false)), ["f", "s"]);
    }

    #[test]
    fn a_shut_folder_is_not_an_empty_one() {
        let items = vec![
            item("f", Kind::Folder, 10, None),
            item("x", Kind::Channel, 20, Some("f")),
            item("y", Kind::Channel, 30, None),
        ];
        assert_eq!(ids(&flatten(&items, &["f".to_string()], true)), ["f", "y"]);
    }

    #[test]
    fn only_a_channel_nests_on_a_drag() {
        let two = vec![item("f", Kind::Folder, 10, None), item("g", Kind::Folder, 20, None)];
        assert_eq!(drop_parent(&two, "g", 100.0, &two), None);
    }

    #[test]
    fn a_parent_that_is_not_a_folder_is_an_orphan() {
        let items = vec![
            item("host", Kind::Channel, 10, None),
            item("lost", Kind::Channel, 20, Some("host")),
        ];
        let rows = flatten(&items, &[], false);
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 0]);
    }

    #[test]
    fn a_folder_is_followed_by_its_children_whatever_the_positions_say() {
        let items = vec![
            item("a", Kind::Channel, 10, None),
            item("f", Kind::Folder, 20, None),
            item("inside", Kind::Channel, 90, Some("f")),
            item("b", Kind::Channel, 30, None),
        ];
        let rows = flatten(&items, &[], false);
        assert_eq!(ids(&rows), ["a", "f", "inside", "b"]);
        assert_eq!(rows.iter().map(|r| r.depth).collect::<Vec<_>>(), [0, 0, 1, 0]);
    }

    #[test]
    fn a_drag_joins_the_folder_above_only_past_the_threshold() {
        let items = sample();
        let order: Vec<Item> = flatten(&items, &[], false).into_iter().map(|r| r.item).collect();
        // c3 sits under f1 already.
        assert_eq!(drop_parent(&order, "c3", 30.0, &items).as_deref(), Some("f1"));
        assert_eq!(drop_parent(&order, "c3", -30.0, &items), None, "dragged out");
        assert_eq!(
            drop_parent(&order, "c3", 0.0, &items).as_deref(),
            Some("f1"),
            "no opinion keeps what it had"
        );
        // c1 is above the folder, so there is none above it.
        assert_eq!(drop_parent(&order, "c1", 30.0, &items), None);
    }

    #[test]
    fn a_top_level_row_ends_the_run_of_a_folder() {
        let items = sample();
        let order: Vec<Item> = flatten(&items, &[], false).into_iter().map(|r| r.item).collect();
        // c4 is top level and sits after c3, so the folder above is cut off
        // by nothing here; but a second top-level row after it is.
        let mut deeper = order.clone();
        deeper.push(item("c5", Kind::Channel, 60, None));
        assert_eq!(drop_parent(&deeper, "c5", 30.0, &items), None, "not in the list");
    }

    #[test]
    fn a_collapsed_folders_children_go_back_into_the_payload() {
        let items = sample();
        let visible: Vec<Item> = flatten(&items, &["f1".to_string()], false)
            .into_iter()
            .map(|r| r.item)
            .collect();
        let out = reorder_payload(&visible, &items, "c1", None);
        let order: Vec<&str> = out.iter().map(|e| e.item_id.as_str()).collect();
        assert_eq!(order, ["c1", "f1", "c2", "c3", "c4"]);
        assert_eq!(out[2].parent_item_id.as_deref(), Some("f1"));
        assert_eq!(out[0].parent_item_id, None);
    }

    #[test]
    fn moving_steps_over_a_hidden_row() {
        let rows = flatten(&sample(), &[], false);
        let moved = move_among_drawn(&rows, "c1", false).expect("down");
        let order: Vec<&str> = moved.iter().map(|i| i.id.as_str()).collect();
        // c1 swaps with the whole folder block, which carries its children.
        assert_eq!(order, ["f1", "c2", "c3", "c1", "c4"]);
        assert_eq!(move_among_drawn(&rows, "c1", true), None, "nothing above it");
    }

    #[test]
    fn a_child_moves_among_its_siblings() {
        let rows = flatten(&sample(), &[], false);
        let moved = move_among_drawn(&rows, "c2", false).expect("down");
        let order: Vec<&str> = moved.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(order, ["c1", "f1", "c3", "c2", "c4"]);
    }

    #[test]
    fn a_folders_drawn_children_travel_with_it() {
        let rows = flatten(&sample(), &[], false);
        let kids: Vec<String> = folder_children(&rows, "f1").into_iter().map(|i| i.id).collect();
        assert_eq!(kids, ["c2", "c3"]);
        let shut = flatten(&sample(), &["f1".to_string()], false);
        assert!(folder_children(&shut, "f1").is_empty(), "none while it is shut");
    }

    #[test]
    fn regrouping_puts_the_children_back_under_the_folder() {
        let items = sample();
        let rows = flatten(&items, &[], false);
        let kids = folder_children(&rows, "f1");
        // The folder moved to the end, its children left behind.
        let order = vec![items[1].clone(), items[4].clone(), items[0].clone()];
        let back: Vec<String> = regroup_folder(&order, "f1", &kids)
            .into_iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(back, ["c1", "c4", "f1", "c2", "c3"]);
    }

    #[test]
    fn a_change_is_the_order_or_the_folder() {
        let rows = flatten(&sample(), &[], false);
        let same: Vec<String> = ids(&rows).iter().map(|s| s.to_string()).collect();
        assert!(!order_changed(&rows, &same, "c2", Some("f1")), "nothing moved");
        assert!(order_changed(&rows, &same, "c2", None), "dragged out of f1");
        let mut swapped = same.clone();
        swapped.swap(0, 1);
        assert!(order_changed(&rows, &swapped, "c2", Some("f1")));
    }

    #[test]
    fn a_new_channel_goes_last_by_default() {
        let spot = place_new_channel(&sample(), &Placement::default());
        assert_eq!(spot.position, 60, "ten past the last");
        assert_eq!(spot.parent_item_id, None);
        assert_eq!(spot.reorder_below, None);
    }

    #[test]
    fn under_a_row_is_the_gap_before_its_next_sibling() {
        let items = sample();
        // c2 is at 30 and c3 at 40, so under c2 is 35.
        let spot = place_new_channel(
            &items,
            &Placement {
                folder_id: Some("f1".into()),
                after_item_id: Some("c2".into()),
            },
        );
        assert_eq!(spot.position, 35);
        assert_eq!(spot.parent_item_id.as_deref(), Some("f1"));
        assert_eq!(spot.reorder_below, None);
    }

    #[test]
    fn a_gap_of_one_has_no_whole_number_in_it() {
        let items = vec![
            item("f1", Kind::Folder, 10, None),
            item("a", Kind::Channel, 20, Some("f1")),
            item("b", Kind::Channel, 21, Some("f1")),
        ];
        let spot = place_new_channel(
            &items,
            &Placement {
                folder_id: Some("f1".into()),
                after_item_id: Some("a".into()),
            },
        );
        assert_eq!(spot.position, 20, "beside it");
        assert_eq!(spot.reorder_below.as_deref(), Some("a"), "and moved after");
    }

    #[test]
    fn after_a_row_in_another_folder_is_ignored() {
        let items = sample();
        let spot = place_new_channel(
            &items,
            &Placement {
                folder_id: None,
                after_item_id: Some("c2".into()),
            },
        );
        assert_eq!(spot.position, 60, "last at the top level");
    }

    #[test]
    fn order_below_moves_one_row_and_states_every_folder() {
        let items = sample();
        let out = order_below(&items, "c4", "c2").expect("moved");
        let order: Vec<&str> = out.iter().map(|e| e.item_id.as_str()).collect();
        assert_eq!(order, ["c1", "f1", "c2", "c4", "c3"]);
        let c4 = out.iter().find(|e| e.item_id == "c4").expect("c4");
        assert_eq!(c4.parent_item_id.as_deref(), Some("f1"), "into c2's folder");
        assert_eq!(order_below(&items, "c4", "c4"), None);
    }

    #[test]
    fn a_title_per_kind() {
        assert_eq!(settings_title(Some(Kind::Folder)), "Folder settings");
        assert_eq!(settings_title(Some(Kind::Spacer)), "Spacer settings");
        assert_eq!(settings_title(None), "Settings");
    }

    #[test]
    fn the_wire_names_are_camel_case() {
        let raw = serde_json::json!({
            "id": "x", "kind": "folder", "position": 10, "label": "Games"
        });
        let item: Item = serde_json::from_value(raw).expect("an item");
        assert_eq!(item.kind, Kind::Folder);
        assert_eq!(item.label.as_deref(), Some("Games"));

        let raw = serde_json::json!({
            "id": "y", "kind": "channel", "channelId": "c", "parentItemId": "x"
        });
        let item: Item = serde_json::from_value(raw).expect("an item");
        assert_eq!(item.channel_id.as_deref(), Some("c"));
        assert_eq!(item.parent_item_id.as_deref(), Some("x"));
        assert_eq!(item.position, None, "absent is nought when it is read");
    }
}
