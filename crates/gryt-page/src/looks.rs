use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use euclid::{Scale, Size2D};
use servo_arc::Arc;
use style::context::{RegisteredSpeculativePainter, RegisteredSpeculativePainters, SharedStyleContext, StyleContext};
use style::device::Device;
use style::animation::{Animation, AnimationState, DocumentAnimationSet, KeyframesIterationState};
use style::device::servo::{FontMetricsProvider, MediaData};
use style::dom::{TElement, TNode};
use style::driver::traverse_dom;
use style::font_metrics::FontMetrics;
use style::media_queries::{MediaList, MediaType};
use style::parser::ParserContext;
use style::properties::ComputedValues;
use style::properties::style_structs::Font;
use style::queries::values::{PrefersColorScheme, PrefersContrast, PrefersReducedMotion, PrefersReducedTransparency};
use style::selector_parser::{PseudoElement, SnapshotMap};
use style::servo::media_features::PointerCapabilities;
use style::shared_lock::StylesheetGuards;
use style::stylesheets::{AllowImportRules, CssRuleType, DocumentStyleSheet, Origin, Stylesheet};
use style::stylist::Stylist;
use style::traversal::{DomTraversal, recalc_style_at};
use style::traversal_flags::TraversalFlags;
use style::values::computed::font::GenericFontFamily;
use style::values::computed::{CSSPixelLength, Length};
use style::values::computed::font::FontSize;
use style::values::generics::NonNegative;
use style::values::specified::font::{KeywordInfo, QueryFontMetricsFlags};
use style::Atom;
use style_traits::ParsingMode;

use gryt_core::page_tree::{Branch, Change, Id, Tree, What};

use crate::dom::{E, N};
use crate::letters::Letters;
use crate::lines::Memory;
use crate::page::{At, Kind, Page};

// What the page is shown on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub size: [f32; 2],
    pub scale: f32,
    pub dark: bool,
}

// What styles asked about letters, for units like `ch`, and what they were told.
type Asked = std::sync::Arc<Mutex<HashMap<(String, u32), (Font, Option<[f32; 4]>)>>>;

// Styles are worked out without the one that measures letters, so the first time they go by a guess.
#[derive(Debug)]
struct Told(Asked);

impl FontMetricsProvider for Told {
    fn query_font_metrics(&self, _: bool, font: &Font, size: CSSPixelLength, _: QueryFontMetricsFlags) -> FontMetrics {
        let mut asked = self.0.lock().unwrap();
        let key = (format!("{} {} {:?}", crate::letters::families(font), font.font_weight.value(), font.font_style), size.px().to_bits());
        let (_, told) = asked.entry(key).or_insert_with(|| {
            let mut font = font.clone();
            font.font_size = FontSize { computed_size: NonNegative(size), used_size: NonNegative(size), keyword_info: KeywordInfo::none() };
            (font, None)
        });
        told.map_or_else(FontMetrics::default, |[zero, x, cap, up]| FontMetrics {
            zero_advance_measure: Some(Length::new(zero)),
            x_height: Some(Length::new(x)),
            cap_height: Some(Length::new(cap)),
            ascent: Length::new(up),
            ..FontMetrics::default()
        })
    }

    fn base_size_for_generic(&self, generic: GenericFontFamily) -> Length {
        Length::new(if generic == GenericFontFamily::Monospace { 13.0 } else { 16.0 })
    }
}

struct NoPainters;

impl RegisteredSpeculativePainters for NoPainters {
    fn get(&self, _: &Atom) -> Option<&dyn RegisteredSpeculativePainter> {
        None
    }
}

struct Walk<'a>(SharedStyleContext<'a>);

impl<'a> DomTraversal<E<'a>> for Walk<'_> {
    fn process_preorder<F: FnMut(N<'a>)>(&self, context: &mut StyleContext<E<'a>>, node: N<'a>, note_child: F) {
        let Some(e) = node.element() else { return };
        // SAFETY: nobody else has this element while it's being gone through.
        unsafe {
            let mut data = e.ensure_data();
            recalc_style_at(self, context, e, &mut data, note_child);
            e.unset_dirty_descendants();
        }
    }

    fn process_postorder(&self, _: &mut StyleContext<E<'a>>, _: N<'a>) {}

    fn needs_postorder_traversal() -> bool {
        false
    }

    fn shared_context(&self) -> &SharedStyleContext<'_> {
        &self.0
    }
}

// A font the site brings with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub family: String,
    pub weight: (f32, f32),
    pub slanted: bool,
    // What the server calls its files, the best first.
    pub files: Vec<String>,
    // The letters it's for. Empty for all.
    pub letters: Vec<(u32, u32)>,
}

// What changed on a page, as far as it can change how something looks.
#[derive(Debug, Default)]
pub struct Touched {
    // Everything can be another way now.
    all: bool,
    // Elements came or went.
    structure: bool,
    // Classes, tags and attributes that came or went.
    names: HashSet<String>,
    // What's in these can.
    under: HashSet<Id>,
}

impl Touched {
    // Everything there is, for a page that's new.
    pub fn all() -> Touched {
        Touched { all: true, ..Default::default() }
    }

