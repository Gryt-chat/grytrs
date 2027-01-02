use gryt_core::page_list::{Held, Rect, Scroller, Sticky, cross};
use style::values::computed::{Length, Overflow, PositionProperty};
use style::values::generics::position::GenericInset;

use crate::boxes::What;
use crate::draw::{Draw, STILL, around};
use crate::sizes::edges;

const MAX_BOXES: usize = 200;

// The boxes that somebody can scroll, and what sticks while they do.
#[derive(Debug, Default)]
pub(crate) struct Scrolls {
    pub boxes: Vec<Scroller>,
    pub sticky: Vec<Sticky>,
    // All there is to see in each of them.
    pub rooms: Vec<Rect>,
    // Which one each box of the page makes, and what it's in itself.
    pub own: Vec<Option<u16>>,
    pub held: Vec<Held>,
}

impl Scrolls {
    pub fn new(n: usize) -> Scrolls {
        Scrolls { own: vec![None; n], held: vec![[None; 2]; n], ..Default::default() }
    }

    // What the things in this box are in.
    pub fn within(&self, i: usize) -> Held {
        self.own[i].map_or(self.held[i], |s| [Some(s), None])
    }
}

impl Draw<'_, '_> {
    // What this box scrolls and sticks with, and what's seen of it. The one it's in comes first.
    pub(crate) fn hold(&mut self, i: usize, size: [f32; 2]) {
        let up = self.b.all[i].up.filter(|_| !self.is_fixed(i));
        self.scrolls.held[i] = up.map_or([None; 2], |u| self.scrolls.within(u));
        if let Some(s) = self.sticks(i, size) {
            self.scrolls.held[i][1] = Some(self.scrolls.sticky.len() as u16);
            self.scrolls.sticky.push(s);
        }
        self.clips[i] = self.clip(i);
        if let Some((s, room)) = self.scrolls_itself(i) {
            self.scrolls.own[i] = Some(self.scrolls.boxes.len() as u16);
            self.scrolls.boxes.push(s);
            self.scrolls.rooms.push(room);
        }
    }

    fn is_page(&self, i: usize) -> bool {
        let x = &self.b.all[i];
        x.up.is_none() || x.node.and_then(|n| self.looks.page.element(n)).is_some_and(|e| e.is("body"))
    }

    // shortcut: only to the top, and one that sticks inside another only follows the outer one.
    fn sticks(&self, i: usize, size: [f32; 2]) -> Option<Sticky> {
        let x = &self.b.all[i];
        let [inner, outer] = self.scrolls.held[i];
        let GenericInset::LengthPercentage(top) = &x.look.get_position().top else { return None };
        if x.node.is_none() || x.look.get_box().position != PositionProperty::Sticky || self.fixed[i] || outer.is_some() || self.moves[i] != STILL {
            return None;
        }
        let home = x.up?;
        let mut up = Some(home);
        while let Some(u) = up.filter(|u| self.scrolls.own[*u].is_none()) {
            // One that hides what sticks out keeps it from following the page.
            if self.b.all[u].look.get_box().overflow_y.is_scrollable() && !self.is_page(u) {
                return None;
            }
            up = self.b.all[u].up;
        }
        let (r, h, l) = (self.rect(i), self.rect(home), &self.b.all[home].layout);
        let scroller = inner.map(|s| (&self.scrolls.boxes[usize::from(s)], self.scrolls.rooms[usize::from(s)]));
        let end = match scroller {
            Some((_, room)) if self.scrolls.own[home] == inner => room[1] + room[3],
            _ => h[1] + h[3] - l.border.bottom,
        };
        let top = top.resolve(Length::new(scroller.map_or(size[1], |(s, _)| s.at[3]))).px();
        Some(Sticky { at: r[1], top, first: r[1], last: (end - l.padding.bottom - x.layout.margin.bottom - r[3]).max(r[1]), inner })
    }

