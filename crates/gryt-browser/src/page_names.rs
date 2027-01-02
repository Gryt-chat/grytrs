use std::collections::HashMap;

use url::Url;

// A picture written into the page itself is sent as it is when it's this small.
const SMALL: usize = 4096;

const AFTER: &str = "gryt:";

// What a picture, a font or an imported sheet is called in what the apps get, and its address.
pub type Names = HashMap<String, String>;

// An address can say who the browser is signed in as, so the apps get a name instead.
pub fn address(raw: &str, base: Option<&Url>, names: &mut Names) -> String {
    let raw = raw.trim();
    let small = raw.len() <= SMALL && raw.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("data:"));
    if raw.is_empty() || raw.starts_with('#') || small {
        return raw.into();
    }
    let whole = base.map_or_else(|| Url::parse(raw), |b| b.join(raw));
    let Ok(mut whole) = whole else { return String::new() };
    // Which part of the file it is can be told.
    let part = whole.fragment().map_or(String::new(), |f| format!("#{f}"));
    whole.set_fragment(None);
    let name = format!("{AFTER}{}", crate::pages::name_of("", whole.as_str()));
    names.insert(name.clone(), whole.into());
    name + &part
}

fn unescape(s: &str) -> String {
    let (mut out, mut c) = (String::new(), s.chars().peekable());
    while let Some(a) = c.next() {
        if a != '\\' {
            out.push(a);
            continue;
        }
        let mut hex = String::new();
        while hex.len() < 6 && let Some(h) = c.next_if(char::is_ascii_hexdigit) {
            hex.push(h);
        }
        if hex.is_empty() {
            out.extend(c.next().filter(|n| *n != '\n'));
        } else {
            c.next_if(|n| n.is_ascii_whitespace());
            out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
        }
    }
    out
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\a "))
}

// How long the string at the start is, with its quotes.
fn string(s: &str) -> usize {
    let (q, mut skip) = (s.as_bytes()[0], false);
    for (i, b) in s.bytes().enumerate().skip(1) {
        match b {
            _ if skip => skip = false,
            b'\\' => skip = true,
            _ if b == q => return i + 1,
            _ => {}
        }
    }
    s.len()
}

fn inner(s: &str) -> &str {
    s[1..].strip_suffix(&s[..1]).unwrap_or(&s[1..])
}

// Styles with what they import written in, as the apps have nowhere to get it. `find` has the styles by the name of their address.
pub fn joined(css: &str, mut find: impl FnMut(&str) -> Option<String>) -> String {
    let (mut out, mut i) = (String::new(), 0);
    loop {
        let rest = &css[i..];
        let mut now = rest.trim_start();
        while let Some(more) = now.strip_prefix("/**/") {
            now = more.trim_start();
        }
        let skip = rest.len() - now.len();
        let end = ends(now);
        if let Some(import) = now[..end].strip_prefix("@import") {
            let mut parts = import.splitn(3, '"').skip(1);
            let (name, how) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            out += &find(name).map_or(String::new(), |css| only(how.trim_start_matches([')', ' ']).trim(), css));
        } else if now[..end].starts_with("@layer") && now[end..].starts_with(';') {
            out += &format!("{};", &now[..end]);
        } else if !now.starts_with("@charset") {
            return if i == 0 { css.into() } else { out + now };
        }
        i = (i + skip + end + 1).min(css.len());
    }
}

// Where a rule ends, or what's in it begins.
fn ends(css: &str) -> usize {
    let (mut i, mut deep) = (0, 0u32);
    while let Some(c) = css[i..].chars().next() {
        match c {
            '"' | '\'' => {
                i += string(&css[i..]);
                continue;
            }
            '(' => deep += 1,
            ')' => deep = deep.saturating_sub(1),
            ';' | '{' if deep == 0 => break,
            _ => {}
        }
        i += c.len_utf8();
    }
    i
}

