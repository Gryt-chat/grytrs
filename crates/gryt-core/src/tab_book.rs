use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

// The number the server hands the book out under, where a page has its tab's.
pub const PAGE: u32 = 0;
// The same with the history in it, for whoever may see that. The server picks which one to give.
pub const PAGE_WITH_PAST: u32 = u32::MAX;
// The same number with this is the tab's page as a tree, for apps that work out how it looks themselves.
pub const TREE: u32 = 1 << 30;

// Every tab of a shared browser, the groups they're in, and who has which open.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    // Whose browser it is. Nobody's when it's public.
    pub owner: Option<String>,
    pub groups: Vec<Group>,
    pub tabs: Vec<Leaf>,
    // Groups the owner closed and can open again.
    pub closed: Vec<Closed>,
    pub marks: Vec<Site>,
    // Where this browser has been, the last one first.
    pub past: Vec<Site>,
    // A new tab shows the favorites and nothing else.
    pub only_marks: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Site {
    pub url: String,
    pub title: String,
    pub icon: u16,
    // When, in milliseconds since 1970. 0 for a bookmark.
    pub at: i64,
    // How many times it was opened. 0 for a bookmark.
    pub times: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Group {
    pub id: u32,
    // Empty until somebody names it.
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Leaf {
    pub id: u32,
    pub group: u32,
    pub title: String,
    pub url: String,
    pub icon: u16,
    pub playing: bool,
    pub muted: bool,
    pub asleep: bool,
    // Its page is on its way.
    pub loading: bool,
    // In percent, for everyone in this tab. 0 from a server that can't.
    pub zoom: u16,
    pub open: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Closed {
    pub id: u32,
    pub name: String,
    // Each tab's title and icon.
    pub tabs: Vec<(String, u16)>,
}

// What somebody wants done with tabs, beyond what the page's own input can say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    // Closes a tab for whoever asks. It's gone when nobody has it open.
    Leave(u32),
    LeaveGroup(u32),
    NewGroup,
    // Into this group, or a new one.
    Move { tab: u32, group: Option<u32> },
    Rename { group: u32, name: String },
    // A closed group, by its number.
    Reopen(u32),
    Forget(u32),
    Zoom { tab: u32, percent: u16 },
    // Bookmarks the page in this tab, or no longer.
    Mark(u32),
    Unmark(String),
    // A favorite somebody writes, or changes: the address it had before.
    Keep { was: Option<String>, url: String, title: String },
    OnlyMarks(bool),
    // Takes one site out of the history.
    Drop(String),
    ClearPast,
}

pub const ZOOMS: [u16; 13] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300];

// The next step up or down from here.
pub fn zoomed(now: u16, up: bool) -> u16 {
    let next = if up { ZOOMS.iter().find(|z| **z > now) } else { ZOOMS.iter().rev().find(|z| **z < now) };
    next.copied().unwrap_or(now.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1]))
}

pub const MAX_NAME: usize = 40;
pub const MAX_ON_NEW_TAB: usize = 12;

impl Book {
    fn has(&self, me: &str, t: &Leaf) -> bool {
        self.owner.is_some() || t.open.contains(me)
    }

    pub fn mine(&self, me: &str, group: u32) -> Vec<&Leaf> {
        self.tabs.iter().filter(|t| t.group == group && self.has(me, t)).collect()
    }

    // What a new tab shows: the favorites, and then the sites that were opened most. True for a favorite.
    pub fn on_new_tab(&self) -> Vec<(&Site, bool)> {
        let mut often: Vec<&Site> = self.past.iter().filter(|p| !self.only_marks && !self.marks.iter().any(|m| m.url == p.url)).collect();
        often.sort_by_key(|p| std::cmp::Reverse((p.times, p.at)));
        self.marks.iter().map(|m| (m, true)).chain(often.into_iter().map(|p| (p, false))).take(MAX_ON_NEW_TAB).collect()
    }

    // What the others in this group have open and I don't.
    pub fn others(&self, me: &str, group: u32) -> Vec<&Leaf> {
        self.tabs.iter().filter(|t| t.group == group && !self.has(me, t)).collect()
    }

