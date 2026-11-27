//! A prefix, a word, and the rest of the line. Anything wanting flags or quoting parses
//! `rest` itself.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandOptions {
    /// One line, for the help listing.
    pub description: Option<String>,
    /// What the bot needs before the command is worth offering. About the bot, not the person.
    pub requires: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedCommand {
    pub name: String,
    pub rest: String,
}

/// Which command a message invokes, if any. Case-insensitive on the command word.
pub fn parse_command(text: &str, prefix: &str) -> Option<ParsedCommand> {
    if prefix.is_empty() {
        return None;
    }
    let body = text.strip_prefix(prefix)?.trim();
    let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
    if name_end == 0 {
        return None;
    }
    Some(ParsedCommand { name: body[..name_end].to_lowercase(), rest: body[name_end..].trim().to_string() })
}

pub fn split_args(rest: &str) -> Vec<String> {
    rest.split_whitespace().map(String::from).collect()
}

/// The default `help`. Commands the bot lacks the permissions for are left out.
pub fn build_help_text<'a>(
    commands: impl IntoIterator<Item = (&'a str, &'a CommandOptions)>,
    prefix: &str,
    can: impl Fn(&str) -> bool,
) -> String {
    let usable: Vec<String> = commands
        .into_iter()
        .filter(|(_, o)| o.requires.iter().all(|p| can(p)))
        .map(|(name, o)| match &o.description {
            Some(d) if !d.is_empty() => format!("`{prefix}{name}` — {d}"),
            _ => format!("`{prefix}{name}`"),
        })
        .collect();
    if usable.is_empty() {
        return "Nothing I can do here.".into();
    }
    usable.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(name: &str, rest: &str) -> Option<ParsedCommand> {
        Some(ParsedCommand { name: name.into(), rest: rest.into() })
    }

    #[test]
    fn takes_the_first_word_after_the_prefix() {
        assert_eq!(parse_command("!ping", "!"), parsed("ping", ""));
        assert_eq!(parse_command("!say hello there", "!"), parsed("say", "hello there"));
    }

    #[test]
    fn is_case_insensitive_on_the_name() {
        assert_eq!(parse_command("!HELP", "!").unwrap().name, "help");
    }

    #[test]
    fn ignores_anything_that_is_not_a_command() {
        for text in ["hello", "", "  ", "?ping", "! ", "!"] {
            assert_eq!(parse_command(text, "!"), None, "{text:?}");
        }
    }

    #[test]
    fn treats_an_empty_prefix_as_the_router_being_off() {
        assert_eq!(parse_command("ping", ""), None);
    }

    #[test]
    fn keeps_newlines_in_the_rest() {
        assert_eq!(parse_command("!note first\nsecond", "!").unwrap().rest, "first\nsecond");
    }

    #[test]
    fn handles_a_multi_character_prefix() {
        assert_eq!(parse_command("gryt: ping now", "gryt:"), parsed("ping", "now"));
    }

    #[test]
    fn splitting_drops_the_empties() {
        assert_eq!(split_args("  a   b  "), ["a", "b"]);
        assert!(split_args("").is_empty());
    }

    fn listing() -> Vec<(&'static str, CommandOptions)> {
        let opt = |d: &str, r: &[&str]| CommandOptions { description: Some(d.into()), requires: r.iter().map(|s| s.to_string()).collect() };
        vec![
            ("ping", opt("Check I am alive", &[])),
            ("say", opt("Repeat something", &["send_messages"])),
            ("purge", opt("Delete messages", &["manage_messages"])),
        ]
    }

    #[test]
    fn help_leaves_out_what_the_bot_cannot_do_here() {
        let commands = listing();
        let text = build_help_text(commands.iter().map(|(n, o)| (*n, o)), "!", |p| p == "send_messages");
        assert_eq!(text, "`!ping` — Check I am alive\n`!say` — Repeat something");
    }

    #[test]
    fn help_says_so_when_there_is_nothing_to_offer() {
        let commands = listing();
        let text = build_help_text(commands[1..].iter().map(|(n, o)| (*n, o)), "!", |_| false);
        assert_eq!(text, "Nothing I can do here.");
    }
}
