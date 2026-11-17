//! `@gryt/ui`'s primitives as GPUI builders. Ported from
//! `packages/ui/src/components/*`, so a component here can be written the way
//! the TSX is rather than restating its geometry every time.
//!
//! Every number is from the source: `Button` is `min-h-9 px-4 text-sm` at
//! `--gryt-radius-control`, `Avatar size="large"` is `h-12 w-12`, and a ghost
//! tone is transparent with `text-gryt-muted` until it is hovered.

#![allow(dead_code)]

use gpui::{div, prelude::*, px, Div, Stateful};
use crate::theme::{rgb, rgba};

use crate::theme as t;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Secondary,
    Neutral,
    Danger,
    Ghost,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    XSmall,
    Small,
    Medium,
    Large,
}

impl Size {
    /// `min-h-8 / 9 / 10 / 12`.
    pub fn min_h(self) -> f32 {
        match self {
            Size::XSmall => 32.0,
            Size::Small => 36.0,
            Size::Medium => 40.0,
            Size::Large => 48.0,
        }
    }

    /// `px-3 / 4 / 5 / 6`.
    pub fn px(self) -> f32 {
        match self {
            Size::XSmall => 12.0,
            Size::Small => 16.0,
            Size::Medium => 20.0,
            Size::Large => 24.0,
        }
    }

    /// `text-xs / sm / sm / base`.
    pub fn text(self) -> f32 {
        match self {
            Size::XSmall => t::TEXT_XS,
            Size::Small | Size::Medium => t::TEXT_SM,
            Size::Large => t::TEXT_BASE,
        }
    }

    /// The line height Tailwind pairs with that size: 16, 20, 20 and 24.
    pub fn line(self) -> f32 {
        match self {
            Size::XSmall => 16.0,
            Size::Small | Size::Medium => 20.0,
            Size::Large => 24.0,
        }
    }
}

/// The fill and text of a tone at rest.
fn tone_colours(tone: Tone) -> (Option<u32>, u32) {
    match tone {
        Tone::Primary => (Some(t::ACCENT), t::ON_ACCENT),
        Tone::Secondary => (Some(t::SECONDARY), t::ON_SECONDARY),
        Tone::Neutral => (Some(t::SURFACE_RAISED), t::TEXT),
        Tone::Danger => (Some(t::DANGER), t::ON_DANGER),
        Tone::Ghost => (None, t::MUTED),
    }
}

/// `hover:bg-white/8` is a white overlay, not a palette step, so a ghost
/// control lightens whatever it is sitting on.
const WHITE_8: u32 = 0xffffff14;

fn tone_hover(tone: Tone) -> (Option<u32>, Option<u32>) {
    match tone {
        Tone::Primary => (Some(t::ACCENT_LIGHT), None),
        Tone::Secondary => (Some(t::SECONDARY_10), None),
        Tone::Neutral => (Some(t::SURFACE_HOVER), None),
        Tone::Danger => (Some(t::DANGER_10), None),
        Tone::Ghost => (None, Some(t::TEXT)),
    }
}

/// `Button`: a pill, `inline-flex items-center justify-center gap-2`,
/// `font-semibold whitespace-nowrap`.
pub fn button(id: impl Into<gpui::ElementId>, tone: Tone, size: Size) -> Stateful<Div> {
    let (fill, text) = tone_colours(tone);
    let (hover_fill, hover_text) = tone_hover(tone);
    let mut d = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .min_h(px(size.min_h()))
        .px(px(size.px()))
        .rounded(px(t::radius_control()))
        .text_size(px(size.text()))
        .line_height(px(size.line()))
        .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(text))
        .cursor_pointer();
    if let Some(fill) = fill {
        d = d.bg(rgb(fill));
    }
    d.hover(move |s| {
        let s = match hover_fill {
            Some(c) => s.bg(rgb(c)),
            None => s.bg(rgba(WHITE_8)),
        };
        match hover_text {
            Some(c) => s.text_color(rgb(c)),
            None => s,
        }
    })
}

