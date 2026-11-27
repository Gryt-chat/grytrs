//! The message list and one message row: avatar, header, reply quote, the
//! Markdown body, attachments, reactions and the action row.
//!
//! `gpui::list` rather than `uniform_list`, because a row's height depends on
//! how long the message is, whether it quotes another one and how many
//! reactions it has. `uniform_list` wants one height for every row and draws
//! the wrong thing the moment that stops being true.

use gpui::{
    div, img, prelude::*, px, AnyElement, Context, InteractiveText, MouseButton,
    StyledText, Window,
};
use crate::theme::{rgb, rgba};
use gryt_core::protocol::Message;

use crate::icons;
use crate::images;
use crate::previews;
use crate::markdown::{self, Kind};

/// `--chat-font-size`, which the slider moves and which defaults to 16. Every
/// gap in a message is a multiple of it, so the rhythm follows the size rather
/// than staying 8px at 10px text and at 24px text.
const MD_BODY: f32 = 16.0;
const MD_UNIT: f32 = MD_BODY;
use crate::theme as t;
use crate::{clock, Client, Panel, Shared};

/// The reactions the picker offers. Gryt's own picker is the full Unicode set
/// plus the server's custom emoji; this is the row people actually use.
pub const EMOJI: &[&str] = &[
    "👍", "👎", "❤️", "🔥", "🎉", "😂", "😮", "😢", "😡", "🙏", "👀", "🤔", "✅", "❌", "💯", "🚀",
    "🙌", "👏", "💪", "🤝", "☕", "🍻", "🧠", "🐛", "⚡", "🌙", "⭐", "🦉", "🎧", "🎮", "💤", "📌",
];

/// `getSenderAvatarUrl`. The picture and the look come from the member list
/// first, since a message carries the avatar its sender had then.
fn avatar(m: &Message, view: &Shared, size: f32) -> AnyElement {
    let member = m.sender_id.as_deref().and_then(|id| view.members.iter().find(|r| r.id == id));
    let file = member.and_then(|r| r.avatar.clone()).or_else(|| m.sender_avatar_file_id.clone()).unwrap_or_default();
    let picture = view.file_url(&file, true).and_then(|url| images::cache().get(&url));
    let name = member.map(|r| r.name.clone()).or_else(|| m.sender_nickname.clone()).unwrap_or_default();
    // A generated face is wrong for something that isn't a person.
    if m.sender_id.as_deref().is_some_and(|id| id.starts_with("webhook:")) {
        let frame = crate::ui::avatar_frame(size);
        return match picture {
            Some(image) => frame.child(gpui::img(image).size(px(size)).rounded(px(t::radius_full()))),
            None => frame.child(t::initial(&name)),
        }
        .into_any_element();
    }
    crate::ui::avatar_for(&name, member.and_then(|r| r.worn.as_deref()), picture, size).into_any_element()
}

/// One Markdown block, at `MarkdownRenderer`'s own numbers.
///
/// `--chat-font-size` defaults to 16 and `--md-unit` follows it, so every gap
/// here is a multiple of 16: a block takes `0.5` above and below, a paragraph
/// after a paragraph takes `1.5`, and a heading takes `1.25`, `1` or `0.75`
/// above with `0.25` below. Headings are ems of the body size.
fn block(
    ix: usize,
    b: usize,
    blk: &markdown::Block,
    message: &str,
    colour: u32,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    // `--chat-font-size`, which the headings and code are ems of.
    let em = crate::display::chat_font();
    let size = match blk.kind {
        Kind::Heading(1) => em * 1.4,
        Kind::Heading(2) => em * 1.2,
        Kind::Heading(_) => em * 1.1,
        Kind::Code => em * 0.85,
        _ => em,
    };
    match blk.kind {
        // `.markdown-message hr`: a 1px `--gryt-neutral-6` rule, a unit above and below.
        Kind::Rule => {
            return div().w_full().h(px(1.0)).bg(rgb(t::NEUTRAL_6)).into_any_element();
        }
        Kind::Table => return table(ix, b, blk, message, actions, em),
        // `.markdown-image-wrap` at most 420px, the picture at most 300px tall at
        // `--gryt-radius-md`, opening in the browser on a click.
        Kind::Image => {
            let src = blk.line.text.clone();
            let Some(image) = images::cache().get(&src) else { return div().into_any_element() };
            return div()
                .max_w(px(420.0))
                .cursor_pointer()
                .child(img(image).max_w(px(420.0)).max_h(px(300.0)).rounded(px(t::radius_md())))
                .on_mouse_down(MouseButton::Left, move |_, _, cx| cx.open_url(&src))
                .into_any_element();
        }
        _ => {}
    }
    let heavy = match blk.kind {
        Kind::Heading(1) | Kind::Heading(2) => Some(t::font_body_bold()),
        Kind::Heading(_) => Some(t::font_body_semibold()),
        _ => None,
    };
    let body = line_element((ix * 64 + b) as u64, &blk.line, heavy, message, actions);
    let _ = cx;

    let mut row = div()
        .text_size(px(size))
        .text_color(rgb(colour))
        // `.md-p` and the list items: `line-height: 1.5`.
        .when(matches!(blk.kind, Kind::Body | Kind::Quote | Kind::Bullet), |d| d.line_height(gpui::relative(1.5)))
        // `.markdown-message :is(h1, h2, h3)`: `line-height: 1.3`.
        .when(matches!(blk.kind, Kind::Heading(_)), |d| d.line_height(gpui::relative(1.3)));
    row = match blk.kind {
        Kind::Heading(1) | Kind::Heading(2) => row.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD),
        Kind::Heading(_) => row.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD),
        _ => row,
    };

    match blk.kind {
        // `CodeBlockPre`: `--gryt-neutral-2` behind a `--gryt-neutral-5`
        // border at `--gryt-radius-md`, `10px 12px`.
        Kind::Code => div()
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(t::radius_md()))
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(t::NEUTRAL_5))
            .font_family(t::font_mono())
            .child(row.child(body))
            .into_any_element(),
        // A 3px `--gryt-accent-9` rule, 12px of indent, `--gryt-neutral-11`.
        Kind::Quote => div()
            .flex()
            .child(div().w(px(3.0)).flex_none().bg(rgb(t::ACCENT_9)))
            .child(
                div()
                    .pl_3()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(row.text_color(rgb(t::NEUTRAL_11)).child(body)),
            )
            .into_any_element(),
        // `padding-left: 20px` with a disc outside it.
        Kind::Bullet => div()
            .flex()
            .pl(px(20.0))
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .ml(px(-12.0))
                    .text_size(px(em))
                    .text_color(rgb(t::NEUTRAL_12))
                    .child("\u{2022}"),
            )
            .child(row.flex_1().min_w(px(0.0)).child(body))
            .into_any_element(),
        Kind::Heading(_) => row.child(body).into_any_element(),
        Kind::Body | Kind::Rule | Kind::Table | Kind::Image => row.child(body).into_any_element(),
    }
}

/// `MarkdownRenderer`'s `table`, `th` and `td`: collapsed 1px `--gryt-neutral-6` borders,
/// `4px 8px` cells at 0.9em, the header on `--gryt-neutral-3` at 600. Drawn as columns, so
/// each is as wide as its widest cell. Cells don't wrap, which keeps the rows level.
fn table(
    ix: usize,
    b: usize,
    blk: &markdown::Block,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    em: f32,
) -> AnyElement {
    let width = blk.cells.first().map_or(0, Vec::len);
    let mut grid = div()
        .flex()
        .max_w_full()
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .text_size(px(em * 0.9))
        .text_color(rgb(t::NEUTRAL_12));
    for c in 0..width {
        let mut column = div().flex().flex_col().flex_none().when(c > 0, |d| d.border_l_1().border_color(rgb(t::NEUTRAL_6)));
        for (r, cells) in blk.cells.iter().enumerate() {
            let head = r == 0;
            let id = (1u64 << 40) + (((ix * 64 + b) as u64) << 16) + ((r as u64) << 8) + c as u64;
            let empty = markdown::Line { text: "\u{a0}".into(), ..Default::default() };
            let cell = cells.get(c).filter(|l| !l.text.is_empty()).unwrap_or(&empty);
            column = column.child(
                div()
                    .px(px(8.0))
                    .py(px(4.0))
                    .whitespace_nowrap()
                    .when(r > 0, |d| d.border_t_1().border_color(rgb(t::NEUTRAL_6)))
                    .when(head, |d| d.bg(rgb(t::NEUTRAL_3)))
                    .child(line_element(id, cell, head.then_some(t::font_body_semibold()), message, actions)),
            );
        }
        grid = grid.child(column);
    }
    grid.into_any_element()
}

/// The mention pills' tints behind a line, as `pillStyle` has them: `--gryt-radius-sm`
/// corners and 2px past each side. The text's layout lags no frame, since it's read in paint.
struct Pills {
    child: AnyElement,
    layout: gpui::TextLayout,
    pills: Vec<(std::ops::Range<usize>, gpui::Hsla)>,
    emoji: Vec<(std::ops::Range<usize>, String)>,
    /// A custom emoji's height in ems: 1.4 in a line, 1.0 on its own.
    emoji_em: f32,
    /// How far past each side the tint reaches, and its corners.
    pad: f32,
    radius: f32,
}

/// `text` with `marks` tinted behind it as rounded spans, the way a `<mark>` with a radius and side
/// padding draws: one text element, so a `line_clamp` above it still clamps.
pub(crate) fn marked(text: String, marks: Vec<(std::ops::Range<usize>, gpui::Hsla)>, ink: gpui::Hsla, pad: f32, radius: f32) -> AnyElement {
    let styled = gpui::StyledText::new(text).with_highlights(marks.iter().map(|(r, _)| (r.clone(), gpui::HighlightStyle { color: Some(ink), ..Default::default() })));
    let layout = styled.layout().clone();
    Pills { child: styled.into_any_element(), layout, pills: marks, emoji: Vec::new(), emoji_em: 1.4, pad, radius }.into_any_element()
}

impl IntoElement for Pills {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Pills {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut gpui::Window, cx: &mut gpui::App) -> (gpui::LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&gpui::GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: gpui::Bounds<gpui::Pixels>, _: &mut (), _: &mut (), window: &mut gpui::Window, cx: &mut gpui::App) {
        let layout = &self.layout;
        let left = f32::from(layout.bounds().left());
        let line_height = f32::from(layout.line_height());
        for (range, tint) in &self.pills {
            let Some(font) = layout.line_layout_for_index(range.start).map(|l| f32::from(l.font_size())) else { continue };
            let text = layout.text();
            let stops: Vec<(usize, f32, f32)> = (range.start..=range.end.min(text.len()))
                .filter(|&i| text.is_char_boundary(i))
                .filter_map(|i| layout.position_for_index(i).map(|p| (i, f32::from(p.x), f32::from(p.y))))
                .collect();
            for (x0, x1, y) in pill_rows(&stops, left) {
                let (top, height) = pill_band(y, line_height, font);
                let bounds = gpui::Bounds::new(gpui::point(px(x0 - self.pad), px(top)), gpui::size(px(x1 - x0 + 2.0 * self.pad), px(height)));
                window.paint_quad(gpui::fill(bounds, *tint).corner_radii(px(self.radius)));
            }
        }
        self.child.paint(window, cx);
        for (range, url) in &self.emoji {
            let Some(font) = layout.line_layout_for_index(range.start).map(|l| f32::from(l.font_size())) else { continue };
            let (Some(a), Some(b)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else { continue };
            let Some(picture) = emoji_picture(url, cx) else { continue };
            // A run that wrapped across two rows has no one place to draw.
            if a.y != b.y {
                continue;
            }
            let side = font * self.emoji_em;
            let (x0, x1) = (f32::from(a.x), f32::from(b.x));
            let top = f32::from(a.y) + (f32::from(layout.line_height()) - side) / 2.0 + font * t::TEXT_LIFT_EM;
            let size = picture.size(0);
            let wide = side * size.width.0 as f32 / (size.height.0 as f32).max(1.0);
            let bounds = gpui::Bounds::new(gpui::point(px((x0 + x1 - wide) / 2.0), px(top)), gpui::size(px(wide), px(side)));
            let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), picture, 0, false);
        }
    }
}

/// A custom emoji's first frame, decoded once per address.
fn emoji_picture(url: &str, cx: &mut gpui::App) -> Option<std::sync::Arc<gpui::RenderImage>> {
    static HELD: std::sync::Mutex<Option<std::collections::HashMap<String, Option<std::sync::Arc<gpui::RenderImage>>>>> = std::sync::Mutex::new(None);
    let image = images::cache().get(url)?;
    let mut held = HELD.lock().expect("emoji frames");
    held.get_or_insert_with(Default::default).entry(url.to_string()).or_insert_with(|| image.to_image_data(cx.svg_renderer()).ok()).clone()
}

/// Where a pill sits on each row it covers, from its stops' positions in order. A row
/// that wraps ends at its last stop and the next row starts at the text's left edge.
fn pill_rows(stops: &[(usize, f32, f32)], left: f32) -> Vec<(f32, f32, f32)> {
    let mut rows: Vec<(f32, f32, f32)> = Vec::new();
    for &(_, x, y) in stops {
        match rows.last_mut() {
            Some(row) if row.2 == y => row.1 = x,
            Some(_) => rows.push((left, x, y)),
            None => rows.push((x, x, y)),
        }
    }
    rows.retain(|(x0, x1, _)| x1 > x0);
    rows
}

/// An inline span's background is Atkinson's ascender and descender, 1.047em, centred in
/// the line box. The text is lifted by `TEXT_LIFT_EM`, and the line box with it, so that goes back.
fn pill_band(row_top: f32, line_height: f32, font: f32) -> (f32, f32) {
    let height = font * (796.0 + 251.0) / 1000.0;
    (row_top + (line_height - height) / 2.0 + font * t::TEXT_LIFT_EM, height)
}

/// The line's highlights, with bold and italic as weight and slant when a theme's own face
/// is in use. A heading or header cell is bold throughout.
fn weighted(line: &markdown::Line, heavy: bool) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    if !t::body_themed() || (line.weights.is_empty() && !heavy) {
        return line.highlights.clone();
    }
    let style = |bold: bool, italic: bool| gpui::HighlightStyle {
        font_weight: bold.then_some(gpui::FontWeight::BOLD),
        font_style: italic.then_some(gpui::FontStyle::Italic),
        ..Default::default()
    };
    let mut marks: Vec<_> = line.weights.iter().map(|(r, b, i)| (r.clone(), style(*b || heavy, *i))).collect();
    if heavy {
        marks = gpui::combine_highlights([(0..line.text.len(), style(true, false))], marks).collect();
    }
    gpui::combine_highlights(line.highlights.clone(), marks).collect()
}

/// One line of Markdown as text, with its links clickable. `heavy` is the face a
/// heading or a header cell puts on its plain runs, and on its italic ones in bold.
fn line_element(
    id: u64,
    line: &markdown::Line,
    heavy: Option<&'static str>,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
) -> AnyElement {
    line_element_at(id, line, heavy, message, actions, 1.4)
}

fn line_element_at(
    id: u64,
    line: &markdown::Line,
    heavy: Option<&'static str>,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    emoji_em: f32,
) -> AnyElement {
    let face = |f: &'static str| match heavy {
        Some(h) if f == t::font_body() => h,
        Some(_) if f == t::font_body_italic() => t::font_body_bold_italic(),
        _ => f,
    };
    let text = StyledText::new(line.text.clone())
        .with_highlights(weighted(line, heavy.is_some()))
        .with_font_family_overrides(
            line.faces
                .iter()
                .map(|(r, f)| (r.clone(), gpui::SharedString::from(face(f)))),
        );
    let layout = text.layout().clone();
    let element = line_text(id, line, text, message, actions);
    if line.pills.is_empty() && line.emoji.is_empty() {
        element
    } else {
        Pills { child: element, layout, pills: line.pills.clone(), emoji: line.emoji.clone(), emoji_em, pad: 2.0, radius: t::radius_sm() }.into_any_element()
    }
}

fn line_text(
    id: u64,
    line: &markdown::Line,
    text: StyledText,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
) -> AnyElement {
    if line.links.is_empty() {
        crate::ui::lift(text).into_any_element()
    } else {
        let targets: Vec<String> = line.links.iter().map(|(_, href)| href.clone()).collect();
        let actions = actions.clone();
        let message = message.to_string();
        crate::ui::lift(InteractiveText::new(("link", id), text)
            .on_click(
                line.links.iter().map(|(r, _)| r.clone()).collect(),
                move |hit, window, cx| {
                    let Some(url) = targets.get(hit) else { return };
                    // `BlurredWord`'s toggle and `openChannelLink`. Both need
                    // the whole client, so they go round through the action
                    // channel and land on the next frame.
                    if let Some(n) = url.strip_prefix("blur:") {
                        let _ = actions.send(crate::debug::Request::Reveal {
                            message: message.clone(),
                            at: n.parse().unwrap_or(0),
                        });
                        window.refresh();
                        return;
                    }
                    if let Some(gryt_core::mentions::Target::Channel { id, host }) =
                        gryt_core::mentions::target(url)
                    {
                        // Another server's channel would mean switching
                        // server too, which this port does not do from a
                        // link yet.
                        if host.is_none() {
                            let _ = actions.send(crate::debug::Request::Open(id));
                            window.refresh();
                        }
                        return;
                    }
                    cx.open_url(url);
                },
            ))
            .into_any_element()
    }
}

/// `FileCard.tsx`'s icon, by media type.
pub(crate) fn file_glyph(mime: &str) -> &'static str {
    if mime.starts_with("image/") {
        icons::IMAGE_FILL
    } else if mime.starts_with("audio/") {
        icons::FILE_AUDIO_FILL
    } else if mime.starts_with("video/") {
        icons::FILE_VIDEO_FILL
    } else if mime == "application/pdf" || mime.starts_with("text/") {
        icons::FILE_TEXT_FILL
    } else if ["zip", "tar", "rar", "gzip", "compress"]
        .iter()
        .any(|k| mime.contains(k))
    {
        icons::FILE_ZIP_FILL
    } else if ["javascript", "json", "xml", "html", "css", "typescript"]
        .iter()
        .any(|k| mime.contains(k))
    {
        icons::CODE_BOLD
    } else {
        icons::FILE_FILL
    }
}

/// `AttachmentGrid.tsx`: two or more pictures as 180px squares at a 4px gap,
/// each cropped to fill, with the last one saying how many more there are
/// past eight.
const SQUARE: f32 = 180.0;
const GRID_GAP: f32 = 4.0;
const SHOWN: usize = 8;

