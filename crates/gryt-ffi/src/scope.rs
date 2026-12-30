use gryt_core::trn;
use gryt_core::lang::tr;
use gryt_core::trf;
use gryt_core::permission_labels::label_for;
use gryt_core::scope::{self, Cell, Effect, Rule};
use gryt_core::session::Command;
use gryt_session::state::{ScopePicker, ServerState};
use serde_json::{json, Value};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub const COMMANDS: &[&str] = &["scope_open", "scope_choose", "scope_role", "scope_cell", "scope_save", "scope_follow"];

// The phone app's own wording, which differs from the desktop's scope::channel_line.
fn describe_rules(rules: &[Rule], name: impl Fn(&str) -> String) -> String {
    if rules.is_empty() {
        return tr("Changes nothing yet.").into();
    }
    let hidden: Vec<String> = rules.iter().filter(|r| r.permission == "read_messages" && r.effect == Effect::Deny).map(|r| name(&r.role_id)).collect();
    let others = rules.iter().filter(|r| r.permission != "read_messages").count();
    let list = match hidden.as_slice() {
        [] => return trn!(others, "{count} change to what roles can do.", "{count} changes to what roles can do."),
        names => gryt_core::lang::list(names),
    };
    if others == 0 {
        return trf!("{roles} cannot see the channel at all.", roles = list);
    }
    trn!(others, "{roles} cannot see the channel at all, and {count} other change.", "{roles} cannot see the channel at all, and {count} other changes.", roles = list)
}

fn same_rules(a: &[Rule], b: &[Rule]) -> bool {
    a.len() == b.len() && b.iter().all(|r| a.contains(r))
}

pub fn view(st: &ServerState) -> Value {
    let s = &st.scope;
    let mut roles = st.tpl_roles.clone();
    roles.sort_by_key(|r| r.rank);
    let role = roles.iter().find(|r| s.role.as_deref() == Some(r.id.as_str())).or(roles.first());
    let name = |id: &str| roles.iter().find(|r| r.id == id).map_or(id.to_string(), |r| r.name.clone());
    let template_name = |id: &str| st.tpl_list.iter().find(|t| t.id == id).and_then(|t| t.name.clone()).or_else(|| s.templates.iter().find(|t| t.0 == id).and_then(|t| t.1.clone()));
    let option = |value: &str, label: &str, hint: String| json!({ "value": value, "label": label, "hint": hint, "selected": s.choice == value });
    let mut options = vec![option(scope::EVERYONE_VALUE, tr("Everyone"), tr("Anyone on the server can see and use this channel.").into())];
    for t in st.tpl_list.iter().filter(|t| t.name.is_some()) {
        let hint = match t.channel_count {
            ..=1 => tr("A shared template.").to_string(),
            n => trn!(n - 1, "Shared with {count} other channel.", "Shared with {count} other channels."),
        };
        options.push(option(&t.id, t.name.as_deref().unwrap_or_default(), hint));
    }
    options.push(option(scope::CUSTOM_VALUE, tr("Custom"), tr("Rules for this channel only.").into()));
    let line = match scope::choice_from_value(&s.choice) {
        scope::Choice::Everyone => tr("Everyone on the server can see and use this channel.").to_string(),
        scope::Choice::Template(id) => template_name(&id).map_or(tr("Follows a template.").into(), |n| trf!("Follows the {template} template. Changing it there changes every channel on it.", template = n)),
        scope::Choice::Custom => describe_rules(&s.rules, name),
    };
    let folder_note = s.folder.as_ref().map(|(_, n)| match s.follows_folder {
        false => scope::folder_follow_note(n.as_deref()),
        true => match n.as_deref().filter(|n| !n.is_empty()) {
            Some(folder) => trf!("Follows the {folder} folder. Pick something here to give this channel its own permissions, or open the folder in Server settings to change its permissions instead.", folder),
            None => tr("Follows its folder. Pick something here to give this channel its own permissions, or open the folder in Server settings to change its permissions instead.").into(),
        },
    });
    let rows: Vec<Value> = role.map(|r| s.permissions.iter().map(|p| {
        let state = match scope::cell_state(&s.rules, &r.id, p) { Cell::Inherit => "inherit", Cell::Allow => "allow", Cell::Deny => "deny" };
        json!({ "permission": p, "label": label_for(p), "state": state, "inherited": r.permissions.contains(p) })
    }).collect()).unwrap_or_default();
    let unchanged = s.choice == s.saved_choice && (s.choice != scope::CUSTOM_VALUE || same_rules(&s.rules, &s.saved_rules));
    json!({
        "type": "scope", "channel_id": (!s.editing_folder).then_some(&s.about), "folder_id": s.editing_folder.then_some(&s.about), "loading": s.loading, "saving": s.saving, "unchanged": unchanged,
        "folder_note": folder_note, "can_follow": s.folder.is_some() && !s.follows_folder,
        "options": options, "line": line, "custom": s.choice == scope::CUSTOM_VALUE,
        "roles": roles.iter().map(|r| json!({ "id": r.id, "name": r.name, "selected": role.is_some_and(|x| x.id == r.id) })).collect::<Vec<_>>(),
        "rows": rows,
    })
}