/// `IconButton`: square, a pill by radius, no padding. The sizes are their own
/// scale — `h-8 w-8` through `h-12 w-12`.
pub fn icon_button(id: impl Into<gpui::ElementId>, tone: Tone, size: Size) -> Stateful<Div> {
    let side = match size {
        Size::XSmall => t::ICON_XS,
        Size::Small => t::ICON_SM,
        Size::Medium => t::ICON_MD,
        Size::Large => t::ICON_LG,
    };
    let (fill, text) = match tone {
        // An icon button's tones are tinted rather than filled: the text takes
        // the tone's 11 step and the hover takes its 3.
        Tone::Primary => (None, t::ACCENT_11),
        Tone::Secondary => (None, t::SECONDARY_11),
        Tone::Danger => (None, t::DANGER_11),
        Tone::Neutral | Tone::Ghost => (None, t::MUTED),
    };
    let hover_fill = match tone {
        Tone::Primary => Some(t::ACCENT_3),
        Tone::Secondary => Some(t::SECONDARY_3),
        Tone::Danger => Some(t::DANGER_3),
        Tone::Neutral | Tone::Ghost => None,
    };
    let mut d = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(t::radius_control()))
        .text_color(rgb(text))
        .cursor_pointer();
    if let Some(fill) = fill {
        d = d.bg(rgb(fill));
    }
    d.hover(move |s| match hover_fill {
        Some(c) => s.bg(rgb(c)),
        None => s.bg(rgba(WHITE_8)).text_color(rgb(t::TEXT)),
    })
}

/// `Surface`: `rounded-(--gryt-radius-surface) border border-gryt-border p-4
/// text-gryt-text`, on `bg-gryt-surface` unless elevated.
/// A sentence with one bold stretch, as one text run so it wraps as a
/// sentence. Bold is its own font family here, so the range gets
/// `FONT_BODY_BOLD` as well as the weight, or it draws at normal weight.
pub fn with_bold(before: &str, bold: &str, after: &str, bold_colour: u32) -> gpui::StyledText {
    let text = format!("{before}{bold}{after}");
    let range = before.len()..before.len() + bold.len();
    gpui::StyledText::new(text)
        .with_highlights(vec![(
            range.clone(),
            gpui::HighlightStyle {
                color: Some(rgb(bold_colour).into()),
                font_weight: Some(gpui::FontWeight::BOLD),
                ..Default::default()
            },
        )])
        .with_font_family_overrides(vec![(range, gpui::SharedString::from(t::font_body_bold()))])
}

/// The same with an italic stretch, which is its own family too.
pub fn with_italic(before: &str, italic: &str, after: &str) -> gpui::StyledText {
    let text = format!("{before}{italic}{after}");
    let range = before.len()..before.len() + italic.len();
    gpui::StyledText::new(text)
        .with_highlights(vec![(
            range.clone(),
            gpui::HighlightStyle { font_style: Some(gpui::FontStyle::Italic), ..Default::default() },
        )])
        .with_font_family_overrides(vec![(range, gpui::SharedString::from(t::font_body_italic()))])
}

/// `Spinner`: Phosphor's CircleNotch in bold, accent-11, turning once a
/// second the way `animate-spin` does.
pub fn spinner(id: &'static str, size: f32) -> gpui::AnyElement {
    use gpui::{percentage, Animation, AnimationExt, Transformation};
    gpui::svg()
        .path(crate::icons::CIRCLE_NOTCH_BOLD)
        .size(px(size))
        .flex_none()
        .text_color(rgb(t::ACCENT_11))
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_secs(1)).repeat(),
            |svg, delta| svg.with_transformation(Transformation::rotate(percentage(delta))),
        )
        .into_any_element()
}

/// `Switch`: a 40x24 pill with a 1px border on surface-raised, and an 18px
/// thumb in the text colour. On, the border goes, the track takes the
/// accent and the thumb moves 16px and takes the background colour.
pub fn switch(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w(px(40.0))
        .h(px(24.0))
        .p(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(if on { gpui::transparent_black() } else { rgb(t::BORDER).into() })
        .bg(rgb(if on { t::ACCENT_9 } else { t::SURFACE_RAISED }))
        .cursor_pointer()
        .when(!on, |d| d.hover(|h| h.border_color(rgb(t::ACCENT_LIGHT))))
        .child(
            div()
                .size(px(18.0))
                .rounded_full()
                .bg(rgb(if on { t::BG } else { t::TEXT }))
                .when(on, |d| d.ml(px(16.0))),
        )
}

/// `ToggleGroup`: the choices in a bordered pill on the surface, 4px apart
/// and 4px in from the edge.
pub fn toggle_group() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .p_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
}

