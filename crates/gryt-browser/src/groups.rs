use std::collections::HashSet;
use std::time::{Duration, Instant};

use base64::Engine as _;
use gryt_core::browser_icons;
use gryt_core::shared_input as si;
use gryt_core::tab_book::{Book, Closed, Group, Leaf, MAX_NAME, Site};
use serde_json::{Value, json};

use crate::page::{Tab, Tabs};

pub const FILE: &str = "groups.json";
// Nobody has looked at it for this long, so its page is let go. The tab stays.
const NAP: Duration = Duration::from_secs(30 * 60);
const MAX_CLOSED: usize = 50;
const MAX_MARKS: usize = 200;
const MAX_ADDRESS: usize = 2000;
const MAX_PAST: usize = 300;

pub struct Shelf {
    pub id: u32,
    pub name: String,
    // The tab that was looked at last.
    pub front: u32,
}

// A closed group as it's kept, with the number it's known by while the browser is open.
pub struct Kept {
    id: u32,
    pages: Pages,
}

#[derive(Clone, Default, PartialEq)]
pub struct Pages {
    name: String,
    front: usize,
    tabs: Vec<(String, String, Vec<u8>)>,
}

// A tab that's on its way: for whom, into which group, or which sleeping one it is.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Making {
    pub who: Option<u32>,
    pub group: u32,
    pub tab: Option<u32>,
    // Behind what they look at.
    pub quiet: bool,
}

impl Pages {
    fn read(v: &Value) -> Option<Pages> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let icon = |v: &Value| base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap_or_default()).unwrap_or_default();
        let tabs: Vec<_> = v["tabs"].as_array()?.iter().filter_map(|t| Some((si::address(t["url"].as_str()?)?, text(&t["title"]), icon(&t["icon"])))).collect();
        let front = (v["front"].as_u64().unwrap_or(0) as usize).min(tabs.len().checked_sub(1)?);
        Some(Pages { name: text(&v["name"]), front, tabs })
    }

    fn write(&self) -> Value {
        let icon = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        json!({ "name": self.name, "front": self.front, "tabs": self.tabs.iter().map(|(url, title, i)| json!({ "url": url, "title": title, "icon": icon(i) })).collect::<Vec<_>>() })
    }
}

impl Tab {
    pub fn asleep(&self) -> bool {
        self.session.is_empty()
    }

    // Has an address that can be opened again.
    pub fn real(&self) -> bool {
        si::address(&self.url).is_some_and(|u| u == self.url)
    }
}

impl Tabs {
    pub fn get(&mut self, id: u32) -> Option<&mut Tab> {
        self.all.iter_mut().find(|t| t.id == id)
    }

    pub fn new_group(&mut self) -> u32 {
        self.groups_made += 1;
        self.groups.push(Shelf { id: self.groups_made, name: String::new(), front: 0 });
        self.groups_made
    }

    // The group of the tab somebody is in, or the first one there is.
    pub fn group_near(&mut self, tab: Option<u32>) -> u32 {
        let near = self.all.iter().find(|t| Some(t.id) == tab).map(|t| t.group);
        near.or(self.groups.first().map(|g| g.id)).unwrap_or_else(|| self.new_group())
    }

    // Those without tabs go, unless one is on its way there.
    pub fn tidy(&mut self, coming: impl Fn(u32) -> bool) {
        let used: HashSet<u32> = self.all.iter().map(|t| t.group).collect();
        self.groups.retain(|g| used.contains(&g.id) || coming(g.id));
    }

    pub fn seen(&mut self, id: u32, user: &str) {
        let Some(t) = self.get(id) else { return };
        if !user.is_empty() {
            t.open.insert(user.into());
        }
        let group = t.group;
        t.used = Instant::now();
        self.groups.iter_mut().filter(|g| g.id == group).for_each(|g| g.front = id);
        if self.owner.as_deref() == Some(user) {
            self.last = id;
        }
    }

    // Returns whether nobody has it open any more.
    pub fn leave(&mut self, id: u32, user: &str) -> bool {
        self.get(id).is_some_and(|t| t.open.remove(user) && t.open.is_empty())
    }

