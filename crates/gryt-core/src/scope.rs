//! `permissions/channelRules.ts` and `permissions/folderRules.ts` from
//! `@gryt/core`, plus the two sentences the client keeps beside them.
//!
//! Inherit is the absence of a row, so a cell has three states and only two
//! are ever written.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Allow,
    Deny,
}

/// What one cell in the matrix is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Inherit,
    Allow,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(rename = "roleId")]
    pub role_id: String,
    pub permission: String,
    pub effect: Effect,
}

/// The dropdown value that means "this channel has its own rules".
pub const CUSTOM_VALUE: &str = "custom";

/// "no rules at all". A word rather than an empty string: the `Select` reads
/// `""` as "nothing chosen" and paints its placeholder over the label.
pub const EVERYONE_VALUE: &str = "everyone";

/// "whatever the folder says", for a channel inside one.
pub const FOLLOW_FOLDER_VALUE: &str = "follow-folder";

/// `cellState`. The TypeScript keys a map on NUL; a linear find over a
/// handful of rules is the same answer without the key.
pub fn cell_state(rules: &[Rule], role_id: &str, permission: &str) -> Cell {
    match rules
        .iter()
        .find(|r| r.role_id == role_id && r.permission == permission)
    {
        Some(r) if r.effect == Effect::Allow => Cell::Allow,
        Some(_) => Cell::Deny,
        None => Cell::Inherit,
    }
}

/// `nextCellState`: inherit, deny, allow, inherit. Deny first, because
/// taking something away is what people open this to do.
pub fn next_cell(current: Cell) -> Cell {
    match current {
        Cell::Inherit => Cell::Deny,
        Cell::Deny => Cell::Allow,
        Cell::Allow => Cell::Inherit,
    }
}

/// `withCell`: set one cell, dropping the row entirely when it goes back to
/// inherit.
pub fn with_cell(rules: &[Rule], role_id: &str, permission: &str, state: Cell) -> Vec<Rule> {
    let mut out: Vec<Rule> = rules
        .iter()
        .filter(|r| !(r.role_id == role_id && r.permission == permission))
        .cloned()
        .collect();
    match state {
        Cell::Inherit => out,
        Cell::Allow | Cell::Deny => {
            out.push(Rule {
                role_id: role_id.to_string(),
                permission: permission.to_string(),
                effect: if state == Cell::Allow { Effect::Allow } else { Effect::Deny },
            });
            out
        }
    }
}

/// The choice in the dropdown, before any matrix is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Everyone,
    Template(String),
    Custom,
}

/// `scopeChoiceValue`: which value a channel is showing. A scope that is not
/// a template is this channel's own, which is Custom; no scope at all is
/// Everyone.
pub fn choice_value(scope_id: Option<&str>, is_template: bool) -> String {
    match scope_id {
        None => EVERYONE_VALUE.to_string(),
        Some(id) if is_template => id.to_string(),
        Some(_) => CUSTOM_VALUE.to_string(),
    }
}

/// `scopeChoiceFromValue`.
pub fn choice_from_value(value: &str) -> Choice {
    match value {
        CUSTOM_VALUE => Choice::Custom,
        EVERYONE_VALUE | "" => Choice::Everyone,
        id => Choice::Template(id.to_string()),
    }
}

/// `scopeSetPayload`. A template deliberately carries no rules: editing one
/// from a channel would change every other channel using it.
pub fn set_payload(choice: &Choice, rules: &[Rule]) -> serde_json::Value {
    match choice {
        Choice::Custom => serde_json::json!({ "custom": true, "rules": rules }),
        Choice::Template(id) => serde_json::json!({ "templateId": id }),
        Choice::Everyone => serde_json::json!({ "templateId": serde_json::Value::Null }),
    }
}

/// `scopeOptions`: Everyone, then each template, then Custom. Custom last,
/// because it is the escape hatch and reaching for it is the uncommon choice.
pub fn options(templates: &[(String, Option<String>)]) -> Vec<(String, String)> {
    let mut out = vec![("Everyone".to_string(), EVERYONE_VALUE.to_string())];
    for (id, name) in templates {
        if let Some(name) = name {
            out.push((name.clone(), id.clone()));
        }
    }
    out.push(("Custom\u{2026}".to_string(), CUSTOM_VALUE.to_string()));
    out
}

