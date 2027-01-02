use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::atomic::Ordering;

use gryt_core::page_tree::Space;
use selectors::attr::{AttrSelectorOperation, CaseSensitivity, NamespaceConstraint};
use selectors::bloom::{BLOOM_HASH_MASK, BloomFilter};
use selectors::matching::{ElementSelectorFlags, MatchingContext};
use selectors::sink::Push;
use selectors::{Element as SelectorsElement, OpaqueElement};
use servo_arc::{Arc, ArcBorrow};
use style::animation::AnimationSetKey;
use style::applicable_declarations::ApplicableDeclarationBlock;
use style::context::{QuirksMode, SharedStyleContext};
use style::data::{ElementDataMut, ElementDataRef};
use style::dom::{LayoutIterator, NodeInfo, OpaqueNode, TDocument, TElement, TNode, TShadowRoot};
use style::properties::PropertyDeclarationBlock;
use style::rule_tree::CascadeLevel;
use style::selector_parser::{NonTSPseudoClass, PseudoElement, SelectorImpl, extended_filtering};
use style::shared_lock::{Locked, SharedRwLock};
use style::stylesheets::layer_rule::LayerOrder;
use style::stylist::CascadeData;
use style::values::computed::Display;
use style::values::{AtomIdent, AtomString};
use style::{Atom, CaseSensitivityExt, LocalName, Namespace};
use stylo_dom::ElementState;

use crate::page::{At, Element, Kind, Node, Page, Shadow};

// A node of a page. Stylo needs it to be no bigger than a pointer, so the node itself knows its page.
#[derive(Clone, Copy)]
pub struct N<'a>(&'a Node);

// The same for one that's known to be an element.
#[derive(Clone, Copy)]
pub struct E<'a>(&'a Node);

#[derive(Clone, Copy)]
pub struct S<'a>(&'a Node);

#[derive(Clone, Copy)]
pub struct D<'a>(pub &'a Page);

impl<'a> N<'a> {
    // Every node is told where its page is, as it's only sure to stay there for as long as this is used.
    pub fn open(page: &'a Page) -> N<'a> {
        page.nodes.iter().for_each(|n| n.page.store(std::ptr::from_ref(page).cast_mut(), Ordering::Relaxed));
        N(&page.nodes[0])
    }

    fn page(self) -> &'a Page {
        // SAFETY: an N is only made by `open`, or from another N, and `open` has just set this from the same borrow.
        unsafe { &*self.0.page.load(Ordering::Relaxed) }
    }

    pub fn to(self, at: Option<At>) -> Option<N<'a>> {
        at.map(|at| N(&self.page().nodes[at as usize]))
    }

    pub fn element(self) -> Option<E<'a>> {
        matches!(self.0.kind, Kind::Element(_)).then_some(E(self.0))
    }
}

impl PartialEq for N<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl PartialEq for E<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for E<'_> {}

impl Hash for E<'_> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.at.hash(h);
    }
}

impl PartialEq for S<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl fmt::Debug for N<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{}", self.0.at)
    }
}

impl fmt::Debug for E<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "<{} #{}>", &*self.e().name, self.0.at)
    }
}

impl fmt::Debug for S<'_> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "shadow #{}", self.0.at)
    }
}

impl NodeInfo for N<'_> {
    fn is_element(&self) -> bool {
        matches!(self.0.kind, Kind::Element(_))
    }

    fn is_text_node(&self) -> bool {
        matches!(self.0.kind, Kind::Text(_))
    }
}

impl<'a> TDocument for D<'a> {
    type ConcreteNode = N<'a>;

    fn as_node(&self) -> N<'a> {
        N(&self.0.nodes[0])
    }

    fn is_html_document(&self) -> bool {
        true
    }

    fn quirks_mode(&self) -> QuirksMode {
        self.0.quirks
    }

    fn shared_lock(&self) -> &SharedRwLock {
        &self.0.lock
    }
}

impl<'a> TNode for N<'a> {
    type ConcreteElement = E<'a>;
    type ConcreteDocument = D<'a>;
    type ConcreteShadowRoot = S<'a>;

    fn parent_node(&self) -> Option<Self> {
        self.to(self.0.parent)
    }

    fn first_child(&self) -> Option<Self> {
        self.to(self.0.first)
    }

    fn last_child(&self) -> Option<Self> {
        self.to(self.0.last)
    }

    fn prev_sibling(&self) -> Option<Self> {
        self.to(self.0.prev)
    }