    // Where somebody goes when this one closes: next to it, among those they have open.
    pub fn next_for(&self, id: u32, user: &str) -> Option<u32> {
        let at = self.all.iter().position(|t| t.id == id)?;
        let theirs = |t: &&Tab| t.id != id && (self.owner.is_some() || t.open.contains(user));
        let (before, after) = self.all.split_at(at);
        let near: Vec<&Tab> = after.iter().filter(theirs).chain(before.iter().rev().filter(theirs)).collect();
        near.iter().find(|t| t.group == self.all[at].group).or(near.first()).map(|t| t.id)
    }

    pub fn rename(&mut self, group: u32, name: &str) {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_NAME).collect();
        self.groups.iter_mut().filter(|g| g.id == group).for_each(|g| g.name.clone_from(&name));
    }

    pub fn move_to(&mut self, tab: u32, group: Option<u32>) {
        let to = match group {
            Some(g) if self.groups.iter().any(|x| x.id == g) => g,
            Some(_) => return,
            None => self.new_group(),
        };
        if let Some(t) = self.get(tab) {
            t.group = to;
        }
    }

    pub fn book(&self) -> Book {
        let title = |t: &Tab| if t.url.starts_with("about:") || t.url.starts_with("data:") { String::new() } else { t.title.chars().take(200).collect() };
        let icon = |i: &[u8]| if i.is_empty() { 0 } else { browser_icons::key_of(i) };
        Book {
            owner: self.owner.clone(),
            groups: self.groups.iter().map(|g| Group { id: g.id, name: g.name.clone() }).collect(),
            tabs: self.all.iter().map(|t| Leaf { id: t.id, group: t.group, title: title(t), url: if t.real() { t.url.chars().take(2000).collect() } else { String::new() }, icon: icon(&t.icon), playing: t.playing, muted: t.muted, asleep: t.asleep(), loading: t.loading || t.waking, zoom: t.zoom, open: t.open.clone() }).collect(),
            closed: self.kept.iter().map(|k| Closed { id: k.id, name: k.pages.name.clone(), tabs: k.pages.tabs.iter().map(|(_, title, i)| (title.clone(), icon(i))).collect() }).collect(),
            marks: self.marks.iter().map(|(url, title, i)| Site { url: url.clone(), title: title.clone(), icon: icon(i), ..Default::default() }).collect(),
            past: self.past.iter().map(|(url, title, i, at, times)| Site { url: url.clone(), title: title.clone(), icon: icon(i), at: *at, times: *times }).collect(),
            only_marks: self.only_marks,
        }
    }

    fn pages(&self, g: &Shelf) -> Pages {
        let kept: Vec<&Tab> = self.all.iter().filter(|t| t.group == g.id && t.real()).collect();
        let front = kept.iter().position(|t| t.id == g.front).unwrap_or(0);
        Pages { name: g.name.clone(), front, tabs: kept.into_iter().map(|t| (t.url.clone(), t.title.clone(), t.icon.clone())).collect() }
    }

    // Puts a group away for later. One with nothing in it isn't worth keeping.
    pub fn keep(&mut self, group: u32) {
        let Some(pages) = self.groups.iter().find(|g| g.id == group).map(|g| self.pages(g)).filter(|p| !p.tabs.is_empty()) else { return };
        self.groups_made += 1;
        self.kept.insert(0, Kept { id: self.groups_made, pages });
        self.kept.truncate(MAX_CLOSED);
    }

    pub fn mark(&mut self, tab: u32) {
        let Some(t) = self.all.iter().find(|t| t.id == tab && t.real()) else { return };
        let (url, title, icon) = (t.url.clone(), t.title.clone(), t.icon.clone());
        if self.marks.iter().any(|m| m.0 == url) {
            self.unmark(&url);
        } else if self.marks.len() < MAX_MARKS {
            self.marks.push((url, title, icon));
        }
    }

    pub fn unmark(&mut self, url: &str) {
        self.marks.retain(|m| m.0 != url);
    }

    // A favorite somebody wrote, or a change to one that's there.
    pub fn keep_mark(&mut self, was: Option<&str>, url: &str, title: &str) {
        let Some(url) = si::address(url).filter(|u| u.len() <= MAX_ADDRESS) else { return };
        let title: String = title.trim().chars().take(MAX_NAME).collect();
        let site = url.split("://").nth(1).unwrap_or(&url).split(['/', '?', '#']).next().unwrap_or_default();
        let title = if title.is_empty() { site.trim_start_matches("www.").to_string() } else { title };
        let seen = self.marks.iter().map(|m| (&m.0, &m.2)).chain(self.past.iter().map(|p| (&p.0, &p.2))).chain(self.all.iter().map(|t| (&t.url, &t.icon)));
        let icon = seen.filter(|(u, i)| **u == url && !i.is_empty()).map(|(_, i)| i.clone()).next().unwrap_or_default();
        self.marks.retain(|m| m.0 != url || was == Some(m.0.as_str()));
        let new = (url, title, icon);
        match self.marks.iter().position(|m| was == Some(m.0.as_str())) {
            Some(at) => self.marks[at] = new,
            None if self.marks.len() < MAX_MARKS => self.marks.push(new),
            None => {}
        }
    }

    // The page in this tab, once it has said what it's called. The same one again only moves up.
    pub fn been(&mut self, tab: u32, now: i64) {
        let Some(t) = self.all.iter_mut().find(|t| t.id == tab && t.real() && !t.title.is_empty() && !t.title.starts_with("http") && !t.asleep()) else { return };
        let (url, title, icon) = (t.url.clone(), t.title.clone(), t.icon.clone());
        if std::mem::replace(&mut t.noted, url.clone()) == url {
            // Its icon, and sometimes its name, comes later.
            for p in self.past.iter_mut().filter(|p| p.0 == url) {
                (p.1, p.2) = (title.clone(), icon.clone());
            }
            self.marks.iter_mut().filter(|m| m.0 == url && m.2.is_empty()).for_each(|m| m.2 = icon.clone());
            return;
        }
        let times = self.past.iter().find(|p| p.0 == url).map_or(0, |p| p.4);
        self.past.retain(|p| p.0 != url);
        self.past.push_front((url, title, icon, now, times.saturating_add(1)));
        self.past.truncate(MAX_PAST);
    }

    pub fn forget(&mut self, closed: u32) {
        self.kept.retain(|k| k.id != closed);
    }

    // Every tab comes back asleep. Returns the one to wake.
    pub fn reopen(&mut self, closed: u32) -> Option<u32> {
        let at = self.kept.iter().position(|k| k.id == closed)?;
        let pages = self.kept.remove(at).pages;
        self.lay_out(pages)
    }

    fn lay_out(&mut self, p: Pages) -> Option<u32> {
        let group = self.new_group();
        let first = self.made + 1;
        for (url, title, icon) in p.tabs {
            self.made += 1;
            self.all.push(Tab { url, title, icon, group, ..Tab::new(self.made) });
        }
        let front = (first + p.front as u32).min(self.made);
        let g = self.groups.last_mut()?;
        (g.front, g.name) = (front, p.name);
        (front >= first).then_some(front)
    }

    pub fn written(&self) -> String {
        let shown = self.all.iter().find(|t| t.id == self.last).or(self.shown()).map(|t| t.group);
        let open: Vec<&Shelf> = self.groups.iter().filter(|g| self.all.iter().any(|t| t.group == g.id && t.real())).collect();
        let at = open.iter().position(|g| Some(g.id) == shown).unwrap_or(0);
        json!({ "at": at, "groups": open.iter().map(|g| self.pages(g).write()).collect::<Vec<_>>(), "closed": self.kept.iter().map(|k| k.pages.write()).collect::<Vec<_>>(),
            "marks": self.marks.iter().map(|(url, title, i)| json!([url, title, base64::engine::general_purpose::STANDARD.encode(i)])).collect::<Vec<_>>(),
            "past": self.past.iter().map(|(url, title, _, at, times)| json!([url, title, "", at, times])).collect::<Vec<_>>(), "onlyMarks": self.only_marks }).to_string()
    }

    // The way it was when it closed. Returns the tab that was in front.
    pub fn read(&mut self, text: &str) -> Option<u32> {
        let v: Value = serde_json::from_str(text).ok()?;
        let all = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Pages::read).collect::<Vec<_>>();
        for pages in all("closed") {
            self.groups_made += 1;
            self.kept.push(Kept { id: self.groups_made, pages });
        }
        let sites = |k: &str, most: usize| v[k].as_array().into_iter().flatten().filter_map(|s| Some((si::address(s[0].as_str()?)?, s[1].as_str()?.to_string(), base64::engine::general_purpose::STANDARD.decode(s[2].as_str().unwrap_or_default()).unwrap_or_default(), s[3].as_i64().unwrap_or(0), s[4].as_u64().map_or(1, |n| n as u32)))).take(most).collect::<Vec<_>>();
        self.marks = sites("marks", MAX_MARKS).into_iter().map(|(u, t, i, ..)| (u, t, i)).collect();
        self.only_marks = v["onlyMarks"] == true;
        self.past = sites("past", MAX_PAST).into();
        let fronts: Vec<u32> = all("groups").into_iter().filter_map(|p| self.lay_out(p)).collect();
        fronts.get(v["at"].as_u64().unwrap_or(0) as usize).or(fronts.first()).copied()
    }

    // Which tabs can sleep: nobody is there, and they don't make a sound.
    pub fn tired(&mut self, empty: impl Fn(u32) -> bool, now: Instant) -> Vec<u32> {
        let shown = self.shown;
        for t in self.all.iter_mut().filter(|t| t.playing || !empty(t.id)) {
            t.used = now;
        }
        self.all.iter().filter(|t| !t.asleep() && t.id != shown && t.real() && now.saturating_duration_since(t.used) > NAP).map(|t| t.id).collect()
    }

    // What Chromium calls it, so it can be closed there.
    pub fn sleep(&mut self, id: u32) -> Option<(String, String)> {
        let t = self.get(id)?;
        t.waking = false;
        Some((std::mem::take(&mut t.target), std::mem::take(&mut t.session)))
    }

    pub fn awake(&self) -> usize {
        self.all.iter().filter(|t| !t.asleep()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs() -> Tabs {
        let mut t = Tabs::default();
        let g = t.group_near(None);
        for (i, url) in ["https://a.example/", "https://b.example/", "about:blank", "https://c.example/"].iter().enumerate() {
            let id = t.open(&format!("t{i}"), &format!("s{i}"), true);
            let tab = t.get(id).unwrap();
            (tab.url, tab.title, tab.group) = (url.to_string(), format!("Site {i}"), g);
        }
        t
    }

    #[test]
    fn a_tab_is_gone_when_everybody_closed_it() {
        let mut t = tabs();
        for (id, who) in [(1, "mia"), (1, "leo"), (2, "mia"), (4, "leo")] {
            t.seen(id, who);
        }
        assert_eq!((t.next_for(1, "mia"), t.next_for(1, "leo"), t.next_for(1, "kim"), t.next_for(4, "leo")), (Some(2), Some(4), None, Some(1)));
        assert!(!t.leave(1, "mia") && !t.leave(1, "mia") && t.leave(1, "leo"));
        assert!(!t.leave(3, "mia"), "one that nobody ever opened stays");
    }

    #[test]
    fn a_closed_group_comes_back_asleep_and_as_it_was() {
        let mut t = tabs();
        t.seen(4, "leo");
        t.rename(1, "  Daily   news ");
        t.keep(1);
        assert_eq!((t.book().closed[0].name.as_str(), t.book().closed[0].tabs.len()), ("Daily news", 3), "an empty tab isn't kept");
        t.all.clear();
        t.tidy(|_| false);
        assert!(t.groups.is_empty());
        let id = t.book().closed[0].id;
        let front = t.reopen(id).unwrap();
        let b = t.book();
        assert_eq!((b.closed.len(), b.tabs.len(), b.groups[0].name.as_str()), (0, 3, "Daily news"));
        assert!(b.tabs.iter().all(|t| t.asleep) && b.tabs.iter().find(|t| t.id == front).unwrap().url == "https://c.example/");
        assert_eq!(t.reopen(id), None);
    }

    #[test]
    fn everything_is_back_the_next_time() {
        let mut t = tabs();
        t.move_to(2, None);
        t.rename(2, "Second");
        t.get(2).unwrap().icon = vec![1, 2, 3];
        t.seen(2, "leo");
        t.last = 2;
        t.keep(1);
        let mut later = Tabs::default();
        let front = later.read(&t.written()).unwrap();
        let (old, new) = (t.book(), later.book());
        assert_eq!(new.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["", "Second"]);
        assert_eq!((new.closed.len(), new.tabs.len()), (old.closed.len(), 3));
        assert!(new.tabs.iter().find(|t| t.id == front).is_some_and(|t| t.url == "https://b.example/" && t.icon == old.tabs[1].icon));
        assert_eq!((Tabs::default().read("{}"), Tabs::default().read("no")), (None, None));
        let bad = r#"{"at":9,"groups":[{"front":9,"tabs":[{"url":"file:///x"},{"url":"https://a.example/"}]},{"tabs":[]}]}"#;
        assert_eq!((later.read(bad).is_some(), later.all.last().unwrap().url.as_str()), (true, "https://a.example/"));
    }

    #[test]
    fn bookmarks_and_history_stay_and_are_told_once() {
        let mut t = tabs();
        (t.mark(1), t.mark(2), t.mark(3), t.mark(1));
        assert_eq!(t.book().marks.iter().map(|m| m.url.as_str()).collect::<Vec<_>>(), ["https://b.example/"], "a second time takes it away, and an empty tab has nothing to mark");
        (t.been(1, 10), t.been(2, 20), t.been(1, 25));
        t.get(1).unwrap().noted.clear();
        (t.been(1, 30), t.been(1, 40), t.been(3, 50));
        assert_eq!(t.book().past.iter().map(|p| (p.title.as_str(), p.at)).collect::<Vec<_>>(), [("Site 0", 30), ("Site 1", 20)]);
        let mut later = Tabs::default();
        later.read(&t.written());
        assert_eq!((later.book().marks, later.book().past), (t.book().marks, t.book().past));
        t.unmark("https://b.example/");
        t.past.clear();
        t.been(1, 60);
        assert!(t.past.is_empty(), "an open page isn't a new visit");
        assert!(t.book().marks.is_empty());
    }

    #[test]
    fn favorites_can_be_written_and_changed() {
        let mut t = tabs();
        let all = |t: &Tabs| t.book().marks.into_iter().map(|m| (m.url, m.title)).collect::<Vec<_>>();
        let site = |url: &str, title: &str| (url.to_string(), title.to_string());
        t.keep_mark(None, "a.example", "  Mine ");
        t.keep_mark(None, "https://www.b.example/x?y", "");
        t.keep_mark(None, "file:///etc/passwd", "no");
        assert_eq!(all(&t), [site("https://a.example", "Mine"), site("https://www.b.example/x?y", "b.example")]);
        t.keep_mark(Some("https://a.example"), "https://c.example", "C");
        assert_eq!(all(&t)[0], site("https://c.example", "C"), "in the same place");
        t.keep_mark(Some("https://c.example"), "https://www.b.example/x?y", "B");
        assert_eq!(all(&t), [site("https://www.b.example/x?y", "B")], "never twice");
        t.only_marks = true;
        let mut later = Tabs::default();
        later.read(&t.written());
        assert!(later.book().only_marks && all(&later) == all(&t));
    }

    #[test]
    fn a_tab_sleeps_when_nobody_needs_it() {
        let mut t = tabs();
        t.shown = 1;
        t.get(2).unwrap().playing = true;
        let later = Instant::now() + NAP + Duration::from_secs(1);
        assert_eq!(t.tired(|id| id != 4, later), [0; 0], "one is shown, one plays, one is empty and one is looked at");
        t.get(2).unwrap().playing = false;
        assert_eq!(t.tired(|_| true, later + NAP + Duration::from_secs(1)), [2, 4]);
        assert_eq!((t.sleep(2), t.awake()), (Some(("t1".into(), "s1".into())), 3));
        assert!(t.book().tabs[1].asleep);
    }

    #[test]
    fn a_group_without_tabs_goes_unless_one_is_coming() {
        let mut t = tabs();
        let new = t.new_group();
        t.tidy(|g| g == new);
        assert_eq!(t.groups.len(), 2);
        t.move_to(1, Some(99));
        t.tidy(|_| false);
        assert_eq!((t.groups.len(), t.all[0].group), (1, 1));
    }
}
