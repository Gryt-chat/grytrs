use crate::mentions::Target;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Text { text: String, marks: Marks, href: Option<String> },
    Token { label: String, target: Target, marks: Marks },
}

fn fenced<'a>(s: &'a str, d: &str) -> Option<(&'a str, &'a str)> {
    let body = s.strip_prefix(d)?;
    let end = body.find(d).filter(|&e| e > 0)?;
    Some((&body[..end], &body[end + d.len()..]))
}

fn url_end(s: &str) -> usize {
    let mut end = s.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(s.len());
    while let Some(last) = s[..end].chars().next_back().filter(|c| matches!(c, '.' | ',' | ')' | ']' | '!' | '?' | ':' | ';' | '\'')) {
        end -= last.len_utf8();
    }
    end
}

fn push(out: &mut Vec<Run>, text: &str, marks: Marks, href: Option<&str>) {
    if text.is_empty() {
        return;
    }
    if let (None, Some(Run::Text { text: last, marks: m, href: None })) = (href, out.last_mut()) {
        if *m == marks {
            last.push_str(text);
            return;
        }
    }
    out.push(Run::Text { text: text.to_string(), marks, href: href.map(str::to_string) });
}

// The phone app's dialect: ** * _ ~~ ` [label](href), bare URLs and mention links. Not CommonMark, and no spoilers.
pub fn runs(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    inline(text, Marks::default(), &mut out);
    out
}

fn inline(mut rest: &str, marks: Marks, out: &mut Vec<Run>) {
    while !rest.is_empty() {
        if let Some((inner, tail)) = fenced(rest, "`") {
            push(out, inner, Marks { code: true, ..marks }, None);
            rest = tail;
            continue;
        }
        let pairs: [(&str, fn(Marks) -> Marks); 4] = [
            ("**", |m| Marks { bold: true, ..m }),
            ("~~", |m| Marks { strike: true, ..m }),
            ("*", |m| Marks { italic: true, ..m }),
            ("_", |m| Marks { italic: true, ..m }),
        ];
        if let Some((inner, tail, add)) = pairs.iter().find_map(|(d, add)| fenced(rest, d).map(|(i, t)| (i, t, add))) {
            inline(inner, add(marks), out);
            rest = tail;
            continue;
        }
        let image = rest.starts_with("![");
        if let Some((label, href, tail)) = rest.strip_prefix(if image { "![" } else { "[" }).and_then(|a| {
            let (label, t) = a.split_once("](")?;
            let end = t.find(')')?;
            Some((label, &t[..end], &t[end + 1..]))
        }) {
            match crate::mentions::target(href).filter(|_| !image) {
                Some(target) => out.push(Run::Token { label: label.to_string(), target, marks }),
                None if crate::links::safe_href(href.trim()) => {
                    push(out, if label.is_empty() { href.trim() } else { label }, marks, Some(href.trim()))
                }
                None => push(out, label, marks, None),
            }
            rest = tail;
            continue;
        }
        if rest.starts_with("http://") || rest.starts_with("https://") {
            let end = url_end(rest);
            if end > 8 {
                push(out, &rest[..end], marks, Some(&rest[..end]));
                rest = &rest[end..];
                continue;
            }
        }
        let c = rest.chars().next().expect("not empty");
        push(out, &rest[..c.len_utf8()], marks, None);
        rest = &rest[c.len_utf8()..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str, marks: Marks) -> Run {
        Run::Text { text: text.into(), marks, href: None }
    }

    #[test]
    fn marks_nest_and_plain_text_stays_one_run() {
        let bold = Marks { bold: true, ..Default::default() };
        assert_eq!(runs("a **b _c_** d"), [text("a ", Marks::default()), text("b ", bold), text("c", Marks { italic: true, ..bold }), text(" d", Marks::default())]);
        assert_eq!(runs("plain words"), [text("plain words", Marks::default())]);
        assert_eq!(runs("`**x**`"), [text("**x**", Marks { code: true, ..Default::default() })]);
    }

    #[test]
    fn links_mentions_and_unsafe_hrefs() {
        assert_eq!(runs("see https://a.com/x."), [text("see ", Marks::default()), Run::Text { text: "https://a.com/x".into(), marks: Marks::default(), href: Some("https://a.com/x".into()) }, text(".", Marks::default())]);
        assert_eq!(runs("[@Kari](mention:u1)"), [Run::Token { label: "@Kari".into(), target: Target::User("u1".into()), marks: Marks::default() }]);
        assert_eq!(runs("[x](javascript:alert(1))"), [text("x)", Marks::default())]);
    }
}
