use gryt_core::md_blocks::{split, LineKind, Piece};
use gryt_core::md_inline::{runs, Marks, Run};
use gryt_core::mentions::{Target, PRIVATE_CHANNEL};
use gryt_session::state::ServerState;
use serde_json::{json, Map, Value};

fn run_json(st: &ServerState, roles: &[String], run: Run) -> Value {
    let (mut o, marks) = match run {
        Run::Text { text, marks, href } => {
            let mut o = json!({ "text": text });
            if let Some(href) = href {
                o["style"] = json!("link");
                o["href"] = json!(href);
            }
            (o, marks)
        }
        Run::Token { label, target, marks } => {
            let hit = |yes: bool| if yes { "hit" } else { "token" };
            let o = match target {
                Target::User(id) => json!({ "text": label, "style": hit(id == st.me) }),
                Target::Everyone | Target::Here => json!({ "text": label, "style": "hit" }),
                Target::Role(id) => {
                    let role = st.roles.iter().find(|r| r.id == id);
                    let mut o = json!({ "text": role.map_or(label, |r| format!("@{}", r.name)), "style": hit(roles.contains(&id)) });
                    if let Some(color) = role.and_then(|r| r.color.clone()).filter(|c| !c.is_empty()) {
                        o["color"] = json!(color);
                    }
                    o
                }
                // Another server's channel is named by the app, which holds that server's connection.
                Target::Channel { id, host: Some(host) } => json!({ "text": PRIVATE_CHANNEL, "style": "private", "channel": id, "host": host }),
                Target::Channel { id, host: None } => match st.channels.iter().find(|c| c.id == id) {
                    Some(c) => json!({ "text": format!("#{}", c.name), "style": "channel", "channel": id }),
                    None => json!({ "text": PRIVATE_CHANNEL, "style": "private" }),
                },
            };
            (o, marks)
        }
    };
    let Marks { bold, italic, strike, code } = marks;
    for (key, on) in [("bold", bold), ("italic", italic), ("strike", strike), ("code", code)] {
        if on {
            o[key] = json!(true);
        }
    }
    o
}

// Space above each block in ems, as the desktop and the TS phone app measure it.
fn top(prev: &str, next: &str, after_blank: bool) -> f64 {
    let margins = |k: &str| match k {
        "h1" => (1.25, 0.25),
        "h2" => (1.0, 0.25),
        "h3" => (0.75, 0.25),
        "rule" => (1.0, 1.0),
        _ => (0.5, 0.5),
    };
    match (prev, next) {
        ("body", "body") if after_blank => 1.5,
        ("body", "body") | ("quote", "quote") if !after_blank => 0.0,
        ("bullet", "bullet") => 0.25,
        (p, n) => f64::max(margins(p).1, margins(n).0),
    }
}

pub fn edit_draft(st: &ServerState, text: &str) -> gryt_core::edit_draft::EditDraft {
    gryt_core::edit_draft::draft(text, &|id, host| host.is_none().then(|| st.channels.iter().find(|c| c.id == id).map(|c| c.name.clone())).flatten())
}

// What the composer shows when this message is edited, when that isn't the stored text.
pub fn draft(st: &ServerState, text: &str) -> Option<String> {
    Some(edit_draft(st, text).text).filter(|d| d != text)
}