/// A small `Toggle` in a group: `h-9 px-2.5 text-sm font-medium` at the pill
/// radius, muted until pressed, then the accent.
pub fn toggle(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, pressed: bool, disabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(36.0))
        .min_w(px(36.0))
        .px(px(10.0))
        .rounded(px(t::radius_control()))
        .text_size(px(t::TEXT_SM))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(if pressed { t::ON_ACCENT } else { t::MUTED }))
        .when(pressed, |d| d.bg(rgb(t::ACCENT)))
        .when(disabled, |d| d.opacity(0.5))
        .when(!disabled, |d| d.cursor_pointer())
        .when(!pressed && !disabled, |d| d.hover(|h| h.bg(rgba(0xffffff14))))
        .child(label.into())
}

/// `Tabs.List`: a pill on `--gryt-surface-raised`, 4px of padding, the tabs 4px apart.
pub fn tab_list() -> Div {
    div().flex().items_center().gap_1().p_1().rounded(px(t::radius_full())).bg(rgb(t::SURFACE_RAISED))
}

/// `Tabs.Tab`: 32px, `6px 16px`, 14px medium. The chosen one sits on the accent indicator in `--gryt-on-accent`.
pub fn tab(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>, on: bool) -> Stateful<Div> {
    tab_base(id, on).child(lift(label.into()))
}

fn tab_base(id: impl Into<gpui::ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(32.0))
        .px_4()
        .py(px(6.0))
        .rounded(px(t::radius_full()))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(if on { t::ON_ACCENT } else { t::MUTED }))
        .when(on, |d| d.bg(rgb(t::ACCENT_9)))
        .when(!on, |d| d.hover(|d| d.text_color(rgb(t::TEXT))))
}

/// `Tabs.Tab` with an icon before its label, `gap-2` apart.
pub fn tab_with_icon(id: impl Into<gpui::ElementId>, icon: &'static str, label: impl Into<gpui::SharedString>, on: bool) -> Stateful<Div> {
    let ink = if on { t::ON_ACCENT } else { t::MUTED };
    tab_base(id, on).gap_2().child(crate::icons::icon(icon, 16.0, ink)).child(lift(label.into()))
}

/// An overlay fading in the way @gryt/ui's dialogs and popups open: opacity 0 to 1 over
/// `--gryt-dur-spring` on `--ease-spring`. Gryt also scales from 0.98, which GPUI can't do to a div.
pub fn appear(id: &'static str, overlay: gpui::AnyElement) -> gpui::AnyElement {
    let spring = gpui::Animation::new(std::time::Duration::from_millis(t::DUR_SPRING_MS)).with_easing(t::ease_spring);
    use gpui::AnimationExt;
    div().size_full().absolute().inset_0().child(overlay).with_animation(id, spring, |d, v| d.opacity(v.min(1.0))).into_any_element()
}

/// How long a shutting overlay is drawn: `--ease-spring` peaks at 1.12 at 7/26 of the way, where
/// `1 - eased` is below zero, and after that it never shows more than 1.3%.
pub const DISAPPEAR: std::time::Duration = std::time::Duration::from_millis(t::DUR_SPRING_MS * 7 / 26 + 1);

/// `appear` run backwards, the way @gryt/ui's dialogs and popups shut.
pub fn disappear(id: &'static str, overlay: gpui::AnyElement) -> gpui::AnyElement {
    let spring = gpui::Animation::new(std::time::Duration::from_millis(t::DUR_SPRING_MS)).with_easing(t::ease_spring);
    use gpui::AnimationExt;
    div()
        .size_full()
        .absolute()
        .inset_0()
        .child(overlay)
        .with_animation(gpui::ElementId::Name(format!("{id}-out").into()), spring, |d, v| d.opacity((1.0 - v).max(0.0)))
        .into_any_element()
}

#[derive(Default)]
struct Presence {
    frame: u64,
    drawn: bool,
    last: std::collections::HashSet<String>,
    this: std::collections::HashSet<String>,
    entering: std::collections::HashMap<String, std::time::Instant>,
}

static PRESENCE: std::sync::Mutex<Option<std::collections::HashMap<&'static str, Presence>>> = std::sync::Mutex::new(None);