    fn next_sibling(&self) -> Option<Self> {
        self.to(self.0.next)
    }

    fn owner_doc(&self) -> D<'a> {
        D(self.page())
    }

    fn is_in_document(&self) -> bool {
        true
    }

    fn traversal_parent(&self) -> Option<E<'a>> {
        self.to(self.page().shown_in(self.0.at))?.element()
    }

    fn opaque(&self) -> OpaqueNode {
        // By its number, as an animation goes on when the page around it is read again.
        OpaqueNode(self.0.id as usize)
    }

    fn debug_id(self) -> usize {
        self.0.at as usize
    }

    fn as_element(&self) -> Option<E<'a>> {
        self.element()
    }

    fn as_document(&self) -> Option<D<'a>> {
        matches!(self.0.kind, Kind::Page(_)).then_some(D(self.page()))
    }

    fn as_shadow_root(&self) -> Option<S<'a>> {
        match &self.0.kind {
            Kind::Shadow(_) => Some(S(self.0)),
            _ => None,
        }
    }
}

impl<'a> S<'a> {
    fn shadow(self) -> &'a Shadow {
        match &self.0.kind {
            Kind::Shadow(s) => s,
            _ => unreachable!("an S is only made of a shadow"),
        }
    }
}

impl<'a> TShadowRoot for S<'a> {
    type ConcreteNode = N<'a>;

    fn as_node(&self) -> N<'a> {
        N(self.0)
    }

    fn host(&self) -> E<'a> {
        N(self.0).to(Some(self.shadow().host)).and_then(N::element).expect("only elements have a shadow")
    }

    fn style_data<'b>(&self) -> Option<&'b CascadeData>
    where
        Self: 'b,
    {
        Some(&self.shadow().styles.data)
    }
}

impl<'a> E<'a> {
    pub fn n(self) -> N<'a> {
        N(self.0)
    }

    pub fn e(self) -> &'a Element {
        match &self.0.kind {
            Kind::Element(e) => e,
            _ => unreachable!("an E is only made of an element"),
        }
    }

    fn near(self, mut go: impl FnMut(&N<'a>) -> Option<N<'a>>) -> Option<Self> {
        let mut at = go(&self.n());
        while let Some(n) = at {
            if let Some(e) = n.element() {
                return Some(e);
            }
            at = go(&n);
        }
        None
    }

    fn lang(self) -> Option<&'a str> {
        let mut at = Some(self);
        while let Some(e) = at {
            if let Some(l) = e.e().attr("lang").or_else(|| e.e().attr("xml:lang")) {
                return Some(l);
            }
            at = e.n().parent_element_or_host();
        }
        None
    }
}

impl<'a> TElement for E<'a> {
    type ConcreteNode = N<'a>;
    type TraversalChildrenIterator = std::vec::IntoIter<N<'a>>;

