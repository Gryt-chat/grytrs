use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::page_list::{Field, Page, What};

// After this long without an answer the page is right, whatever was typed.
const LOST: Duration = Duration::from_secs(10);
const LATE: Duration = Duration::from_millis(1500);

// What's written in a field on a shared page, before the server has shown it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Typed {
    pub text: String,
    // The letters that are chosen, from where the choosing began. The same twice is only the text cursor.
    pub chosen: [usize; 2],
}

enum Did {
    Key { key: String, text: String, mods: Mods },
    // Another field can have the keys from here on, so what comes after waits for the page.
    Press,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub shift: bool,
    // Ctrl, or Alt on a Mac: a whole word at a time.
    pub word: bool,
    // Ctrl, or Cmd on a Mac.
    pub control: bool,
    pub other: bool,
}

struct Ahead {
    host: u32,
    doc: i64,
    field: Option<Field>,
    // What the field said after the last thing the page has answered.
    before: Option<Typed>,
    // What the page hasn't answered, and what the field said after each.
    waiting: Vec<(u32, Did, Option<Typed>)>,
    last: Instant,
}

static AHEAD: Mutex<Option<Ahead>> = Mutex::new(None);

fn of(f: &Field) -> Typed {
    Typed { text: f.words.text.clone(), chosen: f.chosen.map(|n| n as usize) }
}

fn word_back(letters: &[char], mut at: usize) -> usize {
    while at > 0 && !letters[at - 1].is_alphanumeric() { at -= 1 }
    while at > 0 && letters[at - 1].is_alphanumeric() { at -= 1 }
    at
}

fn word_on(letters: &[char], mut at: usize) -> usize {
    while at < letters.len() && !letters[at].is_alphanumeric() { at += 1 }
    while at < letters.len() && letters[at].is_alphanumeric() { at += 1 }
    at
}

// What a key makes of a field. One that does something only the site knows leaves it alone.
fn press(secret: bool, now: &Typed, key: &str, text: &str, mods: Mods) -> Typed {
    let mut letters: Vec<char> = now.text.chars().collect();
    let [anchor, head] = now.chosen.map(|n| n.min(letters.len()));
    let (from, to) = (anchor.min(head), anchor.max(head));
    let moved = |to: usize| Typed { text: now.text.clone(), chosen: [if mods.shift { anchor } else { to }, to] };
    let back = if mods.word { word_back(&letters, head) } else { head.saturating_sub(1) };
    let on = if mods.word { word_on(&letters, head) } else { (head + 1).min(letters.len()) };
    if mods.other {
        return now.clone();
    }
    let at = match key {
        "left" if from < to && !mods.shift && !mods.word => return moved(from),
        "right" if from < to && !mods.shift && !mods.word => return moved(to),
        "left" => return moved(back),
        "right" => return moved(on),
        "home" => return moved(0),
        "end" => return moved(letters.len()),
        "a" if mods.control => return Typed { text: now.text.clone(), chosen: [0, letters.len()] },
        "backspace" | "delete" => {
            let (from, to) = if from < to { (from, to) } else if key == "backspace" { (back, head) } else { (head, on) };
            letters.drain(from..to);
            from
        }
        "enter" | "tab" | "escape" => return now.clone(),
        _ if mods.control || text.is_empty() || text.chars().any(char::is_control) => return now.clone(),
        _ => {
            let new: Vec<char> = if secret { vec!['\u{2022}'; text.chars().count()] } else { text.chars().collect() };
            let end = from + new.len();
            letters.splice(from..to, new);
            end
        }
    };
    Typed { text: letters.into_iter().collect(), chosen: [at; 2] }
}

// What only the site or the lay of the lines can tell in a field with many.
fn is_theirs(field: &Field, key: &str) -> bool {
    field.many && ["enter", "tab", "escape", "up", "down", "home", "end", "pageup", "pagedown"].contains(&key)
}

// What the field says once everything that waits has been done to it.
fn catch_up(field: &Field, page: &Typed, waiting: &mut [(u32, Did, Option<Typed>)]) -> Typed {
    let mut now = page.clone();
    for (_, did, after) in waiting {
        let Did::Key { key, text, mods } = did else { break };
        if is_theirs(field, key) {
            break;
        }
        now = press(field.secret, &now, key, text, *mods);
        *after = Some(now.clone());
    }
    now
}

fn waits(host: u32, page: Option<&Page>, seq: u32, did: Did, now: Instant) {
    let mut ahead = AHEAD.lock().unwrap();
    let doc = page.map_or(0, |p| p.doc);
    if ahead.as_ref().is_none_or(|a| a.host != host || a.doc != doc || a.last.elapsed() > LOST || a.waiting.last().is_some_and(|w| w.0 >= seq)) {
        *ahead = Some(Ahead { host, doc, field: None, before: None, waiting: vec![], last: now });
    }
    if let Some(a) = ahead.as_mut() {
        a.last = now;
        a.waiting.push((seq, did, None));
    }
}