/// One tile of that grid: `--gryt-neutral-3` behind the picture, rounded to
/// `--gryt-radius-md`, the whole square clickable.
fn grid_tile(
    ix: usize,
    a: usize,
    file: &gryt_core::protocol::Attachment,
    more: usize,
    gallery: &[String],
    message: &str,
    view: &Shared,
    cx: &mut Context<Client>,
) -> AnyElement {
    let picture = view
        .file_url(&file.file_id, file.has_thumbnail)
        .and_then(|url| images::cache().get(&url));
    let (gallery, at) = gallery_at(gallery, &file.file_id);
    let cap = image_cap(view);
    let menu_file = file.file_id.clone();
    let menu_message = message.to_string();
    div()
        .id(("tile", (ix * 16 + a) as u64))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(SQUARE))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_3))
        .cursor_pointer()
        .child(crate::probe::probe(format!("thumb-fill:{}", file.file_id)))
        .children(picture.map(|image| {
            // `object-fit: cover` on a square.
            img(image).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element()
        }))
        .children((more > 0).then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x000000b8))
                .text_size(px(24.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(format!("+{more}"))
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.open_lightbox(gallery.clone(), at);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.open_menu(e.position, &menu_message, Some(menu_file.clone()));
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `.chat-file-card`: `10px 14px` on `--gryt-neutral-2` behind a
/// `--gryt-neutral-5` border at `--gryt-radius-md`, between 220 and 340 wide,
/// a 40px icon tile in `--gryt-accent-9` on `--gryt-neutral-4`, the name at
/// 14px medium over the size at 12px muted, and a 32px download square.
pub(crate) fn file_card(
    ix: usize,
    a: usize,
    file: &gryt_core::protocol::Attachment,
    view: &Shared,
    cx: &mut Context<Client>,
) -> AnyElement {
    let url = view.file_url(&file.file_id, false);
    let size = file.human_size();
    let mime = file.mime.clone().unwrap_or_default();
    div()
        .id(("file", (ix * 16 + a) as u64))
        .flex()
        .items_center()
        .gap_3()
        .px(px(14.0))
        .py(px(10.0))
        .min_w(px(220.0))
        .max_w(px(340.0))
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(40.0))
                .rounded(px(t::radius_md()))
                .bg(rgb(t::NEUTRAL_4))
                .child(icons::icon(file_glyph(&mime), 24.0, t::ACCENT_9)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child(file.name().to_string()),
                )
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(size),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded(px(t::radius_md()))
                .bg(rgb(t::NEUTRAL_4))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::ACCENT_4)))
                .child(icons::icon(icons::DOWNLOAD_SIMPLE_FILL, 14.0, t::NEUTRAL_11)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, _, cx| {
                if let Some(url) = &url {
                    crate::sealed_files::open_url(cx, url);
                }
            }),
        )
        .into_any_element()
}

/// `galleryOf`: what the lightbox pages through, pictures and videos.
pub fn message_gallery(files: &[gryt_core::protocol::Attachment], has_host: bool) -> Vec<String> {
    let ids: Vec<String> = files.iter().map(|f| f.file_id.clone()).collect();
    gryt_core::gallery::gallery_of(&ids, files, has_host).into_iter().map(|g| g.file_id).collect()
}

/// The gallery and where this file sits in it. A file the gallery left out, a
/// sealed one say, opens on its own.
pub fn gallery_at(gallery: &[String], file_id: &str) -> (Vec<String>, usize) {
    match gallery.iter().position(|g| g == file_id) {
        Some(at) => (gallery.to_vec(), at),
        None => (vec![file_id.to_string()], 0),
    }
}

/// A picture's cap either way: 480, or 620 from a 1500px window.
fn image_cap(view: &Shared) -> f32 {
    if view.window_width() >= 1500 { 620.0 } else { 480.0 }
}

/// `.chat-attachment-image-wrapper`: one picture, capped either way and
/// rounded to `--gryt-radius-md`.
fn single_image(
    ix: usize,
    file: &gryt_core::protocol::Attachment,
    gallery: &[String],
    message: &str,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let image = view
        .file_url(&file.file_id, file.has_thumbnail)
        .and_then(|url| images::cache().get(&url))?;
    let (gallery, at) = gallery_at(gallery, &file.file_id);
    let cap = image_cap(view);
    let menu_file = file.file_id.clone();
    let menu_message = message.to_string();
    Some(
        div()
            .id(("single", ix as u64))
            .relative()
            .cursor_pointer()
            .child(crate::probe::probe(format!("thumb:{}", file.file_id)))
            .child(match crate::skeletons::picture_size(file.width, file.height, cap) {
                Some((w, h)) => img(image).w(px(w)).h(px(h)).rounded(px(t::radius_md())),
                None => img(image).max_w(px(cap)).max_h(px(cap)).rounded(px(t::radius_md())),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.open_lightbox(gallery.clone(), at);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.open_menu(e.position, &menu_message, Some(menu_file.clone()));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

/// What a message's files look like: one picture on its own, two or more as
/// the grid, and anything that is not a picture as a card.
fn attachment_elements(
    ix: usize,
    m: &Message,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Vec<AnyElement> {
    // The right-click menu on a picture is about the message it is in.
    let message = m.message_id.as_str();
    let files = m.files();
    let mut out: Vec<AnyElement> = Vec::new();

    let waiting: Vec<_> = files.iter().filter(|f| f.processing).collect();
    for f in waiting {
        out.push(
            div()
                .px_2()
                .py_1()
                .rounded(px(t::radius_sm()))
                .bg(rgb(t::NEUTRAL_3))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(format!("{} is still being processed", f.name()))
                .into_any_element(),
        );
    }
    for f in files.iter().filter(|f| f.refused) {
        out.push(
            div()
                .px_2()
                .py_1()
                .rounded(px(t::radius_sm()))
                .bg(rgb(t::NEUTRAL_3))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::DANGER_11))
                .child(format!("{} could not be processed", f.name()))
                .into_any_element(),
        );
    }

    let pictures: Vec<_> = files
        .iter()
        .filter(|f| f.is_image() && !f.processing && !f.refused)
        .collect();
    let gallery = message_gallery(files, !view.host.is_empty());
    match pictures.len() {
        0 => {}
        1 => {
            if let Some(el) = single_image(ix, pictures[0], &gallery, message, view, cx) {
                out.push(el);
            } else {
                // Gryt keeps the box while the picture loads and when it never does.
                out.push(crate::skeletons::picture(pictures[0].width, pictures[0].height, image_cap(view)));
            }
        }
        _ => {
            let shown = pictures.len().min(SHOWN);
            let hidden = pictures.len() - shown;
            out.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(GRID_GAP))
                    .max_w(px(shown as f32 * SQUARE + (shown as f32 - 1.0) * GRID_GAP))
                    .children(pictures.iter().take(shown).enumerate().map(|(a, f)| {
                        let more = if a + 1 == shown { hidden } else { 0 };
                        grid_tile(ix, a, f, more, &gallery, message, view, cx)
                    }))
                    .into_any_element(),
            );
        }
    }

    for (a, f) in files
        .iter()
        .filter(|f| !f.is_image() && !f.processing && !f.refused)
        .enumerate()
    {
        out.push(media(f, view, cx).unwrap_or_else(|| file_card(ix, a + 8, f, view, cx)));
    }
    out
}

/// `MessageAttachment`'s players, where there's one: a server's video or audio, on macOS.
fn media(f: &gryt_core::protocol::Attachment, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    #[cfg(target_os = "macos")]
    {
        let mime = f.mime.as_deref().unwrap_or("");
        let url = view.file_url(&f.file_id, false)?;
        if mime.starts_with("video/") {
            let poster = f.has_thumbnail.then(|| view.file_url(&f.file_id, true)).flatten();
            return Some(crate::media_player::video(f, url, poster, cx));
        }
        if mime.starts_with("audio/") {
            return Some(crate::media_player::audio(f, url, cx));
        }
    }
    let _ = (f, view, cx);
    None
}

/// The line above a reply, naming who is being answered and quoting the start
/// of it. Nothing when the quoted message is not in the page on screen, which
/// is honest: making one up would be worse.
/// `getReplyPreview`: the quoted message's own words, cut to 100 characters
/// with an ellipsis. No sender name — the real one shows the text alone — and
/// mentions read as `@name` rather than as a link, which is what
/// `toPlainNotificationText` does to them.
fn reply_preview(
    quoted: Option<&Message>,
    channels: &[(String, String)],
    max: usize,
) -> String {
    let Some(q) = quoted else {
        return "Original message".to_string();
    };
    let name = |id: &str, host: Option<&str>| {
        host.is_none()
            .then(|| channels.iter().find(|(c, _)| c == id))
            .flatten()
            .map(|(_, n)| n.clone())
    };
    let text = gryt_core::mentions::plain_text(q.body(), &name);
    if !text.is_empty() {
        // Counted in characters, which is what `String.prototype.slice` does
        // to a string of BMP text and what a cut has to respect here anyway.
        let mut cut: String = text.chars().take(max).collect();
        if cut.chars().count() < text.chars().count() {
            cut.push_str("...");
        }
        // `ReplyPreviewText`: smileys drawn the way the message draws them.
        return crate::emoji::shortcodes(&crate::smiley_prefs::convert(&cut)).into_owned();
    }
    // `getAttachmentPreview`: the file names, else the word.
    let names: Vec<String> = q
        .files()
        .iter()
        .filter_map(|f| f.original_name.clone())
        .collect();
    if names.is_empty() {
        "Attachment".to_string()
    } else {
        names.join(", ")
    }
}

/// `MessageRow.tsx`'s reply line: a 2px `--gryt-accent-8` rule, 8px of
/// indent, 2px under it, 12px italic at 0.6 opacity on one line.
fn reply_quote(m: &Message, page: &[Message], channels: &[(String, String)]) -> Option<AnyElement> {
    let id = m.reply_to.as_deref()?;
    let quoted = page.iter().find(|q| q.message_id == id);
    Some(
        div()
            .border_l_2()
            .border_color(rgb(t::ACCENT_8))
            .pl_2()
            .mb(px(2.0))
            .max_w_full()
            .overflow_hidden()
            .text_size(px(12.0))
            .line_height(px(12.0 * 1.4))
            .italic()
            .font_family(t::font_body_italic())
            .opacity(0.6)
            .text_color(rgb(t::NEUTRAL_12))
            .text_ellipsis()
            .whitespace_nowrap()
            .cursor_pointer()
            .child(reply_preview(quoted, channels, 100))
            .into_any_element(),
    )
}

/// One small square button in the action row.
/// `ChatView`'s header buttons and `MessageHoverToolbar`'s are the same shape:
/// a Phosphor icon in a `p-1` hit area, muted until hovered.
fn action(
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    glyph: &'static str,
    colour: u32,
    on_click: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex()
        .items_center()
        .justify_center()
        .p_1()
        .rounded(px(t::radius_sm()))
        .cursor_pointer()
        .text_color(rgb(colour))
        .hover(|d| d.bg(rgba(0xffffff14)).text_color(rgb(t::NEUTRAL_12)))
        .child(icons::icon(glyph, 16.0, colour))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                on_click(this, window, cx);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// The chips under a message, from `MessageRow.tsx`: `3px 8px` at a 28px
/// minimum, 14px text, `--gryt-radius-md`, and a different fill and border
/// when the reaction is yours. The row sits at gap 4.
///
/// The real client hangs these off the row's bottom edge with `translateY`
/// and gives the row `marginBottom: 30` to make room. Here they are in the
/// flow, because `gpui::list` measures a row's real height and a chip hanging
/// outside it would overlap the next one.
/// `MessageRow`'s thread line: nothing until somebody replies, then "N replies".
/// Gryt tints it with the accent when the thread has news; the port has no
/// per-thread unread count yet, so it's always `--gryt-neutral-11`.
fn thread_button(m: &Message, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let count = view.thread_summaries.reply_count(&m.message_id).filter(|&n| n > 0)?;
    let id = m.message_id.clone();
    Some(
        div()
            .id(gpui::SharedString::from(format!("thread-{}", m.message_id)))
            .flex()
            .items_center()
            .gap(px(6.0))
            .mt(px(4.0))
            .px(px(7.0))
            .py(px(3.0))
            .rounded(px(t::radius_sm()))
            .cursor_pointer()
            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
            .text_size(px(12.5))
            .line_height(gpui::relative(1.5))
            .self_start()
            .font_family(t::font_body_bold())
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(t::NEUTRAL_11))
            .child(icons::icon(icons::CHATS_TEARDROP_FILL, 14.0, t::NEUTRAL_11))
            .child(gryt_core::thread_summaries::replies_label(count))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.open_thread(&id, None);
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

/// `ReactionBar`: a chip pops in from 0.6 and out again on `BOUNCY`, drawn smaller round its
/// middle, and the row makes room for them on its own spring. `None` once nothing is left to draw.
fn reaction_pills(m: &Message, me: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = m.message_id.clone();
    let chips = crate::chat_motion::chips(&id, m.reactions());
    let room = crate::chat_motion::follow(&format!("room:{id}"), !m.reactions().is_empty(), crate::chat_motion::ROOM);
    if chips.is_empty() && room <= 0.0 {
        return None;
    }
    let probe = format!("reactions:{id}");
    let row = div()
        .relative()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(crate::probe::probe(probe.clone()))
        // Under a tenth it's gone to the eye, and a text size near 0 lays out as the default.
        .children(chips.into_iter().filter(|(_, a, live)| *live || *a > 0.1).enumerate().map(|(i, (r, a, live))| {
            // One going shrinks all the way, so its neighbours close the gap as it goes.
            let k = if live { 0.6 + 0.4 * a } else { a };
            let mine = r.users.iter().any(|u| u == me);
            let src = r.src.clone();
            let on = id.clone();
            let chip = div()
                .id(("react", (i + 1) as u64))
                .flex()
                .items_center()
                .gap(px(5.0 * k))
                .px(px(8.0 * k))
                .py(px(3.0 * k))
                .min_h(px(28.0 * k))
                .rounded(px(t::radius_md() * k))
                .bg(rgb(if mine { t::ACCENT_3 } else { t::NEUTRAL_3 }))
                .border_1()
                .border_color(rgb(if mine { t::ACCENT_7 } else { t::NEUTRAL_5 }))
                .text_size(px(14.0 * k))
                .text_color(rgb(if mine { t::ACCENT_11 } else { t::NEUTRAL_12 }))
                .cursor_pointer()
                .hover(move |d| {
                    d.bg(rgb(if mine { t::ACCENT_4 } else { t::NEUTRAL_4 }))
                        .border_color(rgb(if mine { t::ACCENT_8 } else { t::NEUTRAL_6 }))
                })
                .child(div().child(src.clone()))
                .child(div().child(r.amount.to_string()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.react(&on, &src);
                        cx.notify();
                    }),
                );
            div().h(px(28.0)).flex().items_center().opacity(a.clamp(0.0, 1.0)).child(chip)
        }));
    let full = crate::probe::bounds(&probe).map_or(32.0, |b| f32::from(b.size.height));
    Some(if room != 1.0 { div().h(px(full * room.max(0.0))).overflow_hidden().child(row).into_any_element() } else { row.into_any_element() })
}

/// `EmojiPicker` in `@gryt/ui`, at its own numbers: a 440x520 popup surface,
/// a 34px category rail down the left, eight 44px cells to a row, 28px
/// glyphs, and a 56px footer that names whatever you point at.
///
/// The catalogue is `emoji.rs`, generated from the same `gemoji` dataset the
/// TypeScript imports, so this offers the same 1870 in the same nine groups
/// rather than a hand-picked few.
/// A cell in the picker's grid: a glyph from the catalogue, or one of this
/// server's own, which is a picture rather than a character.
#[derive(Clone)]
enum Cell {
    Glyph(&'static crate::emoji::Emoji),
    Custom(crate::custom_emoji::Custom),
}

impl Cell {
    /// `pickedText`: `:name:` for this server's own, the character otherwise.
    fn src(&self) -> String {
        match self {
            Cell::Glyph(e) => e.emoji.to_string(),
            Cell::Custom(c) => format!(":{}:", c.name),
        }
    }
}

/// One cell in the picker's grid: 44px square at the pill radius, a 28px
/// glyph, and the reaction it sends. A custom one is a 28px picture in the
/// same box, `h-7 w-7 object-contain` there.
fn emoji_cell(
    n: usize,
    item: &Cell,
    message: &str,
    cx: &mut Context<Client>,
) -> gpui::Stateful<gpui::Div> {
    let src = item.src();
    let on = message.to_string();
    let picture = match item {
        Cell::Custom(c) => images::cache().get(&c.url),
        Cell::Glyph(_) => None,
    };
    let glyph = match item {
        Cell::Glyph(e) => Some(e.emoji),
        Cell::Custom(_) => None,
    };
    div()
        .id(("emoji", n as u64))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.0))
        .rounded(px(t::radius_control()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        // `leading-none`: the 28px glyph in a 28px line, centred in the cell.
        .children(glyph.map(|g| div().text_size(px(28.0)).line_height(px(28.0)).relative().top(px(-(28.0 * t::EMOJI_LIFT_EM).round())).child(g)))
        .children(picture.map(|image| {
            gpui::img(image)
                .size(px(28.0))
                .object_fit(gpui::ObjectFit::Contain)
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                if on == CARD_EMOJI {
                    this.card_edit.draft = crate::card_page::draft_now(this, cx);
                    let id = match src.strip_prefix(':').and_then(|s| s.strip_suffix(':')) {
                        Some(name) => format!("server:{name}"),
                        None => format!("unicode:{src}"),
                    };
                    this.card_edit.draft.card_style.p_emoji = Some(id);
                } else if on == COMPOSER_EMOJI {
                    // `handlePickerEmojiSelect`: the emoji and a space at the caret.
                    let text = format!("{src} ");
                    this.composer.update(cx, |c, cx| c.insert_at_caret(&text, window, cx));
                } else {
                    this.react(&on, &src);
                }
                this.toggle_picker("", window, cx);
                cx.notify();
            }),
        )
}

/// `EmojiPicker` in "above" mode: right-aligned to the message box, 6px above it when
/// there's room or more room than below, else 6px under it, and kept 8px inside the window.
/// `picking_for` while the picker chooses the card's pattern emoji rather than a reaction.
pub const CARD_EMOJI: &str = "card-emoji";
/// `picking_for` while the picker inserts into the channel's composer; also the emoji button's probe.
pub const COMPOSER_EMOJI: &str = "composer-emoji";

pub fn picker_overlay(view: &Shared, search: &gpui::Entity<crate::composer::Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.picking_for.clone()?;
    if id == CARD_EMOJI {
        let anchor = crate::probe::bounds(CARD_EMOJI)?;
        return Some(
            gpui::deferred(
                gpui::anchored()
                    .position(gpui::point(anchor.left(), anchor.bottom() + px(4.0)))
                    .anchor(gpui::Anchor::TopLeft)
                    .snap_to_window_with_margin(px(8.0))
                    .child(picker(&id, view, search, scroll, cx)),
            )
            .with_priority(2)
            .into_any_element(),
        );
    }
    let anchor = if id == COMPOSER_EMOJI {
        crate::probe::bounds(COMPOSER_EMOJI)?
    } else {
        crate::probe::bounds(&format!("msg-box:{id}"))?
    };
    let (top, bottom) = (f32::from(anchor.top()), f32::from(anchor.bottom()));
    let above = top >= 520.0 || top >= view.real_height - bottom;
    let at = if above { gpui::point(anchor.right(), anchor.top() - px(6.0)) } else { gpui::point(anchor.right(), anchor.bottom() + px(6.0)) };
    Some(
        gpui::anchored()
            .position(at)
            .anchor(if above { gpui::Anchor::BottomRight } else { gpui::Anchor::TopRight })
            .snap_to_window_with_margin(px(8.0))
            .child(picker(&id, view, search, scroll, cx))
            .into_any_element(),
    )
}


fn picker(
    message_id: &str,
    view: &Shared,
    search: &gpui::Entity<crate::composer::Composer>,
    scroll: &gpui::ScrollHandle,
    cx: &mut Context<Client>,
) -> AnyElement {
    let id = message_id.to_string();
    let card = message_id == CARD_EMOJI;
    let customs = crate::custom_emoji::cache().get(&view.http_base());
    // `filterEmojiItems`: with a query the grid is the hits under one heading.
    let query = search.read(cx).text().trim().to_string();
    let searching = !query.is_empty();
    let sections: Vec<(&str, &str, Vec<Cell>)> = if searching {
        // This server's hits come first, because its group is the first one searched.
        let hits = crate::custom_emoji::filter(&customs, &query)
            .into_iter()
            .cloned()
            .map(Cell::Custom)
            .chain(crate::emoji::search(&query, 0).into_iter().map(Cell::Glyph))
            .collect();
        vec![("Search results", icons::SPARKLE_BOLD, hits)]
    } else {
        // `availableGroups` drops an empty group, which keeps "This server" out until it has emoji.
        let mut all = Vec::new();
        if !customs.is_empty() {
            all.push(("This server", icons::SPARKLE_BOLD, customs.iter().cloned().map(Cell::Custom).collect()));
        }
        // `getRecentReactions(16)`, keeping what this server or the emoji set still has.
        let recent = crate::reactions::recent(&view.host, 16)
            .iter()
            .filter_map(|src| match customs.iter().find(|c| format!(":{}:", c.name) == *src) {
                Some(c) => Some(Cell::Custom(c.clone())),
                None => crate::emoji::GROUPS.iter().flat_map(|grp| grp.items.iter()).find(|e| e.emoji == *src).map(Cell::Glyph),
            })
            .collect();
        if !card {
            all.push(("Recently used", icons::CLOCK_BOLD, recent));
        }
        all.extend(crate::emoji::GROUPS.iter().map(|g| (g.label, g.icon, g.items.iter().map(Cell::Glyph).collect())));
        all
    };
    let count: usize = sections.iter().map(|s| s.2.len()).sum();
    // Each section is a heading then its rows, so this is where each heading sits among the grid's children.
    let mut starts = Vec::with_capacity(sections.len());
    let mut at = 0;
    for s in &sections {
        starts.push(at);
        at += 1 + s.2.len().div_ceil(8);
    }
    // The rail follows the scroll: the last section whose heading has reached the top.
    let grid_top = scroll.bounds().top();
    let active = starts
        .iter()
        .rposition(|&ix| scroll.bounds_for_item(ix).is_some_and(|b| b.top() <= grid_top + px(1.0)))
        .unwrap_or(0);
    let rail: Vec<(&'static str, usize)> = sections.iter().zip(&starts).map(|(s, &ix)| (s.1, ix)).collect();

    div()
        .flex()
        .flex_col()
        .w(px(440.0))
        .h(px(520.0))
        .overflow_hidden()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        // The search field: `p-3` around a `h-10 pl-9 pr-3 text-[15px]`
        // control on `--gryt-surface-raised` at `--gryt-radius-field`. The
        // field is the composer's own text handling in `Role::Field`.
        .child(
            div()
                .flex_none()
                .p_3()
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(search.clone()),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                // The category rail.
                .child(
                    div()
                        .id("emoji-rail")
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(px(2.0))
                        .px(px(6.0))
                        .py_2()
                        .border_r_1()
                        .border_color(rgb(t::BORDER))
                        .overflow_y_scroll()
                        .children(rail.iter().enumerate().map(|(i, &(glyph, start))| {
                            let on = i == active;
                            let jump = scroll.clone();
                            div()
                                .id(("emoji-cat", i as u64))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(34.0))
                                .rounded(px(t::radius_control()))
                                .when(on, |d| d.bg(rgb(t::ACCENT_3)))
                                .cursor_pointer()
                                .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                                .child(icons::icon(
                                    glyph,
                                    20.0,
                                    if on { t::ACCENT_11 } else { t::MUTED },
                                ))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    // Scrolls that section's heading to the top, as `scrollToGroup` does.
                                    cx.listener(move |_, _, _, cx| {
                                        if let Some(b) = jump.bounds_for_item(start) {
                                            let content_top = jump.bounds().top() + jump.offset().y;
                                            jump.set_offset(gpui::point(px(0.0), content_top - b.top()));
                                        }
                                        cx.notify();
                                    }),
                                )
                        })),
                )
                // The grid, eight to a row.
                .child(div().relative().flex().flex_1().min_w(px(0.0)).child(
                    div()
                        .id("emoji-grid")
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .px_2()
                        .overflow_y_scroll()
                        .track_scroll(scroll)
                        .children({
                            let mut children: Vec<AnyElement> = Vec::new();
                            let mut cell = 0;
                            for (label, _, items) in &sections {
                                children.push(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_end()
                                        .h_8()
                                        .px_1()
                                        .pb(px(6.0))
                                        .text_size(px(t::TEXT_XS))
                                        .line_height(px(16.0))
                                        .font_family(t::font_body_bold())
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(rgb(t::MUTED))
                                        .child(crate::ui::lift(label.to_uppercase()))
                                        .into_any_element(),
                                );
                                for chunk in items.chunks(8) {
                                    let row = div().flex().flex_none().h(px(44.0)).children(chunk.iter().map(|item| {
                                        cell += 1;
                                        emoji_cell(cell, item, &id, cx)
                                    }));
                                    children.push(row.into_any_element());
                                }
                            }
                            if searching && count == 0 {
                                // `emptyMessage`, in the same words.
                                children.push(
                                    div()
                                        .flex()
                                        .h_full()
                                        .items_center()
                                        .justify_center()
                                        .p_6()
                                        .text_size(px(t::TEXT_SM))
                                        .text_color(rgb(t::MUTED))
                                        .child("No emoji found")
                                        .into_any_element(),
                                );
                            }
                            children
                        }),
                    ).children(crate::ui::scrollbar(scroll)),
                ),
        )
        // "Names whatever you point at, or counts what is there."
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .h(px(56.0))
                .px(px(14.0))
                .border_t_1()
                .border_color(rgb(t::BORDER))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(if searching {
                            let n = count;
                            format!("{n} result{}", if n == 1 { "" } else { "s" })
                        } else {
                            format!("{count} emoji")
                        }),
                ),
        )
        .into_any_element()
}