pub fn handle(commands: &UnboundedSender<Command>, state: &Mutex<ServerState>, command: &Value) -> Option<Value> {
    let mut st = state.lock().expect("state");
    let text = |k: &str| command[k].as_str().map(str::to_string);
    let send = |c: Command| {
        let _ = commands.send(c);
    };
    match command["type"].as_str() {
        Some("scope_open") => {
            let folder_id = text("folder_id");
            let channel_id = text("channel_id");
            if folder_id.is_some() == channel_id.is_some() { return None; }
            if folder_id.is_some() && !super::sidebar::can_manage(&st) { return None; }
            let id = folder_id.clone().or_else(|| channel_id.clone())?;
            st.scope = ScopePicker { editing_folder: folder_id.is_some(), loading: true, about: Some(id.clone()), choice: scope::EVERYONE_VALUE.into(), saved_choice: scope::EVERYONE_VALUE.into(), ..Default::default() };
            send(Command::GetScope { channel_id, folder_id });
            if st.can("manage_roles") {
                send(Command::ListRoleDefinitions);
                send(Command::ListTemplates);
            }
        }
        Some("scope_choose") => st.scope.choice = text("value")?,
        Some("scope_role") => st.scope.role = text("role_id"),
        Some("scope_cell") => {
            let (role, permission) = (text("role_id")?, text("permission")?);
            let next = scope::next_cell(scope::cell_state(&st.scope.rules, &role, &permission));
            st.scope.rules = scope::with_cell(&st.scope.rules, &role, &permission, next);
        }
        Some("scope_save") => {
            if st.scope.editing_folder && !super::sidebar::can_manage(&st) { return None; }
            let s = &mut st.scope;
            if s.loading || s.saving { return None; }
            let payload = scope::set_payload(&scope::choice_from_value(&s.choice), &s.rules);
            s.saving = true;
            let id = s.about.clone()?;
            let (channel_id, folder_id) = if s.editing_folder { (None, Some(id)) } else { (Some(id), None) };
            send(Command::SetScope { channel_id, folder_id, payload });
        }
        _ => {
            if st.scope.editing_folder { return None; }
            st.scope.saving = true;
            send(Command::FollowFolder { channel_id: st.scope.about.clone()? });
        }
    }
    Some(view(&st))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::protocol::ScopeState;
    use gryt_session::state::TemplateRole;

    #[test]
    fn folder_scope_never_writes_a_channel() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let state = Mutex::new(ServerState::default());
        state.lock().unwrap().is_owner = true;
        handle(&tx, &state, &json!({"type":"scope_open", "folder_id":"f"}));
        assert!(matches!(rx.try_recv(), Ok(Command::GetScope { folder_id: Some(id), channel_id: None }) if id == "f"));
        state.lock().unwrap().apply_scope(ScopeState { folder_id: Some("f".into()), ..Default::default() }, Some("f".into()));
        while rx.try_recv().is_ok() {}
        handle(&tx, &state, &json!({"type":"scope_follow"}));
        handle(&tx, &state, &json!({"type":"scope_save"}));
        assert!(matches!(rx.try_recv(), Ok(Command::SetScope { folder_id: Some(id), channel_id: None, .. }) if id == "f"));
    }

    #[test]
    fn the_draft_cycles_cells_and_saves_custom_rules() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let state = Mutex::new(ServerState::default());
        handle(&tx, &state, &json!({ "type": "scope_open", "channel_id": "c" }));
        assert!(matches!(rx.try_recv(), Ok(Command::GetScope { .. })));
        {
            let mut st = state.lock().unwrap();
            st.tpl_roles = vec![TemplateRole { id: "mod".into(), name: "Mod".into(), rank: 5, permissions: vec![] }, TemplateRole { id: "member".into(), name: "Member".into(), rank: 1, permissions: vec!["read_messages".into()] }];
            let answer = ScopeState { channel_id: Some("c".into()), permissions: vec!["read_messages".into()], ..Default::default() };
            st.apply_scope(answer, Some("c".into()));
        }
        let v = handle(&tx, &state, &json!({ "type": "scope_choose", "value": "custom" })).unwrap();
        assert_eq!((v["unchanged"].clone(), v["line"].clone()), (json!(false), json!("Changes nothing yet.")));
        assert_eq!(v["rows"][0], json!({ "permission": "read_messages", "label": "Read messages", "state": "inherit", "inherited": true }));
        let v = handle(&tx, &state, &json!({ "type": "scope_cell", "role_id": "member", "permission": "read_messages" })).unwrap();
        assert_eq!(v["line"], "Member cannot see the channel at all.");
        handle(&tx, &state, &json!({ "type": "scope_save" }));
        let Some(Command::SetScope { channel_id, payload, .. }) = std::iter::from_fn(|| rx.try_recv().ok()).last() else { panic!("no save") };
        assert_eq!(channel_id.as_deref(), Some("c"));
        assert_eq!(payload["rules"][0]["effect"], "deny");
    }
}