/// "a, b and c", which both descriptions use for the roles shut out.
fn listed(names: &[String]) -> String {
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        n => format!("{} and {}", names[..n - 1].join(", "), names[n - 1]),
    }
}

fn hidden_and_others(rules: &[Rule], role_names: &[(String, String)]) -> (Vec<String>, usize) {
    let name_of = |id: &str| -> String {
        role_names
            .iter()
            .find(|(role, _)| role == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let hidden: Vec<String> = rules
        .iter()
        .filter(|r| r.permission == "read_messages" && r.effect == Effect::Deny)
        .map(|r| name_of(&r.role_id))
        .collect();
    let others = rules.iter().filter(|r| r.permission != "read_messages").count();
    (hidden, others)
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// `describeRules`. Reading is called out on its own: a role denied
/// `read_messages` is shown nothing at all rather than a locked channel.
pub fn describe_rules(rules: &[Rule], role_names: &[(String, String)]) -> String {
    if rules.is_empty() {
        return "Everyone on the server can see and use this channel.".into();
    }
    let (hidden, others) = hidden_and_others(rules, role_names);
    if hidden.is_empty() {
        return format!(
            "{others} change{} to what roles can do here.",
            plural(others)
        );
    }
    let rest = if others > 0 {
        format!(", and {others} other change{}", plural(others))
    } else {
        String::new()
    };
    format!("{} will not see this channel at all{rest}.", listed(&hidden))
}

/// `describeFolderRules`: reading denied here hides the folder along with
/// every channel in it that follows it.
pub fn describe_folder_rules(rules: &[Rule], role_names: &[(String, String)]) -> String {
    if rules.is_empty() {
        return "Everyone on the server can see and use the channels in this folder.".into();
    }
    let (hidden, others) = hidden_and_others(rules, role_names);
    if hidden.is_empty() {
        return format!(
            "{others} change{} to what roles can do in this folder's channels.",
            plural(others)
        );
    }
    let rest = if others > 0 {
        format!(", and {others} other change{}", plural(others))
    } else {
        String::new()
    };
    format!(
        "{} won't see this folder or anything in it{rest}.",
        listed(&hidden)
    )
}

/// `folderPhrase`: "the X folder", or "its folder" when nothing is named.
pub fn folder_phrase(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("the {name} folder"),
        None => "its folder".to_string(),
    }
}

/// `folderFollowNote`: shown once a channel has permissions of its own.
pub fn folder_follow_note(name: Option<&str>) -> String {
    format!("Has its own permissions instead of {}'s.", folder_phrase(name))
}

/// `followFolderLabel`: the first option in a folder's channel's picker.
pub fn follow_folder_label(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("Follow the {name} folder"),
        None => "Follow folder".to_string(),
    }
}

/// `folderMoveAction`: moving a channel into another folder. Follow when it has
/// no permissions of its own, ask when it has, nothing when there's nothing to decide.
pub fn folder_move_action(from: Option<&str>, to: Option<&str>, scope: Option<(Option<&str>, Option<bool>)>) -> &'static str {
    let from = from.filter(|f| !f.is_empty());
    let Some(to) = to.filter(|t| !t.is_empty()) else { return "none" };
    if Some(to) == from {
        return "none";
    }
    let Some((scope_id, Some(follows))) = scope else { return "none" };
    match from {
        // Following one folder already means following the next.
        Some(_) => if follows { "none" } else { "ask" },
        None => if scope_id.is_some_and(|s| !s.is_empty()) { "ask" } else { "follow" },
    }
}

/// `followingFolderDescription`. `template_name` is set when the folder uses
/// a template, and then its rules are not the point.
pub fn following_folder_description(
    folder_name: Option<&str>,
    rules: &[Rule],
    role_names: &[(String, String)],
    template_name: Option<&str>,
) -> String {
    let folder = match folder_name {
        Some(name) => format!("The {name} folder"),
        None => "Its folder".to_string(),
    };
    let lead = format!("{folder} decides who can use this channel.");
    match template_name {
        Some(name) => format!("{lead} It uses the {name} template."),
        None => format!("{lead} {}", describe_folder_rules(rules, role_names)),
    }
}

