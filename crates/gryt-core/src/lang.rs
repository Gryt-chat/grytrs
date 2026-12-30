use std::collections::HashMap;
use std::fmt::Display;
use std::ops::Range;
use std::sync::{Mutex, RwLock};

pub mod dates;
pub mod download;

pub const SYSTEM: &str = "system";
pub const PRETEND: &str = "en-XA";

// Languages are downloads. Debug builds have a few Norwegian lines for the tests, until the real ones are in the list.
#[cfg(debug_assertions)]
const FILES: &[(&str, &str, &str)] = &[("nb", "Norsk bokmål", include_str!("../tests/sample.po"))];
#[cfg(not(debug_assertions))]
const FILES: &[(&str, &str, &str)] = &[];

#[cfg(debug_assertions)]
const TEMPLATE: &str = include_str!("../lang/gryt.pot");
#[cfg(not(debug_assertions))]
const TEMPLATE: &str = "";

pub struct Table {
    code: &'static str,
    lines: HashMap<(&'static str, &'static str), &'static [&'static str]>,
}

static CURRENT: RwLock<Option<&'static Table>> = RwLock::new(None);

// An English text in a constant or a table. It isn't a &str, so the compiler finds every place that forgets tr.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Msg {
    context: &'static str,
    english: &'static str,
}

impl Msg {
    // For keys, comparisons and anchors, never for showing.
    pub const fn english(self) -> &'static str {
        self.english
    }
}

impl From<&'static str> for Msg {
    fn from(english: &'static str) -> Msg {
        msg(english)
    }
}

impl PartialEq<&str> for Msg {
    fn eq(&self, other: &&str) -> bool {
        self.english == *other
    }
}

pub const fn msg(english: &'static str) -> Msg {
    msgc("", english)
}

// With a context for a word that means two things, such as "May" the month and "may" the verb.
pub const fn msgc(context: &'static str, english: &'static str) -> Msg {
    Msg { context, english }
}

pub fn tr(text: impl Into<Msg>) -> &'static str {
    let Msg { context, english } = text.into();
    trc(context, english)
}

// For a text that comes in as a parameter, such as a field's placeholder.
pub fn find(text: &str) -> Option<&'static str> {
    current().and_then(|t| t.get("", text)).map(|forms| forms[0])
}

pub fn trc(context: &'static str, english: &'static str) -> &'static str {
    current().and_then(|t| t.get(context, english)).map_or(english, |forms| forms[0])
}

// What a server says, which is always English. Sentences with a value in them are matched by the words around it.
pub fn server(said: &str) -> String {
    let Some(table) = current() else { return said.to_string() };
    if let Some(forms) = table.get("server", said) {
        return forms[0].to_string();
    }
    let known = table.lines.iter().filter(|((context, english), _)| *context == "server" && english.contains('{'));
    let best = known.filter_map(|((_, english), forms)| Some((values(english, said)?, forms[0]))).min_by_key(|(values, _)| values.iter().map(|v| v.1.len()).sum::<usize>());
    best.map_or_else(|| said.to_string(), |(values, text)| fill(text, &values.iter().map(|(name, value)| (*name, value as &dyn Display)).collect::<Vec<_>>()))
}

// The value in each gap of the English, when the rest of it is what was said.
fn values<'a>(english: &'a str, said: &'a str) -> Option<Vec<(&'a str, &'a str)>> {
    let (before, mut name, mut rest) = next_gap(english)?;
    let mut said = said.strip_prefix(before)?;
    let mut out = Vec::new();
    loop {
        let next = next_gap(rest);
        let end = match next {
            Some((between, ..)) => said.find(between)?,
            None => said.strip_suffix(rest)?.len(),
        };
        if end == 0 {
            return None;
        }
        out.push((name, &said[..end]));
        let Some((between, following, after)) = next else { return Some(out) };
        said = &said[end + between.len()..];
        (name, rest) = (following, after);
    }
}