    // Before the change is made, as it can be about something that's gone after it.
    pub fn note(&mut self, tree: &Tree, change: &Change) {
        // Those beside it can look different too, and what it's in when that's empty or not.
        let (near, levels) = match change {
            Change::Text { id, text } => {
                let was = tree.get(*id).map(|n| &n.what);
                if !text.is_empty() && !matches!(was, Some(What::Text(t)) if t.is_empty()) {
                    return;
                }
                self.structure = true;
                (Some(*id), 2)
            }
            Change::Attr { id, name, value } => {
                self.names.insert(name.clone());
                if ["class", "id"].contains(&name.as_str()) {
                    let was = tree.get(*id).and_then(|n| if let What::Element { attrs, .. } = &n.what { attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str()) } else { None });
                    let each = |v: Option<&str>| v.unwrap_or_default().split_whitespace().map(String::from).collect::<HashSet<_>>();
                    self.names.extend(each(was).symmetric_difference(&each(value.as_deref())).cloned());
                }
                (Some(*id), 1)
            }
            Change::In { parent, branch, .. } => {
                self.came(branch);
                (Some(*parent), 1)
            }
            Change::Kids { parent, kids } => {
                kids.iter().for_each(|k| self.came(k));
                tree.get(*parent).iter().flat_map(|n| &n.kids).for_each(|k| self.went(tree, *k));
                (Some(*parent), 1)
            }
            Change::Out(id) => {
                self.went(tree, *id);
                (Some(*id), 2)
            }
            _ => (None, 0),
        };
        let up = |id: Id| tree.get(id).and_then(|n| n.parent);
        match (0..levels).try_fold(near, |id, _| id.map(up)).flatten() {
            Some(id) if tree.get(id).is_some_and(|n| matches!(n.what, What::Element { .. })) => drop(self.under.insert(id)),
            _ => self.all = true,
        }
    }

    fn named(&mut self, what: &What) {
        self.structure = true;
        if let What::Element { tag, attrs, .. } = what {
            self.names.insert(tag.clone());
            for (n, v) in attrs {
                self.names.insert(n.clone());
                if ["class", "id"].contains(&n.as_str()) {
                    self.names.extend(v.split_whitespace().map(String::from));
                }
            }
        }
    }

    fn came(&mut self, b: &Branch) {
        self.named(&b.what);
        b.inside.iter().for_each(|i| self.came(i));
        b.kids.iter().for_each(|k| self.came(k));
    }

    fn went(&mut self, tree: &Tree, id: Id) {
        let Some(n) = tree.get(id) else { return };
        self.named(&n.what);
        n.inside.iter().chain(&n.kids).for_each(|k| self.went(tree, *k));
    }

    // True when a rule that looks inside elements can find something else now.
    fn is_seen_by(&self, looked_for: &HashSet<String>) -> bool {
        const PLACES: [&str; 11] = ["*", "empty", "not", "first-child", "last-child", "only-child", "nth-child", "nth-last-child", "first-of-type", "last-of-type", "only-of-type"];
        if looked_for.contains("\\") && (self.structure || !self.names.is_empty()) {
            return true;
        }
        // Our own names have a space first, and the one for the cursor in a field is called something else in a style.
        let focus = || ["focus", "focus-within", "focus-visible"].iter().any(|n| looked_for.contains(*n));
        self.names.iter().any(|n| looked_for.contains(n.trim().to_ascii_lowercase().as_str()) || n == " caret" && focus()) || self.structure && PLACES.iter().any(|p| looked_for.contains(*p))
    }
}

// Every name in what the rules of a sheet look for with :has(), in small letters.
fn looks_for(css: &str) -> HashSet<String> {
    let mut all = HashSet::new();
    for (i, _) in css.match_indices(":has(") {
        let (mut deep, mut word) = (1, String::new());
        for c in css[i + 5..].chars() {
            match c {
                '(' => deep += 1,
                ')' => deep -= 1,
                // One that's written another way could be anything.
                '\\' => drop(all.insert("\\".into())),
                '*' => drop(all.insert("*".into())),
                _ => {}
            }
            if c.is_alphanumeric() || "-_".contains(c) || !c.is_ascii() {
                word.push(c.to_ascii_lowercase());
            } else if !word.is_empty() {
                all.insert(std::mem::take(&mut word));
            }
            if deep == 0 {
                break;
            }
        }
    }
    all
}

pub struct Looks {
    pub page: Page,
    stylist: Stylist,
    // What's been read of the sheets, with what they look for inside elements, and which of them the page itself has.
    sheets: HashMap<u64, (Arc<Stylesheet>, HashSet<String>)>,
    order: Vec<u64>,
    // The steps of what the site's code moves, that the stylist knows.
    steps: HashSet<String>,
    screen: Screen,
    // The words that were measured for it.
    pub(crate) lines: Memory,
    asked: Asked,
    // The page's own animations, and the time they go by, in seconds.
    moving: DocumentAnimationSet,
    pub now: f64,
}