/// The sentence under a channel's dropdown, for whatever is picked.
pub fn channel_line(choice: &str, rules: &[Rule], role_names: &[(String, String)]) -> String {
    if choice == EVERYONE_VALUE {
        return "Everyone on the server can see and use this channel.".into();
    }
    if choice == CUSTOM_VALUE {
        return describe_rules(rules, role_names);
    }
    "Follows a template. Change it in server settings and every channel using it changes with it."
        .into()
}

/// The same for a folder.
pub fn folder_line(choice: &str, rules: &[Rule], role_names: &[(String, String)]) -> String {
    if choice == EVERYONE_VALUE {
        return "Everyone on the server can see and use the channels in this folder.".into();
    }
    if choice == CUSTOM_VALUE {
        return describe_folder_rules(rules, role_names);
    }
    "Uses a template. Edit it in server settings and everything using it changes too.".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(role: &str, permission: &str, effect: Effect) -> Rule {
        Rule {
            role_id: role.into(),
            permission: permission.into(),
            effect,
        }
    }

    fn names() -> Vec<(String, String)> {
        vec![
            ("r1".to_string(), "Guests".to_string()),
            ("r2".to_string(), "Members".to_string()),
            ("r3".to_string(), "Bots".to_string()),
        ]
    }

    #[test]
    fn a_cell_without_a_row_is_inheriting() {
        let rules = vec![rule("r1", "read_messages", Effect::Deny)];
        assert_eq!(cell_state(&rules, "r1", "read_messages"), Cell::Deny);
        assert_eq!(cell_state(&rules, "r1", "send_messages"), Cell::Inherit);
        assert_eq!(cell_state(&rules, "r2", "read_messages"), Cell::Inherit);
    }

    #[test]
    fn clicking_goes_round_with_deny_first() {
        assert_eq!(next_cell(Cell::Inherit), Cell::Deny);
        assert_eq!(next_cell(Cell::Deny), Cell::Allow);
        assert_eq!(next_cell(Cell::Allow), Cell::Inherit);
    }

    #[test]
    fn going_back_to_inherit_drops_the_row() {
        let rules = with_cell(&[], "r1", "send_messages", Cell::Deny);
        assert_eq!(rules.len(), 1);
        let rules = with_cell(&rules, "r1", "send_messages", Cell::Allow);
        assert_eq!(rules.len(), 1, "one row, not two");
        assert_eq!(rules[0].effect, Effect::Allow);
        let rules = with_cell(&rules, "r1", "send_messages", Cell::Inherit);
        assert!(rules.is_empty());
    }

    #[test]
    fn a_scope_that_is_not_a_template_is_custom() {
        assert_eq!(choice_value(None, false), EVERYONE_VALUE);
        assert_eq!(choice_value(Some("sc1"), true), "sc1");
        assert_eq!(choice_value(Some("sc1"), false), CUSTOM_VALUE);
        assert_eq!(choice_from_value("custom"), Choice::Custom);
        assert_eq!(choice_from_value(""), Choice::Everyone);
        assert_eq!(choice_from_value("sc1"), Choice::Template("sc1".into()));
    }

    #[test]
    fn a_template_carries_no_rules() {
        let rules = vec![rule("r1", "read_messages", Effect::Deny)];
        let sent = set_payload(&Choice::Template("sc1".into()), &rules);
        assert_eq!(sent["templateId"], "sc1");
        assert!(sent.get("rules").is_none(), "editing one would change every channel");

        let sent = set_payload(&Choice::Custom, &rules);
        assert_eq!(sent["custom"], true);
        assert_eq!(sent["rules"][0]["roleId"], "r1");
        assert_eq!(sent["rules"][0]["effect"], "deny");

        let sent = set_payload(&Choice::Everyone, &rules);
        assert!(sent["templateId"].is_null());
    }

    #[test]
    fn custom_is_last_and_a_nameless_template_is_left_out() {
        let out = options(&[
            ("t1".into(), Some("Staff only".into())),
            ("t2".into(), None),
        ]);
        let values: Vec<&str> = out.iter().map(|(_, v)| v.as_str()).collect();
        assert_eq!(values, ["everyone", "t1", "custom"]);
        assert_eq!(out[2].0, "Custom\u{2026}");
    }

    #[test]
    fn reading_denied_is_called_out_on_its_own() {
        assert_eq!(
            describe_rules(&[], &names()),
            "Everyone on the server can see and use this channel."
        );
        let only_others = vec![rule("r1", "send_messages", Effect::Deny)];
        assert_eq!(
            describe_rules(&only_others, &names()),
            "1 change to what roles can do here."
        );
        let one = vec![rule("r1", "read_messages", Effect::Deny)];
        assert_eq!(
            describe_rules(&one, &names()),
            "Guests will not see this channel at all."
        );
        let mixed = vec![
            rule("r1", "read_messages", Effect::Deny),
            rule("r2", "read_messages", Effect::Deny),
            rule("r3", "send_messages", Effect::Deny),
        ];
        assert_eq!(
            describe_rules(&mixed, &names()),
            "Guests and Members will not see this channel at all, and 1 other change."
        );
    }

    #[test]
    fn three_roles_are_listed_with_a_comma_and_an_and() {
        let three = vec![
            rule("r1", "read_messages", Effect::Deny),
            rule("r2", "read_messages", Effect::Deny),
            rule("r3", "read_messages", Effect::Deny),
        ];
        assert_eq!(
            describe_rules(&three, &names()),
            "Guests, Members and Bots will not see this channel at all."
        );
    }

    #[test]
    fn an_allow_on_reading_is_not_hiding_anything() {
        let allow = vec![rule("r1", "read_messages", Effect::Allow)];
        assert_eq!(
            describe_rules(&allow, &names()),
            "0 changes to what roles can do here.",
            "read_messages is not counted among the others either"
        );
    }

    #[test]
    fn a_folder_hides_itself_along_with_its_channels() {
        let one = vec![rule("r1", "read_messages", Effect::Deny)];
        assert_eq!(
            describe_folder_rules(&one, &names()),
            "Guests won't see this folder or anything in it."
        );
        assert_eq!(
            describe_folder_rules(&[], &names()),
            "Everyone on the server can see and use the channels in this folder."
        );
    }

    #[test]
    fn an_unnamed_folder_is_its_folder() {
        assert_eq!(folder_phrase(Some("Games")), "the Games folder");
        assert_eq!(folder_phrase(None), "its folder");
        assert_eq!(
            folder_follow_note(Some("Games")),
            "Has its own permissions instead of the Games folder's."
        );
        assert_eq!(follow_folder_label(None), "Follow folder");
        assert_eq!(follow_folder_label(Some("Games")), "Follow the Games folder");
    }

    #[test]
    fn a_template_on_the_folder_makes_its_rules_beside_the_point() {
        let rules = vec![rule("r1", "read_messages", Effect::Deny)];
        assert_eq!(
            following_folder_description(Some("Games"), &rules, &names(), Some("Staff only")),
            "The Games folder decides who can use this channel. It uses the Staff only template."
        );
        assert_eq!(
            following_folder_description(None, &[], &names(), None),
            "Its folder decides who can use this channel. Everyone on the server can see and use the channels in this folder."
        );
    }

    #[test]
    fn the_line_under_the_dropdown_follows_the_choice() {
        assert!(channel_line(EVERYONE_VALUE, &[], &names()).starts_with("Everyone on the server"));
        assert!(channel_line("sc1", &[], &names()).starts_with("Follows a template."));
        assert!(folder_line("sc1", &[], &names()).starts_with("Uses a template."));
    }

    #[test]
    fn the_wire_names_a_rule_the_way_the_server_does() {
        let raw = serde_json::json!({
            "roleId": "r1", "permission": "read_messages", "effect": "deny"
        });
        let rule: Rule = serde_json::from_value(raw).expect("a rule");
        assert_eq!(rule.effect, Effect::Deny);
        assert_eq!(serde_json::to_value(&rule).expect("json")["roleId"], "r1");
    }
}