pub fn plural(n: u64, one: &'static str, other: &'static str) -> &'static str {
    match current().and_then(|t| Some((t, t.get("", one).filter(|f| f.len() == form_count(t.code))?))) {
        Some((t, forms)) => forms[form(t.code, n)],
        None => if n == 1 { one } else { other },
    }
}

fn current() -> Option<&'static Table> {
    *CURRENT.read().expect("language")
}

// The language on screen, which "system" has already been turned into.
pub fn code() -> &'static str {
    current().map_or("en", |t| t.code)
}

pub fn fill(text: &str, gaps: &[(&str, &dyn Display)]) -> String {
    spans(text, gaps).0
}

// Also says where each value landed, for one that's drawn bold or as a link.
pub fn spans(text: &str, gaps: &[(&str, &dyn Display)]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len() + 16);
    let mut at = vec![0..0; gaps.len()];
    let mut rest = text;
    while let Some((before, name, after)) = next_gap(rest) {
        out.push_str(before);
        match gaps.iter().position(|g| g.0 == name) {
            Some(i) => {
                let from = out.len();
                out.push_str(&gaps[i].1.to_string());
                at[i] = from..out.len();
            }
            None => {
                debug_assert!(false, "nothing for {{{name}}} in {text:?}");
                out.push_str(&rest[before.len()..rest.len() - after.len()]);
            }
        }
        rest = after;
    }
    (out + rest, at)
}

fn next_gap(text: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let at = from + text[from..].find('{')?;
        let len = text[at + 1..].find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')).unwrap_or(0);
        if len > 0 && text[at + 1 + len..].starts_with('}') {
            return Some((&text[..at], &text[at + 1..at + 1 + len], &text[at + len + 2..]));
        }
        from = at + 1;
    }
}

// A language with a 24-hour clock writes {hour24} where the English has {hour} and {ampm}.
fn gaps(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((_, name, after)) = next_gap(rest) {
        out.push(if matches!(name, "hh" | "hour24") { "hour" } else { name });
        rest = after;
    }
    out.retain(|g| *g != "ampm");
    out.sort_unstable();
    out.dedup();
    out
}

#[macro_export]
macro_rules! trf {
    ($english:expr $(, $gap:ident $(= $value:expr)?)* $(,)?) => {
        $crate::lang::fill($crate::lang::tr($english), &[$($crate::gap!($gap $(= $value)?)),*])
    };
}

// A trf! that also says where each value landed.
#[macro_export]
macro_rules! spans {
    ($english:expr $(, $gap:ident $(= $value:expr)?)* $(,)?) => {
        $crate::lang::spans($crate::lang::tr($english), &[$($crate::gap!($gap $(= $value)?)),*])
    };
}

// {count} is the number itself unless you pass your own, such as count = lang::number(n).
#[macro_export]
macro_rules! trn {
    ($n:expr, $one:expr, $other:expr $(, $gap:ident $(= $value:expr)?)* $(,)?) => {{
        let n = $n;
        $crate::lang::fill($crate::lang::plural(n as u64, $one, $other), &[$($crate::gap!($gap $(= $value)?),)* ("count", &n)])
    }};
}

#[doc(hidden)]
#[macro_export]
macro_rules! gap {
    ($gap:ident) => {
        (stringify!($gap), &$gap as &dyn std::fmt::Display)
    };
    ($gap:ident = $value:expr) => {
        (stringify!($gap), &$value as &dyn std::fmt::Display)
    };
}

// Turns "system" and what the phone or computer speaks into a language we have, and shows it from the next tr on.
pub fn set(choice: &str, system: &[String], unfinished: bool) -> &'static str {
    let code = resolve(choice, system, unfinished);
    *CURRENT.write().expect("language") = table(code);
    self::code()
}

pub fn available(unfinished: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![("en", "English")];
    out.extend(download::listed().iter().map(|l| (l.code.as_str(), l.name.as_str())));
    let here = FILES.iter().filter(|f| unfinished && out.iter().all(|o| o.0 != f.0)).map(|f| (f.0, f.1)).collect::<Vec<_>>();
    out.extend(here);
    if unfinished && !TEMPLATE.is_empty() {
        out.push((PRETEND, "Pretend"));
    }
    out
}

