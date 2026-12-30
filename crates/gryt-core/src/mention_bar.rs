use crate::trn;
use crate::lang::{Msg, msg, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Member,
    Everyone,
    Here,
    Role,
    Channel,
}

#[derive(Debug, Clone)]
pub struct Candidate {
    pub name: String,
    pub id: String,
    pub kind: Kind,
    pub hint: Option<String>,
    pub tag: Option<String>,
    pub colour: Option<u32>,
}

impl Candidate {
    pub fn glyph(&self) -> String {
        match self.kind {
            Kind::Channel => "#".to_string(),
            Kind::Everyone | Kind::Here | Kind::Role => "@".to_string(),
            Kind::Member => self
                .name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_default(),
        }
    }

    pub fn label(&self) -> String {
        match self.kind {
            Kind::Everyone | Kind::Here | Kind::Role => format!("@{}", self.name),
            _ => self.name.clone(),
        }
    }

    pub fn insert(&self) -> String {
        match self.kind {
            Kind::Everyone => "@everyone ".to_string(),
            Kind::Here => "@here ".to_string(),
            Kind::Member => format!("[@{}](mention:{}) ", self.name, self.id),
            Kind::Role => format!("[@{}](role:{}) ", self.name, self.id),
            Kind::Channel => format!(
                "[#{}]({}) ",
                self.name,
                crate::mentions::channel_href(&self.id, None)
            ),
        }
    }
}

pub fn query_at(text: &str, caret: usize) -> Option<(char, String, usize)> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    if text[caret..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let before = &text[..caret];
    for (sigil, allowed) in [('#', "_-"), ('@', "_ ")] {
        let name_start = before.len()
            - before
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || allowed.contains(*c))
                .map(char::len_utf8)
                .sum::<usize>();
        if !before[..name_start].ends_with(sigil) {
            continue;
        }
        let at = name_start - sigil.len_utf8();
        match before[..at].chars().next_back() {
            None => {}
            Some(c) if c.is_whitespace() => {}
            Some(_) => continue,
        }
        return Some((sigil, before[name_start..].to_string(), at));
    }
    None
}

pub fn filter<'a>(list: &'a [Candidate], query: &str) -> Vec<&'a Candidate> {
    if query.is_empty() {
        return list.iter().take(15).collect();
    }
    let q = query.to_lowercase();
    let mut prefix: Vec<&Candidate> = Vec::new();
    let mut substring: Vec<&Candidate> = Vec::new();
    for c in list {
        let name = c.name.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(c);
        } else if name.contains(&q) {
            substring.push(c);
        }
    }
    prefix.extend(substring);
    prefix.truncate(15);
    prefix
}

pub const EVERYONE_HINT: Msg = msg("Everyone who can read this channel");
pub const HERE_HINT: Msg = msg("Everyone online right now");

fn mentions_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let before = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        let after = text[at + word.len()..].chars().next().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        before && after
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MassAsk {
    pub here: bool,
    pub all: usize,
    pub online: usize,
}

impl MassAsk {
    pub fn of(text: &str, all: usize, online: usize) -> Option<Self> {
        let everyone = mentions_word(text, "@everyone");
        let ask = Self { here: !everyone, all, online };
        ((everyone || mentions_word(text, "@here")) && ask.reach() > 0).then_some(ask)
    }

    pub fn reach(&self) -> usize {
        if self.here { self.online } else { self.all }
    }

    pub fn title(&self) -> String {
        trn!(self.reach(), "Notify up to {count} person?", "Notify up to {count} people?")
    }

