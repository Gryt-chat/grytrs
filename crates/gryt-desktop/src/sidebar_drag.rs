//! `ChannelList`'s drag to reorder, for whoever can manage channels. Gryt reorders under the
//! pointer as it moves; GPUI drops onto a row, so the row lands where that row was. Dragged
//! 24px or more to the right it joins the folder above, as `resolveDropParent` decides.

use gpui::{div, prelude::*, px, AnyElement, Context, Pixels, Render, Window};
use crate::theme::{rgb};
use gryt_core::sidebar as sb;

use crate::{theme as t, Client, Shared};

#[derive(Clone)]
pub struct Drag {
    pub id: String,
    pub label: String,
    pub start_x: Pixels,
}

/// What follows the pointer: the row's name at `whileDrag`'s 1.02 with its shadow.
pub struct Ghost {
    label: String,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py(px(6.0))
            .rounded(px(t::radius_md()))
            .bg(rgb(t::SURFACE_RAISED))
            .shadow_md()
            .text_size(px(t::TEXT_SM * 1.02))
            .text_color(rgb(t::TEXT))
            .child(self.label.clone())
    }
}

/// A drag that put a channel in another folder, waiting on the channel's scope or on the answer.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderMove {
    pub order: Vec<serde_json::Value>,
    pub item_id: String,
    pub channel_id: String,
    pub folder_id: String,
    pub from: Option<String>,
    /// True once the scope came back and said to ask.
    pub asking: bool,
}

/// Wraps a row so it can be picked up and dropped on.
pub fn wrap(row: AnyElement, item: &sb::Item, label: String, n: usize, cx: &mut Context<Client>) -> AnyElement {
    let (id, target) = (item.id.clone(), item.id.clone());
    div()
        .id(("sidebar-drag", n))
        .w_full()
        .child(row)
        .on_drag(Drag { id, label, start_x: px(0.0) }, |drag, _, window, cx| {
            let mut drag = drag.clone();
            drag.start_x = window.mouse_position().x;
            START_X.with(|s| s.set(f32::from(drag.start_x)));
            cx.new(|_| Ghost { label: drag.label })
        })
        .drag_over::<Drag>(|style, _, _, _| style.bg(rgb(t::NEUTRAL_4)).rounded(px(t::radius_md())))
        .on_drop(cx.listener(move |this, drag: &Drag, window, cx| {
            let dx = f32::from(window.mouse_position().x) - START_X.with(|s| s.get());
            this.drop_sidebar_item(&drag.id, &target, dx);
            cx.notify();
        }))
        .into_any_element()
}

thread_local! {
    static START_X: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
}

/// The order and folder after dropping `moved` on `target`: `handleDragEnd` over the drawn rows,
/// with the hidden ones put back. None when nothing changed.
pub fn plan(view: &Shared, moved: &str, target: &str, dx: f32) -> Option<(Vec<serde_json::Value>, Option<String>)> {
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
