//! `ServerPermissionTemplatesTab.tsx`: named sets of channel permissions that
//! several channels share.
//!
//! Needs `manage_roles` rather than `manage_channels`: a template is
//! server-wide policy. The matrix itself is `ChannelPermissionMatrix`, which
//! `scope.rs` already carries.

use serde::Deserialize;

use crate::scope::Rule;

/// One template, as `server:permissions:templates` carries it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Template {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    /// Built in, so it has no delete.
    #[serde(rename = "isSystem", default)]
    pub is_system: bool,
    #[serde(rename = "channelCount", default)]
    pub channel_count: i64,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// Marks a template that hasn't been saved yet, so it has no server id.
pub const NEW_TEMPLATE: &str = "__new__";

/// What the editor shows, and what to do with a fresh list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconcile {
    /// A new one is being written. The list doesn't touch it.
    KeepNew,
    /// The selected one is still there. Its name and rules replace whatever
    /// was being edited: two people's matrices merged is a policy neither
    /// of them chose.
    Replace { name: String, rules: Vec<Rule> },
    /// The selected one is gone, so the editor closes.
    Deselect,
    /// Nothing was selected.
    Nothing,
}

pub fn reconcile(selected: Option<&str>, templates: &[Template]) -> Reconcile {
    match selected {
        None => Reconcile::Nothing,
        Some(NEW_TEMPLATE) => Reconcile::KeepNew,
        Some(id) => match templates.iter().find(|t| t.id == id) {
            Some(t) => Reconcile::Replace {
                name: t.name.clone().unwrap_or_default(),
                rules: t.rules.clone(),
            },
            None => Reconcile::Deselect,
        },
    }
}

/// The line under each name. How many channels a change reaches, on the
/// row rather than behind a click.
pub fn usage_line(channel_count: i64) -> String {
    match channel_count {
        0 => "Not used by any channel yet".to_string(),
        1 => "Used by 1 channel".to_string(),
        n => format!("Used by {n} channels"),
    }
}

/// Said before the save rather than after. By the time it lands, anybody in
/// a voice room they can no longer see has already been removed. Only for a
/// saved template that channels use.
pub fn save_warning(is_new: bool, channel_count: i64) -> Option<String> {
    if is_new || channel_count <= 0 {
        return None;
    }
    Some(format!(
        "Saving changes {channel_count} channel{}. Anyone who loses access to one will be removed from its voice room.",
        if channel_count == 1 { "" } else { "s" }
    ))
}

/// Unlike the other tabs, a missing token reads as not connected too.
pub fn save_refusal(connected: bool, token: &str, name: &str) -> Option<&'static str> {
    if !connected || token.is_empty() {
        return Some(crate::moderation::NOT_CONNECTED);
    }
    if name.trim().is_empty() {
        return Some(NAME_FIRST);
    }
    None
}

/// What `server:permissions:template:save` is sent. The id is left out for
/// a new one so the server mints it; sending `__new__` would make a
/// template called that and keep reusing it. The rules go whole, because
/// the server deletes any it isn't sent.
pub fn save_payload(selected: &str, name: &str, rules: &[Rule]) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if selected != NEW_TEMPLATE {
        out.insert("templateId".into(), selected.into());
    }
    out.insert("name".into(), name.trim().into());
    out.insert("rules".into(), serde_json::to_value(rules).unwrap_or_default());
    serde_json::Value::Object(out)
}

/// The list is asked for again this long after a save or a delete.
pub const REFRESH_AFTER_MS: u64 = 400;

pub fn button_label(saving: bool, is_new: bool) -> &'static str {
    match (saving, is_new) {
        (true, _) => SAVING,
        (false, true) => CREATE,
        (false, false) => SAVE,
    }
}

pub const TITLE: &str = "Permission templates";
pub const INTRO: &str =
    "A named set of channel permissions. Change it here and every channel using it changes with it.";