/// `BAR_BUTTON`: 36px square at radius 8, no fill until hovered, when it takes
/// `--gryt-neutral-5`.
fn bar_button(
    id: impl Into<gpui::ElementId>,
    cx: &mut Context<Client>,
) -> gpui::Stateful<gpui::Div> {
    let _ = cx;
    div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_color(rgb(t::NEUTRAL_11))
        .hover(|d| d.bg(rgb(t::NEUTRAL_5)))
}

/// A joined or left row, from `MessageRow.tsx`'s system branch: `flex gap-3
/// items-baseline`, `3px 6px` with 4 above, a 13px glyph centred in a 51px
/// column so it lines up with where an avatar would be, and the text at 14px
/// in `--gryt-neutral-11` with the time beside it at 0.75 opacity.
/// `COMPACT_TIME_WIDTH`: 8.5ch of Atkinson Hyperlegible Next at 11px,
/// measured on app.gryt.chat in en-US.
const COMPACT_TIME_W: f32 = 60.578125;

/// The compact row's time: `toLocaleTimeString` with a two-digit hour and minute, in the user's
/// language on macOS and en-US elsewhere, like the rest of this port's times.
fn compact_time(m: &Message, align_right: bool) -> AnyElement {
    let text = m.created_at_ms().map(crate::compact_clock).unwrap_or_default();
    div()
        .flex_none()
        .w(px(COMPACT_TIME_W))
        .when(!align_right, |d| d.text_right())
        .text_size(px(11.0))
        .text_color(rgb(t::NEUTRAL_9))
        .child(text)
        .into_any_element()
}

fn system_row(ix: usize, m: &Message, text: Vec<AnyElement>) -> AnyElement {
    // The server writes "X joined" and "X left"; the glyph follows the verb.
    let left = m.body().contains(" left");
    let glyph = if left { icons::DOOR_OPEN_BOLD } else { icons::SIGN_IN_BOLD };
    // Compact: the time in the messages' column and the icon where their
    // names start, so the line sits on the same grid.
    if crate::message_style::style() == gryt_core::message_style::Style::Compact {
        return div()
            .id(ix)
            .role(gpui::Role::ListItem)
            .flex()
            .items_baseline()
            .gap(px(8.0))
            .w_full()
            .py(px(4.0))
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::NEUTRAL_11))
            .child(compact_time(m, false))
            .child(div().flex_none().relative().top(px(2.0)).child(icons::icon(glyph, 13.0, t::NEUTRAL_9)))
            .child(div().flex().flex_col().min_w(px(0.0)).children(text))
            .into_any_element();
    }
    // `mt-1` as padding: a list item's root margin is lost to the next row.
    let probe_id = m.message_id.clone();
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .relative()
        .child(crate::probe::probe(format!("sys-row:{probe_id}")))
        .flex()
        .items_baseline()
        .gap_3()
        .w_full()
        .px(px(6.0))
        .pt(px(3.0 + 4.0))
        .pb(px(3.0))
        .child(
            div()
                .flex()
                .flex_none()
                .justify_center()
                .w(px(51.0))
                .child(icons::icon(
                    if left {
                        icons::DOOR_OPEN_BOLD
                    } else {
                        icons::SIGN_IN_BOLD
                    },
                    13.0,
                    t::NEUTRAL_9,
                )),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap_2()
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_11))
                .child(div().flex().flex_col().min_w(px(0.0)).children(text))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .opacity(0.75)
                        .child(clock(m)),
                ),
        )
        .into_any_element()
}

/// `PollCard.tsx` and `.poll-*` in `style.css`: options to pick before you
/// vote, bars after (GRYT-1732).
///
/// 460px wide on `--gryt-neutral-3` behind a `--gryt-neutral-6` border at 16,
/// 14px of padding, gap 10. An option is 44px tall at radius 12 on
/// `--gryt-neutral-2`, its border `--gryt-accent-9` when you picked it. The
/// bar behind the text is `--gryt-neutral-5`, or `--gryt-accent-5` for a pick
/// and for a winner.
///
/// Three gaps. Who picked an option is a tooltip there and this client has
/// none, so a named poll's voters are not shown. The "ends in" line is
/// computed per frame rather than on a thirty-second timer, which comes to
/// the same thing while the window is drawing. And a poll this reader may not
/// answer is decided by `add_reactions` and the role list: the role check is
/// here, the per-channel permission is not, because nothing in this client
/// reads channel overrides yet.
fn poll_card(
    ix: usize,
    m: &Message,
    first: bool,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::polls;
    let poll = m.poll.as_ref()?;
    let now = crate::now_ms();
    let mine: Vec<usize> = poll.mine.clone().unwrap_or_default();
    let ended = polls::ended(poll, now);
    // `allowed_roles` against this reader's roles. One role per member here,
    // by name, which is what the member list carries.
    let role_ok = match poll.allowed_roles.as_deref() {
        None => true,
        Some(roles) => roles.iter().any(|r| *r == view.role),
    };
    let may_vote = !ended && role_ok && !view.me.is_empty();
    let show_results = ended || !mine.is_empty() || !may_vote;
    let top = poll.options.iter().map(|o| o.count).max().unwrap_or(0);

    let conversation = m.conversation_id.clone();
    let message = m.message_id.clone();

    let mut card = div()
        .flex()
        .flex_col()
        .w(px(460.0))
        .max_w_full()
        .gap(px(10.0))
        .mt(px(if first { 0.0 } else { 4.0 }))
        .p(px(14.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .bg(rgb(t::NEUTRAL_3))
        .child(
            div()
                .text_size(px(16.0))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(poll.question.clone()),
        );

    if !show_results {
        card = card.child(
            div()
                .mt(px(-6.0))
                .text_size(px(13.0))
                .text_color(rgb(t::NEUTRAL_11))
                .child(if poll.multi { "Pick one or more" } else { "Pick one" }),
        );
    }

    card = card.child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(poll.options.iter().enumerate().map(|(i, o)| {
                let picked = mine.contains(&i);
                let pct = polls::poll_percent(o.count, poll.voter_count);
                let winner = ended && o.count > 0 && o.count == top;
                let next = polls::next_picks(poll.multi, &mine, i);
                let (conversation, message) = (conversation.clone(), message.clone());

                let voters = polls::voter_line(o.voters.as_deref(), &view.me, |id| view.members.iter().find(|r| r.id == id).map(|r| r.name.clone()));
                let mut row = div()
                    .id(("poll", (ix * 16 + i) as u64))
                    .when(!voters.is_empty(), |d| d.tooltip(crate::ui::tip(voters.clone())))
                    .relative()
                    .w_full()
                    .min_h(px(44.0))
                    // `.poll-option` sets it, so a right-aligned message doesn't move the options.
                    .text_left()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(rgb(if picked { t::ACCENT_9 } else { t::NEUTRAL_6 }))
                    .bg(rgb(t::NEUTRAL_2))
                    .text_color(rgb(t::NEUTRAL_12))
                    .overflow_hidden();
                if may_vote {
                    row = row
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(t::NEUTRAL_8)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.vote(&conversation, &message, next.clone());
                                cx.notify();
                            }),
                        );
                }
                if show_results {
                    row = row.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(gpui::relative(pct as f32 / 100.0))
                            .bg(rgb(if picked || winner { t::ACCENT_5 } else { t::NEUTRAL_5 })),
                    );
                }

                let mut inner = div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .min_h(px(42.0))
                    .px(px(14.0))
                    .text_size(px(15.0));
                if show_results {
                    if picked {
                        inner = inner.child(
                            div()
                                .flex()
                                .flex_none()
                                .child(icons::icon(icons::CHECK_CIRCLE_FILL, 18.0, t::ACCENT_11)),
                        );
                    }
                } else {
                    // The unfilled control: a circle for one answer, a rounded
                    // square for many.
                    inner = inner.child(
                        div()
                            .flex_none()
                            .size(px(18.0))
                            .rounded(px(if poll.multi { 5.0 } else { 9.0 }))
                            .border_2()
                            .border_color(rgb(t::NEUTRAL_8)),
                    );
                }
                let mut text = div().flex_1().min_w(px(0.0)).py_2().child(o.text.clone());
                if winner {
                    text = text
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD);
                }
                inner = inner.child(text);
                if show_results {
                    inner = inner
                        .child(
                            div()
                                .font_family(t::font_body_bold())
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(format!("{pct}%")),
                        )
                        .child(
                            div()
                                .w(px(60.0))
                                .text_right()
                                .text_size(px(13.0))
                                .text_color(rgb(t::NEUTRAL_11))
                                .child(format!(
                                    "{} vote{}",
                                    o.count,
                                    if o.count == 1 { "" } else { "s" }
                                )),
                        );
                }
                row.child(inner)
            })),
    );

    let votes = format!(
        "{} vote{}",
        poll.voter_count,
        if poll.voter_count == 1 { "" } else { "s" }
    );
    let mut line = if ended {
        format!("Final results \u{b7} {votes}")
    } else {
        match polls::ends_in_text(poll.ends_at.as_deref(), now) {
            Some(ends) => format!("{votes} \u{b7} {ends}"),
            None => votes,
        }
    };
    if poll.anonymous {
        line.push_str(" \u{b7} anonymous");
    }

    let mut foot = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .text_size(px(13.0))
        .text_color(rgb(t::NEUTRAL_11))
        .child(line);

    if !ended && !mine.is_empty() && may_vote {
        let (conversation, message) = (conversation.clone(), message.clone());
        foot = foot.child(div().child("\u{b7}")).child(
            div()
                .id(("poll-undo", ix as u64))
                .text_color(rgb(t::ACCENT_11))
                .cursor_pointer()
                .hover(|d| d.underline())
                .child("Take back vote")
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.vote(&conversation, &message, Vec::new());
                        cx.notify();
                    }),
                ),
        );
    }

    card = card.child(div().flex().flex_col().children([foot.into_any_element()]).children(
        poll.allowed_roles
            .as_deref()
            .filter(|r| !r.is_empty())
            .map(|roles| {
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(t::NEUTRAL_11))
                    .child(format!("Only {} can answer", polls::list_of(roles)))
            }),
    ));

    Some(card.into_any_element())
}

/// `@gryt/ui`'s `WebhookCard`, drawn by `MessageCards`: what a webhook posted.
///
/// The app background inside a hairline box, so the row's hover stops at the
/// border. `--gryt-radius-sm`, `px-3 py-2.5`, gap 2, 512px wide at most. The
/// payload colour is one 8px dot beside the author or the title and never
/// behind text, which is the whole point of the shape. Fields sit on
/// `--gryt-surface-raised` at `px-2 py-1 text-xs`, a non-inline one taking a
/// row of its own. The big picture is 1.91:1 and 288px tall at most.
///
/// One gap. `url` makes the whole card a link there; here the title is the
/// click target, because a card-wide handler would eat the clicks on the
/// author link and the picture.
fn webhook_cards(
    ix: usize,
    m: &Message,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let cards = m.cards.as_ref()?;
    if cards.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .mt(px(4.0))
            // A width of its own: a card-only message has no text to size it.
            .w(px(512.0))
            .max_w_full()
            .children(
                cards
                    .iter()
                    .enumerate()
                    .map(|(n, card)| webhook_card(ix, n, card, &m.message_id, actions, view, cx)),
            )
            .into_any_element(),
    )
}