/// A list row that fades in and drops 8px when it wasn't there the frame before, as Gryt's
/// `ChannelList` rows enter (`initial: { opacity: 0, y: -8 }`). Not on the list's first draw (`initial={false}`),
/// nor for a row inside a folder that was already there: Gryt opens a folder's group with a height fade instead.
pub fn row_enters(list: &'static str, key: &str, parent: Option<&str>, row: gpui::AnyElement) -> gpui::AnyElement {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    let mut all = PRESENCE.lock().unwrap();
    let p = all.get_or_insert_with(std::collections::HashMap::new).entry(list).or_default();
    if p.frame != frame {
        p.drawn |= p.frame != 0;
        p.last = std::mem::take(&mut p.this);
        p.frame = frame;
    }
    p.this.insert(key.to_string());
    if p.drawn && !p.last.contains(key) && !parent.is_some_and(|f| p.last.contains(f)) {
        p.entering.entry(key.to_string()).or_insert_with(std::time::Instant::now);
    }
    let fade = std::time::Duration::from_millis(t::ROW_FADE_MS);
    match p.entering.get(key) {
        Some(since) if since.elapsed() < fade => {
            use gpui::AnimationExt;
            div()
                .relative()
                .w_full()
                .child(row)
                .with_animation(
                    gpui::ElementId::Name(format!("{list}-enter-{key}").into()),
                    gpui::Animation::new(fade).with_easing(t::motion_ease_in_out),
                    |d, v| d.opacity(v).top(gpui::px(-8.0 * (1.0 - v))),
                )
                .into_any_element()
        }
        Some(_) => {
            p.entering.remove(key);
            row
        }
        None => row,
    }
}

#[derive(Default)]
struct Messages {
    conversation: String,
    opened_on: u64,
    seen: std::collections::HashSet<String>,
    entering: std::collections::HashMap<String, std::time::Instant>,
}

static MESSAGES: std::sync::Mutex<Option<Messages>> = std::sync::Mutex::new(None);

impl Messages {
    /// A conversation opening counts everything in it as seen, drawn or not, as `useChatScroll` marks
    /// every message it holds when the conversation changes.
    fn opened<'a>(&mut self, frame: u64, conversation: &str, keys: impl Iterator<Item = &'a str>) {
        if self.conversation != conversation {
            *self = Messages { conversation: conversation.to_string(), opened_on: frame, ..Default::default() };
            self.seen.extend(keys.map(str::to_string));
        }
    }

    /// When `key` started fading in, if it still is: one of the last ten, not drawn before in this
    /// conversation, and not there on the frame the conversation opened.
    fn entering(&mut self, frame: u64, conversation: &str, key: &str, from_end: usize, fade: std::time::Duration) -> Option<std::time::Instant> {
        if self.conversation != conversation {
            *self = Messages { conversation: conversation.to_string(), opened_on: frame, ..Default::default() };
        }
        if self.seen.insert(key.to_string()) && frame != self.opened_on && from_end <= 10 {
            self.entering.insert(key.to_string(), std::time::Instant::now());
        }
        let since = *self.entering.get(key)?;
        if since.elapsed() < fade {
            return Some(since);
        }
        self.entering.remove(key);
        None
    }
}

/// Call before drawing a conversation's rows, with every message it holds.
pub fn messages_shown<'a>(conversation: &str, keys: impl Iterator<Item = &'a str>) {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    MESSAGES.lock().unwrap().get_or_insert_with(Messages::default).opened(frame, conversation, keys);
}

/// A chat row that fades in as `.gryt-message-enter` does when the message is new: one of the last ten,
/// not drawn before in this conversation. Whatever a conversation shows the frame it opens counts as seen.
pub fn message_enters(conversation: &str, key: &str, from_end: usize, row: gpui::AnyElement) -> gpui::AnyElement {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    let fade = std::time::Duration::from_millis(t::MESSAGE_FADE_MS);
    let entering = MESSAGES.lock().unwrap().get_or_insert_with(Messages::default).entering(frame, conversation, key, from_end, fade);
    if entering.is_none() {
        return row;
    }
    use gpui::AnimationExt;
    div()
        .w_full()
        .child(row)
        .with_animation(
            gpui::ElementId::Name(format!("message-enter-{key}").into()),
            gpui::Animation::new(fade).with_easing(t::message_fade_ease),
            |d, v| d.opacity(v),
        )
        .into_any_element()
}

#[cfg(test)]
mod message_enter_tests {
    use super::Messages;

