use gryt_core::lang::tr;
use gryt_core::{invites::Definition, role_order, scope::Rule, session::Command, templates};
use gryt_session::state::ServerState;
use serde_json::{json, Value};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

fn allowed(st: &ServerState) -> bool {
    st.is_owner || (st.permissions_known && st.permissions.iter().any(|p| p == "manage_roles"))
}

fn editable(st: &ServerState, def: &Definition) -> bool {
    allowed(st) && !role_order::read_only(&def.id) &&
        (st.is_owner || st.role_defs.iter().any(|r| r.id == st.role && r.rank > def.rank))
}

pub fn roles(st: &ServerState) -> Vec<Value> {
    st.role_defs.iter().map(|r| json!({
        "id": r.id, "name": r.name, "rank": r.rank, "permissions": r.permissions,
        "editable": editable(st, r)
    })).collect()
}

pub fn templates_view(st: &ServerState) -> Value {
    let templates: Vec<_> = st.tpl_list.iter().map(|t| json!({
        "id": t.id, "name": t.name, "editable": allowed(st) && !t.is_system,
        "rules": t.rules, "channels": t.channel_count
    })).collect();
    json!({"type":"templates", "templates":templates, "permissions":st.tpl_permissions})
}

fn save_template(st: &ServerState, data: &Value) -> Option<Command> {
    let name = data["name"].as_str()?.trim();
    let id = data["id"].as_str()?;
    if !allowed(st) || name.is_empty() { return None; }
    let old: &[Rule] = if id == templates::NEW_TEMPLATE { &[] } else {
        let t = st.tpl_list.iter().find(|t| t.id == id && !t.is_system)?;
        if data["originalName"] != t.name.as_deref().unwrap_or_default() || data["original"] != json!(t.rules) { return None; }
        &t.rules
    };
    let rules: Vec<Rule> = serde_json::from_value(data["rules"].clone()).ok()?;
    for r in old.iter().chain(&rules) {
        if old.contains(r) == rules.contains(r) { continue; }
        if !st.tpl_permissions.contains(&r.permission) || !st.role_defs.iter().any(|d| d.id == r.role_id && editable(st, d)) { return None; }
    }
    Some(Command::SaveTemplate(templates::save_payload(id, name, &rules)))
}

pub fn handle(tx: &UnboundedSender<Command>, state: &Mutex<ServerState>, data: &Value) -> Option<Value> {
    let mut st = state.lock().expect("state");
    let error = || Some(json!({"type":"definition_error","message":tr("Unable to apply this edit. Refresh and check the name, permissions and role rank.")}));
    if !allowed(&st) { return error(); }
    let command = match data["type"].as_str()? {
        "definitions" => {
            st.scope = Default::default();
            let _ = tx.send(Command::ListRoleDefinitions);
            Some(Command::ListTemplates)
        }
        "save_template" => save_template(&st, data),
        _ => None,
    };
    if command.is_some_and(|c| tx.send(c).is_ok()) { None } else { error() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_ranks_and_system_templates_are_protected() {
        let mut st = ServerState::default();
        st.permissions_known = true;
        st.permissions.push("manage_roles".into());
        st.role = "mod".into();
        st.role_defs.push(Definition { id:"mod".into(), rank:10, ..Default::default() });
        assert!(!editable(&st, &st.role_defs[0]));
        st.tpl_list.push(templates::Template { id:"t".into(), is_system:true, ..Default::default() });
        let data = json!({"id":"t","name":"Changed","originalName":"","original":[],"rules":[]});
        assert!(save_template(&st, &data).is_none());
        st.tpl_list[0].is_system = false;
        assert!(matches!(save_template(&st, &data), Some(Command::SaveTemplate(_))));
    }
}