/// `#rrggbb` and nothing else, which is what `HEX_COLOR` allows.
fn card_colour(colour: Option<&str>) -> Option<u32> {
    let hex = colour?.strip_prefix('#')?;
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

/// `openableUrl`: only http(s) becomes a link.
fn openable(url: Option<&str>) -> Option<String> {
    let url = url?.trim();
    (url.starts_with("http://") || url.starts_with("https://"))
        .then(|| url.to_string())
}

/// The 8px dot that carries the payload colour, which is the only place it
/// goes.
fn card_dot(colour: u32) -> AnyElement {
    div()
        .flex_none()
        .size(px(8.0))
        .rounded(px(4.0))
        .bg(rgb(colour))
        .into_any_element()
}

fn webhook_card(
    ix: usize,
    n: usize,
    card: &gryt_core::protocol::WebhookCard,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    view: &Shared,
    cx: &mut Context<Client>,
) -> AnyElement {
    let colour = card_colour(card.color.as_deref()).unwrap_or(t::BORDER);
    let card_url = card.title.as_ref().and_then(|_| openable(card.url.as_deref()));
    let thumbnail = card
        .thumbnail_file_id
        .as_deref()
        .and_then(|id| view.file_url(id, false))
        .and_then(|url| images::cache().get(&url));
    let picture = card
        .image_file_id
        .as_deref()
        .and_then(|id| view.file_url(id, false))
        .and_then(|url| images::cache().get(&url));

    let mut head = div().flex().min_w(px(0.0)).gap_3();
    if let Some(thumb) = thumbnail {
        head = head.child(
            div()
                .flex_none()
                .size(px(40.0))
                .rounded(px(t::radius_sm()))
                .overflow_hidden()
                .child(gpui::img(thumb).size_full().object_fit(gpui::ObjectFit::Cover)),
        );
    }
    let mut lines = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .justify_center()
        .gap(px(2.0));
    if let Some(author) = &card.author {
        lines = lines.child(
            div()
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .child(card_dot(colour))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(author.name.clone()),
                ),
        );
    }
    if let Some(title) = card.title.clone() {
        let open = card_url.clone();
        lines = lines.child(
            div()
                .id(("card-title", (ix * 8 + n) as u64))
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(if card_url.is_some() { t::ACCENT_11 } else { t::TEXT }))
                .when(card_url.is_some(), |d| d.cursor_pointer())
                .children(card.author.is_none().then(|| card_dot(colour)))
                .child(div().min_w(px(0.0)).child(title))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, _, cx| {
                        if let Some(url) = &open {
                            cx.open_url(url);
                        }
                    }),
                ),
        );
    }

    let mut body = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(512.0))
        .min_w(px(0.0))
        .gap_2()
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::BG))
        .px_3()
        .py(px(10.0))
        .text_color(rgb(t::TEXT));

    if card.author.is_some() || card.title.is_some() || card.thumbnail_file_id.is_some() {
        body = body.child(head.child(lines));
    }

    if let Some(description) = card.description.clone() {
        body = body.child(
            div()
                .min_w(px(0.0))
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .children(
                    markdown::parse_with(&description, &markdown::Ctx { server_base: &view.http_base(), ..Default::default() })
                        .iter()
                        .enumerate()
                        .map(|(b, blk)| block(ix * 64 + n * 8, b, blk, message, t::NEUTRAL_12, actions, cx))
                        .collect::<Vec<_>>(),
                ),
        );
    }

    if let Some(fields) = card.fields.as_ref().filter(|f| !f.is_empty()) {
        body = body.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.0))
                .children(fields.iter().map(|field| {
                    div()
                        .flex()
                        .min_w(px(0.0))
                        .max_w_full()
                        .items_baseline()
                        .gap(px(6.0))
                        .rounded(px(t::radius_sm()))
                        .bg(rgb(t::SURFACE_RAISED))
                        .px_2()
                        .py_1()
                        .text_size(px(t::TEXT_XS))
                        .when(!field.inline, |d| d.w_full())
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(t::MUTED))
                                .child(field.name.clone()),
                        )
                        .child(
                            div()
                                .min_w(px(0.0))
                                .text_color(rgb(t::TEXT))
                                .child(field.value.clone()),
                        )
                })),
        );
    }

    if let Some(picture) = picture {
        body = body.child(
            div()
                .w_full()
                .max_h(px(288.0))
                .overflow_hidden()
                .rounded(px(t::radius_sm()))
                .child(gpui::img(picture).w_full()),
        );
    }

    let time = card.timestamp.as_deref().and_then(card_time);
    if card.footer.is_some() || time.is_some() {
        let text = match (card.footer.as_ref().map(|f| f.text.clone()), time) {
            (Some(text), Some(time)) => format!("{text} \u{b7} {time}"),
            (Some(text), None) => text,
            (None, Some(time)) => time,
            (None, None) => String::new(),
        };
        body = body.child(
            div()
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(
                    div()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(text),
                ),
        );
    }

    body.into_any_element()
}

/// `defaultTimestamp`: a medium date and a short time, or nothing when the
/// string does not parse.
fn card_time(iso: &str) -> Option<String> {
    let ms = gryt_core::protocol::iso_to_ms(iso)?;
    Some(crate::clock_at(ms))
}

/// `LinkPreviewCard.tsx` and `.link-embed-card` in `style.css`: a link drawn
/// as a card, in the shape the page gave us rather than one fixed template.
///
/// `--gryt-neutral-2` behind a `--gryt-neutral-5` border at
/// `--gryt-radius-md`, capped at 420px wide, with a 4px accent rule down the
/// left in the site's own brand colour. The body is `10px 14px` at gap 4;
/// a thumbnail is 80px square with `10px 14px 10px 0` of margin; a large
/// image goes under both, 200px tall at most on `--gryt-neutral-3`.
///
/// The site's logo is SVG path data in `@gryt/core`'s `logos.ts`, which this
/// port has not vendored, so the line above the title is the brand colour and
/// the name rather than the mark.
/// `renderEmbed` with `AskFirst` around it: what one URL under a message
/// draws, and whether the reader is asked first.
///
/// A link is the preview card, a picture is the picture, and the eight iframe
/// players are a frame that opens the page. Video and audio files fall through to
/// the preview card — see `embeds.rs`.
fn embed(
    ix: usize,
    n: usize,
    url: &str,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::embeds::{asks_first, embed_type, Embed};

    if view.dismissed_embeds.contains(url) {
        return None;
    }
    let kind = embed_type(url);
    // `URL.host` keeps the port, and the dev servers are told apart by it.
    let here = view.host.to_lowercase();
    let provider = asks_first(kind, url, &here);
    if kind != Embed::Image {
        let player = matches!(kind, Embed::YouTube | Embed::Vimeo | Embed::Twitch | Embed::SoundCloud | Embed::Spotify | Embed::TikTok | Embed::Instagram | Embed::X);
        return match provider {
            Some(provider) if player => Some(crate::embeds::player(n, url, &provider, view, cx)),
            _ => link_card(ix, n, url, view, cx),
        };
    }
    if let Some(provider) = provider {
        if !crate::embeds::asked(view, url, &provider) {
            return Some(crate::embeds::consent(n, url, &provider, cx));
        }
    }
    Some(crate::embeds::image(n, url, cx))
}

fn link_card(
    ix: usize,
    n: usize,
    url: &str,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::links::{self, Layout};
    let _ = cx;
    let base = format!(
        "{}://{}",
        if view.secure { "https" } else { "http" },
        view.host
    );
    let Some(data) = previews::cache().get(&base, &view.token, url) else {
        // Refused is nothing to draw. Not yet asked is the skeleton.
        if previews::cache().refused(url) {
            return None;
        }
        return Some(card_skeleton(url, view));
    };

    let provider = links::provider_for(url);
    let detail = links::provider_detail(url);
    let failure = links::describe_failure(data.status);
    let layout = links::layout(&data);

    // Nothing came back and nothing can be said about why. A page that is
    // merely quiet does not earn a card, unless we recognise the site.
    if layout == Layout::Bare && failure.is_none() && provider.is_none() {
        return None;
    }

    let accent = links::accent(url, data.theme_color.as_deref()).unwrap_or(t::ACCENT_9);
    let title = data.title.clone().or_else(|| detail.clone());
    let subtitle = links::card_subtitle(data.title.as_deref(), detail.as_deref());
    let description = data.description.as_ref().map(|d| {
        if d.chars().count() > 240 {
            format!("{}\u{2026}", d.chars().take(240).collect::<String>())
        } else {
            d.clone()
        }
    });
    // The server's own copy where it kept one, so the card's picture does not
    // tell the linked site who is reading. `autoLoadEmbeds` and the trusted
    // host list decide that there; here the remote URL is simply the
    // fallback, which is what a server that kept no copy leaves.
    let picture = data
        .image_id
        .as_deref()
        .and_then(|id| view.preview_image_url(id))
        .or_else(|| data.image.clone())
        .and_then(|src| images::cache().get(&src));
    let show_image = picture.is_some() && !matches!(layout, Layout::Text | Layout::Bare);

    let mut body = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap_1()
        .px(px(14.0))
        .py(px(if layout == Layout::Bare { 8.0 } else { 10.0 }))
        .child(card_site(url, data.site_name.as_deref(), accent));

    if let Some(title) = title.clone() {
        body = body.child(
            div()
                .text_size(px(14.0))
                .line_height(px(14.0 * 1.35))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t::ACCENT_11))
                // Measured against Gryt on the Mac: the title lands on its rows unlifted there.
                .child(if cfg!(target_os = "macos") { title.into_any_element() } else { crate::ui::lift(title).into_any_element() }),
        );
    }
    if let Some(subtitle) = subtitle {
        body = body.child(card_detail(subtitle));
    }
    if let Some(description) = description.clone() {
        body = body.child(
            div()
                .text_size(px(13.0))
                .line_height(px(13.0 * 1.4))
                .text_color(rgb(t::NEUTRAL_11))
                .child(description),
        );
    }
    if let Some(failure) = failure {
        body = body.child(
            div()
                .text_size(px(12.5))
                .italic()
                .font_family(t::font_body_italic())
                .text_color(rgb(t::NEUTRAL_10))
                .child(failure),
        );
    }
    if title.is_none() && description.is_none() && failure.is_none() {
        body = body.child(card_detail(links::hostname_of(url)));
    }

    let mut main = div().flex().items_start().gap_3().min_w(px(0.0)).child(body);
    if layout == Layout::Thumbnail && show_image {
        main = main.child(
            div()
                .flex_none()
                .size(px(80.0))
                .my(px(10.0))
                .mr(px(14.0))
                .rounded(px(t::radius_sm()))
                .overflow_hidden()
                .bg(rgb(t::NEUTRAL_3))
                .child(
                    gpui::img(picture.clone().expect("shown"))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                ),
        );
    }

    let mut inner = div().flex().flex_col().flex_1().min_w(px(0.0)).child(main);
    if layout == Layout::Large && show_image {
        inner = inner.child(
            div()
                .w_full()
                .max_h(px(200.0))
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(t::NEUTRAL_3))
                .child(gpui::img(picture.expect("shown")).w_full()),
        );
    }

    let open = url.to_string();
    let card = div()
            .id(("link-card", (ix * 8 + n) as u64))
            .max_w(px(420.0))
            .overflow_hidden()
            .rounded(px(t::radius_md()))
            .flex()
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(t::NEUTRAL_5))
            .cursor_pointer()
            .hover(|d| d.border_color(rgb(t::NEUTRAL_7)).bg(rgb(t::NEUTRAL_3)))
            .child(div().w(px(4.0)).flex_none().bg(rgb(accent)))
            .child(inner)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| cx.open_url(&open)),
            );
    Some(div().relative().max_w(px(420.0)).child(card).child(crate::embeds::dismiss(n, url, cx)).into_any_element())
}

/// `.link-embed-card-detail`: 12.5px `--gryt-neutral-11` on one line.
fn card_detail(text: String) -> gpui::Div {
    div()
        .text_size(px(12.5))
        .text_color(rgb(t::NEUTRAL_11))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(text)
}

/// `CardSite`: the line above the title. The real one draws the site's own
/// mark from `logos.ts`; without that path data this is the brand colour on a
/// link glyph, then the name.
fn card_site(url: &str, site_name: Option<&str>, accent: u32) -> AnyElement {
    let label = gryt_core::links::provider_for(url)
        .map(|p| p.label.to_string())
        .or_else(|| site_name.map(str::to_string))
        .unwrap_or_else(|| gryt_core::links::hostname_of(url));
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(icons::icon(icons::LINK_SIMPLE_BOLD, 15.0, accent))
        .child(
            div()
                .text_size(px(12.0))
                .text_color(rgb(t::NEUTRAL_9))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label),
        )
        .into_any_element()
}

/// `LinkPreviewSkeleton`: the card's shape while the server unfurls the page,
/// with `@gryt/ui`'s `Skeleton` bars at 70%, 90% and 60%.
fn card_skeleton(url: &str, view: &Shared) -> AnyElement {
    let _ = view;
    let accent = gryt_core::links::accent(url, None).unwrap_or(t::ACCENT_9);
    // `@gryt/ui`'s own `Skeleton` wash rather than a surface colour: four
    // points of luminance is invisible on a laptop at an angle.
    let bar = |w: f32, h: f32| {
        div()
            .w(gpui::relative(w))
            .h(px(h))
            .rounded(px(t::radius_sm()))
            .bg(rgba(0xffffff17))
    };
    div()
        .max_w(px(420.0))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .flex()
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(div().w(px(4.0)).flex_none().bg(rgb(accent)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .px(px(14.0))
                .py(px(10.0))
                .child(card_site(url, None, accent))
                .child(bar(0.7, 15.0))
                .child(bar(0.9, 12.0))
                .child(bar(0.6, 12.0)),
        )
        .into_any_element()
}

/// `MediaContextMenu.tsx`, over `@gryt/ui`'s `ContextMenu`: the right-click
/// menu on a message, and on a picture inside one.
///
/// `Menu.Popup` is `min-w-44` at `--gryt-radius-popup` with `p-2`, on
/// `--gryt-surface` behind a `--gryt-border` border; `MessageContextMenu`
/// widens it to `min-w-45`. An item is `px-3 py-2 text-sm` at
/// `--gryt-radius-md` with `gap-2`, and `--gryt-surface-raised` under the
/// pointer. A separator is `my-1 h-px bg-gryt-border`. The positioner sits
/// 2px off the pointer rather than Menu's 8, because it anchors to the
/// cursor.
///
/// The emoji submenu is a whole picker nested in the menu, so the smiley opens
/// this client's own picker instead.
const MENU_ITEM_ICON: f32 = 14.0;

fn menu_item(
    id: &'static str,
    glyph: &'static str,
    label: String,
    colour: u32,
    on: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        // `gap-2` from `menuItem`, then `gap-1` inside its own flex row. The
        // icon and the label are that inner row, so they sit 4px apart.
        .gap_1()
        .px_3()
        .py_2()
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(colour))
        .child(icons::icon(glyph, MENU_ITEM_ICON, colour))
        .child(crate::ui::lift(label))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                on(this, window, cx);
                this.close_menu();
                cx.notify();
            }),
        )
        .into_any_element()
}

/// The picture as a PNG on the clipboard, first frame only, whatever format it arrived in.
fn png_clipboard(image: &gpui::Image, cx: &mut gpui::App) -> Option<gpui::ClipboardItem> {
    let frame = image.to_image_data(cx.svg_renderer()).ok()?;
    let size = frame.size(0);
    let mut rgba = frame.as_bytes(0)?.to_vec();
    rgba.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    let buffer = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, rgba)?;
    let mut png = Vec::new();
    buffer.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(gpui::ImageFormat::Png, png)))
}

fn menu_rule() -> AnyElement {
    div()
        .my_1()
        .h(px(1.0))
        .bg(rgb(t::BORDER))
        .into_any_element()
}