    #[test]
    fn only_messages_new_since_the_conversation_opened_fade() {
        let fade = std::time::Duration::from_millis(160);
        let mut m = Messages::default();
        assert!(m.entering(1, "general", "a", 2, fade).is_none(), "there when it opened");
        assert!(m.entering(1, "general", "b", 1, fade).is_none(), "there when it opened");
        assert!(m.entering(2, "general", "a", 3, fade).is_none(), "seen already");
        assert!(m.entering(2, "general", "c", 1, fade).is_some(), "arrived after");
        assert!(m.entering(3, "general", "c", 1, fade).is_some(), "still fading on the next frame");
        assert!(m.entering(3, "general", "old", 40, fade).is_none(), "loaded further up, not new");
        assert!(m.entering(4, "random", "c", 1, fade).is_none(), "another conversation starts seen");
    }

    #[test]
    fn a_message_off_screen_when_the_conversation_opened_is_not_new() {
        let fade = std::time::Duration::from_millis(160);
        let mut m = Messages::default();
        m.opened(1, "general", ["tall", "a", "b"].into_iter());
        assert!(m.entering(1, "general", "b", 1, fade).is_none());
        assert!(m.entering(5, "general", "tall", 3, fade).is_none(), "scrolled to later, was there all along");
        assert!(m.entering(6, "general", "new", 1, fade).is_some());
    }
}

/// Text raised by `TEXT_LIFT_EM` of the font size it inherits.
/// Only the paint moves: layout, and whatever sits beside it, stay where they were.
pub fn lift(child: impl IntoElement) -> Lift {
    Lift { child: child.into_any_element() }
}

pub struct Lift {
    child: gpui::AnyElement,
}

impl IntoElement for Lift {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Lift {
    type RequestLayoutState = gpui::Pixels;
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, gpui::Pixels) {
        let size = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
        (self.child.request_layout(window, cx), px(size * t::TEXT_LIFT_EM))
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, lift: &mut gpui::Pixels, window: &mut gpui::Window, cx: &mut gpui::App) {
        window.with_element_offset(gpui::point(px(0.0), -*lift), |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut gpui::Pixels, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.paint(window, cx);
    }
}

/// `::-webkit-scrollbar`: 6px at the box's right edge, outside its padding, a thumb
/// of `rgba(255, 255, 255, 0.1)` at 3px radius on a clear track.
pub const SCROLLBAR: f32 = 6.0;

/// Whether the content overflows, read from the last frame: the browser only
/// draws a bar, and takes its 6px, when there's something to scroll.
pub fn overflows(handle: &gpui::ScrollHandle) -> bool {
    handle.max_offset().y > px(0.5)
}

/// The thumb, placed absolutely in a `relative` parent the scroller fills.
pub fn scrollbar(handle: &gpui::ScrollHandle) -> Option<gpui::AnyElement> {
    if !overflows(handle) {
        return None;
    }
    let view = f32::from(handle.bounds().size.height);
    let max = f32::from(handle.max_offset().y);
    let content = view + max;
    if view <= 0.0 || content <= 0.0 {
        return None;
    }
    let thumb = (view * view / content).max(SCROLLBAR * 2.0);
    let scrolled = (-f32::from(handle.offset().y)).clamp(0.0, max);
    let top = scrolled / max * (view - thumb);
    Some(
        div()
            .absolute()
            .top(px(top))
            .right_0()
            .w(px(SCROLLBAR))
            .h(px(thumb))
            .rounded(px(SCROLLBAR / 2.0))
            .bg(rgba(0xffffff1a))
            .into_any_element(),
    )
}

pub fn surface(elevated: bool) -> Div {
    div()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .p_4()
        .text_color(rgb(t::TEXT))
        .bg(rgb(if elevated { t::SURFACE_RAISED } else { t::SURFACE }))
}

/// `Avatar`: a circle on `bg-gryt-surface-raised` with `ring-1 ring-gryt-border`,
/// `font-medium text-gryt-text`. The caller fills it with a picture or an
/// initial.
pub fn avatar_frame(side: f32) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .size(px(side))
        .rounded(px(t::radius_full()))
        .bg(rgb(t::SURFACE_RAISED))
        // `ring-1` is a box-shadow outside the circle, so it takes no room from the picture.
        .shadow(vec![gpui::BoxShadow {
            color: rgb(t::BORDER).into(),
            offset: gpui::point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(1.0),
            inset: false,
        }])
        .text_color(rgb(t::TEXT))
        .font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM)
}

