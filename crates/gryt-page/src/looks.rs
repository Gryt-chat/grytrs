use std::collections::HashMap;

use euclid::{Scale, Size2D};
use servo_arc::Arc;
use style::context::{RegisteredSpeculativePainter, RegisteredSpeculativePainters, SharedStyleContext, StyleContext};
use style::device::Device;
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
use style::values::specified::font::QueryFontMetricsFlags;
use style::Atom;
use style_traits::ParsingMode;

use crate::dom::{E, N};
use crate::page::{At, Kind, Page};

// What the page is shown on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub size: [f32; 2],
    pub scale: f32,
    pub dark: bool,
}

// shortcut: no real letters are measured yet, until the lines are laid out.
#[derive(Debug)]
struct Letters;

impl FontMetricsProvider for Letters {
    fn query_font_metrics(&self, _: bool, _: &Font, _: CSSPixelLength, _: QueryFontMetricsFlags) -> FontMetrics {
        FontMetrics::default()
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

pub struct Looks {
    pub page: Page,
    stylist: Stylist,
}

fn device(page: &Page, screen: Screen) -> Device {
    let size = Size2D::new(screen.size[0], screen.size[1]);
    Device::new(
        ComputedValues::initial_values_with_font_override(Font::initial_values()),
        Box::new(Letters),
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
        let mut stylist = Stylist::new(device(&page, screen), page.quirks);
        let guard = page.lock.read();
        for own in [include_str!("html.css"), include_str!("drawing.css")] {
            stylist.append_stylesheet(DocumentStyleSheet(read(&page, own, "", Origin::UserAgent)), &guard);
        }
        drop(guard);
        let mut looks = Looks { stylist, page };
        let mut shadows: Vec<(At, Vec<DocumentStyleSheet>)> = vec![];
        // Each page and shadow has its sheets in the order they're written, and then those it was given by code.
        let roots: Vec<At> = (0..looks.page.nodes.len() as At).filter(|n| matches!(looks.page.nodes[*n as usize].kind, Kind::Page(_) | Kind::Shadow(_))).collect();
        for root in roots {
            let mut mine = vec![];
            for at in looks.page.all_in(root) {
                let Some(e) = looks.page.element(at) else { continue };
                let media = e.attr("media").unwrap_or_default();
                mine.extend(e.sheets.iter().filter_map(|s| css.get(s)).map(|c| read(&looks.page, c, media, Origin::Author)));
            }
            mine.extend(looks.page.given(root).iter().filter_map(|s| css.get(s)).map(|c| read(&looks.page, c, "", Origin::Author)));
            shadows.push((root, mine.into_iter().map(DocumentStyleSheet).collect()));
        }
        let lock = looks.page.lock.clone();
        let guard = lock.read();
        for (root, sheets) in shadows {
            match &mut looks.page.nodes[root as usize].kind {
                Kind::Shadow(s) => {
                    sheets.into_iter().for_each(|sheet| s.styles.stylesheets.append_stylesheet(sheet, &guard));
                    s.styles.flush(&mut looks.stylist, &guard);
                }
                _ => sheets.into_iter().for_each(|sheet| looks.stylist.append_stylesheet(sheet, &guard)),
            }
        }
        drop(guard);
        looks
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
            current_time_for_animations: 0.0,
            traversal_flags: TraversalFlags::empty(),
            snapshot_map: &snapshots,
            animations: Default::default(),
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

    // Takes what the layout found out about the boxes that styles ask about. True when that can change a look.
    pub fn give_room(&mut self, rooms: &[(At, [f32; 2])]) -> bool {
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
}
