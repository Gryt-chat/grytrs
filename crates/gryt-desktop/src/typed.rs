use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::page_list::{Field, Page};

// The server is right in the end: a site can refuse a letter, or write something else.
const TRUSTED: Duration = Duration::from_millis(1500);

// What's written in a field on a shared page, before the server has shown it.
#[derive(Clone, Debug, PartialEq)]
pub struct Typed {
    pub text: String,
    // Where the text cursor stands, in letters.
    pub at: usize,
}

struct Ahead {
    doc: i64,
    // The top left corner of its line says which field it is.
    place: [f32; 2],
    typed: Typed,
    last: Instant,
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);

fn place(f: &Field) -> [f32; 2] {
    [f.at[0], f.at[1]]
}

// None when this key does something only the site knows.
fn press(field: &Field, now: Option<&Typed>, key: &str, text: &str, plain: bool) -> Option<Typed> {
    let mut letters: Vec<char> = now.map_or(&field.words.text, |t| &t.text).chars().collect();
    let [from, to] = now.map_or(field.chosen.map(|n| n as usize), |t| [t.at; 2]).map(|n| n.min(letters.len()));
    if !plain {
        return None;
    }
    let at = match key {
        "backspace" if from < to => { letters.drain(from..to); from }
        "backspace" if from == 0 => 0,
        "backspace" => { letters.remove(from - 1); from - 1 }
        "delete" if from < to => { letters.drain(from..to); from }
        "delete" => { if from < letters.len() { letters.remove(from); } from }
        "left" => if from < to { from } else { from.saturating_sub(1) },
        "right" => if from < to { to } else { (from + 1).min(letters.len()) },
        "enter" | "tab" | "escape" => return None,
        _ if text.is_empty() || text.chars().any(char::is_control) => return None,
        _ => {
            let new: Vec<char> = if field.secret { vec!['\u{2022}'; text.chars().count()] } else { text.chars().collect() };
            let end = from + new.len();
            letters.splice(from..to, new);
            end
        }
    };
    Some(Typed { text: letters.into_iter().collect(), at })
}

// True when the page looks different at once.
pub fn key(page: &Page, key: &str, text: &str, plain: bool, now: Instant) -> bool {
    let mut ahead = AHEAD.lock().unwrap();
    if ["shift", "control", "alt", "platform", "function"].contains(&key) {
        return false;
    }
    let was = ahead.take().filter(|a| page.field.as_ref().is_some_and(|f| a.doc == page.doc && a.place == place(f) && now.duration_since(a.last) < TRUSTED));
    *ahead = page.field.as_ref().and_then(|f| press(f, was.as_ref().map(|a| &a.typed), key, text, plain).map(|typed| Ahead { doc: page.doc, place: place(f), typed, last: now }));
    ahead.is_some() || was.is_some()
}

pub fn forget() {
    *AHEAD.lock().unwrap() = None;
}

// What to show instead of what the page says. None once the page has it.
pub fn shown(page: &Page, now: Instant) -> Option<Typed> {
    let mut ahead = AHEAD.lock().unwrap();
    let a = ahead.as_ref()?;
    let field = page.field.as_ref().filter(|f| a.doc == page.doc && a.place == place(f) && now.duration_since(a.last) < TRUSTED);
    if field.is_none_or(|f| f.words.text == a.typed.text && f.chosen == [a.typed.at as u32; 2]) {
        *ahead = None;
        return None;
    }
    Some(a.typed.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::page_list::Text;

    fn field(text: &str, chosen: [u32; 2]) -> Field {
        Field { room: [0.0; 4], at: [5.0, 6.0, 90.0, 20.0], fixed: false, words: Text { text: text.into(), ..Default::default() }, chosen, ink: 0xff, secret: false, inner: None }
    }

    #[test]
    fn keys_do_what_they_do_in_a_field() {
        let f = field("blåbær", [3, 3]);
        let after = |f: &Field, k: &str, t: &str| press(f, None, k, t, true).map(|t| (t.text, t.at));
        assert_eq!(after(&f, "x", "x"), Some(("blåxbær".into(), 4)));
        assert_eq!(after(&f, "backspace", ""), Some(("blbær".into(), 2)));
        assert_eq!((after(&f, "left", ""), after(&f, "right", "")), (Some(("blåbær".into(), 2)), Some(("blåbær".into(), 4))));
        assert_eq!(after(&field("abcd", [1, 3]), "z", "z"), Some(("azd".into(), 2)));
        assert_eq!(after(&Field { secret: true, ..field("\u{2022}", [1, 1]) }, "z", "z"), Some(("\u{2022}\u{2022}".into(), 2)));
        assert_eq!((after(&f, "enter", "\n"), press(&f, None, "a", "a", false)), (None, None));
    }

    #[test]
    fn the_page_catches_up_or_is_right() {
        let page = |text: &str, at: u32| Page { doc: 1, field: Some(field(text, [at; 2])), ..Default::default() };
        let t = Instant::now();
        assert!(key(&page("", 0), "h", "h", true, t) && key(&page("", 0), "i", "i", true, t));
        assert_eq!([shown(&page("", 0), t), shown(&page("h", 1), t)].map(|s| s.map(|s| s.text)), [Some("hi".into()), Some("hi".into())]);
        assert_eq!((shown(&page("hi", 2), t), shown(&page("", 0), t)), (None, None), "it had it once");
        key(&page("hi", 2), "!", "!", true, t);
        assert!(shown(&page("hi", 2), t).is_some() && shown(&page("hi", 2), t + TRUSTED).is_none(), "the site didn't want it");
    }
}