fn device(page: &Page, screen: Screen, asked: Asked) -> Device {
    let size = Size2D::new(screen.size[0], screen.size[1]);
    Device::new(
        ComputedValues::initial_values_with_font_override(Font::initial_values()),
        Box::new(Told(asked)),
        "Submit".into(),
        // Only for random() in a style, where any two numbers do.
        (1, 2),
        MediaData {
            media_type: MediaType::screen(),
            viewport_size: size,
            device_size: size.cast_unit() * screen.scale,
            device_pixel_ratio: Scale::new(screen.scale),
            quirks_mode: page.quirks,
            prefers_color_scheme: if screen.dark { PrefersColorScheme::Dark } else { PrefersColorScheme::Light },
            prefers_contrast: PrefersContrast::NoPreference,
            prefers_reduced_motion: PrefersReducedMotion::NoPreference,
            prefers_reduced_transparency: PrefersReducedTransparency::NoPreference,
            primary_pointer_capabilities: PointerCapabilities::FINE | PointerCapabilities::HOVER,
            all_pointer_capabilities: PointerCapabilities::FINE | PointerCapabilities::HOVER,
        },
    )
}

impl Looks {
    // `css` has the sheets by the names that the page's elements know them by.
    pub fn new(page: Page, css: &HashMap<String, String>, screen: Screen) -> Looks {
        static ON: std::sync::Once = std::sync::Once::new();
        ON.call_once(crate::switches::all);
        Looks::from(page, css, screen, None)
    }