// The ones to pick between: what's downloaded, and in debug builds the ones in the code.
pub fn here(unfinished: bool) -> Vec<(&'static str, &'static str)> {
    available(unfinished).into_iter().filter(|(code, _)| download::is_here(code) || download::listed().iter().all(|l| l.code != *code)).collect()
}

// What "system" comes to, among the languages there are.
pub fn spoken(system: &[String]) -> &'static str {
    resolve(SYSTEM, system, false)
}

fn resolve(choice: &str, system: &[String], unfinished: bool) -> &'static str {
    if let Some((code, _)) = available(unfinished).into_iter().find(|(code, _)| *code == choice) {
        return code;
    }
    let ready = available(false);
    system.iter().find_map(|wanted| best(wanted, &ready)).unwrap_or("en")
}

fn best(wanted: &str, have: &[(&'static str, &'static str)]) -> Option<&'static str> {
    let wanted = wanted.split(['.', '@']).next()?.replace('_', "-");
    let base = match base(&wanted) {
        "no" | "nn" => "nb",
        b => b,
    };
    have.iter().find(|h| h.0.eq_ignore_ascii_case(&wanted)).or_else(|| have.iter().find(|h| self::base(h.0) == base)).map(|h| h.0)
}

fn base(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

fn forget(code: &str) {
    MADE.lock().expect("languages").retain(|t| t.code != code);
}

static MADE: Mutex<Vec<&'static Table>> = Mutex::new(Vec::new());

// Kept for good once made, so a translation can be a &'static str like the English it stands in for.
fn table(code: &'static str) -> Option<&'static Table> {
    let mut made = MADE.lock().expect("languages");
    if let Some(t) = made.iter().find(|t| t.code == code) {
        return Some(t);
    }
    let t: &'static Table = Box::leak(Box::new(if code == PRETEND {
        Table::new(code, parse(TEMPLATE).into_iter().map(|e| {
            let forms = std::iter::once(&e.id).chain(&e.plural).map(|s| pretend(s)).collect();
            Entry { forms, ..e }
        }))
    } else if let Some(text) = download::text(code) {
        Table::new(code, parse(&text))
    } else {
        Table::new(code, parse(FILES.iter().find(|f| f.0 == code)?.2))
    }));
    made.push(t);
    Some(t)
}

// Every line for the phones, which look them up on their own side. A context goes before the English with \u{4} between.
pub fn lines() -> HashMap<String, &'static [&'static str]> {
    current().into_iter().flat_map(|t| &t.lines).map(|((context, id), forms)| (if context.is_empty() { id.to_string() } else { format!("{context}\u{4}{id}") }, *forms)).collect()
}

pub fn current_form(n: u64) -> usize {
    form(code(), n)
}

impl Table {
    fn new(code: &'static str, entries: impl IntoIterator<Item = Entry>) -> Table {
        fn keep(s: String) -> &'static str {
            Box::leak(s.into_boxed_str())
        }
        let lines = entries.into_iter().filter(|e| e.fits(form_count(code))).map(|e| {
            let forms: Vec<&'static str> = e.forms.into_iter().map(keep).collect();
            ((keep(e.context), keep(e.id)), &*forms.leak())
        });
        Table { code, lines: lines.collect() }
    }

    fn get(&self, context: &str, english: &str) -> Option<&'static [&'static str]> {
        let lines: &HashMap<(&str, &str), &'static [&'static str]> = &self.lines;
        lines.get(&(context, english)).copied()
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Entry {
    context: String,
    id: String,
    plural: Option<String>,
    forms: Vec<String>,
    unsure: bool,
}