    fn as_node(&self) -> N<'a> {
        self.n()
    }

    fn traversal_children(&self) -> LayoutIterator<Self::TraversalChildrenIterator> {
        let all: Vec<N> = self.n().page().shows(self.0.at).into_iter().filter_map(|at| self.n().to(Some(at))).collect();
        LayoutIterator(all.into_iter())
    }

    fn inheritance_parent(&self) -> Option<Self> {
        TElement::traversal_parent(self)
    }

    fn is_html_element(&self) -> bool {
        self.e().what == Space::Html
    }

    fn is_mathml_element(&self) -> bool {
        self.e().what == Space::Math
    }

    fn is_svg_element(&self) -> bool {
        self.e().what == Space::Svg
    }

    fn slotted_nodes(&self) -> &[N<'a>] {
        &[]
    }

    fn style_attribute(&self) -> Option<ArcBorrow<'_, Locked<PropertyDeclarationBlock>>> {
        self.e().style.as_ref().map(Arc::borrow_arc)
    }

    // Stylo adds it after, as a step that starts from the page's own look mustn't start from where it is now.
    fn animation_rule(&self, _: &SharedStyleContext) -> Option<Arc<Locked<PropertyDeclarationBlock>>> {
        None
    }

    fn transition_rule(&self, _: &SharedStyleContext) -> Option<Arc<Locked<PropertyDeclarationBlock>>> {
        None
    }

    fn state(&self) -> ElementState {
        self.e().state
    }

    fn has_part_attr(&self) -> bool {
        self.e().attr("part").is_some()
    }

    fn exports_any_part(&self) -> bool {
        self.e().attr("exportparts").is_some()
    }

    fn id(&self) -> Option<&Atom> {
        self.e().id.as_ref()
    }

    fn each_class<F: FnMut(&AtomIdent)>(&self, callback: F) {
        self.e().classes.iter().for_each(callback);
    }

    fn each_custom_state<F: FnMut(&AtomIdent)>(&self, _: F) {}

    fn each_part<F: FnMut(&AtomIdent)>(&self, mut callback: F) {
        self.e().attr("part").unwrap_or_default().split_ascii_whitespace().for_each(|p| callback(&AtomIdent::from(p)));
    }

    fn each_attr_name<F: FnMut(&LocalName)>(&self, mut callback: F) {
        self.e().attrs.iter().for_each(|(n, _)| callback(n));
    }

    fn has_dirty_descendants(&self) -> bool {
        self.e().dirty.load(Ordering::Relaxed)
    }

    fn has_snapshot(&self) -> bool {
        false
    }

    fn handled_snapshot(&self) -> bool {
        true
    }

    unsafe fn set_handled_snapshot(&self) {}

    unsafe fn set_dirty_descendants(&self) {
        self.e().dirty.store(true, Ordering::Relaxed);
    }

    unsafe fn unset_dirty_descendants(&self) {
        self.e().dirty.store(false, Ordering::Relaxed);
    }

    // Only asked for when there's work on the way up, and there isn't.
    fn store_children_to_process(&self, _: isize) {}

    fn did_process_child(&self) -> isize {
        0
    }

    unsafe fn ensure_data(&self) -> ElementDataMut<'_> {
        self.e().has_data.store(true, Ordering::Relaxed);
        self.e().data.borrow_mut()
    }

    unsafe fn clear_data(&self) {
        *self.e().data.borrow_mut() = Default::default();
        self.e().has_data.store(false, Ordering::Relaxed);
    }

    fn has_data(&self) -> bool {
        self.e().has_data.load(Ordering::Relaxed)
    }

    fn borrow_data(&self) -> Option<ElementDataRef<'_>> {
        self.has_data().then(|| self.e().data.borrow())
    }

    fn mutate_data(&self) -> Option<ElementDataMut<'_>> {
        self.has_data().then(|| self.e().data.borrow_mut())
    }

    fn skip_item_display_fixup(&self) -> bool {
        false
    }

    fn may_have_animations(&self) -> bool {
        self.e().moves.load(Ordering::Relaxed)
    }

    fn set_may_have_animations(&self) {
        self.e().moves.store(true, Ordering::Relaxed);
    }

    fn has_animations(&self, c: &SharedStyleContext) -> bool {
        [None, Some(PseudoElement::Before), Some(PseudoElement::After)].into_iter().any(|p| self.has_css_animations(c, p))
    }

    fn has_css_animations(&self, c: &SharedStyleContext, which: Option<PseudoElement>) -> bool {
        self.may_have_animations() && c.animations.has_active_animations(&AnimationSetKey::new(self.n().opaque(), which))
    }

    // The app itself takes things to their new look.
    fn has_css_transitions(&self, _: &SharedStyleContext, _: Option<PseudoElement>) -> bool {
        false
    }

    fn shadow_root(&self) -> Option<S<'a>> {
        self.n().to(self.e().shadow)?.as_shadow_root()
    }

    fn containing_shadow(&self) -> Option<S<'a>> {
        let mut at = self.n();
        while let Some(parent) = at.parent_node() {
            at = parent;
        }
        at.as_shadow_root()
    }

    fn lang_attr(&self) -> Option<AtomString> {
        self.e().attr("lang").map(AtomString::from)
    }

    fn match_element_lang(&self, over: Option<Option<AtomString>>, value: &Box<str>) -> bool {
        match over {
            Some(l) => extended_filtering(l.as_ref().map_or("", |l| l), value),
            None => extended_filtering(self.lang().unwrap_or_default(), value),
        }
    }

    fn is_html_document_body_element(&self) -> bool {
        self.e().is("body") && SelectorsElement::parent_element(self).is_some_and(|p| p.is_root())
    }

    fn synthesize_presentational_hints_for_legacy_attributes<'b, V>(&self, hints: &mut V)
    where
        V: Push<ApplicableDeclarationBlock<'b>>,
        Self: 'b,
    {
        if let Some(h) = &self.e().hints {
            hints.push(ApplicableDeclarationBlock::from_declarations(style::rule_tree::StyleSourceBorrow::from_declarations(h.borrow_arc()), CascadeLevel::new(style::rule_tree::CascadeOrigin::PresHints), LayerOrder::root()));
        }
    }

    fn local_name(&self) -> &web_atoms::LocalName {
        &self.e().name
    }

    fn namespace(&self) -> &web_atoms::Namespace {
        &self.e().space
    }

    fn query_container_size(&self, _: &Display) -> euclid::default::Size2D<Option<app_units::Au>> {
        let [w, h] = [0, 1].map(|i| self.e().room[i].load(Ordering::Relaxed)).map(|v| (v >= 0).then(|| app_units::Au::from_f64_px(f64::from(v) / 64.0)));
        euclid::default::Size2D::new(w, h)
    }

    fn has_selector_flags(&self, flags: ElementSelectorFlags) -> bool {
        ElementSelectorFlags::from_bits_truncate(self.n().page().flags(self.0.at)).contains(flags)
    }

    fn relative_selector_search_direction(&self) -> ElementSelectorFlags {
        ElementSelectorFlags::from_bits_truncate(self.n().page().flags(self.0.at)) & ElementSelectorFlags::RELATIVE_SELECTOR_SEARCH_DIRECTION_ANCESTOR_SIBLING
    }

    fn get_attr(&self, attr: &LocalName, _: &Namespace) -> Option<String> {
        self.e().attr(attr).map(String::from)
    }
}