// The number is the one it went to the server with.
pub fn key(host: u32, page: &Page, seq: u32, key: &str, text: &str, mods: Mods, now: Instant) {
    if !["shift", "control", "alt", "platform", "function"].contains(&key) {
        waits(host, Some(page), seq, Did::Key { key: key.into(), text: text.into(), mods }, now);
    }
}

pub fn pressed(host: u32, page: &Page, seq: u32, now: Instant) {
    waits(host, Some(page), seq, Did::Press, now);
}

// What to show instead of what the page says, and where. None when the page has answered everything.
pub fn shown(page: &Page, me: u32, now: Instant) -> Option<(Field, Typed)> {
    let mut ahead = AHEAD.lock().unwrap();
    let a = ahead.as_mut()?;
    if a.doc != page.doc || now.duration_since(a.last) > LOST {
        *ahead = None;
        return None;
    }
    let (done, given) = page.heard.iter().find(|(who, ..)| *who == me).map_or((0, 0), |(_, done, given)| (*done, *given));
    let mut gone = a.waiting.iter().take_while(|(seq, ..)| *seq <= done).count();
    // The words of one with many lines come by another way, and can be later than that they were heard.
    if let Some(f) = page.field.as_ref().filter(|f| f.many && now.duration_since(a.last) < LATE) {
        let theirs = |(_, did, _): &(u32, Did, Option<Typed>)| matches!(did, Did::Key { key, .. } if is_theirs(f, key));
        gone = a.waiting[..gone].iter().rposition(|w| theirs(w) || w.2.as_ref().is_some_and(|t| t.text == f.words.text)).map_or(0, |n| n + 1);
    }
    if let Some((_, _, after)) = a.waiting.drain(..gone).next_back() {
        a.before = after;
    }
    if a.waiting.is_empty() {
        *ahead = None;
        return None;
    }
    if matches!(a.waiting[0].1, Did::Press) {
        a.field = None;
        return None;
    }
    // It can be missing for a moment, when it moves while the page is read.
    let same = |f: &Field| page.items.iter().any(|i| i.at[1] == f.at[1] && matches!(&i.what, What::Text(t) if t.loose));
    a.field = page.field.clone().or_else(|| a.field.take().filter(same));
    let field = a.field.clone()?;
    let says = of(&field);
    // The page can have been read with some of them in it already. What it says tells which.
    let maybe = a.waiting.iter().take_while(|(seq, ..)| *seq <= given).count();
    let is = |t: &Option<Typed>| t.as_ref().is_some_and(|t| t.text == says.text);
    // Where the cursor stands is read a little later than the words, so what it was after that key is better.
    let (from, start) = match a.waiting[..maybe].iter().rposition(|(_, _, after)| is(after)) {
        Some(n) => (n + 1, a.waiting[n].2.clone()),
        None if is(&a.before) => (0, a.before.clone()),
        None if a.before.is_none() => (0, None),
        None => (maybe, None),
    };
    if from == a.waiting.len() {
        return None;
    }
    let start = start.unwrap_or(says);
    let typed = catch_up(&field, &start, &mut a.waiting[from..]);
    Some((field, typed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::page_list::Text;

    static ONE: Mutex<()> = Mutex::new(());
    const ME: u32 = 7;

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        *AHEAD.lock().unwrap() = None;
        one
    }

    fn field(text: &str, chosen: [u32; 2]) -> Field {
        Field { room: [0.0; 4], at: [5.0, 6.0, 90.0, 20.0], fixed: false, words: Text { text: text.into(), loose: true, ..Default::default() }, chosen, ink: 0xff, secret: false, many: false, inner: None, sticky: None }
    }

    fn page(text: &str, at: u32, done: u32, given: u32) -> Page {
        Page { doc: 1, field: Some(field(text, [at; 2])), heard: vec![(ME, done, given)], ..Default::default() }
    }

    fn after(f: &Field, k: &str, t: &str, mods: Mods) -> (String, [usize; 2]) {
        let t = press(f.secret, &of(f), k, t, mods);
        (t.text, t.chosen)
    }

    #[test]
    fn keys_do_what_they_do_in_a_field() {
        let (f, none) = (field("blåbær", [3, 3]), Mods::default());
        assert_eq!(after(&f, "x", "x", none), ("blåxbær".into(), [4, 4]));
        assert_eq!(after(&f, "backspace", "", none), ("blbær".into(), [2, 2]));
        assert_eq!((after(&f, "left", "", none).1, after(&f, "right", "", none).1, after(&f, "home", "", none).1, after(&f, "end", "", none).1), ([2; 2], [4; 2], [0; 2], [6; 2]));
        assert_eq!(after(&field("abcd", [1, 3]), "z", "z", none), ("azd".into(), [2, 2]));
        assert_eq!(after(&Field { secret: true, ..field("\u{2022}", [1, 1]) }, "z", "z", none), ("\u{2022}\u{2022}".into(), [2, 2]));
        assert_eq!(after(&f, "enter", "\n", none), ("blåbær".into(), [3, 3]));
    }

    #[test]
    fn whole_words_and_chosen_letters() {
        let f = field("two words", [9, 9]);
        let word = Mods { word: true, control: true, ..Default::default() };
        let shift = Mods { shift: true, ..Default::default() };
        assert_eq!(after(&f, "backspace", "", word), ("two ".into(), [4, 4]));
        assert_eq!((after(&f, "left", "", word).1, after(&f, "a", "", word).1), ([4, 4], [0, 9]));
        assert_eq!((after(&f, "home", "", shift).1, after(&field("abc", [3, 1]), "left", "", shift).1), ([9, 0], [3, 0]));
        assert_eq!(after(&field("abc", [3, 1]), "backspace", "", Mods::default()), ("a".into(), [1, 1]));
        assert_eq!(after(&f, "z", "", word), ("two words".into(), [9, 9]), "undoing is for the site");
    }

    #[test]
    fn what_was_typed_stays_however_late_the_page_is() {
        let _one = alone();
        let t = Instant::now();
        let text = |p: &Page, at: Instant| shown(p, ME, at).map(|(_, t)| t.text);
        let empty = page("", 0, 0, 0);
        for (n, c) in ["h", "e", "i"].iter().enumerate() {
            key(1, &empty, n as u32 + 1, c, c, Mods::default(), t);
        }
        assert_eq!(text(&empty, t + Duration::from_secs(4)), Some("hei".into()), "four seconds without a word from the server");
        assert_eq!(text(&page("h", 1, 1, 3), t), Some("hei".into()));
        assert_eq!(text(&page("he", 2, 1, 3), t), Some("hei".into()), "read with one more in it than it was sure of");
        let moved = Page { field: Some(Field { at: [9.0, 60.0, 90.0, 20.0], ..field("he", [2, 2]) }), ..page("", 0, 2, 3) };
        assert_eq!(text(&moved, t), Some("hei".into()), "the field can move");
        assert_eq!(text(&page("hei", 3, 3, 3), t), None);
    }

    #[test]
    fn the_site_has_the_last_word() {
        let _one = alone();
        let t = Instant::now();
        key(1, &page("12", 2, 0, 0), 5, "x", "x", Mods::default(), t);
        assert_eq!(shown(&page("12", 2, 0, 5), ME, t).map(|(_, t)| t.text), Some("12x".into()));
        assert_eq!(shown(&page("12", 2, 5, 5), ME, t), None, "it only takes numbers");
        key(1, &page("12", 2, 5, 5), 6, "backspace", "", Mods::default(), t);
        key(1, &page("12", 2, 5, 5), 7, "3", "3", Mods::default(), t);
        assert_eq!(shown(&page("12", 2, 5, 7), ME, t).map(|(_, t)| t.text), Some("13".into()));
        assert_eq!(shown(&page("kr 1", 4, 6, 6), ME, t).map(|(_, t)| t.text), Some("kr 13".into()), "written again by the site, and the rest goes on top");
    }

    #[test]
    fn many_lines_wait_for_their_words_and_not_for_what_was_heard() {
        let _one = alone();
        let t = Instant::now();
        let lines = |text: &str, at: u32, done: u32| Page { field: Some(Field { many: true, ..field(text, [at; 2]) }), ..page("", 0, done, done) };
        let text = |p: &Page, at: Instant| shown(p, ME, at).map(|(_, t)| t.text);
        key(1, &lines("", 0, 0), 1, "a", "a", Mods::default(), t);
        key(1, &lines("", 0, 0), 2, "b", "b", Mods::default(), t);
        assert_eq!(text(&lines("", 0, 0), t), Some("ab".into()));
        assert_eq!(text(&lines("", 0, 2), t), Some("ab".into()), "heard, and its words are on their way");
        assert_eq!(text(&lines("a", 1, 2), t), Some("ab".into()));
        assert_eq!(text(&lines("ab", 2, 2), t), None);
        key(1, &lines("ab", 2, 2), 3, "enter", "", Mods::default(), t);
        key(1, &lines("ab", 2, 2), 4, "c", "c", Mods::default(), t);
        assert_eq!(text(&lines("ab", 2, 2), t), Some("ab".into()), "only the site knows what that does");
        assert_eq!(text(&lines("", 0, 3), t), Some("c".into()), "it was sent");
        assert_eq!(text(&lines("no", 2, 4), t + LATE), None, "the site has the last word");
    }

    #[test]
    fn letters_after_a_press_wait_for_the_field_it_went_to() {
        let _one = alone();
        let t = Instant::now();
        let old = page("old", 3, 0, 0);
        pressed(1, &old, 1, t);
        key(1, &old, 2, "a", "a", Mods::default(), t);
        assert_eq!(shown(&old, ME, t), None);
        assert_eq!(shown(&page("", 0, 1, 2), ME, t).map(|(_, t)| t.text), Some("a".into()));
    }
}
