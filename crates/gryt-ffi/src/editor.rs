use gryt_core::lang::tr;
use gryt_core::format_bar::{self as fb, Format};
use gryt_core::md_live::{self, Block, Style};
use serde_json::{json, Value};

const FORMATS: [(&str, Format); 11] = [
    ("bold", Format::Bold), ("italic", Format::Italic), ("strike", Format::Strike), ("code", Format::Code), ("link", Format::Link),
    ("h1", Format::H1), ("h2", Format::H2), ("h3", Format::H3), ("list", Format::List), ("olist", Format::Olist), ("quote", Format::Quote),
];

// The phones count in UTF-16; a place inside a character moves back to its start.
fn byte_at(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if seen + c.len_utf16() > units {
            return i;
        }
        seen += c.len_utf16();
    }
    text.len()
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn format(command: &Value) -> Value {
    let text = command["text"].as_str().unwrap_or_default();
    let place = |k: &str| byte_at(text, command[k].as_u64().unwrap_or(0) as usize);
    let (start, end) = (place("start"), place("end"));
    let Some((_, f)) = FORMATS.iter().find(|(k, _)| command["format"] == *k) else { return json!({ "type": "error", "message": tr("No such format.") }) };
    let (out, mut sel) = fb::apply(text, start..end.max(start), *f);
    // A new link needs its address next.
    if *f == Format::Link && out.len() > text.len() {
        let at = sel.end + "](".len() + fb::NEW_LINK.len();
        sel = at..at;
    }
    json!({ "type": "editor_format", "text": out, "start": units(&out[..sel.start]), "end": units(&out[..sel.end]) })
}

// How each stretch of a message being written looks. Plain ones are left out.
pub fn look(command: &Value) -> Value {
    let text = command["text"].as_str().unwrap_or_default();
    let mut runs = Vec::new();
    let (mut at, mut from) = (0, 0);
    for l in md_live::lines(text) {
        let mut cuts: Vec<usize> = l.marks.iter().chain(l.spans.iter().map(|(r, _)| r)).flat_map(|r| [r.start, r.end]).chain([l.range.start, l.range.end]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let size = match l.block {
            Block::Heading(1) => 1.4,
            Block::Heading(2) => 1.2,
            Block::Heading(_) => 1.1,
            _ => 1.0,
        };
        for w in cuts.windows(2) {
            let within = |r: &std::ops::Range<usize>| r.start <= w[0] && w[1] <= r.end;
            let s = l.spans.iter().rev().find(|(r, _)| within(r)).map_or(Style::default(), |(_, s)| *s);
            let (bold, code) = (s.bold || size > 1.0, s.code || matches!(l.block, Block::Code | Block::Fence));
            let mark = l.block == Block::Fence || l.marks.iter().any(within);
            at += units(&text[from..w[0]]);
            from = w[0];
            if bold || code || mark || s.italic || s.strike || s.link {
                runs.push(json!({ "at": at, "len": units(&text[w[0]..w[1]]), "size": size, "bold": bold, "italic": s.italic, "strike": s.strike, "code": code, "link": s.link, "mark": mark }));
            }
        }
    }
    json!({ "type": "editor_look", "runs": runs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(text: &str, start: usize, end: usize, f: &str) -> (String, u64, u64) {
        let v = format(&json!({ "text": text, "start": start, "end": end, "format": f }));
        (v["text"].as_str().unwrap().into(), v["start"].as_u64().unwrap(), v["end"].as_u64().unwrap())
    }

    #[test]
    fn a_heading_starts_before_anything_is_typed() {
        assert_eq!(made("", 0, 0, "h1"), ("# ".into(), 2, 2));
        assert_eq!(made("hei\n", 4, 4, "h2"), ("hei\n## ".into(), 7, 7));
        assert_eq!(made("# hei", 5, 5, "h1"), ("hei".into(), 3, 3));
    }

    #[test]
    fn places_are_counted_in_utf16() {
        assert_eq!(made("🦉 owl", 3, 6, "bold"), ("🦉 **owl**".into(), 5, 8));
        assert_eq!(made("a link", 2, 6, "link"), ("a [link](https://)".into(), 17, 17));
        assert_eq!(format(&json!({ "text": "a", "format": "nope" }))["type"], "error");
    }

    #[test]
    fn words_look_as_they_will_and_their_marks_fade() {
        let v = look(&json!({ "text": "🦉 **big** a\n# Top" }));
        let runs: Vec<_> = v["runs"].as_array().unwrap().iter().map(|r| (r["at"].as_u64().unwrap(), r["len"].as_u64().unwrap(), r["bold"] == true, r["mark"] == true, r["size"].as_f64().unwrap())).collect();
        assert_eq!(runs, [(3, 2, false, true, 1.0), (5, 3, true, false, 1.0), (8, 2, false, true, 1.0), (13, 2, true, true, 1.4), (15, 3, true, false, 1.4)]);
        assert_eq!(look(&json!({ "text": "just words" }))["runs"], json!([]));
    }
}
