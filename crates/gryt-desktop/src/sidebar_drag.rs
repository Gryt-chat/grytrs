use gpui::{prelude::*, px};
use crate::theme::{rgb};
use gryt_core::sidebar as sb;

use crate::{theme as t, Shared};

#[derive(Clone, Debug, PartialEq)]
pub struct FolderMove {
    pub order: Vec<serde_json::Value>,
    pub item_id: String,
    pub channel_id: String,
    pub folder_id: String,
    pub from: Option<String>,
    pub asking: bool,
    // The list as it was, for when the move is called off.
    pub before: Vec<sb::Item>,
}

pub const LIST: &str = "channels";

// The row lifted out of the list, over the ones it passes.
pub fn lift(d: gpui::Div) -> gpui::Div {
    d.rounded(px(t::radius_control())).bg(rgb(t::NEUTRAL_3)).shadow_md()
}

// The folder a held channel would land in, so its row can step in or out before the drop.
pub fn pending_parent(view: &Shared, moved: &str, target: &str, dx: f32) -> Option<String> {
    let a = arranged(view, moved, target)?;
    sb::drop_parent(&a.order, moved, dx, &view.sidebar)
}

// The new order as if the server had already sent it back, so nothing jumps while it's asked.
pub fn apply(items: &mut Vec<sb::Item>, order: &[serde_json::Value]) {
    let place = |id: &str| order.iter().position(|e| e.get("itemId").and_then(serde_json::Value::as_str) == Some(id));
    for item in items.iter_mut() {
        let Some(at) = place(&item.id) else { continue };
        item.position = Some((at as i64 + 1) * 10);
        item.parent_item_id = order[at].get("parentItemId").and_then(serde_json::Value::as_str).map(str::to_string);
    }
    items.sort_by_key(|i| i.position.unwrap_or(i64::MAX));
}

struct Arranged {
    rows: Vec<sb::Row>,
    order: Vec<sb::Item>,
    hiding: Option<Vec<String>>,
}

fn arranged(view: &Shared, moved: &str, target: &str) -> Option<Arranged> {
    let items = &view.sidebar;
    let hiding = crate::notify_prefs::hidden_rows(view, items).map(|(gone, _)| gone.into_iter().collect::<Vec<String>>());
    let shown: Vec<sb::Item> = match &hiding {
        Some(gone) => items.iter().filter(|i| !gone.contains(&i.id)).cloned().collect(),
        None => items.clone(),
    };
    let rows = sb::flatten(&shown, &view.collapsed, false);
    let folder = items.iter().find(|i| i.id == moved).is_some_and(|i| i.kind == sb::Kind::Folder);
    let children = if folder { sb::folder_children(&rows, moved) } else { Vec::new() };
    let mut order: Vec<sb::Item> = rows.iter().map(|r| r.item.clone()).filter(|i| !children.iter().any(|c| c.id == i.id)).collect();
    let from = order.iter().position(|i| i.id == moved)?;
    let to = order.iter().position(|i| i.id == target)?;
    let item = order.remove(from);
    order.insert(to, item);
    if folder && !children.is_empty() {
        order = sb::regroup_folder(&order, moved, &children);
    }
    Some(Arranged { rows, order, hiding })
}

pub fn plan(view: &Shared, moved: &str, target: &str, dx: f32) -> Option<(Vec<serde_json::Value>, Option<String>)> {
    let items = &view.sidebar;
    let Arranged { rows, order, hiding } = arranged(view, moved, target)?;
    let parent = sb::drop_parent(&order, moved, dx, items);
    let ids: Vec<String> = order.iter().map(|i| i.id.clone()).collect();
    if !sb::order_changed(&rows, &ids, moved, parent.as_deref()) {
        return None;
    }
    let full = match &hiding {
        Some(gone) => {
            let before: Vec<sb::Item> = sb::flatten(items, &view.collapsed, false).into_iter().map(|r| r.item).collect();
            sb::restore_hidden_rows(&order, &before, gone, moved)
        }
        None => order,
    };
    let payload = sb::reorder_payload(&full, items, moved, parent.as_deref());
    Some((payload.into_iter().map(|e| serde_json::json!({ "itemId": e.item_id, "parentItemId": e.parent_item_id })).collect(), parent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_order_shows_before_the_server_answers() {
        let item = |id: &str, position, parent: Option<&str>| sb::Item { id: id.into(), kind: sb::Kind::Channel, position: Some(position), channel_id: None, spacer_height: None, label: None, parent_item_id: parent.map(str::to_string) };
        let mut items = vec![item("a", 10, None), item("b", 20, Some("f")), item("c", 30, None)];
        apply(&mut items, &[serde_json::json!({ "itemId": "c", "parentItemId": "f" }), serde_json::json!({ "itemId": "b", "parentItemId": null }), serde_json::json!({ "itemId": "a", "parentItemId": null })]);
        assert_eq!(items.iter().map(|i| (i.id.as_str(), i.parent_item_id.as_deref())).collect::<Vec<_>>(), [("c", Some("f")), ("b", None), ("a", None)]);
    }
}