    pub fn group_of(&self, tab: u32) -> Option<u32> {
        self.tabs.iter().find(|t| t.id == tab).map(|t| t.group)
    }

    // Its own name, or the title of the tab most people in it look at. Empty for a new one.
    pub fn name_of(&self, group: u32, looks: &HashMap<u32, u32>) -> &str {
        let Some(g) = self.groups.iter().find(|g| g.id == group) else { return "" };
        if !g.name.is_empty() {
            return &g.name;
        }
        self.front(group, looks).map_or("", |t| &t.title)
    }

    pub fn front(&self, group: u32, looks: &HashMap<u32, u32>) -> Option<&Leaf> {
        let on = |t: &Leaf| looks.values().filter(|l| **l == t.id).count();
        // The first of those with the most.
        self.tabs.iter().filter(|t| t.group == group).rev().max_by_key(|t| on(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u32, group: u32, open: &[&str]) -> Leaf {
        Leaf { id, group, title: format!("t{id}"), open: open.iter().map(|o| o.to_string()).collect(), ..Default::default() }
    }

    fn ids(tabs: Vec<&Leaf>) -> Vec<u32> {
        tabs.iter().map(|t| t.id).collect()
    }

    #[test]
    fn a_tab_is_mine_when_i_have_it_open_and_a_private_ones_are_everybodys() {
        let mut b = Book { groups: vec![Group { id: 1, name: String::new() }], tabs: vec![tab(1, 1, &["mia"]), tab(2, 1, &["leo", "mia"]), tab(3, 1, &["leo"]), tab(4, 2, &["mia"])], ..Default::default() };
        assert_eq!((ids(b.mine("mia", 1)), ids(b.others("mia", 1))), (vec![1, 2], vec![3]));
        b.owner = Some("leo".into());
        assert_eq!((ids(b.mine("mia", 1)), b.others("mia", 1).len()), (vec![1, 2, 3], 0));
    }

    #[test]
    fn a_new_tab_has_the_favorites_first_and_then_what_is_opened_most() {
        let site = |url: &str, times: u32, at: i64| Site { url: url.into(), times, at, ..Default::default() };
        let mut b = Book { marks: vec![site("m", 0, 0), site("b", 0, 0)], past: vec![site("a", 1, 9), site("b", 7, 8), site("c", 5, 7), site("d", 5, 8)], ..Default::default() };
        let urls = |b: &Book| b.on_new_tab().iter().map(|(s, mark)| format!("{}{}", s.url, if *mark { "*" } else { "" })).collect::<Vec<_>>();
        assert_eq!(urls(&b), ["m*", "b*", "d", "c", "a"]);
        b.only_marks = true;
        assert_eq!(urls(&b), ["m*", "b*"]);
    }

    #[test]
    fn a_group_without_a_name_has_the_one_of_the_tab_most_look_at() {
        let mut b = Book { groups: vec![Group { id: 1, name: String::new() }], tabs: vec![tab(1, 1, &[]), tab(2, 1, &[])], ..Default::default() };
        let looks = |l: &[(u32, u32)]| l.iter().copied().collect::<HashMap<_, _>>();
        assert_eq!((b.name_of(1, &looks(&[])), b.name_of(1, &looks(&[(7, 2)])), b.name_of(9, &looks(&[]))), ("t1", "t2", ""));
        b.groups[0].name = "Daily".into();
        assert_eq!(b.name_of(1, &looks(&[(7, 2)])), "Daily");
    }

    #[test]
    fn zoom_goes_in_steps() {
        assert_eq!([zoomed(100, true), zoomed(100, false), zoomed(300, true), zoomed(50, false), zoomed(0, true), zoomed(95, false)], [110, 90, 300, 50, 50, 90]);
    }

    #[test]
    fn a_newer_book_is_still_read() {
        let b: Book = serde_json::from_str(r#"{"tabs":[{"id":3,"later":1}],"later":[]}"#).unwrap();
        assert_eq!((b.tabs[0].id, b.owner), (3, None));
        let w = Wish::Move { tab: 3, group: None };
        assert_eq!(serde_json::from_slice::<Wish>(&serde_json::to_vec(&w).unwrap()).unwrap(), w);
    }
}
