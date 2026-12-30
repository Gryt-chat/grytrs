use gryt_core::lang::tr;
use gryt_core::trf;
use gryt_core::session::Command;
use gryt_core::sidebar::Kind;
use gryt_session::state::ServerState;
use serde_json::{json, Value};

use crate::moderation_pages::{act, cards, page};
use crate::settings_form::{note, pick, section, typed};
use crate::sidebar;

pub const COMMANDS: &[&str] = &["folder_new", "folder_name", "folder_place", "folder_delete"];
const TOP: &str = "top";

pub fn view(st: &ServerState) -> Value {
    let folders: Vec<(String, String)> = st.sidebar.iter().filter(|i| i.kind == Kind::Folder).map(|i| (i.id.clone(), i.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| "Folder".into()))).collect();
    let mut list = vec![json!({ "id": "new", "title": tr("Folders"), "chips": [], "lines": [], "actions": [act(tr("New folder"), false, json!({ "type": "folder_new" }), None)] })];
    list.extend(folders.iter().map(|(id, name)| {
        let mut field = typed("text", &format!("name-{id}"), tr("Name"), name, tr("Folder"));
        field["command"] = json!({ "type": "folder_name", "id": id });
        let permissions = act(tr("Permissions"), false, json!({ "type": "scope", "id": id, "label": name }), None);
        let confirm = (trf!("Delete {name}?", name), tr("The channels in it stay.").to_string(), tr("Delete"));
        json!({ "id": id, "title": name, "chips": [], "lines": [], "parts": [field], "actions": [permissions, act(tr("Delete"), true, json!({ "type": "folder_delete", "id": id }), Some(confirm))] })
    }));
    let places = || std::iter::once((TOP.to_string(), tr("Not in a folder").to_string())).chain(folders.iter().cloned());
    let channels: Vec<Value> = gryt_core::sidebar::flatten(&st.sidebar, &[], false)
        .into_iter()
        .filter(|r| r.item.kind == Kind::Channel)
        .filter_map(|r| {
            let name = &st.channels.iter().find(|c| Some(&c.id) == r.item.channel_id.as_ref())?.name;
            let mut place = pick(&r.item.id, name, r.item.parent_item_id.as_deref().unwrap_or(TOP), places());
            place["command"] = json!({ "type": "folder_place", "id": r.item.id });
            Some(place)
        })
        .collect();
    let mut sections = vec![cards("", list)];
    if !folders.is_empty() && !channels.is_empty() {
        sections.push(section(tr("Channels"), std::iter::once(note(tr("A channel can follow its folder's permissions, so check them after moving it."))).chain(channels).collect()));
    }
    page("folders", sections, None)
}

pub fn change(st: &ServerState, command: &Value) -> Option<Command> {
    let (id, value) = (command["id"].as_str(), command["value"].as_str());
    let edit = match command["type"].as_str()? {
        "folder_new" => {
            let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
            json!({ "type": "folder_save", "id": format!("sb_fold_{}", gryt_core::bug_report::uuid_v4(random)), "label": tr("New folder"), "new": true })
        }
        "folder_name" => json!({ "type": "folder_save", "id": id?, "label": value? }),
        "folder_place" => json!({ "type": "folder_move", "id": id?, "parent": value.filter(|v| *v != TOP) }),
        "folder_delete" => return st.sidebar.iter().find(|i| i.kind == Kind::Folder && sidebar::can_move(st) && Some(i.id.as_str()) == id).map(|i| Command::SidebarItemDelete { item_id: i.id.clone() }),
        _ => return None,
    };
    sidebar::edit(st, &edit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::sidebar::Item;

    #[test]
    fn a_folder_is_made_named_filled_and_deleted_by_whoever_may_move_things() {
        let item = |id: &str, kind, position| Item { id: id.into(), kind, position: Some(position), channel_id: (kind == Kind::Channel).then(|| id.into()), spacer_height: None, label: None, parent_item_id: None };
        let mut st = ServerState { is_owner: true, sidebar: vec![item("a", Kind::Channel, 0), item("f", Kind::Folder, 1)], ..Default::default() };
        st.apply_channels(vec![serde_json::from_value(json!({ "id": "a", "name": "general", "type": "text" })).unwrap()]);
        let shown = view(&st)["page"]["sections"].clone();
        assert_eq!((shown[0]["cards"][1]["title"].as_str(), shown[1]["parts"][1]["value"].as_str()), (Some("Folder"), Some(TOP)));
        let mut place = shown[1]["parts"][1]["command"].clone();
        place["value"] = json!("f");
        assert!(matches!(change(&st, &place), Some(Command::SidebarReorder(order)) if order.iter().any(|o| o["itemId"] == "a" && o["parentItemId"] == "f")));
        assert!(matches!(change(&st, &json!({ "type": "folder_new" })), Some(Command::SaveSidebarItem { item_id, .. }) if item_id.starts_with("sb_fold_")));
        assert!(matches!(change(&st, &json!({ "type": "folder_name", "id": "f", "value": "Lamps" })), Some(Command::SaveSidebarItem { label: Some(l), .. }) if l == "Lamps"));
        let delete = json!({ "type": "folder_delete", "id": "f" });
        assert!(matches!(change(&st, &delete), Some(Command::SidebarItemDelete { .. })));
        assert!(change(&st, &json!({ "type": "folder_delete", "id": "a" })).is_none());
        (st.is_owner, st.permissions_known, st.catalogue) = (false, true, vec!["manage_sidebar".into()]);
        assert!(change(&st, &delete).is_none() && change(&st, &place).is_none());
    }
}
