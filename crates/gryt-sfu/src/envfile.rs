use std::collections::HashMap;
use std::path::Path;
use std::sync::LazyLock;

use regex::{Captures, Regex};

// godotenv's own whitespace set: no newline, so a value or key never runs onto the next line.
fn is_space(c: char) -> bool {
    matches!(c, '\t' | '\x0b' | '\x0c' | '\r' | ' ' | '\u{85}' | '\u{a0}')
}

pub fn load(dir: &Path, env: &mut HashMap<String, String>) -> Result<(), String> {
    let vars = read(&dir.join("config.env")).or_else(|_| read(&dir.join(".env")))?;
    for (k, v) in vars.into_iter().filter(|(k, _)| !k.is_empty()) {
        env.entry(k).or_insert(v);
    }
    Ok(())
}

fn read(path: &Path) -> Result<HashMap<String, String>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    parse(&String::from_utf8_lossy(&raw))
}

pub fn parse(src: &str) -> Result<HashMap<String, String>, String> {
    let src = src.replace("\r\n", "\n");
    let mut out = HashMap::new();
    let mut rest = src.as_str();
    while let Some(start) = statement_start(rest) {
        let (key, left) = key_name(start)?;
        let (value, left) = value(left, &out)?;
        out.insert(key, value);
        rest = left;
    }
    Ok(out)
}

fn statement_start(mut src: &str) -> Option<&str> {
    loop {
        src = src.trim_start();
        if src.is_empty() {
            return None;
        }
        if !src.starts_with('#') {
            return Some(src);
        }
        src = &src[src.find('\n')?..];
    }
}

fn key_name(src: &str) -> Result<(String, &str), String> {
    let mut src = src.trim_start_matches(is_space);
    if let Some(rest) = src.strip_prefix("export")
        && rest.starts_with(is_space)
    {
        src = rest.trim_start_matches(is_space);
    }
    let (mut key, mut offset) = ("", 0);
    for (i, b) in src.bytes().enumerate() {
        let c = char::from(b);
        match b {
            _ if is_space(c) => {}
            b'=' | b':' => {
                (key, offset) = (&src[..i], i + 1);
                break;
            }
            b'_' | b'.' => {}
            _ if c.is_alphabetic() || c.is_numeric() => {}
            _ => return Err(format!("unexpected character {:?} in variable name near {src:?}", c.to_string())),
        }
    }
    if src.is_empty() {
        return Err("zero length string".into());
    }
    Ok((key.trim_end().to_string(), src[offset..].trim_start_matches(is_space)))
}

fn value<'a>(src: &'a str, vars: &HashMap<String, String>) -> Result<(String, &'a str), String> {
    let quote = match src.as_bytes().first() {
        Some(q @ (b'"' | b'\'')) => *q,
        _ => {
            let end = src.find(['\n', '\r']).unwrap_or(src.len());
            let line: Vec<char> = src[..end].chars().collect();
            let stop = (1..line.len()).rev().find(|&i| line[i] == '#' && is_space(line[i - 1])).unwrap_or(line.len());
            let trimmed: String = line[..stop].iter().collect();
            return Ok((expand(trimmed.trim_matches(is_space), vars), &src[end..]));
        }
    };
    let b = src.as_bytes();
    if let Some(i) = (1..b.len()).find(|&i| b[i] == quote && b[i - 1] != b'\\') {
        let q = char::from(quote);
        let inner = src[..i].trim_end_matches(q).trim_start_matches(q);
        let value = if quote == b'"' { expand(&escapes(inner), vars) } else { inner.to_string() };
        return Ok((value, &src[i + 1..]));
    }
    Err(format!("unterminated quoted value {}", &src[..src.find('\n').unwrap_or(src.len())]))
}

fn escapes(s: &str) -> String {
    static ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\.").expect("a fixed pattern"));
    static UNESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([^$])").expect("a fixed pattern"));
    let out = ESCAPE.replace_all(s, |c: &Captures| match &c[0][1..] {
        "n" => "\n".to_string(),
        "r" => "\r".to_string(),
        _ => c[0].to_string(),
    });
    UNESCAPE.replace_all(&out, "$1").into_owned()
}