    // shortcut: not one that's turned or made bigger, and one that only a site's own code scrolls stands still.
    fn scrolls_itself(&self, i: usize) -> Option<(Scroller, Rect)> {
        let x = &self.b.all[i];
        let node = x.node.filter(|_| !self.is_page(i) && !matches!(x.what, What::Thing(_)) && self.scrolls.boxes.len() < MAX_BOXES)?;
        let (b, l, m) = (x.look.get_box(), &x.layout, self.moves[i]);
        // Taffy doesn't tell it for things in a row.
        let style = self.b.style(i);
        let bar = |o| if o == taffy::style::Overflow::Scroll { style.scrollbar_width } else { 0.0 };
        let gutter = [bar(style.overflow.x), bar(style.overflow.y)];
        let goes = |o: Overflow, far: f32| if matches!(o, Overflow::Auto | Overflow::Scroll) && far > 1.0 { far } else { 0.0 };
        let (r, [top, right, bottom, left]) = (self.rect(i), edges(&x.look));
        let room = [r[2] - left - right - gutter[1], r[3] - top - bottom - gutter[0]];
        let all = &l.scrollable_overflow_rect;
        let most = [goes(b.overflow_x, all.right - room[0]), goes(b.overflow_y, all.bottom - room[1])];
        if most == [0.0; 2] || m[..4] != STILL[..4] {
            return None;
        }
        let all = around(m, [r[0] + left, r[1] + top, room[0], room[1]]);
        let at = cross(self.clips[i], all);
        let [inside, sticky] = self.scrolls.held[i];
        let s = Scroller { id: self.looks.page.nodes[node as usize].id, at, fixed: self.fixed[i], by: [0.0; 2], most, bars: gutter.map(|g| g > 0.0), gutter, inside, sticky };
        (at[2] >= 1.0 && at[3] >= 1.0).then_some((s, [all[0], all[1], all[2] + most[0], all[3] + most[1]]))
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_list::{Page, What};
    use gryt_core::page_tree::Branch;

    use crate::boxes::tests::{el, laid, words};
    use crate::draw::{Drawn, page};

    fn drawn(css: &str, kids: Vec<Branch>) -> Drawn {
        laid(css, kids, |b, l| page(b, l, [200.0, 100.0]))
    }

    fn of(id: i64, class: &str, kids: Vec<Branch>) -> Branch {
        el(id as _, "div", class, kids)
    }

    // Where the box of this colour is, and what's seen of it, when the page and the boxes in it have scrolled this far.
    fn seen(d: &Drawn, fill: u32, down: f32, by: &[f32]) -> ([f32; 4], [f32; 4]) {
        let p = Page { boxes: d.boxes.clone(), sticky: d.sticky.clone(), ..Default::default() };
        let i = d.items.iter().find(|i| matches!(i.what, What::Box { fill: f, .. } if f == fill)).unwrap();
        p.laid(i.at, i.clip, [i.inner, i.sticky], down, |s| [0.0, by[d.boxes.iter().position(|b| b.id == s.id).unwrap()]])
    }

    #[test]
    fn what_is_in_a_box_that_scrolls_is_all_there_and_moves_with_it() {
        let css = ".s{overflow:auto;width:50px;height:30px;border:2px solid #000;padding:5px} .a{height:40px} .b{height:60px;background:#00000b}";
        let d = drawn(css, vec![of(2, "s", vec![of(3, "a", vec![]), of(4, "b", vec![])])]);
        let s = d.boxes[0];
        assert_eq!((s.id, s.at, s.most, s.inside), (2, [2.0, 2.0, 60.0, 40.0], [0.0, 70.0], None));
        assert_eq!(seen(&d, 0xbff, 0.0, &[0.0]), ([7.0, 47.0, 50.0, 60.0], [2.0, 2.0, 60.0, 40.0]));
        assert_eq!(seen(&d, 0xbff, 0.0, &[70.0]).0, [7.0, -23.0, 50.0, 60.0]);
        assert_eq!(d.items[0].at[3], 100.0, "the page isn't longer because of it");
        assert!(d.items.iter().filter(|i| matches!(i.what, What::Border { .. })).all(|i| i.inner.is_none()), "its own border stays");
    }

    #[test]
    fn words_right_in_one_scroll_too() {
        let d = drawn(".s{overflow-y:scroll;width:40px;height:20px}", vec![of(2, "s", vec![words(3, "one two three four five")])]);
        assert!(d.items.iter().filter(|i| matches!(i.what, What::Text(_))).all(|i| i.inner == Some(0)) && d.boxes[0].most[1] == 20.0, "{d:?}");
    }

    #[test]
    fn only_what_fits_too_little_scrolls_and_what_is_hidden_doesnt() {
        let css = "div{width:50px;height:30px} .s{overflow:auto} .h{overflow:hidden} .i{height:90px}";
        assert!(drawn(css, vec![of(2, "s", vec![of(3, "", vec![])]), of(4, "h", vec![of(5, "i", vec![])])]).boxes.is_empty());
    }

    #[test]
    fn a_scrollbar_takes_the_room_that_chromium_gave_it() {
        let css = "body{display:flex} .s{overflow:auto;width:50px;height:30px} .a{height:90px;background:#00000a}";
        let bars = std::collections::HashMap::from([(2, [0.0, 15.0])]);
        let d = crate::boxes::tests::laid_with(css, vec![of(2, "s", vec![of(3, "a", vec![])])], &bars, |b, l| page(b, l, [200.0, 100.0]));
        assert_eq!((d.boxes[0].at, d.boxes[0].bars, d.boxes[0].most), ([0.0, 0.0, 35.0, 30.0], [false, true], [0.0, 60.0]));
        assert_eq!(seen(&d, 0xaff, 0.0, &[0.0]).0, [0.0, 0.0, 35.0, 90.0]);
    }

    #[test]
    fn a_header_sticks_to_the_window_until_its_part_of_the_page_ends() {
        let css = ".w{padding-top:20px;height:200px} .h{position:sticky;top:5px;height:10px;background:#00000a} .in{height:4px;background:#00000b} .e{height:500px}";
        let d = drawn(css, vec![of(2, "w", vec![of(3, "h", vec![of(4, "in", vec![])])]), of(5, "e", vec![])]);
        assert_eq!([0.0, 10.0, 100.0, 400.0].map(|y| seen(&d, 0xaff, y, &[]).0[1]), [20.0, 20.0, 105.0, 210.0]);
        assert_eq!(seen(&d, 0xbff, 100.0, &[]).0[1], 105.0, "with what's in it");
    }

    #[test]
    fn one_in_a_box_sticks_to_that_box() {
        let css = ".s{overflow:auto;height:50px} .h{position:sticky;top:0;height:10px;background:#00000a} .e{height:200px} .up{height:30px}";
        let d = drawn(css, vec![of(9, "up", vec![]), of(2, "s", vec![of(6, "up", vec![]), of(3, "h", vec![]), of(5, "e", vec![])])]);
        assert_eq!([0.0, 20.0, 100.0].map(|y| seen(&d, 0xaff, 0.0, &[y]).0[1]), [60.0, 40.0, 30.0]);
        assert_eq!(seen(&d, 0xaff, 0.0, &[100.0]).1[1], 30.0);
    }

    #[test]
    fn a_menu_that_sticks_can_scroll_by_itself() {
        let css = ".w{height:1000px} .m{position:sticky;top:0;height:50px;overflow:auto} .e{height:200px;background:#00000a}";
        let d = drawn(css, vec![of(2, "w", vec![of(3, "m", vec![of(4, "e", vec![])])])]);
        let (at, clip) = seen(&d, 0xaff, 300.0, &[20.0]);
        assert_eq!((at[1], clip[1], clip[3]), (280.0, 300.0, 50.0));
    }
}