// None when the text has no markup, so the apps draw it as it is.
pub fn blocks(st: &ServerState, text: &str) -> Option<Value> {
    let roles = gryt_core::permissions::held_role_ids(&st.role, st.role_ids.as_deref());
    let text = gryt_core::emoji::shortcodes(text);
    let styled = |s: &str| runs(s).into_iter().map(|r| run_json(st, &roles, r)).collect::<Vec<_>>();
    let (mut out, mut blank): (Vec<(&str, Vec<Value>, bool)>, bool) = (Vec::new(), false);
    for piece in split(&text) {
        let (kind, runs) = match piece {
            Piece::Blank => {
                blank = true;
                continue;
            }
            Piece::Code(body) => ("code", vec![json!({ "text": body, "code": true })]),
            Piece::Rule => ("rule", Vec::new()),
            // shortcut: a table draws as one line per row, which is how the TS phone app shows it.
            Piece::Table(rows) => {
                for row in rows {
                    out.push(("body", styled(&row.join(" | ")), std::mem::take(&mut blank)));
                }
                continue;
            }
            Piece::Line(kind, body) => (
                match kind {
                    LineKind::Body => "body",
                    LineKind::Quote => "quote",
                    LineKind::Bullet => "bullet",
                    LineKind::Heading(1) => "h1",
                    LineKind::Heading(2) => "h2",
                    LineKind::Heading(_) => "h3",
                },
                styled(&body),
            ),
        };
        out.push((kind, runs, std::mem::take(&mut blank)));
    }
    if let [("body", runs, _)] = out.as_slice() {
        if let [run] = runs.as_slice() {
            if run.as_object().is_some_and(|o| o.len() == 1) {
                return None;
            }
        }
    }
    let list: Vec<Value> = out
        .iter()
        .enumerate()
        .map(|(i, (kind, runs, after_blank))| {
            let mut o = Map::new();
            o.insert("kind".into(), json!(kind));
            o.insert("runs".into(), json!(runs));
            let top = i.checked_sub(1).map_or(0.0, |p| top(out[p].0, kind, *after_blank));
            if top > 0.0 {
                o.insert("top".into(), json!(top));
            }
            Value::Object(o)
        })
        .collect();
    (!list.is_empty()).then(|| json!(list))
}

// The one line a reply shows of the message it answers, as the TS quoteOf.
pub fn quote(st: &ServerState, text: &str, files: usize) -> String {
    let words = |runs: &Value| runs.as_array().into_iter().flatten().filter_map(|r| r["text"].as_str()).collect::<String>();
    let full = match blocks(st, text) {
        Some(list) => list.as_array().into_iter().flatten().map(|b| words(&b["runs"])).collect::<Vec<_>>().join(" "),
        None => gryt_core::emoji::shortcodes(text).into_owned(),
    };
    let line = full.split_whitespace().collect::<Vec<_>>().join(" ");
    match (line.is_empty(), files) {
        (false, _) => line,
        (true, 0) => "a message".into(),
        (true, 1) => "an attachment".into(),
        (true, n) => format!("{n} attachments"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_is_one_plain_line_or_says_what_was_sent() {
        let st = ServerState::default();
        assert_eq!(quote(&st, "**hei**\n\n- one\n- two", 0), "hei one two");
        assert_eq!(quote(&st, "plain  text", 0), "plain text");
        assert_eq!((quote(&st, "", 0), quote(&st, " ", 1), quote(&st, "", 3)), ("a message".into(), "an attachment".into(), "3 attachments".into()));
    }

    #[test]
    fn a_role_mention_takes_the_role_name_and_colour() {
        let role = serde_json::from_value(json!({ "id": "r1", "name": "Mods", "color": "#22c55e" })).unwrap();
        let st = ServerState { roles: vec![role], ..Default::default() };
        let got = blocks(&st, "hi [@role](role:r1)").unwrap();
        assert_eq!(got[0]["runs"][1], json!({ "text": "@Mods", "style": "token", "color": "#22c55e" }));
    }

    #[test]
    fn another_servers_channel_keeps_its_host_for_the_app() {
        let got = blocks(&ServerState::default(), "[#channel](channel:other.host/c1)").unwrap();
        assert_eq!(got[0]["runs"][0], json!({ "text": PRIVATE_CHANNEL, "style": "private", "channel": "c1", "host": "other.host" }));
    }

    #[test]
    fn plain_text_has_no_blocks_and_markup_does() {
        let st = ServerState { me: "me".into(), ..Default::default() };
        assert!(blocks(&st, "just words").is_none());
        assert_eq!(blocks(&st, "one\n\ntwo").unwrap()[1]["top"], 1.5);
        let got = blocks(&st, "# Hi\n\n> **[@Me](mention:me)** and [#x](channel:c9)\n- `a`").unwrap();
        assert_eq!(got, json!([
            { "kind": "h1", "runs": [{ "text": "Hi" }] },
            { "kind": "quote", "top": 0.5, "runs": [
                { "text": "@Me", "style": "hit", "bold": true }, { "text": " and " },
                { "text": PRIVATE_CHANNEL, "style": "private" },
            ] },
            { "kind": "bullet", "top": 0.5, "runs": [{ "text": "a", "code": true }] },
        ]));
    }
}