// What an import says after its address: a layer, what the browser has to know, and which windows it's for.
fn only(how: &str, css: String) -> String {
    let inside = |s: &str| {
        let mut deep = 0;
        s.char_indices().find_map(|(i, c)| { deep += i32::from(c == '(') - i32::from(c == ')'); (deep == 0).then_some(i + 1) }).unwrap_or(s.len())
    };
    let (mut how, mut css) = (how, css);
    let mut layer = None;
    if let Some(rest) = how.strip_prefix("layer") {
        let n = if rest.starts_with('(') { inside(rest) } else { 0 };
        (layer, how) = (Some(rest[..n].trim_matches(['(', ')'])), rest[n..].trim());
    }
    let mut knows = None;
    if let Some(rest) = how.strip_prefix("supports") {
        let n = inside(rest);
        (knows, how) = (Some(&rest[..n]), rest[n..].trim());
    }
    if let Some(name) = layer {
        css = format!("@layer {name}{{{css}}}");
    }
    if let Some(what) = knows {
        css = format!("@supports {what}{{{css}}}");
    }
    if how.is_empty() { css } else { format!("@media {how}{{{css}}}") }
}

// The same styles with a name for each address in them, and without the comments.
pub fn hide(css: &str, base: Option<&Url>, names: &mut Names) -> String {
    let (mut out, mut i) = (String::with_capacity(css.len()), 0);
    // For every bracket it's in, whether a string right there is an address.
    let mut within: Vec<bool> = vec![];
    let mut import = false;
    while let Some(c) = css[i..].chars().next() {
        let rest = &css[i..];
        let word = rest.find(|c: char| !(c.is_alphanumeric() || "-_\\@".contains(c) || !c.is_ascii())).unwrap_or(rest.len());
        if rest.starts_with("/*") {
            // Two words with one between them are still two.
            out.push_str("/**/");
            i += rest.find("*/").map_or(rest.len(), |e| e.max(2) + 2);
        } else if c == '"' || c == '\'' {
            let len = string(rest);
            if std::mem::take(&mut import) || within.last() == Some(&true) {
                out.push_str(&quoted(&address(&unescape(inner(&rest[..len])), base, names)));
            } else {
                out.push_str(&rest[..len]);
            }
            i += len;
        } else if word > 0 {
            let (name, after) = (rest[..word].to_ascii_lowercase(), &rest[word..]);
            i += word;
            if name == "@namespace" {
                let end = after.find(';').unwrap_or(after.len());
                out.push_str(&rest[..word + end]);
                i += end;
            } else if (name == "url" || name == "src") && after.starts_with('(') {
                let arg = after[1..].trim_start();
                let lead = after.len() - arg.len();
                let (raw, len) = if arg.starts_with(['"', '\'']) {
                    let len = string(arg);
                    (inner(&arg[..len]), len + arg[len..].find(')').map_or(arg.len() - len, |e| e + 1))
                } else {
                    let end = arg.char_indices().scan(false, |skip, (i, c)| {
                        let now = std::mem::replace(skip, !*skip && c == '\\');
                        Some((i, c == ')' && !now))
                    });
                    let end = end.filter(|(_, e)| *e).map(|(i, _)| i).next().unwrap_or(arg.len());
                    (&arg[..end], (end + 1).min(arg.len()))
                };
                out.push_str(&format!("url({})", quoted(&address(&unescape(raw), base, names))));
                import = false;
                i += lead + len;
            } else {
                out.push_str(&rest[..word]);
                import = name == "@import";
                if after.starts_with('(') {
                    within.push(name.ends_with("image-set"));
                    out.push('(');
                    i += 1;
                }
            }
        } else {
            match c {
                '(' => within.push(false),
                ')' => drop(within.pop()),
                ';' => import = false,
                _ => {}
            }
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden(css: &str) -> (String, Vec<String>) {
        let mut names = Names::new();
        let mut out = hide(css, Url::parse("https://a.example/css/x.css").ok().as_ref(), &mut names);
        let mut all: Vec<(String, String)> = names.into_iter().collect();
        all.sort_by_key(|(name, _)| out.find(name.as_str()));
        all.iter().enumerate().for_each(|(i, (name, _))| out = out.replace(name.as_str(), &format!("N{i}")));
        (out, all.into_iter().map(|(_, a)| a).collect())
    }

    #[test]
    fn what_a_sheet_imports_is_written_into_it() {
        let have = |n: &str| (n != "gone").then(|| format!("{n}{{}}"));
        assert_eq!(joined("a{b:c}", have), "a{b:c}");
        assert_eq!(joined("/**/@charset \"x\";@import url(\"one\");\n@import \"two\" print and (width > 3px);@import \"gone\";/**/*{}", have), "one{}@media print and (width > 3px){two{}}*{}");
        assert_eq!(joined("@layer a,b;@import url(\"x\") layer(a) supports((a:b) or (c:d)) screen;@layer c{p{}}", have), "@layer a,b;@media screen{@supports ((a:b) or (c:d)){@layer a{x{}}}}@layer c{p{}}");
        assert_eq!(joined("@import url(\"x;y\")", have), "x;y{}");
        let mut names = Names::default();
        let base = Url::parse("https://a.test/css/all.css").unwrap();
        let css = hide("@import url(https://f.test/one.css?a=1;2);@import 'two.css';", Some(&base), &mut names);
        let mut asked = vec![];
        joined(&css, |n| { asked.push(names[n].to_string()); None });
        assert_eq!(asked, ["https://f.test/one.css?a=1;2", "https://a.test/css/two.css"]);
    }

    #[test]
    fn every_address_gets_a_name() {
        for (css, out, addresses) in [
            ("a{background:url(me.png?key=1)}", r#"a{background:url("N0")}"#, vec!["https://a.example/css/me.png?key=1"]),
            ("a{background:URL( '../b.png' ) no-repeat}", r#"a{background:url("N0") no-repeat}"#, vec!["https://a.example/b.png"]),
            (r"a{background:url(a\)b\20 c.png)}", r#"a{background:url("N0")}"#, vec!["https://a.example/css/a)b%20c.png"]),
            (r#"@import "b.css" screen;a{content:"b.css"}"#, r#"@import "N0" screen;a{content:"b.css"}"#, vec!["https://a.example/css/b.css"]),
            (r#"@import url(//b.example/c.css);"#, r#"@import url("N0");"#, vec!["https://b.example/c.css"]),
            (r#"a{x:image-set("a.png" type("image/png") 1x, url(b.png) 2x)}"#, r#"a{x:image-set("N0" type("image/png") 1x, url("N1") 2x)}"#, vec!["https://a.example/css/a.png", "https://a.example/css/b.png"]),
            ("a{mask:url(i.svg#owl)}", r##"a{mask:url("N0#owl")}"##, vec!["https://a.example/css/i.svg"]),
        ] {
            assert_eq!(hidden(css), (out.into(), addresses.into_iter().map(String::from).collect()), "{css}");
        }
    }

    #[test]
    fn the_rest_stays_as_it_is() {
        for css in [
            r##"a{fill:url("#g")}"##,
            r#"@namespace svg url(http://www.w3.org/2000/svg);a{}"#,
            r#"a::before{content:"url(x.png) /* no */ \" é"}"#,
            r#"a{background:url("data:image/gif;base64,R0lG")}"#,
            "a{x:curl(1);--b:calc((1px + 2px)*3)}é{}",
        ] {
            assert_eq!(hidden(css), (css.into(), vec![]));
        }
        assert_eq!(hidden("a/* https://a.example/me */.b{}").0, "a/**/.b{}");
    }

    #[test]
    fn styles_cut_short_are_no_trouble() {
        let css = r#"@import "é\"b.css";a{b:url( "x\)y" ) url(z\) image-set('q' 1x)}/* é */"#;
        for i in (0..css.len()).filter(|i| css.is_char_boundary(*i)) {
            hidden(&css[..i]);
            hidden(&css[i..]);
        }
    }

    #[test]
    fn a_big_picture_in_the_page_is_fetched_like_the_others() {
        let mut names = Names::new();
        let big = format!("data:image/png;base64,{}", "A".repeat(SMALL));
        let name = address(&big, None, &mut names);
        assert_eq!((name.starts_with(AFTER), names[&name].as_str()), (true, big.as_str()));
        assert_eq!(address("http://[", None, &mut names), "");
    }
}