impl SelectorsElement for E<'_> {
    type Impl = SelectorImpl;

    fn opaque(&self) -> OpaqueElement {
        OpaqueElement::new(self.0)
    }

    fn parent_element(&self) -> Option<Self> {
        self.n().parent_node()?.element()
    }

    fn parent_node_is_shadow_root(&self) -> bool {
        self.n().parent_node().is_some_and(|p| matches!(p.0.kind, Kind::Shadow(_)))
    }

    fn containing_shadow_host(&self) -> Option<Self> {
        self.containing_shadow().map(|s| s.host())
    }

    fn is_pseudo_element(&self) -> bool {
        false
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.near(N::prev_sibling)
    }

    fn next_sibling_element(&self) -> Option<Self> {
        self.near(N::next_sibling)
    }

    fn first_element_child(&self) -> Option<Self> {
        let first = self.n().first_child()?;
        first.element().or_else(|| E(first.0).next_sibling_element())
    }

    fn is_html_element_in_html_document(&self) -> bool {
        self.is_html_element()
    }

    fn has_local_name(&self, name: &web_atoms::LocalName) -> bool {
        *self.e().name == *name
    }

    fn has_namespace(&self, space: &web_atoms::Namespace) -> bool {
        *self.e().space == *space
    }

    fn is_same_type(&self, other: &Self) -> bool {
        self.e().name == other.e().name && self.e().space == other.e().space
    }

    fn attr_matches(&self, _: &NamespaceConstraint<&Namespace>, name: &LocalName, operation: &AttrSelectorOperation<&AtomString>) -> bool {
        self.e().attrs.iter().any(|(n, v)| n == name && operation.eval_str(v))
    }

    fn match_non_ts_pseudo_class(&self, pc: &NonTSPseudoClass, _: &mut MatchingContext<SelectorImpl>) -> bool {
        match pc {
            NonTSPseudoClass::Lang(l) => self.match_element_lang(None, l),
            NonTSPseudoClass::Link => self.is_link(),
            NonTSPseudoClass::CustomState(_) => false,
            NonTSPseudoClass::MozTableBorderNonzero => self.e().is("table") && self.e().attr("border").is_some_and(|b| b != "0"),
            _ => self.e().state.intersects(pc.state_flag()),
        }
    }

    fn match_pseudo_element(&self, _: &PseudoElement, _: &mut MatchingContext<SelectorImpl>) -> bool {
        false
    }

    fn apply_selector_flags(&self, flags: ElementSelectorFlags) {
        let own = flags.for_self();
        if !own.is_empty() {
            self.n().page().add_flags(self.0.at, own.bits());
        }
        if let Some(p) = self.0.parent.filter(|_| !flags.for_parent().is_empty()) {
            self.n().page().add_flags(p, flags.for_parent().bits());
        }
    }

    fn is_link(&self) -> bool {
        self.e().state.intersects(ElementState::VISITED_OR_UNVISITED)
    }

    fn is_html_slot_element(&self) -> bool {
        self.e().is("slot")
    }

    fn assigned_slot(&self) -> Option<Self> {
        self.n().to(self.e().slot)?.element()
    }

    fn has_id(&self, id: &AtomIdent, case: CaseSensitivity) -> bool {
        self.e().id.as_ref().is_some_and(|i| case.eq_atom(i, id))
    }

    fn has_class(&self, name: &AtomIdent, case: CaseSensitivity) -> bool {
        self.e().classes.iter().any(|c| case.eq_atom(c, name))
    }

    fn has_custom_state(&self, _: &AtomIdent) -> bool {
        false
    }

    fn imported_part(&self, _: &AtomIdent) -> Option<AtomIdent> {
        None
    }

    fn is_part(&self, name: &AtomIdent) -> bool {
        self.e().attr("part").is_some_and(|p| p.split_ascii_whitespace().any(|p| p == &***name))
    }

    fn is_empty(&self) -> bool {
        self.n().dom_children().all(|k| match &k.0.kind {
            Kind::Element(_) => false,
            Kind::Text(t) => t.is_empty(),
            _ => true,
        })
    }

    fn is_root(&self) -> bool {
        self.n().parent_node().is_some_and(|p| matches!(p.0.kind, Kind::Page(_)))
    }

    fn add_element_unique_hashes(&self, filter: &mut BloomFilter) -> bool {
        style::bloom::each_relevant_element_hash(*self, |h| filter.insert_hash(h & BLOOM_HASH_MASK));
        true
    }
}