impl Entry {
    // A line that would lose a value or break the layout isn't used, and the English shows instead.
    fn fits(&self, forms: usize) -> bool {
        let all = [&self.id, self.plural.as_ref().unwrap_or(&self.id)].map(|s| gaps(s));
        let needed = |g: &&str| self.plural.is_none() || *g != "count";
        !self.id.is_empty() && self.forms.len() == if self.plural.is_some() { forms } else { 1 } && self.forms.iter().all(|f| {
            let has = gaps(f);
            !f.is_empty()
                && !f.chars().any(|c| c.is_control() && !(c == '\n' && self.id.contains('\n')) || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                && all.concat().iter().filter(|g| needed(g)).all(|g| has.contains(g))
                && has.iter().all(|g| all.concat().contains(g))
        })
    }
}

// The part of gettext's PO format that Poedit, Weblate and Crowdin write.
fn parse(po: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut e = Entry::default();
    let mut into = "";
    let mut unsure = false;
    for line in po.lines().map(str::trim).chain(["msgid \"\""]) {
        // Editors mark a guess for a changed English line this way, and nobody has looked at it yet.
        unsure |= line.starts_with("#,") && line.contains("fuzzy");
        let (word, quoted) = match line.find('"') {
            Some(at) if !line.starts_with('#') => (line[..at].trim_end(), &line[at..]),
            _ => continue,
        };
        if word == "msgctxt" || word == "msgid" && into != "msgctxt" {
            out.push(std::mem::replace(&mut e, Entry { unsure: std::mem::take(&mut unsure), ..Entry::default() }));
        }
        if !word.is_empty() {
            into = word;
        }
        if into.starts_with("msgstr") && !word.is_empty() {
            e.forms.push(String::new());
        }
        let text = unquote(quoted);
        match into {
            "msgctxt" => e.context.push_str(&text),
            "msgid" => e.id.push_str(&text),
            "msgid_plural" => e.plural.get_or_insert_default().push_str(&text),
            _ => e.forms.last_mut().into_iter().for_each(|f| f.push_str(&text)),
        }
    }
    out.retain(|e| !e.id.is_empty() && !e.unsure);
    out
}

fn unquote(quoted: &str) -> String {
    let inner = quoted.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or_default();
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(c) => c,
                None => break,
            },
            c => c,
        });
    }
    out
}

// Accents on everything and about a third longer, so text that isn't translated or doesn't fit stands out.
fn pretend(english: &str) -> String {
    let accent = |c: char| "aåbƀcçdðeéfƒgĝhĥiîjĵkķlĺnñoöpþrŕsštţuûwŵyýzžAÅCÇDÐEÉGĜHĤIÎJĴKĶLĹNÑOÖRŔSŠTŢUÛWŴYÝZŽ".chars().skip_while(|k| *k != c).nth(1).unwrap_or(c);
    let mut extra = english.chars().count() * 35 / 100;
    let mut out = String::from("[!!");
    let mut say = |out: &mut String, text: &str| for c in text.chars() {
        out.push(accent(c));
        if extra > 0 && "aeiouAEIOU".contains(c) {
            out.push(accent(c.to_ascii_lowercase()));
            extra -= 1;
        }
    };
    let mut rest = english;
    while let Some((before, name, after)) = next_gap(rest) {
        say(&mut out, before);
        out.push_str(&format!("{{{name}}}"));
        rest = after;
    }
    say(&mut out, rest);
    out + "!!]"
}

// Which plural form a whole number takes, numbered as in the file's Plural-Forms line. CLDR's rules.
fn form(code: &str, n: u64) -> usize {
    let (ones, tens) = (n % 10, n % 100);
    match base(code) {
        "id" | "ja" | "ko" | "ms" | "th" | "vi" | "zh" => 0,
        "fr" | "pt" if code != "pt-PT" => usize::from(n > 1),
        "is" => usize::from(ones != 1 || tens == 11),
        "cs" | "sk" => if n == 1 { 0 } else if (2..=4).contains(&n) { 1 } else { 2 },
        "pl" if n == 1 => 0,
        "pl" => if (2..=4).contains(&ones) && !(12..=14).contains(&tens) { 1 } else { 2 },
        "be" | "bs" | "hr" | "ru" | "sr" | "uk" => {
            if ones == 1 && tens != 11 { 0 } else if (2..=4).contains(&ones) && !(12..=14).contains(&tens) { 1 } else { 2 }
        }
        "lt" => if ones == 1 && tens != 11 { 0 } else if ones >= 2 && !(11..=19).contains(&tens) { 1 } else { 2 },
        "lv" => if ones == 0 || (11..=19).contains(&tens) { 0 } else if ones == 1 { 1 } else { 2 },
        "ro" => if n == 1 { 0 } else if n == 0 || (1..=19).contains(&tens) { 1 } else { 2 },
        "sl" => match tens { 1 => 0, 2 => 1, 3 | 4 => 2, _ => 3 },
        _ => usize::from(n != 1),
    }
}

