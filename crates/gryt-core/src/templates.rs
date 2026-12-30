use crate::trn;
use crate::lang::{Msg, msg, tr};
use serde::Deserialize;

use crate::scope::Rule;

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Template {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(rename = "isSystem", default)]
    pub is_system: bool,
    #[serde(rename = "channelCount", default)]
    pub channel_count: i64,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

pub const NEW_TEMPLATE: &str = "__new__";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reconcile {
    KeepNew,
    Replace { name: String, rules: Vec<Rule> },
    Deselect,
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

pub fn usage_line(channel_count: i64) -> String {
    match channel_count {
        0 => tr("Not used by any channel yet").to_string(),
        n => trn!(n, "Used by {count} channel", "Used by {count} channels"),
    }
}

pub fn save_warning(is_new: bool, channel_count: i64) -> Option<String> {
    if is_new || channel_count <= 0 {
        return None;
    }
    Some(trn!(
        channel_count,
        "Saving changes {count} channel. Anyone who loses access to one will be removed from its voice room.",
        "Saving changes {count} channels. Anyone who loses access to one will be removed from its voice room."
    ))
}

pub fn save_refusal(connected: bool, token: &str, name: &str) -> Option<&'static str> {
    if !connected || token.is_empty() {
        return Some(tr(crate::moderation::NOT_CONNECTED));
    }
    if name.trim().is_empty() {
        return Some(tr(NAME_FIRST));
    }
    None
}

pub fn save_payload(selected: &str, name: &str, rules: &[Rule]) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    if selected != NEW_TEMPLATE {
        out.insert("templateId".into(), selected.into());
    }
    out.insert("name".into(), name.trim().into());
    out.insert("rules".into(), serde_json::to_value(rules).unwrap_or_default());
    serde_json::Value::Object(out)
}

pub const REFRESH_AFTER_MS: u64 = 400;

pub fn button_label(saving: bool, is_new: bool) -> &'static str {
    match (saving, is_new) {
        (true, _) => tr(SAVING),
        (false, true) => tr(CREATE),
        (false, false) => tr(SAVE),
    }
}

pub const TITLE: Msg = msg("Permission templates");
pub const INTRO: Msg =
    msg("A named set of channel permissions. Change it here and every channel using it changes with it.");
pub const NONE_YET: Msg = msg("No templates yet. Channels can still have their own permissions \u{2014} a template is for when several of them should match.");
pub const NAME: Msg = msg("Name");
pub const NAME_PLACEHOLDER: Msg = msg("Owners only");
pub const NAME_FIRST: Msg = msg("Give the template a name first.");
pub const SAVING: Msg = msg("Saving\u{2026}");
pub const CREATE: Msg = msg("Create template");
pub const SAVE: Msg = msg("Save template");
pub const CANCEL: Msg = msg("Cancel");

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
        assert_eq!(save_refusal(false, "t", "n"), Some(tr(crate::moderation::NOT_CONNECTED)));
        assert_eq!(save_refusal(true, "", "n"), Some(tr(crate::moderation::NOT_CONNECTED)));
        assert_eq!(save_refusal(true, "t", "  "), Some(tr(NAME_FIRST)));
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
        assert_eq!(button_label(true, true), tr(SAVING));
        assert_eq!(button_label(false, true), tr(CREATE));
        assert_eq!(button_label(false, false), tr(SAVE));
    }
}