#[cfg(test)]
mod tests {
    use gryt_core::page_tree::{Branch, Change, Id, Tree, What};

    use super::*;

    fn el(id: Id, tag: &str, attrs: &[(&str, &str)], kids: Vec<Branch>) -> Branch {
        let attrs = attrs.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
        Branch { id, what: What::Element { tag: tag.into(), space: Space::Html, attrs }, inside: None, sheets: vec![], kids }
    }

    fn page() -> Page {
        let list = vec![el(4, "li", &[("class", "a b"), ("lang", "nb-NO")], vec![]), el(5, "li", &[("data-x", "one two")], vec![el(6, "a", &[("href", "/")], vec![])]), el(7, "li", &[], vec![])];
        let mut host = el(8, "x-card", &[], vec![el(9, "b", &[], vec![])]);
        host.inside = Some(Box::new(Branch { id: 10, what: What::Shadow, inside: None, sheets: vec![], kids: vec![el(11, "i", &[], vec![el(12, "slot", &[], vec![])])] }));
        let body = el(2, "html", &[], vec![el(3, "ul", &[("id", "list")], list), host]);
        let mut t = Tree::default();
        t.apply(Change::Whole(Branch { id: 1, what: What::Page { quirks: false }, inside: None, sheets: vec![], kids: vec![body] })).unwrap();
        Page::new(&t)
    }

    // The elements that a selector finds, by their id.
    fn find(p: &Page, selector: &str) -> Vec<Id> {
        let list = style::selector_parser::SelectorParser::parse_author_origin_no_namespace(selector, &p.url).unwrap();
        let root = N::open(p);
        (0..p.nodes.len() as At)
            .filter(|at| root.to(Some(*at)).and_then(N::element).is_some_and(|e| style::dom_apis::element_matches(&e, &list, p.quirks)))
            .map(|at| p.nodes[at as usize].id)
            .collect()
    }

    #[test]
    fn selectors_find_what_they_say() {
        let p = page();
        for (selector, ids) in [
            ("#list > li", vec![4, 5, 7]),
            (".b:first-child", vec![4]),
            ("li:nth-child(2n + 1)", vec![4, 7]),
            ("li + li:not(:last-child)", vec![5]),
            ("[data-x~=two]", vec![5]),
            (":lang(nb)", vec![4]),
            ("li:empty", vec![4, 7]),
            ("a:any-link", vec![6]),
            (":root", vec![2]),
            ("ul b, x-card > b", vec![9]),
            ("i slot", vec![12]),
            ("x-card i", vec![]),
        ] {
            assert_eq!(find(&p, selector), ids, "{selector}");
        }
    }

    #[test]
    fn a_look_comes_down_from_where_its_shown() {
        let p = page();
        let root = N::open(&p);
        let e = |id| root.to(p.at.get(&id).copied()).and_then(N::element).unwrap();
        let from = |id| TElement::inheritance_parent(&e(id)).map(|e| p.nodes[e.n().0.at as usize].id);
        assert_eq!((from(9), from(11), from(6), from(2)), (Some(12), Some(8), Some(5), None));
        assert_eq!(e(11).containing_shadow_host().map(|h| h == e(8)), Some(true));
    }
}