// Only names set earlier in the same file expand, never the process environment, as in godotenv 1.5.1.
fn expand(v: &str, vars: &HashMap<String, String>) -> String {
    static VAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\\)?(\$)(\()?\{?([A-Z0-9_]+)?\}?").expect("a fixed pattern"));
    VAR.replace_all(v, |c: &Captures| match (c.get(1), c.get(4)) {
        (Some(_), _) => c[0][1..].to_string(),
        (None, Some(name)) => vars.get(name.as_str()).cloned().unwrap_or_default(),
        (None, None) => c[0].to_string(),
    })
    .into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn config_env_wins_over_dot_env_and_the_environment_over_both() {
        let dir = std::env::temp_dir().join(format!("gryt-sfu-envfile-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::HashMap<_, _>>();
        let mut got = env(&[("SFU_PORT", "7000")]);
        let missing = super::load(&dir, &mut got).unwrap_err();
        assert!(missing.starts_with(&format!("open {}: ", dir.join(".env").display())), "{missing}");
        std::fs::write(dir.join(".env"), "SFU_PORT=1\nDEBUG=false\n").unwrap();
        super::load(&dir, &mut got).unwrap();
        assert_eq!(got, env(&[("SFU_PORT", "7000"), ("DEBUG", "false")]));
        std::fs::write(dir.join("config.env"), "MAX_PEERS=3\n").unwrap();
        let mut got = env(&[]);
        super::load(&dir, &mut got).unwrap();
        assert_eq!(got, env(&[("MAX_PEERS", "3")]), "both files were read");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_as_godotenv_1_5_1_does() {
        let cases: Vec<String> = serde_json::from_str(
            r#"[
            "A=1\nB = two \n# comment\n  C=3 # trailing\nexport D=4\nE: five\n",
            "F=\"a\\nb\"\nG='x\\ny'\nH=\"say \\\"hi\\\"\"\nI='it\\'s'\n",
            "J=one\nK=${J}-$J-\\$J-$(J)\nL=\"${J}x\"\nM='${J}'\nN=${UNSET}\nPATHY=$HOME\n",
            "O=a#b\nP=a #b #c\nQ=\"q\" # c\nR=",
            "S=1\r\nT=\"2\"\r\n",
            "U=\"oops\nV=1\n",
            "V-W=1\n",
            "export=1\nexportX=2\nexport\tTAB=3\n",
            "Y=\"a\"Z=2\n",
            "LAST",
            "ESC=\"a\\tb\\\\c\\$d\"\n",
            "FOO BAR=1\n",
            "EMPTY=\nNEXT=x\n",
            "export ",
            "Q2=\"\"\nQ3=''\nQ4=\"a\"\"\n",
            "lower.case_1=ok\n",
            "X=\"multi\nline\"\n",
            "CR=a\rB=c\n"
            ]"#,
        )
        .unwrap();
        let expected = r#"
            {"A":"1","B":"two","C":"3","D":"4","E":"five"}
            {"F":"a\nb","G":"x\\ny","H":"say \"hi\\","I":"it\\'s"}
            {"J":"one","K":"one-one-$J-one)","L":"onex","M":"${J}","N":"","PATHY":""}
            {"O":"a#b","P":"a #b","Q":"q","R":""}
            {"S":"1","T":"2"}
            ERR
            ERR
            {"TAB":"3","export":"1","exportX":"2"}
            {"Y":"a","Z":"2"}
            {"":"LAST"}
            {"ESC":"atb\\c$d"}
            {"FOO BAR":"1"}
            {"EMPTY":"","NEXT":"x"}
            ERR
            ERR
            {"lower.case_1":"ok"}
            {"X":"multi\nline"}
            {"B":"c","CR":"a"}
        "#;
        let expected: Vec<&str> = expected.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        assert_eq!(cases.len(), expected.len());
        for (case, want) in cases.iter().zip(expected) {
            let got = super::parse(case).map(|m| serde_json::to_value(m).unwrap());
            match want {
                "ERR" => assert!(got.is_err(), "{case:?} parsed: {got:?}"),
                _ => assert_eq!(got.unwrap(), serde_json::from_str::<serde_json::Value>(want).unwrap(), "{case:?}"),
            }
        }
    }
}