fn form_count(code: &str) -> usize {
    (0..200).map(|n| form(code, n)).max().unwrap_or(0) + 1
}

// 12345 as "12,345", with the marks the language uses.
pub fn number(n: impl Display) -> String {
    let plain = n.to_string();
    let (whole, fraction) = plain.split_once('.').map_or((plain.as_str(), None), |(w, f)| (w, Some(f)));
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 && !out.ends_with('-') {
            out.push_str(trc("between thousands", ","));
        }
        out.push(c);
    }
    match fraction {
        Some(f) => out + trc("decimal mark", ".") + f,
        None => out,
    }
}

pub fn decimal(n: impl Display) -> String {
    n.to_string().replace('.', trc("decimal mark", "."))
}

// "Kari, Bo and Eli".
pub fn list<S: AsRef<str>>(names: &[S]) -> String {
    match names {
        [] => String::new(),
        [one] => one.as_ref().to_string(),
        [first @ .., last] => {
            let names = first.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(", ");
            crate::trf!("{names} and {last}", names, last = last.as_ref())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, plural: Option<&str>, forms: &[&str]) -> Entry {
        Entry { id: id.into(), plural: plural.map(Into::into), forms: forms.iter().map(|s| s.to_string()).collect(), ..Entry::default() }
    }

    #[test]
    fn reads_what_poedit_writes() {
        let po = "msgid \"\"\nmsgstr \"\"\n\"Language: nb\\n\"\n\n#: a.rs\nmsgctxt \"verb\"\nmsgid \"Pin\"\nmsgstr \"Fest\"\n\n#, fuzzy\nmsgid \"New\"\nmsgstr \"Gammel\"\n\nmsgid \"\"\n\"Two \"\n\"lines \\\"here\\\"\"\nmsgstr \"\"\n\"To \"\n\"linjer\"\n\nmsgid \"{count} file\"\nmsgid_plural \"{count} files\"\nmsgstr[0] \"{count} fil\"\nmsgstr[1] \"{count} filer\"\n#~ msgid \"Old\"\n#~ msgstr \"Gammel\"\n";
        assert_eq!(parse(po), [
            Entry { context: "verb".into(), ..entry("Pin", None, &["Fest"]) },
            entry("Two lines \"here\"", None, &["To linjer"]),
            entry("{count} file", Some("{count} files"), &["{count} fil", "{count} filer"]),
        ]);
        assert_eq!(parse(&po.replace('\n', "\r\n")).len(), 3);
    }

    #[test]
    fn a_line_that_does_not_match_the_english_is_left_out() {
        let fits = |id, plural, forms: &[&str]| entry(id, plural, forms).fits(2);
        assert!(fits("Hi {name}", None, &["Hei {name}"]));
        assert!(!fits("Hi {name}", None, &["Hei {navn}"]));
        assert!(!fits("Hi {name}", None, &["Hei"]));
        assert!(!fits("Hi", None, &["Hei {name}"]));
        assert!(!fits("Hi", None, &[""]));
        assert!(!fits("Hi", None, &["Hei\u{7}"]) && !fits("Hi", None, &["Hei\nder"]) && !fits("Hi", None, &["\u{202e}ieH"]));
        assert!(fits("Hi\nyou", None, &["Hei\ndu"]));
        assert!(fits("{name} has {count} file", Some("{name} has {count} files"), &["{name} har én fil", "{name} har {count} filer"]));
        assert!(!fits("{count} file", Some("{count} files"), &["{count} fil"]));
        assert!(fits("{hour}:{minute} {ampm}", None, &["{hour24}:{minute}"]) && !fits("{hour}:{minute} {ampm}", None, &["{minute} {ampm}"]));
    }

    #[test]
    fn every_line_in_a_built_in_language_fits() {
        for (code, name, po) in FILES {
            let (entries, forms) = (parse(po), form_count(code));
            let bad: Vec<_> = entries.iter().filter(|e| e.forms.iter().any(|f| !f.is_empty()) && !e.fits(forms)).map(|e| &e.id).collect();
            assert!(bad.is_empty(), "{name}: {bad:?}");
            assert!(po.contains(&format!("nplurals={forms};")), "{name}: {forms} plural forms");
        }
    }

    #[test]
    fn follows_the_system_only_to_a_language_we_have() {
        let have = [("en", ""), ("nb", ""), ("pt-BR", "")];
        for (wanted, got) in [("nb-NO", Some("nb")), ("no", Some("nb")), ("nn_NO.UTF-8", Some("nb")), ("pt", Some("pt-BR")), ("en-GB", Some("en")), ("de-DE", None), ("C", None)] {
            assert_eq!(best(wanted, &have), got, "{wanted}");
        }
        let system = ["nb-NO".to_string()];
        assert_eq!(resolve("nb", &[], true), "nb");
        assert_eq!(resolve("gone", &system, true), resolve(SYSTEM, &system, false));
    }

    #[test]
    fn plural_forms_follow_cldr() {
        let forms = |code: &str| [0, 1, 2, 5, 11, 12, 21, 22, 101].map(|n| form(code, n));
        assert_eq!(forms("nb"), [1, 0, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(forms("fr"), [0, 0, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(forms("pl"), [2, 0, 1, 2, 2, 2, 2, 1, 2]);
        assert_eq!(forms("uk"), [2, 0, 1, 2, 2, 2, 0, 1, 0]);
        assert_eq!(forms("cs"), [2, 0, 1, 2, 2, 2, 2, 2, 2]);
        assert_eq!((form_count("ja"), form_count("nb"), form_count("ru"), form_count("sl")), (1, 2, 3, 4));
    }

    #[test]
    fn gaps_are_filled_by_name() {
        let who = "Kari";
        assert_eq!(trf!("{who} and {n}", who, n = 3), "Kari and 3");
        assert_eq!(trf!("{who}: {}", who = "{n}"), "{n}: {}");
        assert_eq!((trn!(1, "{count} file", "{count} files"), trn!(0usize, "{count} file", "{count} files")), ("1 file".into(), "0 files".into()));
        assert_eq!(trn!(1234, "{count} file", "{count} files", count = number(1234)), "1,234 files");
        assert_eq!((number(-1234), number(999), number("1234.5")), ("-1,234".into(), "999".into(), "1,234.5".into()));
        assert_eq!((list::<&str>(&[]), list(&["a"]), list(&["a", "b", "c"])), (String::new(), "a".into(), "a, b and c".into()));
    }

    #[test]
    fn what_a_server_said_is_matched_by_the_words_around_its_values() {
        assert_eq!(values("Emoji :{name}: not found.", "Emoji :owl: not found."), Some(vec![("name", "owl")]));
        assert_eq!(values("{who} changed the theme to {theme}", "[@Kari](mention:u1) changed the theme to Dunes"), Some(vec![("who", "[@Kari](mention:u1)"), ("theme", "Dunes")]));
        assert_eq!((values("{who} joined the server", "Kari left the server"), values("No seats left ({used}/{max}).", "No seats left (/9).")), (None, None));
        assert_eq!(server("Emoji :owl: not found."), "Emoji :owl: not found.");
    }

    #[test]
    fn the_pretend_language_is_longer_and_keeps_the_gaps() {
        let line = pretend("Remove {name} from here");
        assert!(line.starts_with("[!!Ŕ") && line.contains("{name}") && line.ends_with("!!]"), "{line}");
        assert!(line.chars().count() >= 23 * 13 / 10);
    }
}