pub fn context_menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let menu = view.menu.clone()?;
    let m = view
        .messages
        .iter()
        .find(|m| m.message_id == menu.message)
        .cloned()?;
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let may_moderate = view.may_here("manage_messages");
    let can_react = view.may_here("add_reactions");
    let pinned = m.is_pinned();
    let url = menu.file.as_ref().and_then(|f| view.file_url(f, false));

    let id = m.message_id.clone();
    let body = m.body().to_string();
    let (reply_id, edit_id, pin_id, delete_id, picker_id) =
        (id.clone(), id.clone(), id.clone(), id.clone(), id.clone());

    let mut items: Vec<AnyElement> = Vec::new();

    // Media first, the way `MediaItems` comes before the message actions.
    if let Some(url) = url.clone() {
        let save = url.clone();
        items.push(menu_item(
            "menu-save",
            icons::CLOUD_ARROW_DOWN_FILL,
            "Save As".into(),
            t::TEXT,
            move |_, _, cx| crate::sealed_files::open_url(cx, &save),
            cx,
        ));
        let copy = url.clone();
        // A sealed file's address means nothing outside this app.
        if !copy.starts_with(crate::sealed_files::PREFIX) {
            items.push(menu_item(
                "menu-copy-link",
                icons::COPY_FILL,
                "Copy Link".into(),
                t::TEXT,
                move |_, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                },
                cx,
            ));
        }
        // Only once the picture's bytes are here, so the row is never a dead one.
        let picture = menu.file.as_deref().and_then(|f| m.files().iter().find(|a| a.file_id == f)).is_some_and(|a| a.is_image());
        if let Some(image) = picture.then(|| images::cache().get(&url)).flatten() {
            items.push(menu_item(
                "menu-copy-image",
                icons::COPY_FILL,
                "Copy Image".into(),
                t::TEXT,
                move |_, _, cx| {
                    if let Some(item) = png_clipboard(&image, cx) {
                        cx.write_to_clipboard(item);
                    }
                },
                cx,
            ));
        }
        items.push(menu_rule());
        items.push(menu_item(
            "menu-open",
            icons::ARROW_SQUARE_OUT_FILL,
            "Open in Browser".into(),
            t::TEXT,
            move |_, _, cx| crate::sealed_files::open_url(cx, &url),
            cx,
        ));
        items.push(menu_rule());
    }

    if !body.is_empty() {
        items.push(menu_item(
            "menu-copy",
            icons::COPY_FILL,
            "Copy Message".into(),
            t::TEXT,
            move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(body.clone())),
            cx,
        ));
    }
    items.push(menu_item(
        "menu-reply",
        icons::ARROW_BEND_UP_LEFT_FILL,
        "Reply".into(),
        t::TEXT,
        move |this, _, _| this.reply_to(&reply_id),
        cx,
    ));
    // `onOpenThread` once it has one, else `onStartThread` where you may post.
    let replies = view.thread_summaries.reply_count(&id);
    if replies.is_some() || view.may_here("send_messages") {
        let label = match replies {
            Some(0) => "Open thread".to_string(),
            Some(n) => format!("Open thread ({n})"),
            None => "Start thread".to_string(),
        };
        let root = id.clone();
        items.push(menu_item(
            "menu-thread",
            icons::CHATS_TEARDROP_FILL,
            label.into(),
            t::TEXT,
            move |this, _, _| this.open_thread(&root, None),
            cx,
        ));
    }
    // `mayPin`: a server channel pins with `manage_messages`, the same as deleting anyone's.
    if may_moderate {
        items.push(menu_item(
            "menu-pin",
            if pinned { icons::PUSH_PIN_SLASH_FILL } else { icons::PUSH_PIN_FILL },
            if pinned { "Unpin Message".into() } else { "Pin Message".into() },
            t::TEXT,
            move |this, _, _| this.pin(&pin_id, !pinned),
            cx,
        ));
    }
    if mine && !m.waiting && !m.body().is_empty() && view.may_here("edit_own_messages") {
        items.push(menu_item(
            "menu-edit",
            icons::PENCIL_SIMPLE_FILL,
            "Edit Message".into(),
            t::TEXT,
            move |this, window, cx| this.start_edit(&edit_id, window, cx),
            cx,
        ));
    }
    if view.may_here("report_messages") {
        let report_id = id.clone();
        items.push(menu_item(
            "menu-report",
            icons::FLAG_FILL,
            "Report".into(),
            t::TEXT,
            move |this, _, _| this.report_message(&report_id),
            cx,
        ));
    }
    if may_moderate || (mine && view.may_here("delete_own_messages")) {
        items.push(menu_item(
            "menu-delete",
            icons::TRASH_SIMPLE_FILL,
            "Delete Message".into(),
            t::DANGER_11,
            move |this, _, _| this.delete(&delete_id),
            cx,
        ));
    }

    Some(
        div()
            .id("menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.close_menu();
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.close_menu();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .absolute()
                    // `sideOffset: 2` from the pointer.
                    .left(menu.at.x + px(2.0))
                    .top(menu.at.y - px(crate::titlebar::HEIGHT) + px(2.0))
                    .flex()
                    .flex_col()
                    .min_w(px(180.0))
                    .p_2()
                    .rounded(px(t::radius_popup()))
                    .bg(rgb(t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    // `QuickReactions`: the same four as the hover bar, 36px
                    // square at `--gryt-radius-sm`, then the picker. Only with `add_reactions`.
                    .when(can_react, |d| d.child(
                        div()
                            .flex()
                            .justify_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .children(crate::reactions::frequent(&view.host, 4).into_iter().map(|src| {
                                let on = id.clone();
                                let src = src.to_string();
                                div()
                                    .id(gpui::SharedString::from(format!("menu-react-{src}")))
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(36.0))
                                    .rounded(px(t::radius_sm()))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                                    // `EmojiText`'s 22px is for the emoji it draws as pictures; a plain one is the menu's 14px.
                                    .text_size(px(t::TEXT_SM))
                                    .child(src.clone())
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, _, cx| {
                                            this.react(&on, &src);
                                            this.close_menu();
                                            cx.notify();
                                        }),
                                    )
                            }))
                            .child(
                                div()
                                    .id("menu-picker")
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .size(px(36.0))
                                    .rounded(px(t::radius_sm()))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                                    // A submenu trigger: Base UI adds the caret, and the 20px smiley shrinks to 16 beside it.
                                    .gap_2()
                                    .child(icons::icon(icons::SMILEY_WINK_FILL, 16.0, t::NEUTRAL_10))
                                    .child(icons::icon(icons::CARET_RIGHT_BOLD, 12.0, t::MUTED))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _, window, cx| {
                                            this.close_menu();
                                            this.toggle_picker(&picker_id, window, cx);
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    // `QuickReactions` ends with a separator of its own.
                    .child(menu_rule()))
                    .children(items),
            )
            .into_any_element(),
    )
}

/// `.rml-button`: a round, bordered control on the backdrop, 18px icon.
pub(crate) fn rml_button(
    id: &'static str,
    glyph: &'static str,
    cx: &mut Context<Client>,
) -> gpui::Stateful<gpui::Div> {
    let _ = cx;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(t::radius_control()))
        .border_1()
        // --rml-border.
        .border_color(rgba(0xffffff33))
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0xffffff1a)))
        .child(icons::icon(glyph, 18.0, 0xf2f2f5))
}

/// `CollapsibleText.tsx` folds by rendered height; this counts lines, since `gpui::list`
/// wants a row's height before layout and a measured fold would change it afterwards.
const COLLAPSED_MAX_LINES: usize = 20;
/// Folding only pays once it hides as much as it shows.
const WORTH_FOLDING_LINES: usize = 20;

fn fold_toggle(ix: usize, hidden: usize, open: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(("fold", ix as u64))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.0))
        .mt_1()
        .pl_2()
        .pr(px(9.0))
        .py(px(3.0))
        .rounded(px(t::radius_sm()))
        .bg(rgb(t::NEUTRAL_3))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)).text_color(rgb(t::NEUTRAL_12)))
        .text_size(px(12.0))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::NEUTRAL_11))
        .map(|d| if open {
            d.child("Show less")
        } else {
            // Three flex items, so the 5px gap is the space between the words.
            d.child("Show")
                .child(div().text_color(rgb(t::NEUTRAL_12)).child(hidden.to_string()))
                .child(if hidden == 1 { "more line" } else { "more lines" })
        })
        .child(icons::icon(
            if open { icons::FOLD_CHEVRON_UP } else { icons::FOLD_CHEVRON_DOWN },
            10.0,
            t::NEUTRAL_11,
        ))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.toggle_fold(ix);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `NameTag.tsx`: the `#1` after a name somebody else here also uses
/// (GRYT-1674). Mono at 0.85em and weight 500 in `--gryt-neutral-10`, so the
/// name still reads first.
///
pub fn name_tag(tag: &str, em: f32) -> AnyElement {
    div()
        .id("name-tag")
        .tooltip(crate::ui::tip(gryt_core::name_tags::TAG_TIP))
        .flex_none()
        .font_family(t::font_ui_mono())
        .text_size(px(em * 0.85))
        .line_height(gpui::relative(1.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::NEUTRAL_10))
        .child(tag.to_string())
        .into_any_element()
}

/// `BotTag.tsx`: the mark that says a bot wrote this. `--gryt-neutral-6`
/// behind a `--gryt-border` border at `--gryt-radius-sm`, 0.62rem at weight
/// 700, uppercase. Derived by the server from the identity, so a person
/// cannot spell their way into it and a bot cannot spell its way out.
fn bot_tag() -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        // 0.16em 0.36em of a 9.92px font.
        .px(px(3.6))
        .py(px(1.6))
        .rounded(px(t::radius_sm()))
        .bg(rgb(t::NEUTRAL_6))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_size(px(9.92))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(t::TEXT))
        .child("BOT")
        .into_any_element()
}

/// `MessageRow.tsx`. The numbers are its: a 51px avatar with `mt-0.5`, a 12px
/// gap to the column, 12px above a first-in-group row, 63px of indent on a
/// continuation (the avatar plus the gap), 8px of padding on the hovered part
/// with `calc(--gryt-radius-md + 8px)` of radius, and `--gryt-neutral-4` under
/// the cursor.
pub fn row(
    ix: usize,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    row_of(&view.messages, ix, view, actions, cx)
}

/// The same row over a list that is not the channel's. `ThreadPanel` takes
/// `renderMessage` from its caller there for the same reason: the row needs
/// a dozen things the chat view already holds.
pub fn row_of(
    messages: &[Message],
    ix: usize,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let Some(m) = messages.get(ix).cloned() else {
        return div().into_any_element();
    };
    // `dayBreak`: the first message of each local day, the first loaded one
    // included, gets a `DateSeparator` above it.
    let day = m.created_at_ms().and_then(crate::local_day);
    let prev_day = ix
        .checked_sub(1)
        .and_then(|p| messages.get(p))
        .and_then(|p| p.created_at_ms())
        .and_then(crate::local_day);
    let divider = (day.is_some() && day != prev_day)
        .then(|| m.created_at_ms().map(|ms| date_separator(&crate::day_label(ms, crate::now_ms()))))
        .flatten();
    // The first message after an imported run gets the line above it.
    let discord_ends = ix.checked_sub(1).and_then(|p| messages.get(p)).is_some_and(|p| p.imported_from.is_some()) && m.imported_from.is_none();
    let ends = discord_ends.then(|| {
        let rule = || div().flex_1().h(px(1.0)).bg(rgb(t::NEUTRAL_5));
        div()
            .flex()
            .w_full()
            .items_center()
            .gap_3()
            .py_2()
            .pr(px(14.0))
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::NEUTRAL_10))
            .child(rule())
            .child(div().flex().items_center().gap(px(6.0)).child(icons::icon(icons::ARCHIVE_FILL, 11.0, t::NEUTRAL_10)).child(gryt_core::chat_view::DISCORD_ENDS))
            .child(rule())
            .into_any_element()
    });
    let row = row_inner(messages, ix, m, view, actions, cx);
    match (divider, ends) {
        (None, None) => row,
        (d, e) => div().flex().flex_col().w_full().children(d).children(e).child(row).into_any_element(),
    }
}

/// `DateSeparator`: `LabelledDivider` at `py-2`, a 1px `--gryt-border` rule
/// either side of an `xs` muted label at weight 500.
fn date_separator(label: &str) -> AnyElement {
    let rule = || div().flex_1().h(px(1.0)).bg(rgb(t::BORDER));
    div()
        .flex()
        .w_full()
        .items_center()
        .gap_3()
        .py_2()
        // Inside `MessageRow`'s 14px right padding in Gryt, like the row under it.
        .pr(px(14.0))
        .relative()
        .child(crate::probe::probe(format!("date-sep:{label}")))
        .child(rule())
        .child(
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::MUTED))
                .child(crate::ui::lift(label.to_string())),
        )
        .child(rule())
        .into_any_element()
}

/// The sender's role colour, through `readableRoleColor` for the dark theme.
fn role_colour(view: &Shared, sender: Option<&str>) -> Option<u32> {
    let role = &view.members.iter().find(|r| Some(r.id.as_str()) == sender)?.role;
    let hex = view.roles.iter().find(|r| &r.id == role)?.color.clone()?;
    let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some(gryt_core::role_color::readable(rgb, true))
}

