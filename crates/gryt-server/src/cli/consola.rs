//! What `consola` prints for the admin commands with no TTY and no `CI`: the fancy reporter,
//! without colours or columns. Objects print as `util.inspect` with `compact: true`.

use std::io::Write as _;

pub enum Val {
    Null,
    Undefined,
    Bool(bool),
    Num(i64),
    Str(String),
}

impl From<Option<String>> for Val {
    fn from(v: Option<String>) -> Self {
        v.map_or(Val::Null, Val::Str)
    }
}

pub fn success(msg: &str) {
    let _ = writeln!(std::io::stdout(), "{}", line("✔", msg));
}

pub fn info(msg: &str) {
    let _ = writeln!(std::io::stdout(), "{}", line("ℹ", msg));
}

pub fn error(msg: &str) {
    let _ = writeln!(std::io::stderr(), "\n{}\n", line(" ERROR ", msg));
}

/// `formatLogObj` with `characterFormat`: without colour, `x` and _x_ just lose their marks.
fn line(kind: &str, msg: &str) -> String {
    let format = |s: &str| {
        let ticked = regex::Regex::new("`([^`]+)`").unwrap().replace_all(s, "$1").into_owned();
        regex::Regex::new(r"\s+_([^_]+)_\s+").unwrap().replace_all(&ticked, " $1 ").into_owned()
    };
    let (first, rest) = msg.split_once('\n').map_or((msg, None), |(a, b)| (a, Some(b)));
    let first = format(first);
    let mut s = if first.is_empty() { kind.to_string() } else { format!("{kind} {first}") };
    if let Some(rest) = rest {
        s += &format(&format!("\n{rest}"));
    }
    s
}

/// `inspect` of a flat object: one line when it fits in 80 UTF-16 units, else one entry per line.
pub fn object(fields: &[(&str, Val)]) -> String {
    let entries: Vec<String> = fields.iter().map(|(k, v)| format!("{k}: {}", value(v))).collect();
    let total = entries.len() * 2 + entries.iter().map(|e| crate::js::len(e)).sum::<usize>();
    if total <= 80 { format!("{{ {} }}", entries.join(", ")) } else { format!("{{ {} }}", entries.join(",\n  ")) }
}

fn value(v: &Val) -> String {
    match v {
        Val::Null => "null".into(),
        Val::Undefined => "undefined".into(),
        Val::Bool(b) => b.to_string(),
        Val::Num(n) => n.to_string(),
        Val::Str(s) => quote(s),
    }
}

/// `strEscape`: single quotes unless the text has one, then double, then backticks.
fn quote(s: &str) -> String {
    let q = if !s.contains('\'') {
        '\''
    } else if !s.contains('"') {
        '"'
    } else if !s.contains('`') && !s.contains("${") {
        '`'
    } else {
        '\''
    };
    let mut o = String::from(q);
    for c in s.chars() {
        match c {
            '\u{8}' => o += "\\b",
            '\t' => o += "\\t",
            '\n' => o += "\\n",
            '\u{c}' => o += "\\f",
            '\r' => o += "\\r",
            '\\' => o += "\\\\",
            c if c == q => o.extend(['\\', c]),
            c if (c as u32) < 0x20 || (0x7f..=0x9f).contains(&(c as u32)) => o += &format!("\\x{:02X}", c as u32),
            c => o.push(c),
        }
    }
    o.push(q);
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_matches_node() {
        assert_eq!(object(&[("a", Val::Null), ("b", Val::Num(0))]), "{ a: null, b: 0 }");
        let long = object(&[("from", Val::Null), ("to", Val::Str("g-alice".into())), ("demotedOwners", Val::Num(0)), ("ensuredOwnerRole", Val::Bool(false)), ("ensuredServerUserId", Val::Undefined)]);
        assert_eq!(long, "{ from: null,\n  to: 'g-alice',\n  demotedOwners: 0,\n  ensuredOwnerRole: false,\n  ensuredServerUserId: undefined }");
        assert_eq!(quote("it's"), "\"it's\"");
        assert_eq!(quote("'\"`"), "'\\'\"`'");
        assert_eq!(quote("'\""), "`'\"`");
        assert_eq!(quote("a\u{1}\u{7f}\u{b}\\"), "'a\\x01\\x7F\\x0B\\\\'");
    }

    #[test]
    fn marks_drop_without_colour() {
        assert_eq!(line("✔", "a `b` _c_ d\n  x _y_ z"), "✔ a b c d\n  x y z");
        assert_eq!(line(" ERROR ", "msg"), " ERROR  msg");
    }
}