/// `Avatar` filled: the uploaded picture when there is one, otherwise this
/// person's owl, and the initial only for a blank name.
pub fn avatar(name: &str, picture: Option<std::sync::Arc<gpui::Image>>, side: f32) -> Div {
    avatar_for(name, None, picture, side)
}

/// `resolveAvatarSrc`: the owl they designed, then their picture, then the
/// owl their name draws.
pub fn face(name: &str, worn: Option<&str>, picture: Option<std::sync::Arc<gpui::Image>>) -> Option<std::sync::Arc<gpui::Image>> {
    use gryt_core::owl_avatar::Face;
    match gryt_core::owl_avatar::face(picture, name, worn)? {
        Face::Designed { seed, worn } => crate::owls::designed(&seed, &worn),
        Face::Uploaded(image) => Some(image),
        Face::Named(_) => crate::owls::for_name(name),
    }
}

pub fn avatar_for(name: &str, worn: Option<&str>, picture: Option<std::sync::Arc<gpui::Image>>, side: f32) -> Div {
    let frame = avatar_frame(side);
    match face(name, worn, picture) {
        Some(image) => frame.child(gpui::img(image).size(px(side)).rounded(px(t::radius_full()))),
        None => frame.child(t::initial(name)),
    }
}

/// The owl filling whatever round frame it's put in, or the initial for a
/// blank name. For the places that draw their own frame.
pub fn owl_fill(name: &str) -> gpui::AnyElement {
    owl_fill_for(name, None)
}

pub fn owl_fill_for(name: &str, worn: Option<&str>) -> gpui::AnyElement {
    match face(name, worn, None) {
        Some(image) => gpui::img(image).size_full().rounded(px(t::radius_full())).into_any_element(),
        None => div().child(t::initial(name)).into_any_element(),
    }
}

/// `Badge`: `min-w-5 rounded-full px-1.5 py-0.5 text-[0.65rem] leading-none
/// font-semibold tabular-nums`, `bg-gryt-unread text-gryt-on-unread` for
/// anything waiting and the accent for a message that named you. `ring-2
/// ring-gryt-bg` when it is anchored to a corner, so it reads as sitting on
/// top of what it overlaps.
pub fn badge(count: usize, mentions: bool) -> Div {
    badge_with_ring(count, mentions, true)
}

/// The rail's server badge: `tone="neutral"` (`surface-hover`, text ink) unless something named you.
pub fn server_badge(count: usize, mentions: bool) -> Div {
    let tone = if mentions { (t::ACCENT, t::ON_ACCENT) } else { (t::SURFACE_HOVER, t::TEXT) };
    // Gryt's `ring-2` is a shadow outside `min-w-5`; a GPUI border is inside the box, so 4px more.
    toned_badge(count, tone, true).min_w(px(24.0))
}

pub fn badge_with_ring(count: usize, mentions: bool, ring: bool) -> Div {
    toned_badge(count, if mentions { (t::ACCENT, t::ON_ACCENT) } else { (t::UNREAD, t::ON_UNREAD) }, ring)
}

fn toned_badge(count: usize, (fill, ink): (u32, u32), ring: bool) -> Div {
    let mut d = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(px(20.0))
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(t::radius_full()))
        .bg(rgb(fill))
        // 0.65rem at a 16px root.
        .text_size(px(10.4))
        // `leading-none`, which keeps the pill 14px tall.
        .line_height(px(10.4))
        .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(ink));
    if ring {
        d = d.border_2().border_color(rgb(t::BG));
    }
    // `max = 99`.
    d.child(if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    })
}

/// `Tooltip`'s popup: raised surface at radius-md with a border, `px-2.5 py-1.5 text-xs`.
pub struct Tip(gpui::SharedString);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        div()
            .max_w(px(320.0))
            .px(px(10.0))
            .py(px(6.0))
            .rounded(px(t::radius_md()))
            .border_1()
            .border_color(rgb(t::BORDER))
            .bg(rgb(t::SURFACE_RAISED))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::TEXT))
            .font_family(t::font_body())
            .child(self.0.clone())
    }
}

/// For `.tooltip(...)` on a stateful element. GPUI places it by the pointer, where Gryt's
/// sits 8px above the trigger.
pub fn tip(text: impl Into<gpui::SharedString>) -> impl Fn(&mut gpui::Window, &mut gpui::App) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}