fn row_inner(
    messages: &[Message],
    ix: usize,
    m: Message,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let first_in_group = !ix
        .checked_sub(1)
        .and_then(|p| messages.get(p))
        .is_some_and(|prev| m.groups_with(prev) && m.reply_to.is_none());
    let system = m.is_system_line();
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let look = crate::message_style::style();
    let (compact, bubbles) = (look == gryt_core::message_style::Style::Compact, look == gryt_core::message_style::Style::Bubbles);
    let align_right = mine && !system && crate::message_style::side() == gryt_core::message_style::Side::Right;
    let may_moderate = view.may_here("manage_messages");
    let group = gpui::SharedString::from(format!("m{ix}"));
    let held = view.hovering.as_deref() == Some(m.message_id.as_str());
    // The tag is the member list's, so a sender who has left this server has
    // none — which is right: there is nobody left to tell them apart from.
    let sender_tag = m.sender_id.as_deref().and_then(|id| {
        view.members
            .iter()
            .find(|r| r.id == id)
            .and_then(|r| r.tag.clone())
    });

    let open = view.unfolded.contains(&m.message_id);
    // One element per line either way. `remarkBreaks` is in the renderer's
    // plugin list, so a newline is a hard break — and the fold counts lines,
    // which it cannot do if the whole body is one element.
    // `MarkdownRenderer` is handed the flagged ranges and puts its markers in
    // before parsing, so a flagged word survives emphasis or a link around it.
    // `blurProfanity`, on unless it's been turned off.
    let flagged: Vec<(usize, usize)> = if !crate::prefs::get(&crate::prefs::BLUR_PROFANITY) {
        Vec::new()
    } else {
        m.profanity_matches.as_deref().unwrap_or_default().iter().map(|r| (r.start, r.end)).collect()
    };
    let marked = crate::smiley_prefs::convert(&markdown::with_profanity(m.body(), &flagged));
    // What `channelName` resolves against: the channels this reader can see.
    // One that is not in the list draws as `#private-channel`.
    let seen: Vec<(String, String)> = view
        .channels
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    let server_base = view.http_base();
    let ctx = markdown::Ctx {
        me: &view.me,
        channels: &seen,
        suppress_everyone: crate::notify_prefs::suppress_everyone(&view.host),
        revealed: view.revealed.get(&m.message_id).map(Vec::as_slice).unwrap_or(&[]),
        server_base: &server_base,
        members: &view.members,
    };
    // `drawsMessageText`: a fallback line is the summary the server wrote for
    // a client that cannot draw the cards, so a client that can draws the
    // cards instead. (The poll and system cases join it in their own rows.)
    let draws_text = !m.text_fallback && m.poll.is_none() && !m.body().trim().is_empty();
    let lines: Vec<AnyElement> = if !draws_text {
        Vec::new()
    } else if crate::emoji::is_emoji_only(m.body()) {
        // `.emoji-only`: the whole message at the standalone emoji size.
        let size = crate::display::emoji_size();
        // A custom emoji can't be a glyph, so it goes through the line painter at the full size.
        let jumbo = markdown::parse_with(&marked, &ctx).into_iter().next().filter(|b| !b.line.emoji.is_empty());
        let row = div().text_size(px(size)).line_height(px(size * 1.25));
        vec![match jumbo {
            Some(b) => row.child(line_element_at(ix as u64, &b.line, None, &m.message_id, actions, 1.0)),
            None => row.child(crate::emoji::shortcodes(m.body().trim()).into_owned()),
        }
        .into_any_element()]
    } else if markdown::is_plain(&marked) {
        marked
            .lines()
            .map(|line| {
                div()
                    .text_size(px(crate::display::chat_font()))
                    .line_height(gpui::relative(1.5))
                    .text_color(rgb(if system { t::NEUTRAL_11 } else { t::NEUTRAL_12 }))
                    .child(crate::ui::lift(line.to_string()))
                    .into_any_element()
            })
            .collect()
    } else {
        let mut blocks = markdown::parse_with(&marked, &ctx);
        // A picture still loading draws nothing, so it takes no space between its neighbours.
        blocks.retain(|b| b.kind != markdown::Kind::Image || images::cache().get(&b.line.text).is_some());
        let em = crate::display::chat_font();
        blocks
            .iter()
            .zip(markdown::gaps(&blocks))
            .enumerate()
            .map(|(b, (blk, gap))| {
                let drawn = block(ix, b, blk, &m.message_id, if system { t::MUTED } else { t::NEUTRAL_12 }, actions, cx);
                if gap > 0.0 { div().mt(px(em * gap)).child(drawn).into_any_element() } else { drawn }
            })
            .collect()
    };
    // A system line has its own row: no avatar, no name, no toolbar. Its
    // text is Markdown like any message's, so a mention draws as a pill.
    if system {
        return system_row(ix, &m, lines);
    }
    let hidden = lines.len().saturating_sub(COLLAPSED_MAX_LINES);
    let hidden = if hidden < WORTH_FOLDING_LINES { 0 } else { hidden };
    let body: Vec<AnyElement> = if open || hidden == 0 {
        lines
    } else {
        lines.into_iter().take(COLLAPSED_MAX_LINES).collect()
    };
    // `.message-body > :first-child { margin-top: 0 }`: a poll with nothing above it.
    let poll_first = body.is_empty() && m.files().is_empty();

    let id_reply = m.message_id.clone();
    let id_edit = m.message_id.clone();
    let id_delete = m.message_id.clone();
    let id_pin = m.message_id.clone();
    let id_react = m.message_id.clone();
    let id_picker = m.message_id.clone();
    let pinned = m.is_pinned();
    let attachments = m.attachment_count();
    let edited = m.was_edited();

    // `MessageHoverToolbar` in `ChatMessage.tsx`: `--gryt-neutral-3` behind a
    // `--gryt-neutral-6` border at radius 12, `3px 5px`, gap 2, with a drop
    // shadow. Reactions first, then a 1px divider, then reply and the rest -
    // the Teams order, which GRYT-1722 settled.
    let mut toolbar = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(2.0))
        .px(px(5.0))
        .py(px(3.0))
        .rounded(px(12.0))
        .bg(rgb(t::NEUTRAL_3))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .shadow_lg()
        .children(crate::reactions::frequent(&view.host, 4).into_iter().enumerate().map(|(i, src)| {
            let src = src.to_string();
            let on = id_react.clone();
            bar_button(("quick", i as u64), cx).aria_label(format!("React with {src}"))
                // 21px, from the GRYT-1722 drafts.
                .child(div().text_size(px(21.0)).child(src.clone()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.react(&on, &src);
                        cx.notify();
                    }),
                )
        }))
        .child({
            let on = id_picker.clone();
            bar_button("open-picker", cx).aria_label("React with another emoji")
                .child(icons::icon(icons::SMILEY_WINK_BOLD, 20.0, t::NEUTRAL_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.toggle_picker(&on, window, cx);
                        cx.notify();
                    }),
                )
        })
        .child(
            div()
                .w(px(1.0))
                .h(px(22.0))
                .mx(px(4.0))
                .bg(rgb(t::NEUTRAL_6)),
        )
        .child({
            let on = id_reply.clone();
            bar_button("reply", cx).aria_label("Reply")
                .child(icons::icon(
                    icons::ARROW_BEND_UP_LEFT_BOLD,
                    20.0,
                    t::NEUTRAL_11,
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.reply_to(&on);
                        cx.notify();
                    }),
                )
        });
    // A held message isn't sent yet, so there's nothing to edit.
    if mine && !m.waiting {
        let on = id_edit.clone();
        toolbar = toolbar.child(
            bar_button("edit", cx).aria_label("Edit")
                .child(icons::icon(icons::PENCIL_SIMPLE_BOLD, 20.0, t::NEUTRAL_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.start_edit(&on, window, cx);
                        cx.notify();
                    }),
                ),
        );
    }
    if may_moderate {
        let on = id_pin.clone();
        toolbar = toolbar.child(
            bar_button("pin", cx).aria_label(if pinned { "Unpin" } else { "Pin" })
                .child(icons::icon(
                    icons::PUSH_PIN_FILL,
                    20.0,
                    if pinned { t::ACCENT_11 } else { t::NEUTRAL_11 },
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.pin(&on, !pinned);
                        cx.notify();
                    }),
                ),
        );
    }
    if mine || may_moderate {
        let on = id_delete.clone();
        toolbar = toolbar.child(
            bar_button("delete", cx).aria_label("Delete")
                .child(icons::icon(icons::TRASH_SIMPLE_BOLD, 20.0, t::DANGER_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.delete(&on);
                        cx.notify();
                    }),
                ),
        );
    }

    let name_line = first_in_group.then(|| {
            div()
                .flex()
                .when(align_right, |d| d.justify_end())
                .items_baseline()
                .gap_2()
                .mb(px(2.0))
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                        // Role colour first, then the accent for your own and
                        // `neutral-12` for everyone else.
                        .text_color(rgb(role_colour(view, m.sender_id.as_deref()).unwrap_or(if mine {
                            t::ACCENT_11
                        } else {
                            t::NEUTRAL_12
                        })))
                        .child(crate::ui::lift(if system {
                            "system".to_string()
                        } else {
                            m.who().to_string()
                        })),
                )
                .children(sender_tag.map(|tag| name_tag(&tag, MD_BODY)))
                .children(m.sender_is_bot.then(bot_tag))
                // `MessageTimestamp`: 12px `neutral-11`, the AA-readable step.
                .child(
                    div()
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(crate::ui::lift(clock(&m))),
                )
                .children(m.imported_from.is_some().then(|| {
                    div()
                        .id(("discord-tag", ix))
                        .tooltip(crate::ui::tip(gryt_core::chat_view::DISCORD_TAG_TIP))
                        .px(px(6.0))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_7))
                        .text_size(px(10.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::NEUTRAL_10))
                        .child(gryt_core::chat_view::DISCORD_TAG)
                }))
                .children(edited.then(|| {
                    div()
                        .text_size(px(10.0))
                        .line_height(gpui::relative(1.5))
                        .text_color(rgb(t::NEUTRAL_8))
                        .child(crate::ui::lift("(edited)"))
                }))
        });
    // `MessageContent`: the hover box wraps the content only, not the avatar
    // or the name, and hugs it. 8px of padding and -8px of margin, so the text
    // stays put and the highlight reaches into the gap. A bubble is 10px in,
    // at most 85% of the row or 680px, in accent-4 for yours and neutral-4
    // for everyone else's, a step up while it's hovered.
    let (bubble_rest, bubble_lit) = if mine { (t::ACCENT_4, t::ACCENT_5) } else { (t::NEUTRAL_4, t::NEUTRAL_5) };
    // `restingBg`: a message that names the reader rests on accent-a3 until it's hovered.
    let roles: Vec<String> = (!view.role.is_empty()).then(|| view.role.clone()).into_iter().collect();
    let mentioned = gryt_core::mentions::mentions_viewer(
        m.body(),
        m.text_fallback,
        m.sender_id.as_deref(),
        Some(view.me.as_str()),
        Some((crate::notify_prefs::suppress_everyone(&view.host), roles.as_slice())),
    );
    let probe_id = m.message_id.clone();
    // `.gryt-jump-mark`: a 2px accent-9 outline 2px outside the content box, its radius grown to match.
    let marked = view.jump_mark.as_ref().is_some_and(|(id, until)| *id == m.message_id && crate::now_ms() < *until);
    let box_radius = if bubbles { t::radius_md() + 10.0 } else { t::radius_md() + 8.0 };
    let inner = div()
        .relative()
        .child(crate::probe::probe(format!("msg-box:{probe_id}")))
        .flex()
        .flex_col()
        .when(align_right && !bubbles, |d| d.text_right().items_end())
        .when(bubbles, |d| {
            d.max_w(px(680.0))
                .p(px(10.0))
                .rounded(px(t::radius_md() + 10.0))
                .bg(rgb(if held { bubble_lit } else { bubble_rest }))
                .hover(move |d| d.bg(rgb(bubble_lit)))
        })
        .when(!bubbles, |d| {
            d.max_w_full()
                .my(px(-2.0))
                .p_2()
                .rounded(px(t::radius_md() + 8.0))
                .when(mentioned && !held, |d| d.bg(rgba(0x968aff24)))
                .when(held, |d| d.bg(rgb(t::NEUTRAL_4)))
                .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
        })
        .child({
            // `hoverBarPlacement`: just above the highlight's far end, or its start when a
            // message on the left is narrower than the bar. Widths are last frame's.
            let width = |name: String| crate::probe::bounds(&name).map(|b| f32::from(b.size.width));
            // Before a first measure, the start: the far end can push the bar off the pane.
            let bar = width(format!("msg-bar:{probe_id}")).unwrap_or(330.0);
            let short = !align_right && width(format!("msg-box:{probe_id}")).is_none_or(|w| w < bar);
            // `HoverBar`: opacity and y 4 on `BOUNCY`; the 0.9 scale isn't drawn.
            let shown = crate::chat_motion::amount(&format!("bar:{probe_id}"), held || crate::chat_motion::hovered(&probe_id), gryt_core::spring::BOUNCY);
            let bar_id = probe_id.clone();
            div()
                .id(("msg-bar", ix))
                .on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&bar_id, 2, *on))
                .absolute()
                .bottom(gpui::relative(1.0))
                .pb(px(4.0 * shown))
                .when(short, |d| d.left_0())
                .when(!short, |d| d.right_0())
                .opacity(shown.clamp(0.0, 1.0))
                .when(shown <= 0.0, |d| d.invisible())
                .child(toolbar.child(crate::probe::probe(format!("msg-bar:{probe_id}"))))
        })
        .children(reply_quote(&m, messages, &seen))
        // `.message-body` is as wide as its widest child, which the fade spans.
        .map(|d| {
            if hidden == 0 {
                return d.children(body);
            }
            let fade = gpui::linear_gradient(180.0, gpui::linear_color_stop(rgba(t::NEUTRAL_1 << 8), 0.0), gpui::linear_color_stop(rgb(t::NEUTRAL_1), 1.0));
            d.child(
                div().flex().child(
                    div()
                        .relative()
                        .min_w_0()
                        .max_w_full()
                        .flex()
                        .flex_col()
                        .children(body)
                        // A row around it: the toggle is `inline-flex`, so the column mustn't stretch it.
                        .child(div().flex().child(fold_toggle(ix, hidden, open, cx)))
                        .when(!open, |d| {
                            d.child(div().absolute().left_0().right_0().bottom(px(25.6)).h(px(48.0)).bg(fade))
                        }),
                ),
            )
        })
        // `messageActions.pinned`: 10px neutral-9 under the text.
        .when(m.pinned_at.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(10.0))
                    .text_color(rgb(t::NEUTRAL_9))
                    .child(icons::icon(icons::PUSH_PIN_FILL, 10.0, t::NEUTRAL_9))
                    .child(crate::ui::lift("pinned")),
            )
        })
        .when(marked, |d| {
            d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).right(px(-4.0)).bottom(px(-4.0)).rounded(px(box_radius + 4.0)).border_2().border_color(rgb(t::ACCENT_9)))
        })
        .children((attachments > 0 && m.files().is_empty()).then(|| {
            // A server that does not enrich sends ids only, so the count is
            // all there is to say.
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::SECONDARY_11))
                .child(format!(
                    "{attachments} {}",
                    if attachments == 1 { "file" } else { "files" }
                ))
        }))
        .children((!m.files().is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .py(px(2.0))
                .children(attachment_elements(ix, &m, view, cx))
        }))
        .children(m.waiting.then(|| div().mt(px(2.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::NEUTRAL_9)).child(gryt_core::chat_view::WAITING_LINE)))
        // `PollCard`, which sits where the text would be.
        .children(poll_card(ix, &m, poll_first, view, cx))
        // `MessageCards`: what a webhook posted, before the link cards.
        .children(webhook_cards(ix, &m, actions, view, cx))
        // `LinkEmbed` mounts one per link, under the text and the
        // attachments. Four, because that is where a wall of cards starts
        // being worse than the message.
        .children({
            let cards: Vec<AnyElement> = gryt_core::links::extract_urls(m.body())
                .iter()
                .take(4)
                .enumerate()
                .filter_map(|(n, url)| embed(ix, n, url, view, cx))
                .collect();
            (!cards.is_empty()).then(|| {
                div().flex().flex_col().gap_1().py(px(2.0)).children(cards)
            })
        })
        .children(reaction_pills(&m, &view.me, cx))
        // Inside the message's own box, as `MessageRow` has it.
        .children(thread_button(&m, view, cx));
    // The outer half stretches across the row and lines the box up on its
    // side, so the bubble's 85% is of the row rather than of the bubble.
    let content = div()
        .flex()
        .flex_col()
        .self_stretch()
        // Gryt's bubble sits -6px out and 6px back in, which GPUI would take
        // out of the text's width, so a bubble just has neither.
        .when(!bubbles, |d| d.mx(px(-8.0)))
        .when(align_right, |d| d.items_end())
        .when(!align_right, |d| d.items_start())
        .child(
            div()
                .flex()
                .flex_col()
                .when(align_right, |d| d.items_end())
                .when(bubbles, |d| d.max_w(gpui::relative(0.85)))
                .when(!bubbles, |d| d.max_w_full())
                .child(inner),
        );

    let name_colour = role_colour(view, m.sender_id.as_deref()).unwrap_or(if mine { t::ACCENT_11 } else { t::NEUTRAL_12 });
    let has_text = !m.body().trim().is_empty();
    // One element, drawn by whichever layout is on.
    let mut content = Some(content);
    // The column beside the avatar, or the whole row on a continuation.
    // Bubbles hug their text, so the column lines them up on their side.
    let column = div()
        .flex()
        .flex_col()
        .when(bubbles && align_right, |d| d.items_end())
        .when(bubbles && !align_right, |d| d.items_start())
        .flex_1()
        .min_w(px(0.0))
        .children(name_line.filter(|_| !compact))
        .children(if compact { None } else { content.take() });

    // Compact: time in a column so times scan down one line, then the name,
    // then the message, on the text's baseline or the top when there's none.
    let compact_row = compact.then(|| {
        div()
            .flex()
            .w_full()
            .gap(px(8.0))
            .when(align_right, |d| d.flex_row_reverse())
            .mt(px(if first_in_group { 6.0 } else { 0.0 }))
            .when(has_text, |d| d.items_baseline())
            .when(!has_text, |d| d.items_start())
            .child(compact_time(&m, align_right))
            .child(
                div()
                    .flex_none()
                    .text_size(px(t::TEXT_SM))
                    .font_family(t::font_body_bold())
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(name_colour))
                    .child(m.who().to_string()),
            )
            .children(m.sender_is_bot.then(bot_tag))
            .child(div().flex().flex_col().flex_1().min_w(px(0.0)).children(content.take()))
    });

    // The first of a group has the avatar, on your side when yours sit on the
    // right, and no avatar for your own bubbles. A continuation indents by
    // the avatar plus the gap, the 63 the TSX writes down.
    let cozy_row = (!compact).then(|| {
        if first_in_group {
            div()
                .flex()
                .gap_3()
                .items_start()
                .w_full()
                .when(align_right, |d| d.flex_row_reverse())
                .when(!(bubbles && align_right), |d| d.child(avatar(&m, view, 51.0)))
                .child(column)
        } else {
            div()
                .flex()
                .w_full()
                .when(align_right, |d| d.pr(px(if bubbles { 0.0 } else { 63.0 })))
                .when(!align_right, |d| d.pl(px(63.0)))
                .child(column)
        }
    });

    let hovered = div().flex().flex_col().w_full().children(cozy_row).children(compact_row);

    let menu_for = m.message_id.clone();
    let hover_id = m.message_id.clone();
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .group(group)
        .on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&hover_id, 1, *on))
        .relative()
        .child(crate::probe::probe(format!("msg-row:{probe_id}")))
        .flex()
        .flex_col()
        .w_full()
        .pr(px(14.0))
        // The box's -2px margin pokes out below; Gryt's scroller counts that, `list` doesn't.
        .when(!bubbles && ix + 1 == messages.len(), |d| d.pb(px(2.0)))
        // Padding, not margin: `list` measures an item without its root's margin,
        // so a margin here pushed the row 12px into the one after it.
        .pt(px(match (compact, first_in_group, bubbles) {
            (true, ..) => 0.0,
            (false, true, true) => 14.0,
            (false, true, false) => 12.0,
            (false, false, true) => 4.0,
            (false, false, false) => 0.0,
        }))
        .child(hovered)
        // `ContextMenu.Trigger` around the row. A picture inside stops the
        // event first and adds its own half, the way `media && e.stopPropagation()`
        // does there.
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.open_menu(e.position, &menu_for, None);
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `ChatView.tsx`'s "Jump to present": a pill floating over the last messages
/// on a zero-height anchor, so it does not push them up. `rounded-full border
/// px-3.5 py-1.5 text-xs shadow-lg` on `--gryt-neutral-3`, with the count in
/// `--gryt-accent-11` at weight 600 and a `\u{b7}` between.
///
/// There is no "New messages" line in the list. This port had one; the real
/// client marks unread with this pill and the channel row's badge instead.
fn jump_to_present(new_below: u64, window: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    if new_below == 0 && !window {
        return None;
    }
    let count = (new_below > 0).then(|| if new_below > 99 { "99+".to_string() } else { new_below.to_string() });
    Some(
        div()
            .relative()
            .h(px(0.0))
            .child(
                div()
                    .id("jump-to-present")
                    .absolute()
                    .bottom(px(8.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(t::radius_full()))
                            .bg(rgb(t::NEUTRAL_3))
                            .border_1()
                            .border_color(rgb(t::NEUTRAL_6))
                            .shadow_lg()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::NEUTRAL_12))
                            .cursor_pointer()
                            .children(count.map(|n| {
                                div()
                                    .font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(rgb(t::ACCENT_11))
                                    .child(format!("{n} new"))
                            }))
                            .children((new_below > 0).then(|| div().text_color(rgb(t::NEUTRAL_9)).child("\u{b7}")))
                            .child(div().child("Jump to present"))
                            .child(icons::icon(icons::ARROW_DOWN_BOLD, 12.0, t::NEUTRAL_12)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.jump_to_present();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

/// `WelcomeMessage` in `ChatMessage.tsx`: an 11px tinted square with the
/// channel's glyph, a 30px bold line, the muted line under it, then a rule and
/// a small monospace note.
fn welcome(view: &Shared) -> AnyElement {
    let channel = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref());
    let name = channel
        .map(|c| crate::emoji::shortcodes(&c.name).into_owned())
        .unwrap_or_else(|| "channel".to_string());
    let voice = channel.is_some_and(|c| c.kind == "voice");
    // `WelcomeMessage` with `conversationKind="dm"`, which here is always on MLS.
    let dm = open_dm_title(view).map(|n| crate::emoji::shortcodes(&n).into_owned());
    let (title, line, history) = match &dm {
        Some(peer) => (
            format!("You and {peer}."),
            gryt_core::chat_view::DM_EMPTY_LINE.to_string(),
            gryt_core::chat_view::dm_history_line(&view.server),
        ),
        None => (
            format!("{}{name} is open.", if voice { "" } else { "#" }),
            "There\u{2019}s nothing to catch up on. Start wherever you like.".to_string(),
            "The first message begins the history.".to_string(),
        ),
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(576.0))
        .px_6()
        .py(px(48.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_6()
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(44.0))
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::ACCENT_3))
                        .border_1()
                        .border_color(rgb(t::NEUTRAL_7))
                        .child(icons::icon(
                            if voice {
                                icons::SPEAKER_HIGH_FILL
                            } else {
                                icons::CHAT_TEARDROP_TEXT_FILL
                            },
                            22.0,
                            t::ACCENT_9,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .text_size(px(30.0))
                                .font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                                .text_color(rgb(t::NEUTRAL_12))
                                .child(title),
                        )
                        .child(
                            div()
                                .mt_2()
                                .text_size(px(t::TEXT_LG))
                                .text_color(rgb(t::MUTED))
                                .child(line),
                        ),
                ),
        )
        .child(div().mt_6().h(px(1.0)).w_full().bg(rgb(t::NEUTRAL_6)))
        .child(
            div()
                .mt_4()
                .ml(px(64.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .font_family(t::font_mono())
                .child(history),
        )
        .into_any_element()
}

/// `ChatView.tsx`'s header: `flex min-w-0 items-center gap-2`, 16px of margin
/// under it, 12px of padding above that, and a 1px `--gryt-neutral-6` rule.
/// The title is `text-lg font-bold` in `--gryt-neutral-12`.
/// The open DM's name, when the messages space shows one in the middle.
fn open_dm_title(view: &Shared) -> Option<String> {
    if view.panel != Panel::Messages || view.mls.is_none() {
        return None;
    }
    let id = view.dm_open.as_deref()?;
    let held = crate::dm_feeds::store().for_host(&view.host);
    Some(held.iter().find(|c| c.conversation_id == id).map(gryt_core::dm::conversation_title).unwrap_or_else(|| "Direct message".into()))
}

/// `ServerChip`: the server a conversation is on, its rail icon and name, in a neutral chip.
fn server_chip(name: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .min_w(px(14.0 + 16.0 + 2.0))
        .overflow_hidden()
        .px_2()
        .py(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .text_color(rgb(t::MUTED))
        .child(gpui::img(crate::owls::for_server(name)).flex_none().size(px(14.0)).rounded(px(4.0)))
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.to_string()))
        .into_any_element()
}

/// The other person in the open one-to-one DM.
fn dm_peer(view: &Shared) -> Option<String> {
    let id = view.dm_open.as_deref()?;
    let c = crate::dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id)?;
    (!c.is_group()).then(|| c.other.map(|o| o.server_user_id)).flatten()
}

