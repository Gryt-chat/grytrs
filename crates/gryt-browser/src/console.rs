use std::time::{Duration, Instant};

use serde_json::Value;

const LONGEST: usize = 300;
// A page can write thousands of lines a second.
const MOST: u32 = 30;
const WITHIN: Duration = Duration::from_secs(10);

// What the pages of a public browser complain about, for the server's log.
#[derive(Default)]
pub struct Console {
    since: Option<Instant>,
    said: u32,
}

impl Console {
    // None unless the server's owner asked for it, and never for a private browser.
    pub fn new(private: bool, asked: Option<&str>) -> Option<Console> {
        (!private && asked.is_some_and(|v| ["on", "true", "1"].contains(&v.trim().to_ascii_lowercase().as_str()))).then(Console::default)
    }

    pub fn line(&mut self, method: &str, p: &Value, now: Instant) -> Option<String> {
        let line = line_of(method, p)?;
        if self.since.is_none_or(|t| now.duration_since(t) >= WITHIN) {
            (self.since, self.said) = (Some(now), 0);
        }
        self.said += 1;
        match self.said {
            n if n < MOST => Some(line),
            MOST => Some(format!("more than {MOST} lines in {} s, leaving out the rest", WITHIN.as_secs())),
            _ => None,
        }
    }
}

fn line_of(method: &str, p: &Value) -> Option<String> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let (kind, words, url) = match method {
        "Log.entryAdded" => (text(&p["entry"]["level"]), text(&p["entry"]["text"]), &p["entry"]["url"]),
        "Runtime.exceptionThrown" => {
            let d = &p["exceptionDetails"];
            let words = d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or_default();
            ("error".into(), words.lines().next().unwrap_or_default().into(), if d["url"].is_string() { &d["url"] } else { &d["stackTrace"]["callFrames"][0]["url"] })
        }
        "Runtime.consoleAPICalled" => {
            let words = p["args"].as_array().into_iter().flatten().map(|a| match &a["value"] {
                Value::Null => text(&a["description"]),
                Value::String(s) => s.clone(),
                v => v.to_string(),
            });
            (text(&p["type"]), words.collect::<Vec<_>>().join(" "), &p["stackTrace"]["callFrames"][0]["url"])
        }
        _ => return None,
    };
    let words = tidy(&words);
    if !["error", "warning", "assert"].contains(&kind.as_str()) || words.is_empty() {
        return None;
    }
    let site = url.as_str().and_then(site_of).unwrap_or("a page");
    Some(format!("{kind} on {site}: {words}"))
}

fn site_of(url: &str) -> Option<&str> {
    let whole = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
    whole.rsplit('@').next().filter(|s| !s.is_empty())
}

// On one line, and with only the site of any address, as the rest can hold a sign-in.
fn tidy(text: &str) -> String {
    let words = text.split_whitespace().map(|w| {
        let Some(at) = w.find("://") else { return w.to_string() };
        let start = w[..at].rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |i| i + 1);
        format!("{}{}", &w[..start], site_of(&w[start..]).unwrap_or_default().trim_end_matches(['"', '\'', ')', ',', ']']))
    });
    let line: String = words.collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect();
    if line.chars().count() > LONGEST { line.chars().take(LONGEST).chain(['\u{2026}']).collect() } else { line }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pages_complaints_become_one_line_without_addresses() {
        let now = Instant::now();
        let mut c = Console::new(false, Some("on")).unwrap();
        let entry = json!({ "entry": { "source": "network", "level": "error", "text": "Failed to load https://me:pw@a.example/x?key=secret now", "url": "https://video.example/play?key=secret" } });
        assert_eq!(c.line("Log.entryAdded", &entry, now).unwrap(), "error on video.example: Failed to load a.example now");
        let thrown = json!({ "exceptionDetails": { "text": "Uncaught", "url": "https://b.example/app.js?v=1", "exception": { "description": "TypeError: no\n    at https://b.example/app.js?v=1:2:3" } } });
        assert_eq!(c.line("Runtime.exceptionThrown", &thrown, now).unwrap(), "error on b.example: TypeError: no");
        let said = |kind: &str| json!({ "type": kind, "args": [{ "value": "player\u{1b}[31m" }, { "value": 5 }, { "description": "Error: (https://c.example/a?b)" }] });
        assert_eq!(c.line("Runtime.consoleAPICalled", &said("warning"), now).unwrap(), "warning on a page: player[31m 5 Error: (c.example");
        assert_eq!((c.line("Runtime.consoleAPICalled", &said("log"), now), c.line("Page.loadEventFired", &json!({}), now)), (None, None));
    }

    #[test]
    fn it_is_off_unless_asked_for_and_never_on_for_a_private_browser() {
        assert!(Console::new(false, None).is_none() && Console::new(false, Some("off")).is_none() && Console::new(true, Some("on")).is_none());
    }

    #[test]
    fn a_noisy_page_is_cut_short_for_a_while() {
        let (mut c, now) = (Console::default(), Instant::now());
        let entry = json!({ "entry": { "level": "error", "text": "again" } });
        let many: Vec<_> = (0..100).filter_map(|_| c.line("Log.entryAdded", &entry, now)).collect();
        assert!(many.len() == MOST as usize && many.last().unwrap().contains("leaving out the rest"));
        assert!(c.line("Log.entryAdded", &entry, now + WITHIN).is_some());
    }
}