    pub fn description(&self) -> String {
        if self.here {
            tr("@here pings everyone who's online and can read this channel. Each of them gets a notification.").into()
        } else {
            trn!(self.online, "@everyone pings everyone who can read this channel, and {count} of them is online right now. Each of them gets a notification.", "@everyone pings everyone who can read this channel, and {count} of them are online right now. Each of them gets a notification.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str) -> Candidate {
        Candidate {
            name: name.into(),
            id: format!("id-{name}"),
            kind: Kind::Member,
            hint: None,
            tag: None,
            colour: None,
        }
    }

    #[test]
    fn the_sigil_has_to_start_a_word() {
        assert_eq!(
            query_at("hey @si", 7),
            Some(('@', "si".to_string(), 4))
        );
        assert_eq!(query_at("@si", 3), Some(('@', "si".to_string(), 0)));
        assert_eq!(query_at("someone@example", 15), None);
    }

    #[test]
    fn a_channel_query_takes_a_hyphen_and_a_mention_takes_a_space() {
        assert_eq!(
            query_at("see #voice-dev", 14),
            Some(('#', "voice-dev".to_string(), 4))
        );
        assert_eq!(
            query_at("@Sivert G", 9),
            Some(('@', "Sivert G".to_string(), 0))
        );
    }

    #[test]
    fn an_emoji_before_the_caret_is_not_sliced() {
        assert_eq!(query_at("\u{1f44d} ", 5), None);
        assert_eq!(query_at("\u{1f44d} @a", 7), Some(('@', "a".to_string(), 5)));
    }

    #[test]
    fn nothing_opens_in_the_middle_of_a_word() {
        assert_eq!(query_at("@sivert", 4), None);
    }

    #[test]
    fn a_bare_sigil_opens_the_whole_list() {
        assert_eq!(query_at("@", 1), Some(('@', String::new(), 0)));
        assert_eq!(query_at("hey #", 5), Some(('#', String::new(), 4)));
    }

    #[test]
    fn a_name_that_starts_with_the_query_beats_one_that_contains_it() {
        let list = vec![member("Kari"), member("Sivert"), member("Oskar")];
        let hits = filter(&list, "ar");
        assert_eq!(hits[0].name, "Kari", "starts with it");
        assert_eq!(hits[1].name, "Oskar", "only contains it");
        assert_eq!(hits.len(), 2);
    }

    #[test]
    fn an_empty_query_is_the_list_as_it_came() {
        let list: Vec<Candidate> = (0..20).map(|i| member(&format!("m{i}"))).collect();
        assert_eq!(filter(&list, "").len(), 15);
        assert_eq!(filter(&list, "")[0].name, "m0");
    }

    #[test]
    fn what_a_pick_writes() {
        let mut c = member("Sivert");
        c.id = "user_abc".into();
        assert_eq!(c.insert(), "[@Sivert](mention:user_abc) ");

        c.kind = Kind::Channel;
        c.name = "general".into();
        c.id = "general".into();
        assert_eq!(c.insert(), "[#general](channel:general) ");

        c.kind = Kind::Everyone;
        assert_eq!(c.insert(), "@everyone ", "the server writes the link");

        c.kind = Kind::Role;
        c.name = "Mods".into();
        c.id = "mods".into();
        assert_eq!((c.insert(), c.label()), ("[@Mods](role:mods) ".to_string(), "@Mods".to_string()));
    }

    #[test]
    fn a_mass_mention_asks_with_the_web_clients_words() {
        assert_eq!(MassAsk::of("hi @everyone", 5, 2).map(|a| a.title()).as_deref(), Some("Notify up to 5 people?"));
        let here = MassAsk::of("@here look", 5, 2).expect("asks");
        assert_eq!((here.here, here.title()), (true, "Notify up to 2 people?".to_string()));
        assert!(MassAsk::of("@everyone", 5, 2).unwrap().description().contains("2 of them are online"));
        for quiet in ["mail@everyone.com", "@everyoneelse", "@here_now", "nobody here"] {
            assert!(MassAsk::of(quiet, 5, 2).is_none(), "{quiet}");
        }
        assert!(MassAsk::of("@here", 5, 0).is_none(), "nobody online, nothing to ask");
        assert!(MassAsk::of("@everyone", 0, 0).is_none());
    }
}