    // The same page after something changed. Sheets that are as they were aren't read again, and looks that can't have changed are kept.
    pub fn again(mut self, tree: &Tree, css: &HashMap<String, String>, screen: Screen, touched: &Touched) -> Looks {
        let page = Page::with_lock(tree, self.page.lock.clone());
        for (id, at) in &page.at {
            let old = self.page.at.get(id).and_then(|at| self.page.element(*at));
            if let Some((old, new)) = old.zip(page.element(*at)) {
                (0..2).for_each(|i| new.room[i].store(old.room[i].load(Ordering::Relaxed), Ordering::Relaxed));
                new.moves.store(old.moves.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        }
        let mut old = std::mem::replace(&mut self.page, Page::with_lock(&Tree::default(), page.lock.clone()));
        self.page.quirks = old.quirks;
        let same_rules = (self.order.clone(), screen == self.screen && page.quirks == old.quirks);
        let lines = std::mem::take(&mut self.lines).next();
        let (moving, now) = (std::mem::take(&mut self.moving), self.now);
        let mut looks = Looks::from(page, css, screen, Some(self));
        (looks.lines, looks.moving, looks.now) = (lines, moving, now);
        if !touched.all && same_rules == (looks.order.clone(), true) && !looks.sheets.values().any(|s| touched.is_seen_by(&s.1)) {
            looks.keep(&mut old, touched);
        }
        looks
    }

    // Measures the letters that styles asked about. True when a style went by something else, and has to be worked out again.
    pub fn measure(&self, letters: &mut dyn Letters) -> bool {
        let mut news = false;
        for (font, told) in self.asked.lock().unwrap().values_mut() {
            let f = letters.font(font);
            let (m, zero) = (letters.metrics(f), letters.shape(f, "0").iter().map(|g| g.1).sum());
            let now = Some([zero, m.x, m.cap, m.up]);
            news |= *told != now;
            *told = now;
        }
        news
    }

    // For when letters are as wide as another font has them.
    pub fn forget_words(&mut self) {
        self.lines = Memory::default();
    }

    fn keep(&mut self, old: &mut Page, touched: &Touched) {
        let page = &mut self.page;
        let mut stale = vec![false; page.nodes.len()];
        let mut left: Vec<At> = touched.under.iter().filter_map(|id| page.at.get(id).copied()).collect();
        while let Some(at) = left.pop() {
            if !std::mem::replace(&mut stale[at as usize], true) {
                left.extend(page.kids(at));
                left.extend(page.element(at).and_then(|e| e.shadow));
            }
        }
        for at in 0..page.nodes.len() {
            let Some(was) = old.at.get(&page.nodes[at].id).copied().filter(|_| !stale[at]) else { continue };
            let (Kind::Element(e), Kind::Element(o)) = (&mut page.nodes[at].kind, &mut old.nodes[was as usize].kind) else { continue };
            if o.looked_at() {
                e.data = std::mem::take(&mut o.data);
                e.data.borrow_mut().clear_restyle_flags_and_damage();
                (e.has_data, e.dirty) = (true.into(), false.into());
            }
        }
        // The way down to those without a look is gone through again.
        for at in 0..page.nodes.len() as At {
            if page.element(at).is_none_or(|e| e.looked_at()) {
                continue;
            }
            let mut up = Some(at);
            while let Some(n) = up {
                up = match &page.nodes[n as usize].kind {
                    Kind::Shadow(s) => Some(s.host),
                    _ => page.nodes[n as usize].parent,
                };
                if let Some(e) = up.and_then(|u| page.element(u)).filter(|e| e.looked_at()) && e.dirty.swap(true, Ordering::Relaxed) {
                    break;
                }
            }
        }
    }

    fn from(mut page: Page, css: &HashMap<String, String>, screen: Screen, old: Option<Looks>) -> Looks {
        let quirks = page.quirks;
        // What was read for a page in quirks mode means something else in another.
        let old = old.filter(|o| o.page.quirks == quirks);
        let asked = old.as_ref().map(|o| o.asked.clone()).unwrap_or_default();
        let mut read_already = HashMap::new();
        let (order, stylist, mut steps) = old.map_or_else(Default::default, |o| {
            read_already = o.sheets;
            ((o.screen == screen).then_some(o.order), Some(o.stylist), o.steps)
        });
        let mut sheets: HashMap<u64, (Arc<Stylesheet>, HashSet<String>)> = HashMap::new();
        let mut sheet = |page: &Page, css: &str, media: &str, origin: Origin| {
            let key = { let mut h = DefaultHasher::new(); (css, media, origin as u8).hash(&mut h); h.finish() };
            let s = sheets.entry(key).or_insert_with(|| read_already.remove(&key).unwrap_or_else(|| (read(page, css, media, origin), looks_for(css))));
            (key, DocumentStyleSheet(s.0.clone()))
        };
        // Each page and shadow has its sheets in the order they're written, and then those it was given by code.
        let roots: Vec<At> = (0..page.nodes.len() as At).filter(|n| matches!(page.nodes[*n as usize].kind, Kind::Page(_) | Kind::Shadow(_))).collect();
        let mut main: Vec<(u64, DocumentStyleSheet)> = [include_str!("html.css"), include_str!("drawing.css")].map(|own| sheet(&page, own, "", Origin::UserAgent)).into();
        let mut shadows: Vec<(At, Vec<DocumentStyleSheet>)> = vec![];
        for root in roots {
            let mut mine = vec![];
            for at in page.all_in(root) {
                let Some(e) = page.element(at) else { continue };
                let media = e.attr("media").unwrap_or_default();
                mine.extend(e.sheets.iter().filter_map(|s| css.get(s)).map(|c| sheet(&page, c, media, Origin::Author)));
            }
            mine.extend(page.given(root).iter().filter_map(|s| css.get(s)).map(|c| sheet(&page, c, "", Origin::Author)));
            // The same text twice counts where it's last, and Stylo takes each only once.
            let mut later = HashSet::new();
            let mut mine: Vec<_> = mine.into_iter().rev().filter(|s| later.insert(s.0)).collect();
            mine.reverse();
            if let Kind::Shadow(_) = page.nodes[root as usize].kind {
                shadows.push((root, mine.into_iter().map(|s| s.1).collect()));
            } else {
                main.extend(mine);
            }
        }
        let lock = page.lock.clone();
        let guard = lock.read();
        let now: Vec<u64> = main.iter().map(|s| s.0).collect();
        let mut stylist = match stylist.filter(|_| order.as_ref() == Some(&now) && steps.len() < 500) {
            Some(s) => {
                // SAFETY: this is the only thread that knows this tree. The page before is gone, so what its looks were made of can go.
                unsafe { s.rule_tree().root().maybe_gc() };
                s
            }
            None => {
                steps.clear();
                let mut s = Stylist::new(device(&page, screen, asked.clone()), quirks);
                main.into_iter().for_each(|(_, sheet)| s.append_stylesheet(sheet, &guard));
                s
            }
        };
        for n in &page.nodes {
            let Kind::Element(e) = &n.kind else { continue };
            let Some((_, css)) = e.attr(" moves").and_then(|m| m.split_once('\n')) else { continue };
            if steps.insert(css.into()) {
                stylist.append_stylesheet(DocumentStyleSheet(read(&page, css, "", Origin::Author)), &guard);
            }
        }
        for (root, sheets) in shadows {
            if let Kind::Shadow(s) = &mut page.nodes[root as usize].kind {
                sheets.into_iter().for_each(|sheet| s.styles.stylesheets.append_stylesheet(sheet, &guard));
                s.styles.flush(&mut stylist, &guard);
            }
        }
        drop(guard);
        Looks { page, stylist, sheets, order: now, steps, screen, lines: Memory::default(), asked, moving: Default::default(), now: 0.0 }
    }

    // Goes on to this time. What moved since the last one has to be looked at again.
    pub fn tick(&mut self, now: f64, touched: &mut Touched) {
        for (key, set) in self.moving.sets.write().iter_mut() {
            for a in set.animations.iter_mut().filter(|a| moves(a, self.now)) {
                touched.under.insert(key.node.0 as Id);
                if a.state == AnimationState::Pending && a.started_at <= now {
                    a.state = AnimationState::Running;
                }
                // It's never told that it ended, or Stylo forgets it and starts it over.
                (0..1000).any(|_| !a.iterate_if_necessary(now));
            }
        }
        self.now = now;
    }

    // True when something will be somewhere else soon. `all` also counts what never ends.
    pub fn is_moving(&mut self, all: bool) -> bool {
        let shown = |id: Id| self.page.at.get(&id).and_then(|at| self.look(*at)).is_some_and(|l| !l.get_box().display.is_none());
        let mut sets = self.moving.sets.write();
        sets.retain(|key, _| shown(key.node.0 as Id));
        sets.values().flat_map(|s| &s.animations).any(|a| moves(a, self.now) && (all || matches!(a.iteration_state, KeyframesIterationState::Finite(..))))
    }

    // Works out the look of everything that's shown and hasn't one yet.
    pub fn work_out(&mut self) {
        let guard = self.page.lock.read();
        let guards = StylesheetGuards::same(&guard);
        self.stylist.flush(&guards);
        let Some(root) = N::open(&self.page).dom_children().find_map(N::element) else { return };
        let snapshots = SnapshotMap::new();
        let context = SharedStyleContext {
            stylist: &self.stylist,
            visited_styles_enabled: false,
            options: Default::default(),
            guards,
            current_time_for_animations: self.now,
            traversal_flags: TraversalFlags::empty(),
            snapshot_map: &snapshots,
            animations: self.moving.clone(),
            registered_speculative_painters: &NoPainters,
        };
        let token = Walk::pre_traverse(root, &context);
        if token.should_traverse() {
            traverse_dom(&Walk(context), token, None);
        }
    }

    pub fn pseudo(&self, at: At, which: PseudoElement) -> Option<Arc<ComputedValues>> {
        let e = self.page.element(at)?;
        let data = e.looked_at().then(|| e.data.borrow())?;
        data.styles.pseudos.get(&which).cloned()
    }

    pub fn faces(&self) -> Vec<Face> {
        let guard = self.page.lock.read();
        let all = self.stylist.iter_extra_data_origins().flat_map(|(data, _)| data.font_faces.iter());
        all.filter_map(|(rule, _)| {
            let d = &rule.read_with(&guard).descriptors;
            let weight = d.font_weight.as_ref().and_then(|w| w.compute()).map_or((400.0, 400.0), |w| (w.0.value(), w.1.value()));
            let files = d.src.as_ref()?.0.iter().filter_map(|s| match s {
                style::font_face::Source::Url(u) => Some(u.url.as_str().to_string()),
                style::font_face::Source::Local(_) => None,
            });
            Some(Face {
                family: d.font_family.as_ref()?.name.to_string(),
                weight,
                slanted: d.font_style.as_ref().and_then(|s| s.compute()).is_some_and(|s| s.1 != style::values::computed::font::FontStyle::NORMAL),
                files: files.collect(),
                letters: d.unicode_range.iter().flatten().map(|r| (r.start, r.end)).collect(),
            })
        })
        .collect()
    }

    // True when these boxes aren't as big as their styles were told.
    pub fn is_news(&self, rooms: &[(At, [f32; 2])]) -> bool {
        let size = |v: f32| (v * 64.0).round() as i32;
        rooms.iter().any(|(at, room)| self.page.element(*at).is_some_and(|e| (0..2).any(|i| e.room[i].load(Ordering::Relaxed) != size(room[i]))))
    }

    // Takes what the layout found out about the boxes that styles ask about. True when that can change a look.
    pub fn give_room(&mut self, rooms: &[(At, [f32; 2])]) -> bool {
        if !self.is_news(rooms) {
            return false;
        }
        let mut new = false;
        for (at, room) in rooms {
            let Some(e) = self.page.element(*at) else { continue };
            for i in 0..2 {
                let v = (room[i] * 64.0).round() as i32;
                new |= e.room[i].swap(v, std::sync::atomic::Ordering::Relaxed) != v;
            }
        }
        if new {
            // shortcut: everything is worked out again, until only what's inside those boxes is.
            for n in &mut self.page.nodes {
                if let Kind::Element(e) = &mut n.kind {
                    e.data = Default::default();
                    (e.has_data, e.dirty) = (false.into(), true.into());
                }
            }
            self.work_out();
        }
        new
    }

    // How the words of an empty field look.
    pub fn placeholder(&self, at: At) -> Option<Arc<ComputedValues>> {
        let own = self.look(at)?;
        let guard = self.page.lock.read();
        let e = N::open(&self.page).to(Some(at))?.element()?;
        self.stylist.lazily_compute_pseudo_element_style(&StylesheetGuards::same(&guard), e, &PseudoElement::Placeholder, style::stylist::RuleInclusion::All, &own, false, None)
    }

    pub fn look(&self, at: At) -> Option<Arc<ComputedValues>> {
        let e = self.page.element(at)?;
        let data = e.looked_at().then(|| e.data.borrow())?;
        data.styles.get_primary().cloned()
    }
}

fn moves(a: &Animation, now: f64) -> bool {
    matches!(a.state, AnimationState::Pending | AnimationState::Running) && !a.has_ended(now)
}

fn read(page: &Page, css: &str, media: &str, origin: Origin) -> Arc<Stylesheet> {
    let mut context = ParserContext::new(origin, &page.url, Some(CssRuleType::Style), ParsingMode::DEFAULT, page.quirks, Default::default(), None, None, Default::default());
    let media = if media.is_empty() { MediaList::empty() } else { MediaList::parse(&mut context, &mut cssparser::Parser::new(media)) };
    let media = Arc::new(page.lock.wrap(media));
    Arc::new(Stylesheet::from_str(css, page.url.clone(), origin, media, page.lock.clone(), None, None, page.quirks, AllowImportRules::No))
}

#[cfg(test)]
pub(crate) mod tests {
    use gryt_core::page_tree::{Branch, Change, Id, Space, Tree, What};
    use style::properties::{PropertyDeclarationId, PropertyId};

    use super::*;

    fn el(id: Id, tag: &str, attrs: &[(&str, &str)], kids: Vec<Branch>) -> Branch {
        let attrs = attrs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        Branch { id, what: What::Element { tag: tag.into(), space: Space::Html, attrs }, inside: None, sheets: vec![], kids }
    }

    fn sheet(id: Id, name: &str, attrs: &[(&str, &str)]) -> Branch {
        Branch { sheets: vec![name.into()], ..el(id, "style", attrs, vec![]) }
    }

    fn looks(kids: Vec<Branch>, css: &[(&str, &str)], screen: Screen) -> Looks {
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(2, "html", &[], kids)] })).unwrap();
        let css = css.iter().map(|(n, c)| (n.to_string(), c.to_string())).collect();
        let mut l = Looks::new(Page::new(&t), &css, screen);
        l.work_out();
        l
    }

    const SCREEN: Screen = Screen { size: [800.0, 600.0], scale: 1.0, dark: false };

    fn get(l: &Looks, id: Id, name: &str) -> String {
        let Ok(PropertyId::NonCustom(p)) = PropertyId::parse_unchecked(name, None) else { panic!("{name} isn't known") };
        l.look(l.page.at[&id]).unwrap().computed_value_to_string(PropertyDeclarationId::Longhand(p.longhand_or_shorthand().unwrap()))
    }

    // How a box looks that's told only this.
    pub fn look_of(css: &str) -> Arc<ComputedValues> {
        let l = looks(vec![el(3, "div", &[("style", css)], vec![])], &[], SCREEN);
        l.look(l.page.at[&3]).unwrap()
    }

    #[test]
    fn a_site_says_how_it_looks_and_html_says_the_rest() {
        let kids = vec![sheet(3, "a", &[]), sheet(4, "b", &[("media", "print")]), el(5, "h1", &[("class", "x")], vec![]), el(6, "p", &[("style", "color:blue"), ("class", "x")], vec![el(7, "b", &[], vec![])])];
        let l = looks(kids, &[("a", ".x{color:red;margin-top:3px}"), ("b", ".x{color:lime}")], SCREEN);
        let all = |id, names: [&str; 4]| names.map(|n| get(&l, id, n));
        assert_eq!(all(5, ["color", "font-size", "margin-top", "display"]), ["rgb(255, 0, 0)", "32px", "3px", "block"]);
        assert_eq!(all(7, ["color", "font-weight", "display", "margin-top"]), ["rgb(0, 0, 255)", "700", "inline", "0px"]);
    }

    #[test]
    fn a_shadow_keeps_its_styles_to_itself() {
        let mut host = el(5, "x-card", &[], vec![el(6, "p", &[], vec![])]);
        host.inside = Some(Box::new(Branch { id: 10, what: What::Shadow, inside: None, sheets: vec!["given".into()], kids: vec![sheet(11, "in", &[]), el(12, "p", &[], vec![el(13, "slot", &[], vec![])])] }));
        let css = [("out", "p{color:red}"), ("in", "p{color:lime} ::slotted(p){top:4px} :host{left:5px}"), ("given", "p{right:6px}")];
        let l = looks(vec![sheet(3, "out", &[]), host], &css, SCREEN);
        assert_eq!([get(&l, 6, "color"), get(&l, 6, "top"), get(&l, 6, "right")], ["rgb(255, 0, 0)", "4px", "auto"]);
        assert_eq!([get(&l, 12, "color"), get(&l, 12, "right"), get(&l, 5, "left")], ["rgb(0, 255, 0)", "6px", "5px"]);
    }

    #[test]
    fn the_screen_decides_too() {
        let css = [("a", "p{color:light-dark(red,blue)} :root{color-scheme:light dark} @media (width<500px){p{top:1px}} @media (prefers-color-scheme:dark){p{left:1px}} p{right:1vw}")];
        let kids = || vec![sheet(3, "a", &[]), el(5, "p", &[], vec![])];
        let all = |screen| { let l = looks(kids(), &css, screen); ["color", "top", "left", "right"].map(|n| get(&l, 5, n)) };
        assert_eq!(all(SCREEN), ["rgb(255, 0, 0)", "auto", "auto", "8px"]);
        assert_eq!(all(Screen { size: [400.0, 600.0], scale: 2.0, dark: true }), ["rgb(0, 0, 255)", "1px", "1px", "4px"]);
    }

    #[test]
    fn what_stylo_leaves_out_is_on() {
        let css = [("a", "#c{container:big/size} @container big (width<600px){p{top:1px}} p{left:10cqw} div:has(p){right:2px} p{-webkit-line-clamp:3;word-break:break-word}")];
        let mut l = looks(vec![sheet(3, "a", &[]), el(4, "div", &[("id", "c")], vec![el(5, "p", &[], vec![])])], &css, SCREEN);
        assert_eq!([get(&l, 4, "right"), get(&l, 5, "word-break")], ["2px", "break-word"]);
        let c = l.page.at[&4];
        assert!(l.give_room(&[(c, [500.0, 100.0])]) && !l.give_room(&[(c, [500.0, 100.0])]));
        assert_eq!([get(&l, 5, "top"), get(&l, 5, "left")], ["1px", "50px"]);
    }

    #[test]
    fn the_sites_own_fonts_are_listed() {
        let l = looks(vec![sheet(3, "a", &[])], &[("a", "@font-face{font-family:Owl;font-weight:400 700;src:url(\"gryt:f1\")format(\"woff2\");unicode-range:U+41-5A}")], SCREEN);
        assert_eq!(l.faces(), [Face { family: "Owl".into(), weight: (400.0, 700.0), slanted: false, files: vec!["gryt:f1".into()], letters: vec![(0x41, 0x5a)] }]);
    }

    #[test]
    fn a_change_gives_the_same_looks_as_starting_over() {
        let css = HashMap::from([("s".to_string(), ".a{color:#f00} .b{color:#00f} .a+p{margin-top:7px}".to_string()), ("t".to_string(), "p{color:#0f0}".to_string())]);
        let style = Branch { sheets: vec!["s".into()], ..el(9, "style", &[], vec![]) };
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(2, "html", &[], vec![style, el(3, "p", &[("class", "a")], vec![]), el(4, "p", &[], vec![])])] })).unwrap();
        let mut l = Looks::new(Page::new(&t), &css, SCREEN);
        l.work_out();
        let color = |l: &Looks, id: Id| crate::draw::rgba(l.look(l.page.at[&id]).unwrap().get_inherited_text().color);
        assert_eq!((color(&l, 3), color(&l, 4)), (0xff00_00ff, 0x0000_00ff));
        let told = l.stylist.num_selectors();
        for (change, want) in [(Change::Attr { id: 3, name: "class".into(), value: Some("b".into()) }, 0x0000_ffff), (Change::Uses { id: 9, sheets: vec!["t".into()] }, 0x00ff_00ff)] {
            t.apply(change).unwrap();
            l = l.again(&t, &css, SCREEN, &Touched::all());
            l.work_out();
            assert_eq!(color(&l, 3), want);
        }
        assert!(told > l.stylist.num_selectors(), "another sheet is another stylist");
        assert_eq!(l.sheets.len(), 3, "what nobody uses is forgotten");
    }

    // A list in a menu, with rules that look at what's beside, around, before and in an element.
    fn menu() -> (Tree, HashMap<String, String>) {
        let css = ".on{color:#f00} .on+li{color:#00f} .open li{margin-left:3px} ul:empty{height:9px} li:first-child{padding-top:1px} li b{color:inherit} #x{width:1px}";
        let style = Branch { sheets: vec!["s".into()], ..el(90, "style", &[], vec![]) };
        let item = |id: Id| el(id, "li", &[], vec![el(id + 1, "b", &[], vec![Branch { id: id + 2, what: What::Text("owl".into()), inside: None, sheets: vec![], kids: vec![] }])]);
        let body = el(3, "body", &[], vec![el(4, "nav", &[], vec![el(5, "ul", &[], vec![item(10), item(20), item(30)])]), el(6, "p", &[], vec![])]);
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(2, "html", &[], vec![style, body])] })).unwrap();
        (t, HashMap::from([("s".to_string(), css.to_string())]))
    }

    fn all_looks(l: &Looks) -> Vec<(Id, String)> {
        let of = |s: &ComputedValues| format!("{:?} {:?} {:?} {:?}", s.get_inherited_text().color, s.get_margin().margin_left, s.get_padding().padding_top, s.get_position().height);
        let mut all: Vec<_> = l.page.at.iter().filter_map(|(id, at)| Some((*id, of(&*l.look(*at)?)))).collect();
        all.sort();
        all
    }

    #[test]
    fn keeping_looks_gives_the_same_as_starting_over() {
        let (mut t, css) = menu();
        let mut l = Looks::new(Page::new(&t), &css, SCREEN);
        l.work_out();
        let class = |id: Id, v: &str| Change::Attr { id, name: "class".into(), value: Some(v.into()) };
        let changes = [class(10, "on"), class(4, "open"), class(10, ""), class(20, "on"), Change::Out(10), Change::In { parent: 5, after: None, branch: el(40, "li", &[("class", "on")], vec![]) }, Change::Text { id: 32, text: "two owls".into() }, Change::Kids { parent: 5, kids: vec![] }, Change::In { parent: 5, after: None, branch: el(50, "li", &[], vec![]) }, class(2, "on")];
        for c in changes {
            let mut touched = Touched::default();
            touched.note(&t, &c);
            let what = format!("{c:?}");
            t.apply(c).unwrap();
            l = l.again(&t, &css, SCREEN, &touched);
            l.work_out();
            let mut fresh = Looks::new(Page::new(&t), &css, SCREEN);
            fresh.work_out();
            assert_eq!(all_looks(&l), all_looks(&fresh), "{what}");
        }
    }

    #[test]
    fn a_change_of_words_keeps_every_look() {
        let (mut t, css) = menu();
        let mut l = Looks::new(Page::new(&t), &css, SCREEN);
        l.work_out();
        let was = l.look(l.page.at[&11]).unwrap();
        let c = Change::Text { id: 12, text: "x".into() };
        let mut touched = Touched::default();
        touched.note(&t, &c);
        t.apply(c).unwrap();
        l = l.again(&t, &css, SCREEN, &touched);
        l.work_out();
        assert!(Arc::ptr_eq(&was, &l.look(l.page.at[&11]).unwrap()));
    }

    #[test]
    fn rules_that_look_inside_are_followed_too() {
        let (t, mut css) = menu();
        css.insert("s".into(), "nav:has(.on){color:#f00} body:has(> p ~ hr){color:#00f} ul:has(li:nth-child(4)){margin-left:5px} ul:has([data-x]) li{padding-top:2px} .on{height:3px}".into());
        let class = |id: Id, v: &str| Change::Attr { id, name: "class".into(), value: Some(v.into()) };
        let changes = [class(20, "on"), class(20, "off"), Change::Attr { id: 11, name: "data-x".into(), value: Some("".into()) }, Change::In { parent: 3, after: Some(6), branch: el(60, "hr", &[], vec![]) }, Change::In { parent: 5, after: None, branch: el(50, "li", &[], vec![]) }, Change::Out(60), Change::Out(50), Change::Out(10)];
        let mut tree = t;
        let mut l = Looks::new(Page::new(&tree), &css, SCREEN);
        l.work_out();
        for c in changes {
            let mut touched = Touched::default();
            touched.note(&tree, &c);
            let what = format!("{c:?}");
            tree.apply(c).unwrap();
            l = l.again(&tree, &css, SCREEN, &touched);
            l.work_out();
            let mut fresh = Looks::new(Page::new(&tree), &css, SCREEN);
            fresh.work_out();
            assert_eq!(all_looks(&l), all_looks(&fresh), "{what}");
        }
    }

    #[test]
    fn only_names_that_rules_look_for_count() {
        let found = looks_for(".a:has(> .Menu-item:hover, [aria-open=true]) .b{x:y} p:has(:not(.c)){}");
        assert!(["menu-item", "aria-open", "true", "c", "not"].iter().all(|w| found.contains(*w)) && !found.contains("b"), "{found:?}");
        let (t, _) = menu();
        let mut touched = Touched::default();
        touched.note(&t, &Change::Attr { id: 20, name: "class".into(), value: Some("other".into()) });
        assert!(!touched.is_seen_by(&looks_for("a:has(.on){}")) && touched.is_seen_by(&looks_for("a:has(.other){}")) && touched.is_seen_by(&looks_for("a:has(.\\31 x){}")));
    }

    #[test]
    fn a_page_is_light_until_it_says_it_can_be_dark() {
        let back = |css: &str| {
            let style = Branch { sheets: vec!["s".into()], ..el(9, "style", &[], vec![]) };
            let l = looks(vec![style, el(3, "input", &[], vec![])], &[("s", css)], Screen { dark: true, ..SCREEN });
            let s = l.look(l.page.at[&3]).unwrap();
            crate::draw::rgba(s.resolve_color(&s.get_background().background_color))
        };
        assert_eq!((back(""), back(":root{color-scheme:light dark}")), (0xffff_ffff, 0x3b3b_3bff));
    }

    #[test]
    fn the_next_page_has_its_own_styles_from_the_start() {
        let whole = |first: Id, name: &str| {
            let style = Branch { sheets: vec![name.into()], ..el(first, "style", &[], vec![]) };
            let mut frame = el(first + 2, "iframe", &[], vec![]);
            let inner = Branch { sheets: vec!["in".into()], ..el(first + 11, "style", &[], vec![]) };
            frame.inside = Some(Box::new(Branch { id: first + 10, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(first + 12, "html", &[], vec![inner])] }));
            Change::Whole(Branch { id: first + 20, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![el(first + 21, "html", &[], vec![style, el(first + 1, "p", &[], vec![]), frame])] })
        };
        let sheet = |name: &str, css: &str| Change::Sheet { id: name.into(), css: css.into() };
        let mut t = Tree::default();
        for c in [whole(100, "a"), sheet("a", "p{color:#f00}")] { t.apply(c).unwrap() }
        let mut l = Looks::new(Page::new(&t), &t.sheets.clone(), SCREEN);
        l.work_out();
        let mut step = |l: Looks, all: Vec<Change>| {
            if all.iter().any(|c| matches!(c, Change::Whole(_))) { t = Tree::default() }
            let mut touched = Touched::default();
            for c in all { touched.note(&t, &c); t.apply(c).unwrap() }
            let mut l = l.again(&t, &t.sheets, SCREEN, &touched);
            l.work_out();
            l
        };
        let l = step(l, vec![Change::SheetOut("a".into())]);
        let l = step(l, vec![whole(1, "b"), sheet("b", "p{color:#00f}"), sheet("in", "p{color:#0f0}")]);
        assert_eq!(get(&l, 2, "color"), "rgb(0, 0, 255)");
    }

    #[test]
    fn what_the_sites_code_moves_goes_on_from_where_it_was() {
        let (mut t, css) = menu();
        let mut l = Looks::new(Page::new(&t), &css, SCREEN);
        l.work_out();
        let mut step = |mut l: Looks, now: f64, value: Option<&str>| {
            let mut touched = Touched::default();
            if let Some(v) = value {
                let c = Change::Attr { id: 10, name: " moves".into(), value: Some(v.into()) };
                touched.note(&t, &c);
                t.apply(c).unwrap();
            }
            l.tick(now, &mut touched);
            let mut l = l.again(&t, &css, SCREEN, &touched);
            l.work_out();
            let seen = l.look(l.page.at[&10]).unwrap().get_effects().opacity;
            (l, seen)
        };
        let (l, seen) = step(l, 0.0, Some("animation:gryt-1 1000ms linear -500ms 1 normal none running\n@keyframes gryt-1{0%{opacity:0;}100%{opacity:0.5;}}"));
        assert_eq!(seen, 0.25);
        let (l, seen) = step(l, 0.25, None);
        assert_eq!(seen, 0.375);
        assert_eq!(step(l, 2.0, None).1, 1.0, "it's over");
    }

    #[test]
    fn the_same_sheet_twice_counts_where_it_is_last() {
        let style = |id, name: &str| Branch { sheets: vec![name.into()], ..el(id, "style", &[], vec![]) };
        let l = looks(vec![style(5, "a"), style(6, "b"), style(7, "a2"), el(3, "p", &[], vec![])], &[("a", "p{color:#f00}"), ("b", "p{color:#0f0}"), ("a2", "p{color:#f00}")], SCREEN);
        assert_eq!(get(&l, 3, "color"), "rgb(255, 0, 0)");
    }
}