pub const NONE_YET: &str = "No templates yet. Channels can still have their own permissions \u{2014} a template is for when several of them should match.";
pub const NAME: &str = "Name";
pub const NAME_PLACEHOLDER: &str = "Owners only";
pub const NAME_FIRST: &str = "Give the template a name first.";
pub const SAVING: &str = "Saving\u{2026}";
pub const CREATE: &str = "Create template";
pub const SAVE: &str = "Save template";
pub const CANCEL: &str = "Cancel";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scope::Effect;
    use serde_json::json;

    fn rule(role: &str, permission: &str) -> Rule {
        Rule { role_id: role.into(), permission: permission.into(), effect: Effect::Deny }
    }

    fn template(id: &str, name: &str, count: i64) -> Template {
        Template {
            id: id.into(),
            name: Some(name.into()),
            is_system: false,
            channel_count: count,
            rules: vec![rule("guest", "read_messages")],
        }
    }

    #[test]
    fn a_template_reads_the_wire_shape() {
        let t: Template = serde_json::from_value(json!({
            "id": "t1",
            "name": "Owners only",
            "isSystem": true,
            "channelCount": 3,
            "rules": [{ "roleId": "guest", "permission": "read_messages", "effect": "deny" }],
        }))
        .unwrap();
        assert!(t.is_system);
        assert_eq!(t.channel_count, 3);
        assert_eq!(t.rules.len(), 1);
    }

    #[test]
    fn a_new_template_survives_a_fresh_list() {
        assert_eq!(reconcile(Some(NEW_TEMPLATE), &[]), Reconcile::KeepNew);
    }

    #[test]
    fn a_fresh_list_replaces_what_was_being_edited() {
        // Merging two people's matrices is a policy neither chose.
        let list = vec![template("t1", "Owners only", 2)];
        assert_eq!(
            reconcile(Some("t1"), &list),
            Reconcile::Replace {
                name: "Owners only".into(),
                rules: vec![rule("guest", "read_messages")],
            }
        );
    }

    #[test]
    fn a_deleted_template_closes_the_editor() {
        let list = vec![template("t1", "Owners only", 2)];
        assert_eq!(reconcile(Some("t2"), &list), Reconcile::Deselect);
        assert_eq!(reconcile(None, &list), Reconcile::Nothing);
    }

    #[test]
    fn the_usage_line_counts_channels() {
        assert_eq!(usage_line(0), "Not used by any channel yet");
        assert_eq!(usage_line(1), "Used by 1 channel");
        assert_eq!(usage_line(4), "Used by 4 channels");
    }

    #[test]
    fn the_warning_only_shows_for_a_used_saved_template() {
        assert_eq!(save_warning(true, 3), None);
        assert_eq!(save_warning(false, 0), None);
        assert!(save_warning(false, 1).unwrap().starts_with("Saving changes 1 channel."));
        assert!(save_warning(false, 3).unwrap().starts_with("Saving changes 3 channels."));
    }

    #[test]
    fn a_missing_token_reads_as_not_connected() {
        assert_eq!(save_refusal(false, "t", "n"), Some(crate::moderation::NOT_CONNECTED));
        assert_eq!(save_refusal(true, "", "n"), Some(crate::moderation::NOT_CONNECTED));
        assert_eq!(save_refusal(true, "t", "  "), Some(NAME_FIRST));
        assert_eq!(save_refusal(true, "t", "n"), None);
    }

    #[test]
    fn a_new_template_is_saved_without_an_id() {
        let p = save_payload(NEW_TEMPLATE, " Owners only ", &[]);
        assert!(p.get("templateId").is_none());
        assert_eq!(p["name"], "Owners only");
        assert_eq!(p["rules"], json!([]));
    }

    #[test]
    fn a_saved_template_sends_its_id_and_every_rule() {
        let rules = vec![rule("guest", "read_messages"), rule("member", "send_messages")];
        let p = save_payload("t1", "Owners only", &rules);
        assert_eq!(p["templateId"], "t1");
        assert_eq!(p["rules"].as_array().unwrap().len(), 2);
        assert_eq!(p["rules"][0]["roleId"], "guest");
    }

    #[test]
    fn the_button_says_what_it_will_do() {
        assert_eq!(button_label(true, true), SAVING);
        assert_eq!(button_label(false, true), CREATE);
        assert_eq!(button_label(false, false), SAVE);
    }
}