/// Board 1's DM header: the face where a channel has its icon, and under the name where the
/// conversation lives and that it's encrypted (`dmHeaderIcon`, `dmHeaderSubtitle`).
fn dm_header_parts(view: &Shared, cx: &mut Context<Client>) -> Option<(AnyElement, AnyElement)> {
    let id = view.dm_open.as_deref().filter(|_| view.panel == Panel::Messages && view.mls.is_some())?;
    let c = crate::dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id)?;
    let face = if c.is_group() {
        crate::group_face::face(view, &c, 36.0)
    } else {
        let who = c.other.clone().unwrap_or_default();
        let picture = view.avatar_url(&who.server_user_id).and_then(|url| images::cache().get(&url));
        let status = view.members.iter().find(|m| m.id == who.server_user_id).map(|m| m.presence.clone()).filter(|p| !p.is_empty());
        div()
            .relative()
            .flex_none()
            .child(crate::ui::avatar_for(&who.nickname, who.avatar_worn.as_deref(), picture, 36.0))
            .children(status.map(|p| {
                div().absolute().right(px(-1.0)).bottom(px(-1.0)).p(px(2.5)).rounded_full().bg(rgb(t::NEUTRAL_2)).child(div().size(px(9.0)).rounded(px(4.5)).bg(rgb(t::presence_colour(&p))))
            }))
            .into_any_element()
    };
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let lead = if c.is_group() { format!("{} people \u{b7}", c.members.len() + 1) } else { "on".to_string() };
    let peer = (!c.is_group()).then(|| c.other.clone().unwrap_or_default());
    let compared = peer.as_ref().and_then(|p| crate::compare_codes::code(view, &p.server_user_id)).and_then(|(_, at)| at).is_some();
    let ink = if compared { t::SUCCESS_9 } else { t::NEUTRAL_10 };
    let encrypted = div()
        .id("dm-header-encrypted")
        .flex()
        .items_center()
        .gap_1()
        .text_color(rgb(ink))
        .child(icons::icon(icons::SHIELD_CHECK_FILL, 11.0, ink))
        .child(if compared { "Encrypted, codes compared" } else { "Encrypted" });
    let encrypted = match peer {
        Some(p) => encrypted.role(gpui::Role::Button).cursor_pointer().underline().on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            crate::compare_codes::open(this, &p.server_user_id, &p.nickname);
            cx.notify();
        })).into_any_element(),
        None => encrypted.into_any_element(),
    };
    let subtitle = div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(6.0))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::NEUTRAL_10))
        .child(lead)
        .child(server_chip(&server))
        .child("\u{b7}")
        .child(encrypted)
        .into_any_element();
    Some((face, subtitle))
}

fn header(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let dm = open_dm_title(view);
    let dm_parts = dm_header_parts(view, cx);
    let channel = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref())
        .filter(|_| dm.is_none());
    let title = dm.clone().unwrap_or_else(|| {
        channel
            .map(|c| crate::emoji::shortcodes(&c.name).into_owned())
            .unwrap_or_else(|| "Pick a channel".to_string())
    });
    let glyph = gryt_core::chat_view::header_glyph(
        channel.is_some_and(|c| c.layout.as_deref() == Some("forum")),
        channel.is_some_and(|c| c.automated),
        channel.is_some_and(|c| c.kind == "voice"),
    );
    let description = channel.map(|c| c.description.clone()).unwrap_or_default();
    div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap_2()
        .mb_4()
        .pb_3()
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_6))
        .children(dm_parts.is_none().then(|| {
            div()
                .flex_none()
                .text_size(px(16.0))
                .text_color(rgb(t::NEUTRAL_11))
                .child(icons::icon(
                    match glyph {
                        _ if dm.is_some() => icons::USER_FILL,
                        gryt_core::chat_view::Glyph::Forum => icons::CHATS_TEARDROP_FILL,
                        gryt_core::chat_view::Glyph::Automated => icons::ROBOT_FILL,
                        gryt_core::chat_view::Glyph::Voice => icons::SPEAKER_HIGH_FILL,
                        gryt_core::chat_view::Glyph::Chat => icons::CHAT_TEARDROP_TEXT_FILL,
                    },
                    18.0,
                    t::NEUTRAL_11,
                ))
        }))
        .child(match dm_parts {
            Some((face, subtitle)) => div()
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .child(face)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(17.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::NEUTRAL_12)).child(title.clone()))
                        .child(subtitle),
                )
                .into_any_element(),
            None => div()
                .flex_none()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(t::TEXT_LG))
                .line_height(px(28.0))
                .font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::NEUTRAL_12))
                .child(title)
                .into_any_element(),
        })
        // `ChannelDescription`, which takes the room the title used to.
        .children(crate::create_channel::beside_the_name(&description))
        .child(div().flex_1().min_w(px(0.0)))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                // Search, then `PinsButton`, then More, as `ChatView` orders them.
                .child(action(
                    "search-panel",
                    "Search",
                    icons::MAGNIFYING_GLASS_BOLD,
                    if view.panel == Panel::Search || view.dm_search { t::ACCENT_11 } else { t::NEUTRAL_11 },
                    |this, _, _| {
                        if this.shared.lock().expect("ui state").panel == Panel::Messages {
                            crate::search_panel::toggle_dm(this);
                        } else {
                            this.open_panel(Panel::Search);
                        }
                    },
                    cx,
                ))
                .child(
                    div()
                        .relative()
                        .child(action(
                            "pins-panel",
                            "Pinned messages",
                            icons::PINNED_MESSAGES,
                            t::NEUTRAL_11,
                            |this, _, _| crate::panels::toggle_pins(this),
                            cx,
                        ))
                        .when(view.panel == Panel::Pins, |d| d.child(gpui::deferred(crate::panels::pins_popover(view, cx)).with_priority(1))),
                )
                .child(
                    div()
                        .relative()
                        .child(action(
                            "chat-more",
                            "More",
                            icons::DOTS_THREE_BOLD,
                            t::NEUTRAL_11,
                            |this, _, _| {
                                // A press on ⋯ with the menu out is also a press outside it, which just shut it.
                                if crate::now_ms() - MORE_CLOSED.load(std::sync::atomic::Ordering::Relaxed) < 100 {
                                    return;
                                }
                                let mut st = this.shared.lock().expect("ui state");
                                st.more_menu = !st.more_menu;
                            },
                            cx,
                        ))
                        .when(view.more_menu, |d| d.child(gpui::deferred(more_menu(view, cx)).with_priority(1))),
                ),
        )
        .into_any_element()
}

static MORE_CLOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(crate) fn close_more(c: &Client) {
    MORE_CLOSED.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
    c.shared.lock().expect("ui state").more_menu = false;
    crate::sidebar_menu::close_sub();
}

/// `channelMoreMenu`, behind ⋯: both side lists, then this channel's notifications.
fn more_menu(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    use crate::side_fold::Side;
    let side_item = |id: &'static str, glyph: &'static str, side: Side, pinned: bool, hide: &str, keep: &str, cx: &mut Context<Client>| {
        crate::sidebar_menu::item_in(id, Some((glyph, 16.0, 8.0)), if pinned { hide } else { keep }.to_string(), t::TEXT, true, close_more, move |this, _, _| {
            let mut st = this.shared.lock().expect("ui state");
            let fold = crate::side_fold::of(&mut st, side);
            fold.toggle_pin(crate::now_ms());
            fold.save();
        }, cx)
    };
    let mut items = vec![side_item("more-channels", icons::SIDEBAR_SIMPLE_FILL, Side::Left, view.left_fold.pinned, "Hide channels", "Keep channels open", cx)];
    if view.can("view_members") {
        items.push(side_item("more-members", icons::SIDEBAR_SIMPLE_FILL_MIRRORED, Side::Right, view.right_fold.pinned, "Hide members", "Keep members open", cx));
    }
    items.push(crate::sidebar_menu::rule());
    if let Some(open) = view.open.clone() {
        items.push(crate::sidebar_menu::level_menu(view, view.host.clone(), gryt_core::notification_prefs::Scope::Channel(open), None, cx));
    }
    div()
        .id("chat-more-menu")
        .absolute()
        // Under the 24px trigger at Base UI's 8px side offset, right edges level.
        .top(px(32.0))
        .right_0()
        .flex()
        .flex_col()
        .min_w(px(240.0))
        .p_2()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            close_more(this);
            cx.notify();
        }))
        .children(items)
        .into_any_element()
}

/// `MentionAutocomplete.tsx`: the `@` and `#` lists over the composer.
///
/// The same card as the shortcode list \u2014 `--gryt-neutral-2` behind a
/// `--gryt-neutral-6` border at `--gryt-radius-lg`, 4px of padding, 280px
/// tall at most \u2014 with a `6px 10px` row at `--gryt-radius-md` and
/// `--gryt-neutral-4` under the highlighted one. The 24px disc in front is
/// `--gryt-accent-5` under `--gryt-accent-11`, carrying the avatar where
/// there is one and the first letter where there is not.
///
/// Two gaps. A role never appears, because this client reads one role per
/// member off the member list rather than a role registry, so there is
/// nothing to offer that is not already a member or a channel. And a member
/// with no avatar gets the letter rather than their generated face, which is
/// the same `fallbackAvatarUrl` gap the rest of this port has.
fn mention_suggestions(
    composer: &gpui::Entity<crate::composer::Composer>,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let (hits, at, sigil, query) = {
        let c = composer.read(cx);
        let (sigil, query) = match c.mention_query() {
            Some((sigil, query, _)) => (sigil, query),
            None => return None,
        };
        (c.mentions(), c.highlighted(), sigil, query)
    };
    if hits.is_empty() {
        return None;
    }
    let composer = composer.clone();
    let title = if sigil == '#' { "Channels" } else { "Members" };

    Some(
        div()
            .id("mention-autocomplete")
            .absolute()
            .bottom_full()
            .left_0()
            .right_0()
            .mb(px(4.0))
            .p(px(4.0))
            .max_h(px(280.0))
            .overflow_y_scroll()
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(t::NEUTRAL_6))
            .shadow_lg()
            // The heading shows before anything is typed, and goes once the
            // list is a set of hits rather than the whole thing.
            .children(query.is_empty().then(|| {
                div()
                    .pt_1()
                    .px(px(10.0))
                    .pb(px(2.0))
                    .text_size(px(11.0))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(t::NEUTRAL_9))
                    .child(title.to_uppercase())
            }))
            .children(hits.iter().enumerate().map(|(ix, hit)| {
                let composer = composer.clone();
                let picture = (hit.kind == crate::mention_bar::Kind::Member)
                    .then(|| view.avatar_url(&hit.id))
                    .flatten()
                    .and_then(|url| images::cache().get(&url));
                div()
                    .id(("mention-hit", ix as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(t::radius_md()))
                    .cursor_pointer()
                    .when(ix == at, |d| d.bg(rgb(t::NEUTRAL_4)))
                    .text_size(px(MD_BODY))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .rounded(px(12.0))
                            .overflow_hidden()
                            .bg(rgb(t::ACCENT_5))
                            .text_size(px(12.0))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(t::ACCENT_11))
                            .child(match picture {
                                Some(image) => gpui::img(image)
                                    .size_full()
                                    .object_fit(gpui::ObjectFit::Cover)
                                    .into_any_element(),
                                None => hit.glyph().into_any_element(),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(2.0))
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(t::NEUTRAL_12))
                            .child(hit.label())
                            .children(hit.tag.as_deref().map(|tag| name_tag(tag, MD_BODY))),
                    )
                    .children(hit.hint.clone().map(|hint| {
                        div()
                            .flex_none()
                            .text_size(px(12.0))
                            .text_color(rgb(t::NEUTRAL_9))
                            .child(hint)
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, window, cx| {
                            composer.update(cx, |c, cx| c.pick_mention(ix, window, cx));
                            cx.notify();
                        }),
                    )
            }))
            .into_any_element(),
    )
}

/// `EmojiAutocomplete.tsx`: the shortcode list over the composer.
/// `--gryt-neutral-2` behind a `--gryt-neutral-6` border at
/// `--gryt-radius-lg`, 4px of padding, 280px tall at most, with a row of
/// `6px 10px` at `--gryt-radius-md` and `--gryt-neutral-4` under the
/// highlighted one.
///
/// Two things are not here. Custom and server emoji, which are images at
/// `/api/emojis/img/:id` and need the emoji protocol first, so no row carries
/// the "custom" chip. And the recents list the real one shows for an empty
/// query, which has nothing to read recents from yet. `emojiQueryAt` refuses
/// a name under two characters, so the composer never asks for that list.
fn emoji_suggestions(
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let (customs, hits, at) = {
        let c = composer.read(cx);
        (c.custom_suggestions(), c.suggestions(), c.highlighted())
    };
    if customs.is_empty() && hits.is_empty() {
        return None;
    }
    let offset = customs.len();
    let composer = composer.clone();
    Some(
        div()
            .id("emoji-autocomplete")
            .absolute()
            .bottom_full()
            .left_0()
            .right_0()
            .mb(px(4.0))
            .p(px(4.0))
            .max_h(px(280.0))
            .overflow_y_scroll()
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::NEUTRAL_2))
            .border_1()
            .border_color(rgb(t::NEUTRAL_6))
            .shadow_lg()
            // This server's own, with the chip that says so.
            .children(customs.iter().enumerate().map(|(ix, hit)| {
                let composer = composer.clone();
                let picture = images::cache().get(&hit.url);
                div()
                    .id(("custom-hit", ix as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(t::radius_md()))
                    .cursor_pointer()
                    .when(ix == at, |d| d.bg(rgb(t::NEUTRAL_4)))
                    .text_size(px(MD_BODY))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .children(picture.map(|image| {
                                gpui::img(image)
                                    .size(px(24.0))
                                    .object_fit(gpui::ObjectFit::Contain)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(t::NEUTRAL_12))
                            .child(format!(":{}:", hit.name)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(t::radius_sm()))
                            .bg(rgb(t::NEUTRAL_3))
                            .text_size(px(10.0))
                            .text_color(rgb(t::NEUTRAL_9))
                            .child("custom"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, window, cx| {
                            composer.update(cx, |c, cx| c.pick_suggestion(ix, window, cx));
                            cx.notify();
                        }),
                    )
            }))
            .children(hits.iter().enumerate().map(|(ix, hit)| {
                let ix = ix + offset;
                let composer = composer.clone();
                div()
                    .id(("emoji-hit", ix as u64))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(t::radius_md()))
                    .cursor_pointer()
                    .when(ix == at, |d| d.bg(rgb(t::NEUTRAL_4)))
                    .text_size(px(MD_BODY))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .text_size(px(20.0))
                            .child(hit.emoji),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(t::NEUTRAL_12))
                            .child(format!(":{}:", hit.name)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, window, cx| {
                            composer.update(cx, |c, cx| c.pick_suggestion(ix, window, cx));
                            cx.notify();
                        }),
                    )
            }))
            .into_any_element(),
    )
}

/// `ChatEditorBar.tsx`: what is being replied to, or that a message is being
/// edited. `6px 12px` on `--gryt-neutral-4` behind a 3px left rule \u2014
/// `--gryt-accent-9` for a reply, `--gryt-warning-9` for an edit \u2014 square on
/// that side and `--gryt-radius-md` on the other, with 4px under it.
///
/// Both are cancelled with Escape, which the composer binds, and with the
/// ghost button on the right.
fn composing_banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (rule, lead, who, tail) = if view.editing.is_some() {
        (
            t::WARNING_9,
            "Editing message",
            None,
            Some("press Escape to cancel".to_string()),
        )
    } else if let Some(m) = &view.replying_to {
        let channels: Vec<(String, String)> = view
            .channels
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        (
            t::ACCENT_9,
            "Replying to",
            Some(m.who().to_string()),
            // `getReplyPreview(replyingTo, 80)`: eighty here, where the row
            // above a message gets a hundred.
            Some(reply_preview(Some(m), &channels, 80)),
        )
    } else {
        return None;
    };

    Some(
        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(6.0))
            .mb(px(4.0))
            .border_l_3()
            .border_color(rgb(rule))
            .bg(rgb(t::NEUTRAL_4))
            .rounded_r(px(t::radius_md()))
            .text_size(px(13.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .flex_1()
                    .min_w(px(0.0))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(t::MUTED))
                            .child(lead),
                    )
                    .children(who.map(|who| {
                        div()
                            .flex_none()
                            .text_size(px(t::TEXT_SM))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(who)
                    }))
                    .children(tail.map(|tail| {
                        div()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_XS))
                            .text_color(rgb(t::MUTED))
                            .child(tail)
                    })),
            )
            .child(
                div()
                    .id("cancel-composing")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.cancel_composing();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

/// `ComposerFormatBar`: shows while text is selected, at the box's top left
/// so it never jumps around.
///
/// `--gryt-neutral-4` behind a `--gryt-neutral-7` border at the pill radius,
/// 4px of padding, gap 2, with a drop shadow. A button is 30px square, its
/// glyph `--gryt-neutral-11`, and `--gryt-accent-a4` under `--gryt-accent-11`
/// when the selection already carries that format. Groups sit 4px apart
/// behind a `--gryt-neutral-6` rule.
///
/// Two gaps. There is no link field: the real bar opens one over itself to
/// type the address into, and this inserts `https://` as a placeholder with
/// the caret on it.
fn format_bar(
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use crate::format_bar::{self, Format};
    let (text, selection) = {
        let c = composer.read(cx);
        (c.text().to_string(), c.selection())
    };
    let open = !selection.is_empty();
    let v = crate::chat_motion::amount("format-bar", open, gryt_core::spring::SNAPPY);
    let (text, selection) = FORMAT_BAR.with(|g| g.hold(open.then_some((text, selection)), v))?;

    // `y: 6` to 0; the 0.94 scale is left out, since GPUI can't scale a div.
    let mut bar = div()
        .absolute()
        .bottom(px(8.0 - 6.0 * (1.0 - v)))
        .left_0()
        .opacity(v.clamp(0.0, 1.0))
        .flex()
        .items_center()
        .gap(px(2.0))
        .p(px(4.0))
        .rounded(px(t::radius_control()))
        .bg(rgb(t::NEUTRAL_4))
        .border_1()
        .border_color(rgb(t::NEUTRAL_7))
        .shadow_lg();

    for (g, group) in format_bar::GROUPS.iter().enumerate() {
        let mut row = div().flex().gap(px(2.0));
        if g > 0 {
            row = row
                .ml_1()
                .pl(px(6.0))
                .border_l_1()
                .border_color(rgb(t::NEUTRAL_6));
        }
        for format in group.iter().copied() {
            let on = format_bar::active(&text, selection.clone(), format);
            let composer = composer.clone();
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(30.0))
                    .rounded(px(t::radius_control()))
                    .when(on, |d| d.bg(rgba(0x9184ff33)))
                    .id(gpui::SharedString::from(format!("fmt-{}", format.label())))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::NEUTRAL_5)))
                    .child(icons::icon(
                        format.icon(),
                        16.0,
                        if on { t::ACCENT_11 } else { t::NEUTRAL_11 },
                    ))
                    .when(open, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, window, cx| {
                                composer.update(cx, |c, cx| c.format(format, window, cx));
                                cx.notify();
                            }),
                        )
                    }),
            );
        }
        bar = bar.child(row);
    }

    Some(
        // `.chat-editor-format-anchor`: a zero-sized box at the top left, so
        // the bar above it sits in one place rather than following the caret.
        // It's inside `.chat-editor-wrapper`, which starts after the attach button, past its 1px border.
        div()
            .absolute()
            .top(px(1.0))
            .left(px(crate::composer::PLUS_SIZE + crate::composer::PLUS_GAP + 1.0))
            .w(px(0.0))
            .h(px(0.0))
            .child(bar)
            .into_any_element(),
    )
}

thread_local! {
    static FORMAT_BAR: crate::chat_motion::Ghost<(String, std::ops::Range<usize>)> = const { crate::chat_motion::Ghost::new() };
    static TYPING: crate::chat_motion::Ghost<(String, Option<(String, String)>)> = const { crate::chat_motion::Ghost::new() };
}

/// `TypingIndicator`: above the composer, and no height at all while nobody types. Height and
/// opacity come and go over 0.15s; `2px 12px 4px`, a 16px avatar of the first typer, 13px `neutral-11`.
fn typing_line(view: &Shared) -> Option<AnyElement> {
    let now = view.typing_line().map(|label| (label, view.typing.first().cloned()));
    let v = crate::chat_motion::amount("typing-line", now.is_some(), gryt_core::spring::QUICK);
    let (label, first) = TYPING.with(|g| g.hold(now, v))?;
    let first = first.map(|(id, name)| {
        let worn = view.members.iter().find(|m| m.id == id).and_then(|m| m.worn.clone());
        crate::ui::avatar_for(&name, worn.as_deref(), None, 16.0).flex_none()
    });
    let full = crate::probe::bounds("typing-line").map_or(22.0, |b| f32::from(b.size.height));
    let line = div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .pt(px(2.0))
        .px(px(12.0))
        .pb(px(4.0))
        .child(crate::probe::probe("typing-line"))
        .children(first)
        .child(div().text_size(px(13.0)).text_color(rgb(t::NEUTRAL_11)).child(label));
    Some(div().flex_none().overflow_hidden().h(px(full * v.clamp(0.0, 1.0))).opacity(v.clamp(0.0, 1.0)).child(line).into_any_element())
}

#[allow(clippy::too_many_arguments)]
/// `ChatView`'s root: a `--gryt-neutral-3` card at `--gryt-radius-lg`, with
/// the `flex min-w-0 grow flex-col p-3` column inside.
fn card() -> gpui::Stateful<gpui::Div> {
    div()
        .id("conversation")
        .role(gpui::Role::Main)
        .aria_label("Conversation")
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .p_3()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::NEUTRAL_3))
}

/// ChatView's `muteLine`, over the composer while a server mute holds.
fn mute_line(view: &Shared) -> Option<AnyElement> {
    let now = crate::now_ms();
    let mute = view.text_mutes.mute_for(&view.host, now as f64)?;
    let at = mute.until.map(|u| crate::mute_lifts_at(u as i64, now));
    Some(
        div()
            .mb(px(6.0))
            .flex()
            .items_start()
            .gap(px(6.0))
            .px_1()
            .text_size(px(t::TEXT_XS))
            .line_height(px(t::TEXT_XS * 1.375))
            .text_color(rgb(t::NEUTRAL_11))
            .child(div().flex_none().mt(px(1.0)).child(icons::icon(icons::PROHIBIT_FILL, 13.0, t::NEUTRAL_11)))
            .child(gryt_core::text_mute::mute_line(at.as_deref()))
            .into_any_element(),
    )
}

/// `LocalHistoryProblem`, compact, above a DM's composer. Try again never deletes anything.
fn local_history_line(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::mls_notice as mn;
    view.dm_open.as_ref().filter(|_| view.dm_archive_failed && view.panel == crate::Panel::Messages)?;
    let job = |job: fn() -> crate::mls_desktop::Job| {
        cx.listener(move |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut Window, _: &mut Context<Client>| {
            if let Some(mls) = this.shared.lock().expect("ui state").mls.clone() {
                let _ = mls.send(job());
            }
        })
    };
    let retry = crate::ui::button("history-retry", crate::ui::Tone::Neutral, crate::ui::Size::XSmall).child("Try again").on_mouse_down(MouseButton::Left, job(|| crate::mls_desktop::Job::RetryArchive));
    let clear = crate::ui::button("history-clear", crate::ui::Tone::Danger, crate::ui::Size::XSmall).child(mn::CLEAR_LOCAL_HISTORY).on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, _, _, cx| {
            this.shared.lock().expect("ui state").clear_history_confirm = true;
            cx.notify();
        }),
    );
    Some(
        div()
            .mb(px(6.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px_1()
            .text_size(px(t::TEXT_XS))
            .line_height(px(t::TEXT_XS * 1.375))
            .text_color(rgb(t::NEUTRAL_11))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.0))
                    .child(div().flex_none().mt(px(1.0)).child(icons::icon(icons::WARNING_FILL, 13.0, t::WARNING_11)))
                    .child(format!("{} Until then, you can't send messages here. Nothing has been deleted.", mn::LOCAL_HISTORY_PROBLEM)),
            )
            .child(div().flex().flex_wrap().gap_2().child(retry).child(clear))
            .into_any_element(),
    )
}

/// `ConfirmDialog` for clearing local history, which can't be undone.
pub fn clear_history_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::mls_notice as mn;
    if !view.clear_history_confirm {
        return None;
    }
    let on_confirm = cx.listener(|this, _, _, cx| {
        let mut st = this.shared.lock().expect("ui state");
        st.clear_history_confirm = false;
        if let Some(mls) = st.mls.clone() {
            let _ = mls.send(crate::mls_desktop::Job::ClearArchive);
        }
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").clear_history_confirm = false;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("clear-history-confirm", mn::CLEAR_CONFIRM_TITLE, "Clear local history", Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(mn::CLEAR_CONFIRM_TEXT).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

/// `MlsNoticeLine`: what MLS says about the open DM, above the composer, with its button.
fn mls_notice_line(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::mls_notice::{self as mn, Action, Lost};
    let id = view.dm_open.as_ref().filter(|_| view.panel == crate::Panel::Messages && view.mls.is_some())?;
    let mut problems = view.dm_problems.get(id).cloned().unwrap_or_default();
    if view.dm_device_removed {
        problems.lost = Some(Lost::DeviceRemoved);
    }
    let peer = open_dm_title(view).unwrap_or_else(|| "them".into());
    // shortcut: guests only, so a removed device is set up again from the recovery words.
    let other = dm_peer(view);
    let key_changed = other.as_ref().and_then(|o| view.key_states.get(o)).is_some_and(|k| matches!(k.decision, gryt_core::peer_pins::Decision::Changed { .. }));
    let text = mn::notice(None, &problems, &peer, key_changed, false)?;
    let buttons = mn::actions(&problems, &peer, key_changed).into_iter().enumerate().map(|(i, (label, action))| {
        let (conversation_id, name, other) = (id.clone(), peer.clone(), other.clone());
        crate::ui::button(("mls-notice-action", i), if i == 0 { crate::ui::Tone::Primary } else { crate::ui::Tone::Neutral }, crate::ui::Size::XSmall)
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                let mut st = this.shared.lock().expect("ui state");
                match action {
                    Action::Ask => {
                        if let Some(mls) = st.mls.clone() {
                            let _ = mls.send(crate::mls_desktop::Job::RequestAdd { conversation_id: conversation_id.clone() });
                        }
                    }
                    Action::RemoveDevices => st.user_settings = Some("devices".into()),
                    Action::Compare => {
                        drop(st);
                        if let Some(o) = &other {
                            crate::compare_codes::open(this, o, &name);
                        }
                        cx.notify();
                        return;
                    }
                    Action::AskCopy => {
                        if let Some(mls) = st.mls.clone() {
                            let _ = mls.send(crate::mls_desktop::Job::AskCopy { conversation_id: conversation_id.clone(), name: name.clone() });
                        }
                    }
                }
                cx.notify();
            }))
    });
    Some(
        div()
            .mb(px(6.0))
            .flex()
            .items_start()
            .gap(px(6.0))
            .px_1()
            .text_size(px(t::TEXT_XS))
            .line_height(px(t::TEXT_XS * 1.375))
            .text_color(rgb(t::NEUTRAL_11))
            .child(div().flex_none().mt(px(1.0)).child(icons::icon(icons::INFO_FILL, 13.0, t::NEUTRAL_11)))
            .child(div().flex().flex_col().gap_2().min_w(px(0.0)).child(text).child(div().flex().flex_wrap().gap_2().children(buttons)))
            .into_any_element(),
    )
}

/// The thread box's placeholder and lock: "Reply to thread…" where the channel takes posts, and
/// shut by a mute as the channel's is.
pub fn set_thread_placeholder(view: &Shared, composer: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) {
    let Some(open) = view.thread.as_ref() else { return };
    let channel = view.channels.iter().find(|c| c.id == open.thread.conversation_id);
    let answers = channel.map(|c| &c.answers);
    let may_post = gryt_core::permissions::can_in(answers, |p| view.can(p), "send_messages");
    let may_send = may_post && view.text_mutes.mute_for(&view.host, crate::now_ms() as f64).is_none();
    let text = if may_post { gryt_core::chat_view::THREAD_PLACEHOLDER } else { gryt_core::chat_view::READ_ONLY_LINE };
    let current = composer.read(cx);
    if current.placeholder() != text || current.disabled() == may_send {
        composer.update(cx, |c, cx| {
            c.set_placeholder(text);
            c.set_disabled(!may_send);
            cx.notify();
        });
    }
}

/// `placeholderFor`, pushed into the composer when it changes.
fn set_placeholder(
    view: &Shared,
    channel: Option<&crate::ChannelRow>,
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) {
    let name = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let offline = gryt_core::chat_view::connection_line(false, view.failed, &name);
    // A mute is on top of the channel's answer, and server-wide.
    let may_send = view.may_here("send_messages") && view.text_mutes.mute_for(&view.host, crate::now_ms() as f64).is_none();
    let may_read = view.may_here("read_messages");
    let dm = open_dm_title(view);
    let channel_name = dm.clone().or_else(|| channel.map(|c| crate::emoji::shortcodes(&c.name).into_owned()));
    let state = gryt_core::chat_view::Placeholder {
        offline_line: offline.as_deref(),
        voice_text_hidden: false,
        may_read,
        may_send,
        wait_seconds: view.rate_limited_until.map_or(0, |until| ((until - crate::now_ms()).max(0) as f64 / 1000.0).ceil() as u32),
        channel_name: channel_name.as_deref(),
        dm: dm.is_some(),
        in_clear: false,
    };
    let text = gryt_core::chat_view::placeholder_for(&state);
    let disabled = gryt_core::chat_view::editor_disabled(&state, false);
    let current = composer.read(cx);
    if current.placeholder() != text.as_str() || current.disabled() != disabled {
        composer.update(cx, |c, cx| {
            c.set_placeholder(text);
            c.set_disabled(disabled);
            cx.notify();
        });
    }
}

pub fn pane(
    view: &Shared,
    composer: &gpui::Entity<crate::composer::Composer>,
    topic_title: &gpui::Entity<crate::composer::Composer>,
    topic_body: &gpui::Entity<crate::composer::Composer>,
    list: gpui::ListState,
    new_below: u64,
    cx: &mut Context<Client>,
) -> AnyElement {
    let empty = view.messages.is_empty();
    // A forum channel lists topics where a chat channel has a stream. An open DM is neither.
    let channel = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref())
        .filter(|_| open_dm_title(view).is_none());
    let forum = channel.is_some_and(|c| c.layout.as_deref() == Some("forum"));
    let palette = channel.map(|c| c.forum_tags.clone()).unwrap_or_default();
    if forum {
        let may_post = view.may_here("send_messages");
        return card()
            .children(crate::notices::banner(view, cx))
            .children(crate::plan_mode::banner(view, cx))
            .child(header(view, cx))
            .children(crate::server_notice::panel(view, cx))
            .child(crate::forum::view(view, &palette, crate::now_ms(), may_post, cx))
            .children(crate::forum::composer(view, &palette, topic_title, topic_body, cx))
            .into_any_element();
    }
    set_placeholder(view, channel, composer, cx);
    card()
        // `SecurityNoticeBanner`: Gryt talking about the server, so it sits
        // above the server's own view.
        .children(crate::notices::banner(view, cx))
        .children(crate::plan_mode::banner(view, cx))
        .child(header(view, cx))
        .children(crate::server_notice::panel(view, cx))
        .child(if !view.exhausted && !empty {
            div()
                .id("older")
                .flex()
                .items_center()
                .justify_center()
                .h(px(26.0))
                .cursor_pointer()
                // `ChatView.tsx` draws this as `text-xs text-gryt-muted` in
                // a `py-2` row, with its own copy.
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(if view.loading_older {
                            "Loading older messages..."
                        } else {
                            "Load older messages"
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.load_older();
                        cx.notify();
                    }),
                )
                .into_any_element()
        } else {
            div().h(px(0.0)).into_any_element()
        })
        .child(if empty {
            div()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .pb_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_4()
                        .map(|d| match open_dm_title(view).is_none().then(|| crate::cloud_away::welcome(view, cx)).flatten() {
                            Some(greeting) => d.child(greeting),
                            None => d.child(welcome(view)).children(open_dm_title(view).is_none().then(|| crate::discord_link::offer(view, cx)).flatten()),
                        }),
                )
                .into_any_element()
        } else {
            if let Some(first) = view.messages.first() {
                crate::ui::messages_shown(&first.conversation_id, view.messages.iter().map(|m| m.message_id.as_str()));
            }
            let bar = crate::ui::list_scrollbar(&list);
            let room = if bar.is_some() { crate::ui::SCROLLBAR } else { 0.0 };
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    gpui::list(
                        list,
                        cx.processor(|this, ix: usize, _window, cx| {
                            let view = crate::shown(this.shared.lock().expect("ui state").clone());
                            let actions = this.actions.clone();
                            let drawn = row(ix, &view, &actions, cx);
                            match view.messages.get(ix) {
                                Some(m) => crate::ui::message_enters(&m.conversation_id, &m.message_id, view.messages.len() - ix, drawn),
                                None => drawn,
                            }
                        }),
                    )
                    .flex_1()
                    // `::-webkit-scrollbar` takes its 6px from the content once there's something to scroll.
                    .pr(px(room)),
                )
                .children(bar)
                .into_any_element()
        })
        .children(jump_to_present(new_below, view.present.is_some(), cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                // `.chat-scroll-container` ends 12px above the composer.
                .pt_3()
                .children(composing_banner(view, cx))
                .children(mute_line(view))
                .children(local_history_line(view, cx))
                .children(mls_notice_line(view, cx).filter(|_| !view.dm_archive_failed))
                .children(crate::storage_full::banner(view, cx))
                // `TypingIndicator`: above the composer, and no height at all while nobody types.
                // `2px 12px 4px`, a 16px avatar of the first typer, 13px `--gryt-neutral-11`.
                .children(typing_line(view))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .child(crate::probe::probe("composer"))
                        .child(composer.clone())
                        .children(emoji_suggestions(composer, cx))
                        // One list at a time: a `#` or an `@` at the caret
                        // closes the shortcode one, which is what
                        // `updateQueries` does by asking in that order.
                        .children(mention_suggestions(composer, view, cx))
                        // `ComposerFormatBar` anchors to the box's top left,
                        // so it goes in the same relative wrapper.
                        .children(format_bar(composer, cx)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod gallery_tests {
    use super::{gallery_at, message_gallery};

    #[test]
    fn the_lightbox_pages_through_the_message_pictures_and_videos() {
        let files: Vec<gryt_core::protocol::Attachment> = serde_json::from_value(serde_json::json!([
            {"fileId": "a", "mime": "image/png"},
            {"fileId": "notes", "mime": "text/plain"},
            {"fileId": "clip", "mime": "video/mp4"},
            {"fileId": "b", "mime": "image/webp"},
            {"fileId": "busy", "mime": "image/png", "processing": true},
            {"fileId": "c", "mime": "image/jpeg"},
        ]))
        .unwrap();
        let gallery = message_gallery(&files, true);
        assert_eq!(gallery, ["a", "clip", "b", "c"]);
        assert_eq!(gallery_at(&gallery, "b"), (vec!["a".to_string(), "clip".into(), "b".into(), "c".into()], 2));
        // Left out of the gallery, so it opens on its own.
        assert_eq!(gallery_at(&gallery, "busy"), (vec!["busy".to_string()], 0));
        assert!(message_gallery(&files, false).is_empty());
    }
}

#[cfg(test)]
mod pill_tests {
    use super::{pill_band, pill_rows};

    #[test]
    fn a_pill_on_one_row_spans_its_text() {
        let stops = [(0, 40.0, 100.0), (1, 48.0, 100.0), (2, 61.0, 100.0)];
        assert_eq!(pill_rows(&stops, 10.0), vec![(40.0, 61.0, 100.0)]);
    }

    #[test]
    fn a_wrapped_pill_starts_its_second_row_at_the_left_edge() {
        // The wrap's own index reports the end of the first row, as GPUI's layout does.
        let stops = [(0, 300.0, 100.0), (1, 312.0, 100.0), (2, 330.0, 100.0), (3, 9.0, 122.0), (4, 20.0, 122.0)];
        assert_eq!(pill_rows(&stops, 0.0), vec![(300.0, 330.0, 100.0), (0.0, 20.0, 122.0)]);
        assert!(pill_rows(&[(0, 5.0, 1.0)], 0.0).is_empty(), "nothing to cover");
    }

    #[test]
    fn the_band_is_the_content_area_centred_in_the_line_box() {
        let (top, height) = pill_band(0.0, 22.0, 16.0);
        assert!((height - 16.752).abs() < 1e-3);
        assert!((top - ((22.0 - 16.752) / 2.0 + 16.0 * crate::theme::TEXT_LIFT_EM)).abs() < 1e-3);
    }
}
