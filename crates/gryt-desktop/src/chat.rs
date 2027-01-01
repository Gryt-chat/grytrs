use gpui::{
    div, img, prelude::*, px, AnyElement, Context, InteractiveText, MouseButton,
    StyledText, Window,
};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::protocol::Message;

use crate::icons;
use crate::images;
use crate::previews;
use crate::markdown::{self, Kind};

const MD_BODY: f32 = 16.0;
pub(crate) mod bubbles;
pub(crate) mod imessage;
use crate::theme as t;
use gryt_core::webhook_cards;
use gryt_core::lang::{msg, tr};
use gryt_core::{trf, trn};
use crate::{clock, Client, Panel, Shared};

fn avatar(m: &Message, view: &Shared, size: f32, cx: &mut Context<Client>) -> AnyElement {
    avatar_keyed(m, view, size, format!("chat-avatar:{}", m.message_id), cx)
}

fn avatar_keyed(m: &Message, view: &Shared, size: f32, key: String, cx: &mut Context<Client>) -> AnyElement {
    let member = m.sender_id.as_deref().and_then(|id| view.members.iter().find(|r| r.id == id));
    let file = member.and_then(|r| r.avatar.clone()).or_else(|| m.sender_avatar_file_id.clone()).unwrap_or_default();
    let picture = view.file_url(&file, true).and_then(|url| images::cache().get(&url));
    let name = member.map(|r| r.name.clone()).or_else(|| m.sender_nickname.clone()).unwrap_or_default();
    if webhook_cards::from_webhook(m.sender_id.as_deref()) {
        let frame = crate::ui::avatar_frame(size);
        return match picture {
            Some(image) => frame.child(gpui::img(image).size(px(size)).rounded(px(t::radius_full()))),
            None => frame.child(t::initial(&name)),
        }
        .into_any_element();
    }
    let moving = member.filter(|_| crate::chat_motion::hovered(&row_key(&m.message_id))).and_then(|r| crate::member_card::moving_face(view, r, picture.clone()));
    let face = match moving {
        Some(face) => crate::ui::avatar_frame(size).child(face),
        None => crate::ui::avatar_for(&name, member.and_then(|r| r.worn.as_deref()), picture, size),
    };
    let Some(id) = member.map(|r| r.id.clone()) else { return face.into_any_element() };
    div()
        .id(gpui::SharedString::from(key.clone()))
        .relative()
        .flex_none()
        .cursor_pointer()
        .child(crate::probe::probe(key.clone()))
        .child(face)
        .stop_press().on_release(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_card_from(&id, &key);
            cx.notify();
        }))
        .into_any_element()
}

// A sender's name opens their card, like their avatar; non-members stay plain text.
fn name_link(m: &Message, view: &Shared, key: String, name: gpui::Div, cx: &mut Context<Client>) -> AnyElement {
    let Some(id) = m.sender_id.clone().filter(|id| view.members.iter().any(|r| &r.id == id)) else { return name.into_any_element() };
    name.id(gpui::SharedString::from(key.clone()))
        .relative()
        .cursor_pointer()
        .hover(|d| d.underline())
        .child(crate::probe::probe(key.clone()))
        .stop_press().on_release(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.toggle_card_from(&id, &key);
            cx.notify();
        }))
        .into_any_element()
}

const AVATAR: f32 = 51.0;
const COLUMN: f32 = 63.0;

// Above the header: a line curls from the avatar to the quoted author; the row jumps, their name and face open the card.
fn reply_row(m: &Message, page: &[Message], channels: &[(String, String)], view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = m.reply_to.clone()?;
    let quoted = page.iter().find(|q| q.message_id == id);
    let row_h = 22.0;
    let spine = div()
        .absolute()
        .left(px(AVATAR / 2.0 - 1.0))
        .top(px(row_h / 2.0))
        .w(px(COLUMN - AVATAR / 2.0 - 5.0))
        .h(px(row_h / 2.0 + 4.0))
        .border_l_2()
        .border_t_2()
        .rounded_tl(px((t::radius_sm() * 0.75).min(row_h / 2.0 + 4.0)))
        .border_color(rgb(t::NEUTRAL_7));
    let excerpt = div()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .text_color(rgb(t::NEUTRAL_11))
        .group_hover("reply-row", |d| d.text_color(rgb(t::NEUTRAL_12)))
        .when(quoted.is_none(), |d| d.italic().font_family(t::font_body_italic()))
        .child(reply_preview(quoted, channels, 160));
    Some(
        div()
            .id(gpui::SharedString::from(format!("reply-row-{}", m.message_id)))
            .group("reply-row")
            .relative()
            .flex()
            .items_center()
            .gap(px(4.0))
            .h(px(row_h))
            .mb(px(4.0))
            .pl(px(COLUMN))
            .text_size(px(13.0))
            .cursor_pointer()
            .child(spine)
            .when_some(quoted, |d, q| {
                let colour = role_colour(view, q.sender_id.as_deref()).unwrap_or(t::NEUTRAL_12);
                let name = div().flex_none().font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(colour)).child(q.who().to_string());
                d.child(avatar_keyed(q, view, 16.0, format!("reply-avatar:{}", m.message_id), cx))
                    .child(name_link(q, view, format!("reply-name:{}", m.message_id), name, cx))
            })
            .child(excerpt)
            .on_release(cx.listener(move |this, _, _, cx| {
                this.jump_to_message(&id);
                cx.notify();
            }))
            .into_any_element(),
    )
}

fn body_px(system: bool) -> f32 {
    match (t::cupertino(), system) {
        (false, _) => crate::display::chat_font(),
        (true, true) => imessage::CAPTION,
        (true, false) => imessage::body(),
    }
}

fn leading() -> gpui::DefiniteLength {
    gpui::relative(if t::cupertino() { imessage::leading() } else { 1.5 })
}

pub(crate) fn block(
    ix: usize,
    b: usize,
    blk: &markdown::Block,
    message: &str,
    colour: gpui::Rgba,
    // Set inside a coloured bubble, where everything is drawn in its one ink.
    code: Option<gpui::Hsla>,
    em: f32,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    large: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let inked = code.is_some();
    let size = match blk.kind {
        Kind::Heading(1) => em * 1.4,
        Kind::Heading(2) => em * 1.2,
        Kind::Heading(_) => em * 1.1,
        Kind::Code => em * 0.85,
        _ => em,
    };
    match blk.kind {
        Kind::Rule => {
            return div().w_full().h(px(1.0)).bg(rgb(t::NEUTRAL_6)).into_any_element();
        }
        Kind::Table => return table(ix, b, blk, message, actions, em, inked.then_some(colour)),
        Kind::Image => {
            let src = blk.line.text.clone();
            let Some(image) = images::cache().get(&src) else { return div().into_any_element() };
            let (w, h) = if large { (620.0, 480.0) } else { (420.0, 300.0) };
            return div()
                .id(gpui::SharedString::from(format!("md-image-{message}-{ix}-{b}")))
                .max_w(px(w))
                .cursor_pointer()
                .child(img(image).max_w(px(w)).max_h(px(h)).rounded(px(t::radius_md())))
                .stop_press().on_release(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&src);
                })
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
        .text_color(colour)
        .when(matches!(blk.kind, Kind::Body | Kind::Quote | Kind::Bullet), |d| d.line_height(leading()))
        .when(matches!(blk.kind, Kind::Heading(_)), |d| d.line_height(gpui::relative(1.3)));
    row = match blk.kind {
        Kind::Heading(1) | Kind::Heading(2) => row.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD),
        Kind::Heading(_) => row.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD),
        _ => row,
    };

    match blk.kind {
        Kind::Code => div()
            .w_full()
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(t::radius_md()))
            .when(!inked, |d| d.bg(rgb(t::NEUTRAL_2)).border_1().border_color(rgb(t::NEUTRAL_5)))
            .when_some(code, |d, fill| d.my(px(2.0)).bg(fill))
            .font_family(t::font_mono())
            .child(row.child(body))
            .into_any_element(),
        Kind::Quote => div()
            .flex()
            .child(div().w(px(3.0)).flex_none().bg(if inked { colour } else { rgb(t::ACCENT_11) }))
            .child(
                div()
                    .pl_3()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(row.text_color(if inked { colour } else { rgb(t::NEUTRAL_11) }).child(body)),
            )
            .into_any_element(),
        Kind::Bullet => div()
            .flex()
            .pl(px(20.0))
            .child(
                div()
                    .flex_none()
                    .w(px(12.0))
                    .ml(px(-12.0))
                    .text_size(px(em))
                    .text_color(if inked { colour } else { rgb(t::NEUTRAL_12) })
                    .child("\u{2022}"),
            )
            .child(row.flex_1().min_w(px(0.0)).child(body))
            .into_any_element(),
        Kind::Heading(_) => row.child(body).into_any_element(),
        Kind::Body | Kind::Rule | Kind::Table | Kind::Image => row.child(body).into_any_element(),
    }
}

fn table(
    ix: usize,
    b: usize,
    blk: &markdown::Block,
    message: &str,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    em: f32,
    ink: Option<gpui::Rgba>,
) -> AnyElement {
    let line = ink.map_or_else(|| rgb(t::NEUTRAL_6).into(), |c| gpui::Hsla::from(c).opacity(0.35));
    let width = blk.cells.first().map_or(0, Vec::len);
    let mut grid = div()
        .flex()
        .max_w_full()
        .border_1()
        .border_color(line)
        .text_size(px(em * 0.9))
        .text_color(ink.unwrap_or_else(|| rgb(t::NEUTRAL_12)));
    for c in 0..width {
        let mut column = div().flex().flex_col().flex_none().when(c > 0, |d| d.border_l_1().border_color(line));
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
                    .when(r > 0, |d| d.border_t_1().border_color(line))
                    .when(head && ink.is_none(), |d| d.bg(rgb(t::NEUTRAL_3)))
                    .child(line_element(id, cell, head.then_some(t::font_body_semibold()), message, actions)),
            );
        }
        grid = grid.child(column);
    }
    grid.into_any_element()
}

struct Pills {
    child: AnyElement,
    layout: gpui::TextLayout,
    pills: Vec<(std::ops::Range<usize>, gpui::Hsla)>,
    emoji: Vec<(std::ops::Range<usize>, String)>,
    emoji_em: f32,
    pad: f32,
    radius: f32,
    anchors: Vec<(std::ops::Range<usize>, String)>,
    still: bool,
}

// Plain UI text otherwise falls back to the system emoji font, which has no flags on Windows.
pub(crate) fn with_emoji(text: &str) -> AnyElement {
    let Some(line) = markdown::parse_with(text, &markdown::Ctx::default()).into_iter().next().map(|b| b.line).filter(|l| !l.emoji.is_empty()) else {
        return gpui::SharedString::from(text.to_string()).into_any_element();
    };
    let styled = gpui::StyledText::new(line.text.clone()).with_highlights(line.highlights.clone());
    let layout = styled.layout().clone();
    Pills { child: styled.into_any_element(), layout, pills: Vec::new(), emoji: line.emoji, emoji_em: 1.4, pad: 2.0, radius: t::radius_sm(), anchors: Vec::new(), still: false }.into_any_element()
}

// A channel's name with this server's emojis drawn in it. They stand still unless `moves`.
pub(crate) fn channel_name(name: &str, base: &str, moves: bool) -> AnyElement {
    let text = channel_text(name, &if name.matches(':').count() > 1 { crate::custom_emoji::cache().get(base) } else { Vec::new() });
    let ctx = markdown::Ctx { server_base: base, ..Default::default() };
    let line = text.1.then(|| markdown::parse_with(&text.0, &ctx).into_iter().next().map(|b| b.line)).flatten().filter(|l| !l.emoji.is_empty());
    let Some(line) = line else { return gpui::SharedString::from(text.0).into_any_element() };
    let styled = gpui::StyledText::new(line.text.clone()).with_highlights(line.highlights.clone());
    let layout = styled.layout().clone();
    Pills { child: styled.into_any_element(), layout, pills: Vec::new(), emoji: line.emoji, emoji_em: 1.25, pad: 2.0, radius: t::radius_sm(), anchors: Vec::new(), still: !moves }.into_any_element()
}

// Shortcodes become emoji, except where the server has its own emoji by that name. Also says whether it had any.
fn channel_text(name: &str, customs: &[crate::custom_emoji::Custom]) -> (String, bool) {
    let (mut out, mut rest, mut any) = (String::new(), name, false);
    while let Some((at, token)) = customs.iter().map(|c| format!(":{}:", c.name)).filter_map(|k| Some((rest.find(&k)?, k))).min_by_key(|x| x.0) {
        out.push_str(&crate::emoji::shortcodes(&rest[..at]));
        out.push_str(&token);
        rest = &rest[at + token.len()..];
        any = true;
    }
    out.push_str(&crate::emoji::shortcodes(rest));
    (out, any)
}

pub(crate) fn marked(text: String, marks: Vec<(std::ops::Range<usize>, gpui::Hsla)>, ink: gpui::Hsla, pad: f32, radius: f32) -> AnyElement {
    let styled = gpui::StyledText::new(text).with_highlights(marks.iter().map(|(r, _)| (r.clone(), gpui::HighlightStyle { color: Some(ink), ..Default::default() })));
    let layout = styled.layout().clone();
    Pills { child: styled.into_any_element(), layout, pills: marks, emoji: Vec::new(), emoji_em: 1.4, pad, radius, anchors: Vec::new(), still: false }.into_any_element()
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
        for (range, key) in &self.anchors {
            let (Some(a), Some(b)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else { continue };
            let right = if a.y == b.y { b.x } else { a.x + px(1.0) };
            crate::probe::record(key, gpui::Bounds::from_corners(a, gpui::point(right, a.y + layout.line_height())));
        }
        self.child.paint(window, cx);
        struct Placed {
            range: std::ops::Range<usize>,
            row: f32,
            x0: f32,
            x1: f32,
            top: f32,
            side: f32,
            wide: f32,
            picture: Option<std::sync::Arc<gpui::RenderImage>>,
        }
        let placed: Vec<Placed> = self
            .emoji
            .iter()
            .filter_map(|(range, url)| {
                let font = f32::from(layout.line_layout_for_index(range.start)?.font_size());
                let (mut a, b) = (layout.position_for_index(range.start)?, layout.position_for_index(range.end)?);
                // One that wraps starts its row, where the index before it still says the end of the last row.
                if a.y != b.y {
                    a = gpui::point(px(left), b.y);
                }
                let side = font * self.emoji_em;
                let picture = emoji_picture(url, cx);
                let wide = picture.as_ref().map_or(side, |p| side * p.size(0).width.0 as f32 / (p.size(0).height.0 as f32).max(1.0));
                let top = f32::from(a.y) + (f32::from(layout.line_height()) - side) / 2.0 + font * t::TEXT_LIFT_EM;
                Some(Placed { range: range.clone(), row: f32::from(a.y), x0: f32::from(a.x), x1: f32::from(b.x), top, side, wide, picture })
            })
            .collect();
        // Emoji sent with nothing between them touch; a run starts where its first emoji alone would.
        let mut i = 0;
        while i < placed.len() {
            let mut j = i + 1;
            while j < placed.len() && placed[j].range.start == placed[j - 1].range.end && placed[j].row == placed[i].row {
                j += 1;
            }
            let run = &placed[i..j];
            let mut x = (run[0].x0 + run[0].x1 - run[0].wide) / 2.0;
            for p in run {
                let bounds = gpui::Bounds::new(gpui::point(px(x), px(p.top)), gpui::size(px(p.wide), px(p.side)));
                if p.picture.is_none() {
                    window.paint_quad(gpui::fill(bounds, rgb(t::NEUTRAL_4)).corner_radii(px(p.side / 2.0)));
                }
                if let Some(picture) = &p.picture {
                    let _ = window.paint_image(bounds, bounds, gpui::Corners::default(), picture.clone(), if self.still { 0 } else { crate::emoji_motion::frame(picture, window) }, false);
                }
                x += p.wide;
            }
            i = j;
        }
    }
}

// Decoding to frames costs a few ms per emoji, so it runs off the UI thread; None until it lands.
pub(crate) fn emoji_picture(url: &str, cx: &mut gpui::App) -> Option<std::sync::Arc<gpui::RenderImage>> {
    type Frames = std::collections::HashMap<String, Option<Option<std::sync::Arc<gpui::RenderImage>>>>;
    static HELD: std::sync::Mutex<Option<Frames>> = std::sync::Mutex::new(None);
    let mut held = HELD.lock().expect("emoji frames");
    let held = held.get_or_insert_with(Default::default);
    if let Some(state) = held.get(url) {
        return state.clone().flatten();
    }
    let image = images::cache().get(url)?;
    held.insert(url.to_string(), None);
    let (url, svg) = (url.to_string(), cx.svg_renderer());
    cx.background_executor()
        .spawn(async move {
            let frames = image.to_image_data(svg).ok();
            HELD.lock().expect("emoji frames").get_or_insert_with(Default::default).insert(url, Some(frames));
            crate::wake();
        })
        .detach();
    None
}

pub(crate) fn pill_rows(stops: &[(usize, f32, f32)], left: f32) -> Vec<(f32, f32, f32)> {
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

fn pill_band(row_top: f32, line_height: f32, font: f32) -> (f32, f32) {
    let height = font * (796.0 + 251.0) / 1000.0;
    (row_top + (line_height - height) / 2.0 + font * t::TEXT_LIFT_EM, height)
}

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

// Compact's time and name in mini mode, at the start of the first line so the text wraps back under them, as the web's float does.
fn led(line: &markdown::Line, time: &str, name: &str, colour: u32, member: Option<&str>) -> markdown::Line {
    let lead = format!("{time} {name} ");
    let n = lead.len();
    let name_at = time.len() + 1..time.len() + 1 + name.len();
    let shift = |r: &std::ops::Range<usize>| r.start + n..r.end + n;
    let style = |size: f32, colour: u32, gap: f32| gpui::HighlightStyle {
        font_size: Some(px(size)),
        color: Some(rgb(colour).into()),
        letter_spacing: (gap > 0.0).then(|| px(gap)),
        ..Default::default()
    };
    let mut out = markdown::Line { text: lead + &line.text, ..Default::default() };
    out.highlights = vec![
        (0..time.len(), style(11.0, t::NEUTRAL_9, 0.0)),
        (time.len()..name_at.start, style(11.0, t::NEUTRAL_9, 3.0)),
        (name_at.clone(), gpui::HighlightStyle { font_weight: Some(gpui::FontWeight::BOLD), ..style(t::TEXT_SM, colour, 0.0) }),
        (name_at.end..n, style(t::TEXT_SM, colour, 4.0)),
    ];
    out.highlights.extend(line.highlights.iter().map(|(r, h)| (shift(r), *h)));
    out.links = member.map(|id| (name_at.clone(), format!("mention:{id}"))).into_iter().chain(line.links.iter().map(|(r, l)| (shift(r), l.clone()))).collect();
    out.faces = std::iter::once((name_at.clone(), t::font_body_bold())).chain(line.faces.iter().map(|(r, f)| (shift(r), *f))).collect();
    out.weights = std::iter::once((name_at, true, false)).chain(line.weights.iter().map(|(r, b, i)| (shift(r), *b, *i))).collect();
    out.pills = line.pills.iter().map(|(r, c)| (shift(r), *c)).collect();
    out.emoji = line.emoji.iter().map(|(r, e)| (shift(r), e.clone())).collect();
    out
}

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
    let element = if line.pills.is_empty() && line.emoji.is_empty() && !line.links.iter().any(|(_, href)| href.starts_with("mention:")) {
        element
    } else {
        let anchors = line.links.iter().filter(|(_, href)| href.starts_with("mention:")).map(|(r, _)| (r.clone(), pill_key(message, id, r.start))).collect();
        Pills { child: element, layout: layout.clone(), pills: line.pills.clone(), emoji: line.emoji.clone(), emoji_em, pad: 4.0, radius: t::radius_sm(), anchors, still: false }.into_any_element()
    };
    crate::text_select::selectable(element, layout, message, id)
}

fn pill_key(message: &str, line: u64, at: usize) -> String {
    format!("pill:{message}:{line}:{at}")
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
        let targets: Vec<(String, String, usize)> = line.links.iter().map(|(r, href)| (line.text.get(r.clone()).unwrap_or_default().to_string(), href.clone(), r.start)).collect();
        let actions = actions.clone();
        let message = message.to_string();
        crate::ui::lift(InteractiveText::new(("link", id), text)
            .on_click(
                line.links.iter().map(|(r, _)| r.clone()).collect(),
                move |hit, window, cx| {
                    cx.stop_propagation();
                    let Some((label, url, at)) = targets.get(hit) else { return };
                    if let Some(n) = url.strip_prefix("blur:") {
                        let _ = actions.send(crate::debug::Request::Reveal {
                            message: message.clone(),
                            at: n.parse().unwrap_or(0),
                        });
                        window.refresh();
                        return;
                    }
                    match gryt_core::mentions::target(url) {
                        Some(gryt_core::mentions::Target::Channel { id, host }) => {
                            let _ = actions.send(match host {
                                Some(host) => crate::debug::Request::OpenOn { host, id },
                                None => crate::debug::Request::Open(id),
                            });
                            window.refresh();
                            return;
                        }
                        Some(gryt_core::mentions::Target::User(member)) => {
                            let _ = actions.send(crate::debug::Request::MentionCard { member, anchor: pill_key(&message, id, *at) });
                            window.refresh();
                            return;
                        }
                        Some(_) => return,
                        None => {}
                    }
                    if gryt_core::links::hides_target(label, url) {
                        crate::confirm_dialog::open_link(url);
                    } else if gryt_core::links::safe_href(url) {
                        cx.open_url(url);
                    }
                },
            ))
            .into_any_element()
    }
}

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

const SQUARE: f32 = 180.0;
const GRID_GAP: f32 = 4.0;
const SHOWN: usize = 8;

fn failed_picture(id: impl Into<gpui::ElementId>, url: &str, (w, h): (f32, f32), message: String, file: String, cx: &mut Context<Client>) -> AnyElement {
    let url = url.to_string();
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(tr("Image didn\u{2019}t load. Try again"))
        .flex()
        .flex_none()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .w(px(w))
        .h(px(h))
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_4))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_3)))
        .child(icons::icon(icons::IMAGE_FILL, 20.0, t::NEUTRAL_9))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Image didn\u{2019}t load")))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::ACCENT_11)).child(tr("Try again")))
        .on_release(cx.listener(move |_, _, _, cx| {
            images::cache().retry(&url);
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.open_menu(e.position, &message, Some(file.clone()));
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .into_any_element()
}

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
    let url = view.file_url(&file.file_id, false);
    let picture = url.as_deref().filter(|_| !file.processing).and_then(|url| images::cache().get(url));
    let (gallery, at) = gallery_at(gallery, &file.file_id);
    let menu_file = file.file_id.clone();
    let menu_message = message.to_string();
    let ready = !file.processing;
    if let Some(url) = url.as_deref().filter(|u| ready && more == 0 && images::cache().gave_up(u)) {
        return failed_picture(("tile", (ix * 16 + a) as u64), url, (square(), square()), menu_message, menu_file, cx);
    }
    div()
        .id(("tile", (ix * 16 + a) as u64))
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(square()))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_3))
        .opacity(crate::lightbox::tile_opacity(&file.file_id))
        .when(ready, |d| d.cursor_pointer())
        .child(crate::probe::probe(format!("thumb-fill:{}", file.file_id)))
        .children(images::revealing(url.as_deref(), picture, &file.palette, Some((1, 1)), |i| i.size_full().rounded(px(t::radius_md())).object_fit(gpui::ObjectFit::Cover)))
        .children((more > 0).then(|| {
            div()
                .absolute()
                .inset_0()
                .rounded(px(t::radius_md()))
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
        .when(ready, |d| {
            d.on_release(cx.listener(move |this, _, _, cx| {
                this.open_lightbox(gallery.clone(), at);
                cx.notify();
            }))
        })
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

pub(crate) fn file_card(
    ix: usize,
    a: usize,
    file: &gryt_core::protocol::Attachment,
    view: &Shared,
    cx: &mut Context<Client>,
) -> AnyElement {
    let (file_id, save_name) = (file.file_id.clone(), crate::sealed_files::save_name(file));
    let size = file.human_size();
    let mime = file.mime.clone().unwrap_or_default();
    div()
        .id(("file", (ix * 16 + a) as u64))
        .flex()
        .items_center()
        .gap_3()
        .px(px(14.0))
        .py(px(10.0))
        .min_w(px(if large(view) { 280.0 } else { 220.0 }))
        .max_w(px(if large(view) { 480.0 } else { 340.0 }))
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
                .child(icons::icon(file_glyph(&mime), 24.0, t::ACCENT_11)),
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
            crate::fade::fill(div().id("download"), rgb(t::NEUTRAL_4), rgb(t::ACCENT_4))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(32.0))
                .rounded(px(t::radius_md()))
                .cursor_pointer()
                .child(icons::icon(icons::DOWNLOAD_SIMPLE_FILL, 14.0, t::NEUTRAL_11)),
        )
        .on_release(
            cx.listener(move |this, _, _, cx| crate::sealed_files::save_as(this, &file_id, &save_name, cx)),
        )
        .into_any_element()
}

pub fn message_gallery(files: &[gryt_core::protocol::Attachment], has_host: bool) -> Vec<String> {
    let ids: Vec<String> = files.iter().map(|f| f.file_id.clone()).collect();
    gryt_core::gallery::gallery_of(&ids, files, has_host).into_iter().map(|g| g.file_id).collect()
}

pub fn gallery_at(gallery: &[String], file_id: &str) -> (Vec<String>, usize) {
    match gallery.iter().position(|g| g == file_id) {
        Some(at) => (gallery.to_vec(), at),
        None => (vec![file_id.to_string()], 0),
    }
}

// Gryt's @media (min-width: 1500px), which makes pictures, players and file cards bigger.
pub fn large(view: &Shared) -> bool {
    view.window_width() >= 1500
}

// A card's width, or what's left beside the faces in a chat too narrow for it.
pub(crate) fn room(wide: f32) -> f32 {
    column().map_or(wide, |b| wide.min((f32::from(b.size.width) - 112.0).max(160.0)))
}

fn column() -> Option<gpui::Bounds<gpui::Pixels>> {
    crate::probe::bounds(if crate::text_select::current_panel() == crate::text_select::Panel::Thread { "thread-slot" } else { MESSAGES_PROBE })
}

fn image_cap(view: &Shared) -> f32 {
    room(if large(view) { 620.0 } else { 480.0 })
}

fn square() -> f32 {
    ((room(2.0 * SQUARE + GRID_GAP) - GRID_GAP) / 2.0).floor()
}

fn single_image(
    ix: usize,
    file: &gryt_core::protocol::Attachment,
    gallery: &[String],
    message: &str,
    view: &Shared,
    cx: &mut Context<Client>,
) -> AnyElement {
    let cap = image_cap(view);
    let size = crate::skeletons::picture_size(file.width, file.height, cap);
    let url = view.file_url(&file.file_id, false);
    let picture = url.as_deref().filter(|_| !file.processing).and_then(|url| images::cache().get(url));
    let Some(image) = picture else {
        let (w, h) = size.unwrap_or_else(|| (room(320.0), room(320.0) * 0.75));
        if let Some(url) = url.as_deref().filter(|u| !file.processing && images::cache().gave_up(u)) {
            return failed_picture(("single-failed", ix as u64), url, (w.max(120.0), h.max(96.0)), message.to_string(), file.file_id.clone(), cx);
        }
        return div()
            .id(("single-waiting", ix as u64))
            .when(file.processing, |d| d.role(gpui::Role::Image).aria_label(trf!("{file} is still being processed", file = file.name())))
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .children(images::revealing(url.as_deref(), None, &file.palette, Some((w as u32, h as u32)), |i| i.size_full().rounded(px(t::radius_md()))))
            .into_any_element();
    };
    let (gallery, at) = gallery_at(gallery, &file.file_id);
    let menu_file = file.file_id.clone();
    let menu_message = message.to_string();
    div()
        .id(("single", ix as u64))
        .relative()
        // No wider than the picture, or a click beside it opens it too.
        .max_w(px(size.map_or(cap, |(w, _)| w)))
        .cursor_pointer()
        .opacity(crate::lightbox::tile_opacity(&file.file_id))
        .child(crate::probe::probe(format!("thumb:{}", file.file_id)))
        .children(images::revealing(url.as_deref(), Some(image), &file.palette, size.map(|(w, h)| (w as u32, h as u32)), |i| match size {
            Some((w, h)) => i.w(px(w)).h(px(h)).rounded(px(t::radius_md())),
            None => i.max_w(px(cap)).max_h(px(cap)).rounded(px(t::radius_md())),
        }))
        .on_release(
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

pub(crate) fn attachment_elements(
    ix: usize,
    m: &Message,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Vec<AnyElement> {
    let message = m.message_id.as_str();
    let files = m.files();
    let mut out: Vec<AnyElement> = Vec::new();

    for f in files.iter().filter(|f| f.deleted) {
        out.push(deleted(f));
    }
    let waiting: Vec<_> = files.iter().filter(|f| f.processing && !f.is_image() && !f.deleted).collect();
    for f in waiting {
        out.push(
            div()
                .px_2()
                .py_1()
                .rounded(px(t::radius_sm()))
                .bg(rgb(t::NEUTRAL_3))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(trf!("{file} is still being processed", file = f.name()))
                .into_any_element(),
        );
    }
    for f in files.iter().filter(|f| f.refused && !f.deleted) {
        out.push(
            div()
                .px_2()
                .py_1()
                .rounded(px(t::radius_sm()))
                .bg(rgb(t::NEUTRAL_3))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::DANGER_11))
                .child(trf!("{file} could not be processed", file = f.name()))
                .into_any_element(),
        );
    }

    let pictures: Vec<_> = files
        .iter()
        .filter(|f| f.is_image() && !f.refused && !f.deleted)
        .collect();
    let gallery = message_gallery(files, !view.host.is_empty());
    match pictures.len() {
        0 => {}
        1 => out.push(single_image(ix, pictures[0], &gallery, message, view, cx)),
        _ => {
            let shown = pictures.len().min(SHOWN);
            let hidden = pictures.len() - shown;
            // As wide as the squares in a line, so they end where the message does.
            let across = (room(f32::MAX) / (square() + GRID_GAP)).floor().max(2.0) * (square() + GRID_GAP) - GRID_GAP;
            out.push(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(GRID_GAP))
                    .max_w(px(shown as f32 * (square() + GRID_GAP) - GRID_GAP).min(px(across)))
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
        .filter(|f| !f.is_image() && !f.processing && !f.refused && !f.deleted)
        .enumerate()
    {
        out.push(media(f, view, cx).unwrap_or_else(|| file_card(ix, a + 8, f, view, cx)));
    }
    out
}

// An owner deleted the file. The message keeps its place and says what was there.
fn deleted(f: &gryt_core::protocol::Attachment) -> AnyElement {
    let name = f.original_name.as_deref().filter(|n| !n.is_empty());
    let shell = div()
        .flex()
        .items_center()
        .rounded(px(t::radius_md()))
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_4));
    if f.is_image() {
        return shell
            .flex_col()
            .justify_center()
            .gap(px(6.0))
            .size(px(square()))
            .child(icons::icon(icons::IMAGE_FILL, 20.0, t::NEUTRAL_9))
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Image deleted")))
            .into_any_element();
    }
    shell
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(10.0))
        .max_w_full()
        .child(icons::icon(icons::FILE_FILL, 18.0, t::NEUTRAL_9))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .text_size(px(13.0))
                .text_color(rgb(t::MUTED))
                .children(name.map(|n| div().truncate().line_through().child(n.to_string())))
                .child(if name.is_some() { tr("\u{a0}\u{b7} Deleted") } else { tr("File deleted") }),
        )
        .into_any_element()
}

fn media(f: &gryt_core::protocol::Attachment, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    {
        if !crate::media_player::available() { return None; }
        let mime = f.mime.as_deref().unwrap_or("");
        let url = view.file_url(&f.file_id, false)?;
        if mime.starts_with("video/") {
            let poster = f.has_thumbnail.then(|| view.file_url(&f.file_id, true)).flatten();
            return Some(crate::media_player::video(f, url, poster, large(view), cx));
        }
        if mime.starts_with("audio/") {
            return Some(crate::media_player::audio(f, url, large(view), cx));
        }
    }
    let _ = (f, view, cx);
    None
}

fn reply_preview(
    quoted: Option<&Message>,
    channels: &[(String, String)],
    max: usize,
) -> String {
    let Some(q) = quoted else {
        return tr("Original message").to_string();
    };
    let name = |id: &str, host: Option<&str>| {
        host.is_none()
            .then(|| channels.iter().find(|(c, _)| c == id))
            .flatten()
            .map(|(_, n)| n.clone())
    };
    let text = gryt_core::mentions::plain_text(q.body(), &name);
    if !text.is_empty() {
        let mut cut: String = text.chars().take(max).collect();
        if cut.chars().count() < text.chars().count() {
            cut.push_str("...");
        }
        return crate::emoji::shortcodes(&crate::smiley_prefs::convert(&cut)).into_owned();
    }
    let names: Vec<String> = q
        .files()
        .iter()
        .filter_map(|f| f.original_name.clone())
        .collect();
    if names.is_empty() {
        tr("Attachment").to_string()
    } else {
        names.join(", ")
    }
}

fn reply_quote(m: &Message, page: &[Message], channels: &[(String, String)], cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = m.reply_to.clone()?;
    let quoted = page.iter().find(|q| q.message_id == id);
    Some(
        div()
            .id(gpui::SharedString::from(format!("reply-quote-{}", m.message_id)))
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
            .stop_press().on_release(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.jump_to_message(&id);
                cx.notify();
            }))
            .child(reply_preview(quoted, channels, 100))
            .into_any_element(),
    )
}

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
        .when(label != "Search", |d| d.hover(|d| d.bg(rgba(t::NEUTRAL_A4)).text_color(rgb(t::NEUTRAL_12))))
        .child(icons::icon(glyph, 16.0, colour))
        .on_release(
            cx.listener(move |this, _, window, cx| {
                on_click(this, window, cx);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn round(id: &'static str, label: &'static str, glyph: &'static str, colour: u32, on_click: impl Fn(&mut Client, &mut Window, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    round_face(crate::fade::fill(div().id(id).role(gpui::Role::Button).aria_label(label), rgb(t::NEUTRAL_4), rgb(t::NEUTRAL_6)))
        .size(px(40.0))
        .justify_center()
        .cursor_pointer()
        .child(icons::icon(glyph, 18.0, colour))
        .on_release(cx.listener(move |this, _, window, cx| {
            on_click(this, window, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn round_face<E: gpui::Styled>(e: E) -> E {
    e.flex().flex_none().items_center().rounded_full()
}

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
            .on_release(
                cx.listener(move |this, _, _, cx| {
                    this.open_thread(&id, None);
                    cx.notify();
                }),
            )
            .into_any_element(),
    )
}

fn failed_line(m: &Message) -> gpui::Div {
    div()
        .mt(px(2.0))
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(t::DANGER_12))
        .child(m.failure.clone().unwrap_or_else(|| tr(gryt_core::chat_view::FAILED_LINE).into()))
}

fn reaction_pills(m: &Message, view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let (me, can_react) = (view.me.as_str(), may_react(view, m));
    let id = m.message_id.clone();
    let chips = crate::chat_motion::chips(&id, m.reactions());
    let room = crate::chat_motion::follow(&format!("room:{id}"), !m.reactions().is_empty(), crate::chat_motion::ROOM);
    if chips.is_empty() && room <= 0.0 {
        return None;
    }
    let key = row_key(&id);
    let probe = format!("reactions:{key}");
    let row = div()
        .relative()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1()
        .child(crate::probe::probe(probe.clone()))
        .children(chips.into_iter().filter(|(_, a, live)| *live || *a > 0.1).enumerate().map(|(i, (r, a, live))| {
            let k = if live { 1.0 } else { a };
            let mine = r.users.iter().any(|u| u == me);
            let src = r.src.clone();
            let on = id.clone();
            let (fill, hover_fill) = if mine { (t::ACCENT_3, t::ACCENT_4) } else { (t::NEUTRAL_3, t::NEUTRAL_4) };
            let (edge, hover_edge) = if mine { (t::ACCENT_7, t::ACCENT_8) } else { (t::NEUTRAL_5, t::NEUTRAL_6) };
            let (hover_fill, hover_edge) = if can_react { (hover_fill, hover_edge) } else { (fill, edge) };
            let who = gryt_core::chat_view::reacted_by(&r.users, me, |u| view.members.iter().find(|p| p.id == u).map(|p| p.name.clone()).filter(|n| !n.is_empty()));
            let card = ReactionCard::new(&r.src, usize::try_from(r.amount).unwrap_or(0), &r.users, view);
            let chip = crate::fade::fill(div().id(("react", (i + 1) as u64)), rgb(fill), rgb(hover_fill))
                .border(rgb(edge), rgb(hover_edge))
                .aria_label(trf!("{emoji}, {count} by {names}", emoji = card.label, count = r.amount, names = who))
                .tooltip(move |_, cx| cx.new(|_| card.clone()).into())
                .flex()
                .items_center()
                .gap(px(5.0 * k))
                .px(px(8.0 * k))
                .py(px(3.0 * k))
                .min_h(px(28.0 * k))
                .rounded(px(t::radius_md() * k))
                .border_1()
                .text_size(px(14.0 * k))
                .text_color(rgb(if mine { t::ACCENT_11 } else { t::NEUTRAL_12 }))
                .when(can_react, |d| d.cursor_pointer())
                .child(reaction_face(&src, 16.0 * k, view, cx).unwrap_or_else(|| div().child(src.clone()).into_any_element()))
                .child(div().child(r.amount.to_string()))
                .when(can_react, |d| d.on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.react(&on, &src);
                        cx.notify();
                    }),
                ));
            let chip = crate::ui::scaled(if live { 0.6 + 0.4 * a } else { 1.0 }, chip);
            div().h(px(28.0)).flex().items_center().opacity(a.clamp(0.0, 1.0)).child(chip)
        }))
        .when(can_react, |d| {
            let shown = crate::chat_motion::amount(&format!("add:{key}"), crate::chat_motion::hovered(&key) || view.picking_for.as_deref() == Some(id.as_str()), gryt_core::spring::QUICK);
            let on = id.clone();
            d.child(
                crate::fade::fill(div().id("react-add"), rgb(t::NEUTRAL_3), rgb(t::NEUTRAL_4))
                    .border(rgb(t::NEUTRAL_5), rgb(t::NEUTRAL_6))
                    .child(crate::probe::probe(format!("react-add:{key}")))
                    .aria_label(tr("Add reaction"))
                    .tooltip(crate::ui::tip(tr("Add reaction").to_string()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(28.0))
                    .min_h(px(28.0))
                    .rounded(px(t::radius_md()))
                    .border_1()
                    .cursor_pointer()
                    .text_size(px(16.0))
                    .text_color(rgb(t::NEUTRAL_10))
                    .opacity(shown.clamp(0.0, 1.0))
                    .when(shown <= 0.0, |d| d.invisible())
                    .child("+")
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.toggle_picker(&on, window, cx);
                            cx.notify();
                        }),
                    ),
            )
        });
    let full = crate::probe::bounds(&probe).map_or(32.0, |b| f32::from(b.size.height));
    Some(if room != 1.0 { div().h(px(full * room.max(0.0))).overflow_hidden().child(row).into_any_element() } else { row.into_any_element() })
}

const CARD_PEOPLE: usize = 10;

#[derive(Clone)]
struct ReactionCard {
    src: String,
    base: String,
    label: String,
    amount: usize,
    people: Vec<(String, Option<String>, Option<std::sync::Arc<gpui::Image>>)>,
}

impl ReactionCard {
    fn new(src: &str, amount: usize, users: &[String], view: &Shared) -> Self {
        let label = match src.strip_prefix(':').and_then(|s| s.strip_suffix(':')) {
            Some(custom) => format!(":{custom}:"),
            None => gryt_core::emoji::name_of(src).map_or_else(|| src.to_string(), |n| format!(":{n}:")),
        };
        let mut order: Vec<&String> = users.iter().filter(|u| **u == view.me).chain(users.iter().filter(|u| **u != view.me)).collect();
        order.dedup();
        let people = order
            .into_iter()
            .take(CARD_PEOPLE)
            .map(|id| {
                let member = view.members.iter().find(|p| &p.id == id);
                let known = member.map(|p| p.name.clone()).filter(|n| !n.is_empty());
                let name = if *id == view.me { tr("You").to_string() } else { known.unwrap_or_else(|| tr("Someone").into()) };
                let picture = member.and_then(|p| p.avatar.clone()).and_then(|f| view.file_url(&f, true)).and_then(|url| images::cache().get(&url));
                (name, member.and_then(|p| p.worn.clone()), picture)
            })
            .collect();
        Self { src: src.to_string(), base: view.http_base(), label, amount, people }
    }
}

impl gpui::Render for ReactionCard {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let face = reaction_face_on(&self.src, 32.0, &self.base, cx).unwrap_or_else(|| div().text_size(px(28.0)).child(self.src.clone()).into_any_element());
        let count = trn!(self.amount, "{count} reaction", "{count} reactions");
        let more = self.amount.saturating_sub(self.people.len());
        div()
            .w(px(240.0))
            .p(px(12.0))
            .rounded(px(t::radius_lg()))
            .map(|d| crate::ui::bar_glass_or(d, t::SURFACE_RAISED, t::BORDER))
            .font_family(t::font_body())
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().flex_none().size(px(32.0)).flex().items_center().justify_center().child(face))
                    .child(
                        div()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(self.label.clone()))
                            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(count)),
                    ),
            )
            .child(div().h(px(1.0)).bg(rgb(t::BORDER)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .children(self.people.iter().map(|(name, worn, picture)| {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(crate::ui::avatar_for(name, worn.as_deref(), picture.clone(), 20.0).flex_none().text_size(px(9.0)))
                            .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).child(name.clone()))
                    }))
                    .when(more > 0, |d| d.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(trf!("and {count} more", count = more)))),
            )
    }
}

fn reaction_face(src: &str, size: f32, view: &Shared, cx: &mut gpui::App) -> Option<AnyElement> {
    reaction_face_on(src, size, &view.http_base(), cx)
}

fn reaction_face_on(src: &str, size: f32, base: &str, cx: &mut gpui::App) -> Option<AnyElement> {
    crate::emoji_pack::picture(src, size, cx).or_else(|| {
        let name = src.strip_prefix(':')?.strip_suffix(':')?;
        let (base, cache) = (base.to_string(), crate::custom_emoji::cache());
        let gap = || loading_emoji(size);
        let Some(custom) = cache.get(&base).into_iter().find(|c| c.name == name) else {
            return Some(if cache.loaded(&base) { missing_emoji(name, size, cx) } else { gap() });
        };
        Some(match emoji_picture(&custom.url, cx) {
            Some(image) => gpui::img(image).id("reaction-face").flex_none().size(px(size)).object_fit(gpui::ObjectFit::Contain).into_any_element(),
            None => gap(),
        })
    })
}

pub(crate) fn loading_emoji(size: f32) -> AnyElement {
    // A wash, not a solid neutral: themes recolour NEUTRAL_4, and the picker filled with brown dots.
    div().flex_none().size(px(size)).rounded_full().bg(rgba(t::NEUTRAL_A4)).into_any_element()
}

pub(crate) fn missing_emoji(name: &str, size: f32, cx: &mut gpui::App) -> AnyElement {
    let cross = crate::emoji_pack::picture("\u{274c}", size * 0.75, cx);
    div()
        .id(gpui::SharedString::from(format!("missing-emoji-{name}")))
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .tooltip(crate::ui::tip(format!(":{name}:")))
        .children(cross)
        .into_any_element()
}

#[derive(Clone)]
enum Cell {
    Glyph(&'static crate::emoji::Emoji),
    Custom(crate::custom_emoji::Custom),
    Foreign(crate::custom_emoji::Custom),
}

impl Cell {
    fn src(&self) -> String {
        match self {
            Cell::Glyph(e) => e.emoji.to_string(),
            Cell::Custom(c) | Cell::Foreign(c) => format!(":{}:", c.name),
        }
    }
}

fn emoji_cell(
    n: usize,
    item: &Cell,
    message: &str,
    client: gpui::WeakEntity<Client>,
    cx: &mut gpui::App,
) -> gpui::Stateful<gpui::Div> {
    let src = item.src();
    let on = message.to_string();
    let picture = match item {
        Cell::Custom(c) | Cell::Foreign(c) => images::cache().get(&c.url),
        Cell::Glyph(_) => None,
    };
    let glyph = match item {
        Cell::Glyph(e) => Some(e.emoji),
        Cell::Custom(_) | Cell::Foreign(_) => None,
    };
    let custom = match item {
        Cell::Custom(c) | Cell::Foreign(c) => Some(c.clone()),
        Cell::Glyph(_) => None,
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
        .children(glyph.map(|g| crate::emoji_pack::picture(g, 28.0, cx).unwrap_or_else(|| if crate::emoji_pack::in_pack(g) { loading_emoji(28.0) } else { div().text_size(px(28.0)).line_height(px(28.0)).relative().top(px(-(28.0 * t::EMOJI_LIFT_EM).round())).child(g).into_any_element() })))
        .children(custom.is_some().then(|| match picture {
            Some(image) => gpui::img(image).id("emoji-face").size(px(28.0)).object_fit(gpui::ObjectFit::Contain).into_any_element(),
            None => loading_emoji(28.0),
        }))
        .on_release(move |_, window, cx| {
            let _ = client.update(cx, |this, cx| {
                if on == CARD_EMOJI {
                    this.card_edit.draft = crate::card_page::draft_now(this, cx);
                    let id = match src.strip_prefix(':').and_then(|s| s.strip_suffix(':')) {
                        Some(name) => format!("server:{name}"),
                        None => format!("unicode:{src}"),
                    };
                    this.card_edit.draft.card_style.p_emoji = Some(id);
                } else if on == COMPOSER_EMOJI || on == THREAD_EMOJI {
                    let text = format!("{src} ");
                    let field = if on == THREAD_EMOJI { &this.thread_composer } else { &this.composer };
                    field.update(cx, |c, cx| match &custom {
                        Some(custom) => c.insert_custom(custom, window, cx),
                        None => c.insert_at_caret(&text, window, cx),
                    });
                } else {
                    this.react(&on, &src);
                }
                this.toggle_picker("", window, cx);
                this.close_menu();
                cx.notify();
            });
        })
}

pub const CARD_EMOJI: &str = "card-emoji";
pub const COMPOSER_EMOJI: &str = "composer-emoji";
pub const THREAD_EMOJI: &str = "thread-emoji";

// A message can be drawn in the chat and in the panel beside it at once; each has its own hover and places.
fn row_key(id: &str) -> String {
    match crate::text_select::current_panel() {
        crate::text_select::Panel::Main => id.to_string(),
        crate::text_select::Panel::Thread => format!("thread-{id}"),
    }
}

pub fn picker_triggers(id: &str) -> Vec<String> {
    ["react-add:", "msg-bar:", "react-add:thread-", "msg-bar:thread-"].iter().map(|at| format!("{at}{id}")).collect()
}

pub fn picker_sheet(view: &Shared, search: &gpui::Entity<crate::composer::Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.picking_for.clone().filter(|_| view.tiny())?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.shared.lock().expect("ui state").picking_for = None);
    Some(crate::ui::scrim("emoji-sheet").child(picker(&id, view, search, scroll, cx)).into_any_element())
}

pub fn picker_overlay(view: &Shared, search: &gpui::Entity<crate::composer::Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.picking_for.clone().filter(|_| !view.tiny())?;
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
    let anchor = if id == COMPOSER_EMOJI || id == THREAD_EMOJI {
        crate::probe::bounds(&id)?
    } else {
        // The button that opened it; the bubble's hover menu and the debug socket have none.
        view.picking_from.as_deref().and_then(crate::probe::bounds).map_or_else(|| crate::probe::bounds(&format!("msg-box:{id}")), Some)?
    };
    let (top, bottom) = (f32::from(anchor.top()), f32::from(anchor.bottom()));
    let above = top >= 520.0 || top >= view.real_height - bottom;
    let left = f32::from(anchor.center().x) < view.real_width.unwrap_or(1600) as f32 / 2.0;
    let x = if left { anchor.left() } else { anchor.right() };
    let at = if above { gpui::point(x, anchor.top() - px(6.0)) } else { gpui::point(x, anchor.bottom() + px(6.0)) };
    let corner = match (above, left) {
        (true, true) => gpui::Anchor::BottomLeft,
        (true, false) => gpui::Anchor::BottomRight,
        (false, true) => gpui::Anchor::TopLeft,
        (false, false) => gpui::Anchor::TopRight,
    };
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(at)
                .anchor(corner)
                .snap_to_window_with_margin(px(8.0))
                .child(picker(&id, view, search, scroll, cx)),
        )
        .with_priority(2)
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
    let writes = message_id == COMPOSER_EMOJI || message_id == THREAD_EMOJI;
    let (tabs, gifs) = (writes && crate::gifs::offered(view), writes && crate::gifs::on(view));
    let hint = tr(if gifs { gryt_core::gifs::SEARCH } else { msg("Search emoji") });
    if search.read(cx).placeholder() != hint {
        search.update(cx, |f, _| f.set_placeholder(hint));
    }
    let foreign = if writes { view.foreign_emojis() } else { Vec::new() };
    let query = search.read(cx).text().trim().to_string();
    let searching = !query.is_empty();
    let sections: Vec<(&str, &str, Vec<Cell>)> = if searching {
        let hits = crate::custom_emoji::filter(&customs, &query)
            .into_iter()
            .cloned()
            .map(Cell::Custom)
            .chain(foreign.iter().flat_map(|(_, list)| crate::custom_emoji::filter(list, &query).into_iter().cloned().map(Cell::Foreign)))
            .chain(crate::emoji::search(&query, 0).into_iter().map(Cell::Glyph))
            .collect();
        vec![(tr("Search results"), icons::SPARKLE_BOLD, hits)]
    } else {
        let mut all = Vec::new();
        if !customs.is_empty() {
            all.push((tr("This server"), icons::SPARKLE_BOLD, customs.iter().cloned().map(Cell::Custom).collect()));
        }
        for (name, list) in &foreign {
            all.push((name.as_str(), icons::HARD_DRIVES_FILL, list.iter().cloned().map(Cell::Foreign).collect()));
        }
        let recent = crate::reactions::recent(&view.host, 16)
            .iter()
            .filter_map(|src| match customs.iter().find(|c| format!(":{}:", c.name) == *src) {
                Some(c) => Some(Cell::Custom(c.clone())),
                None => crate::emoji::GROUPS.iter().flat_map(|grp| grp.items.iter()).find(|e| e.emoji == *src).map(Cell::Glyph),
            })
            .collect();
        if !card {
            all.push((tr("Recently used"), icons::CLOCK_BOLD, recent));
        }
        all.extend(crate::emoji::GROUPS.iter().map(|g| (tr(g.label), emoji_group_icon(g.label.english()), g.items.iter().map(Cell::Glyph).collect())));
        all
    };
    let count: usize = sections.iter().map(|s| s.2.len()).sum();
    // As many as fit beside the rail.
    let per_row = if view.tiny() { ((view.window_width() as f32 - 68.0) / 44.0).clamp(4.0, 8.0) as usize } else { 8 };
    let mut starts = Vec::with_capacity(sections.len());
    let mut at = 0;
    for s in &sections {
        starts.push(at);
        at += 1 + s.2.len().div_ceil(per_row);
    }
    let grid_top = scroll.bounds().top();
    let active = starts
        .iter()
        .rposition(|&ix| scroll.bounds_for_item(ix).is_some_and(|b| b.top() + scroll.offset().y <= grid_top + px(1.0)))
        .unwrap_or(0);
    let rail: Vec<(&'static str, usize)> = sections.iter().zip(&starts).map(|(s, &ix)| (s.1, ix)).collect();

    let triggers = if card || writes { vec![message_id.to_string()] } else { picker_triggers(message_id) };
    div()
        .on_mouse_down_out(cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            if crate::gifs::menu_open() || triggers.iter().any(|k| crate::probe::bounds(k).is_some_and(|b| b.contains(&e.position))) {
                return;
            }
            this.shared.lock().expect("ui state").picking_for = None;
            cx.notify();
        }))
        .flex()
        .flex_col()
        .w(px(440.0))
        .h(px(520.0))
        .overflow_hidden()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .children(tabs.then(|| crate::gifs::tabs(cx)))
        .child(
            div()
                .flex_none()
                .p_3()
                .when(!gifs, |d| d.border_b_1())
                .border_color(rgb(t::BORDER))
                .child(search.clone()),
        )
        .children(gifs.then(|| crate::gifs::grid(message_id, view, search, scroll, cx)))
        .children((!gifs).then(|| {
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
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
                                .on_release(
                                    cx.listener(move |_, _, _, cx| {
                                        if let Some(b) = jump.bounds_for_item(start) {
                                            jump.set_offset(gpui::point(px(0.0), jump.bounds().top() - b.top()));
                                        }
                                        cx.notify();
                                    }),
                                )
                        })),
                )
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
                                for chunk in items.chunks(per_row) {
                                    let (first, cells, id, client) = (cell, chunk.to_vec(), id.clone(), cx.entity().downgrade());
                                    cell += chunk.len();
                                    let row = crate::lazy::lazy(gpui::size(px(352.0), px(44.0)), move |_, cx| {
                                        div().flex().children(cells.iter().enumerate().map(|(i, item)| emoji_cell(first + i + 1, item, &id, client.clone(), cx))).into_any_element()
                                    });
                                    children.push(row.into_any_element());
                                }
                            }
                            if searching && count == 0 {
                                children.push(
                                    div()
                                        .flex()
                                        .h_full()
                                        .items_center()
                                        .justify_center()
                                        .p_6()
                                        .text_size(px(t::TEXT_SM))
                                        .text_color(rgb(t::MUTED))
                                        .child(tr("No emoji found"))
                                        .into_any_element(),
                                );
                            }
                            children
                        }),
                    ).children(crate::ui::scrollbar("emoji-bar", scroll)),
                )
        }))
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
                .children(gifs.then(crate::gifs::foot))
                .children((!gifs).then(||
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(if searching {
                            trn!(count, "{count} result", "{count} results")
                        } else {
                            trf!("{count} emoji", count)
                        }),
                )),
        )
        .into_any_element()
}

fn bar_button(
    id: impl Into<gpui::ElementId>,
    cx: &mut Context<Client>,
) -> crate::fade::Fade {
    let _ = cx;
    let button = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .text_color(rgb(t::NEUTRAL_11));
    crate::fade::over(button, rgb(t::NEUTRAL_5), None)
}

const COMPACT_TIME_W: f32 = 60.578125;

fn compact_time(m: &Message, align_right: bool) -> AnyElement {
    let text = m.created_at_ms().map(crate::compact_clock).unwrap_or_default();
    div()
        .id(gpui::SharedString::from(format!("compact-time:{}", m.message_id)))
        .when_some(m.created_at_ms(), |d, ms| d.tooltip(crate::ui::tip(crate::locale_stamp(ms))))
        .flex_none()
        .w(px(COMPACT_TIME_W))
        .when(!align_right, |d| d.text_right())
        .text_size(px(11.0))
        .text_color(rgb(t::NEUTRAL_9))
        .child(text)
        .into_any_element()
}

pub(crate) fn poll_card(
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
    let held: Vec<&str> = match &view.role_ids {
        Some(ids) => ids.iter().map(String::as_str).collect(),
        None => vec![view.role.as_str()],
    };
    let role_ok = match poll.allowed_roles.as_deref() {
        None => true,
        Some(roles) => roles.iter().any(|r| held.contains(&r.as_str())),
    };
    let channel = view.channels.iter().find(|c| c.id == m.conversation_id);
    let may_react = gryt_core::permissions::can_in(channel.map(|c| &c.answers), |p| view.can(p), "add_reactions");
    let may_vote = !ended && role_ok && may_react && !view.me.is_empty();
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
                .child(if poll.multi { tr("Pick one or more") } else { tr("Pick one") }),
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
                    .text_left()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(rgb(if picked { t::ACCENT_11 } else { t::NEUTRAL_6 }))
                    .bg(rgb(t::NEUTRAL_2))
                    .text_color(rgb(t::NEUTRAL_12))
                    .overflow_hidden();
                if may_vote {
                    row = row
                        .cursor_pointer()
                        .hover(|d| d.border_color(rgb(t::NEUTRAL_8)))
                        .on_release(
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
                            .w(gpui::relative(
                                crate::call_motion::glide(&format!("poll-{}-{i}", m.message_id), pct as f32, 300.0, crate::now_ms(), |p| t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p)) / 100.0,
                            ))
                            .rounded_l(px(11.0))
                            .when(pct >= 100, |d| d.rounded_r(px(11.0)))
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
                                .child(trn!(o.count, "{count} vote", "{count} votes")),
                        );
                }
                row.child(inner)
            })),
    );

    let votes = trn!(poll.voter_count, "{count} vote", "{count} votes");
    let mut line = if ended {
        trf!("Final results \u{b7} {votes}", votes)
    } else {
        match polls::ends_in_text(poll.ends_at.as_deref(), now) {
            Some(ends) => format!("{votes} \u{b7} {ends}"),
            None => votes,
        }
    };
    if poll.anonymous {
        line.push_str(" \u{b7} ");
        line.push_str(tr("anonymous"));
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
                .child(tr("Take back vote"))
                .on_release(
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
                    .child(trf!("Only {roles} can answer", roles = polls::list_of(roles)))
            }),
    ));

    Some(card.into_any_element())
}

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
    let colour = webhook_cards::colour(card.color.as_deref()).unwrap_or(t::BORDER);
    let card_url = card.title.as_ref().and_then(|_| webhook_cards::openable(card.url.as_deref()));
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
    if let (Some(thumb), Some(file)) = (thumbnail, card.thumbnail_file_id.clone()) {
        head = head.child(
            card_picture(file, cx)
                .flex_none()
                .size(px(40.0))
                .rounded(px(t::radius_sm()))
                .overflow_hidden()
                .child(gpui::img(thumb).size_full().rounded(px(t::radius_sm())).object_fit(gpui::ObjectFit::Cover)),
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
        let name = div()
            .id(("card-author", (ix * 8 + n) as u64))
            .min_w(px(0.0))
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child(author.name.clone());
        let name = match webhook_cards::openable(author.url.as_deref()) {
            Some(url) => name
                .cursor_pointer()
                .hover(|s| s.underline())
                .active(|s| s.opacity(0.8))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    cx.open_url(&url);
                }),
            None => name,
        };
        lines = lines.child(
            div()
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap_2()
                .child(card_dot(colour))
                .child(name),
        );
    }
    if let Some(title) = card.title.clone() {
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
                .when(card_url.is_some(), |d| {
                    d.group_hover(CARD_GROUP, |s| s.underline()).active(|s| s.opacity(0.8))
                })
                .children(card.author.is_none().then(|| card_dot(colour)))
                .child(div().min_w(px(0.0)).child(card_text(title, crate::text_select::card_line(n, crate::text_select::CARD_TITLE), message))),
        );
    }

    let mut body = div()
        .id(("webhook-card", (ix * 8 + n) as u64))
        .group(CARD_GROUP)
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
                        .map(|(b, blk)| block((crate::text_select::card_line(n, crate::text_select::CARD_BODY) / 64) as usize, b, blk, message, rgb(t::NEUTRAL_12), imessage::code(), body_px(false), actions, large(view), cx))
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
                .children(fields.iter().enumerate().map(|(f, field)| {
                    let line = crate::text_select::card_line(n, crate::text_select::CARD_FIELDS + f as u64 * 2);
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
                                .child(card_text(field.name.clone(), line, message)),
                        )
                        .child(
                            div()
                                .min_w(px(0.0))
                                .text_color(rgb(t::TEXT))
                                .child(card_text(field.value.clone(), line + 1, message)),
                        )
                })),
        );
    }

    if let (Some(picture), Some(file)) = (picture, card.image_file_id.clone()) {
        body = body.child(
            card_picture(file, cx)
                .w_full()
                .max_h(px(288.0))
                .overflow_hidden()
                .rounded(px(t::radius_sm()))
                .child(gpui::img(picture).w_full().rounded(px(t::radius_sm()))),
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

    match card_url {
        Some(url) => crate::fade::fill(
            body.cursor_pointer().on_click({
                let message = message.to_string();
                move |_, _, cx| {
                    if !crate::text_select::selecting_in(&message) {
                        cx.open_url(&url);
                    }
                }
            }),
            rgb(t::BG),
            rgb(t::BG),
        )
        .border(rgb(t::BORDER), rgb(t::NEUTRAL_8))
        .into_any_element(),
        None => body.into_any_element(),
    }
}

const CARD_GROUP: &str = "webhook-card";

fn card_text(content: String, line: u64, message: &str) -> AnyElement {
    let text = StyledText::new(content);
    let layout = text.layout().clone();
    crate::text_select::selectable(text.into_any_element(), layout, message, line)
}

fn card_picture(file: String, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    div().id(gpui::SharedString::from(format!("card-picture-{file}"))).stop_press().on_release(
        cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            this.open_lightbox(vec![file.clone()], 0);
            cx.notify();
        }),
    )
}

fn card_time(iso: &str) -> Option<String> {
    let ms = gryt_core::protocol::iso_to_ms(iso)?;
    Some(crate::clock_at(ms))
}

fn embed(
    ix: usize,
    n: usize,
    m: &Message,
    own: bool,
    url: &str,
    tail: bool,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::embeds::{asks_first, embed_type, Embed};

    if crate::embeds::is_dismissed(&m.message_id, url) {
        return None;
    }
    let kind = embed_type(url);
    let here = view.host.to_lowercase();
    let provider = asks_first(kind, url, &here);
    let player = matches!(kind, Embed::YouTube | Embed::Vimeo | Embed::Twitch | Embed::SoundCloud | Embed::Spotify | Embed::TikTok | Embed::Instagram | Embed::X);
    let live = crate::webview::supported() && crate::webview::player(url, large(view)).is_some();
    let key = gryt_core::embeds::dismissal_key(&m.message_id, url);
    if crate::webview::not_found(&key) {
        return None;
    }
    let mut width = crate::embeds::max_width(large(view));
    let card = match provider {
        Some(provider) if live && !own && !crate::embeds::asked(view, url, &provider) => crate::embeds::consent(n, url, &provider, large(view), cx),
        Some(provider) if player => {
            width = crate::embeds::player_width(&key, url, large(view)).map_or(width, |w| w.min(width));
            crate::embeds::player(n, &key, url, &provider, own, tail, view, cx)
        }
        _ if kind != Embed::Image => link_card(ix, n, url, own, tail, view, cx)?,
        Some(provider) if !own && !crate::embeds::asked(view, url, &provider) => crate::embeds::consent(n, url, &provider, large(view), cx),
        _ => crate::embeds::image(n, url, large(view), cx),
    };
    if shows_gif(url, view) {
        return Some(card);
    }
    Some(div().relative().max_w(px(width)).group(crate::embeds::EMBED_GROUP).child(card).child(crate::embeds::dismiss(n, &m.message_id, url, cx)).into_any_element())
}

fn link_card(
    ix: usize,
    n: usize,
    url: &str,
    own: bool,
    tail: bool,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::links::{self, Layout};
    let base = format!(
        "{}://{}",
        if view.secure { "https" } else { "http" },
        view.host
    );
    let Some(data) = previews::cache().get(&base, &view.token, url) else {
        if previews::cache().refused(&base, url) {
            return None;
        }
        if links::is_gif(url) {
            return Some(crate::embeds::gif_coming(n));
        }
        if t::cupertino() {
            return Some(imessage::rich_link(None, None, links::hostname_of(url), own, tail).into_any_element());
        }
        return Some(card_skeleton(url, view));
    };

    if let Some((src, sized)) = gif(&data, view).filter(|_| links::is_gif(url)) {
        // Asked for now, so it's known by the time the menu opens.
        crate::gifs::is_favorite(view, url);
        return Some(crate::embeds::gif(n, url, &src, sized, &data.image_palette, large(view), cx));
    }

    let provider = links::provider_for(url);
    let detail = links::provider_detail(url);
    let failure = links::describe_failure(data.status);
    let layout = links::layout(&data);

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
    let src = data
        .image_id
        .as_deref()
        .and_then(|id| view.preview_image_url(id))
        .or_else(|| gryt_core::embeds::direct_picture(&data.image).filter(|_| crate::embeds::remote_images_ok(url)));
    let picture = src.as_deref().and_then(|src| images::cache().get(src));
    let sized = data.image_width.zip(data.image_height).filter(|&(w, h)| w > 0 && h > 0);
    let failed = src.as_deref().is_some_and(|src| images::cache().state(src) == Some("failed"));
    let reserve = sized.is_some() && src.is_some() && !failed;
    let show_image = (picture.is_some() || reserve) && !matches!(layout, Layout::Text | Layout::Bare);

    if t::cupertino() {
        let media = show_image.then(|| {
            div()
                .h(px(imessage::link_media_height(sized)))
                .bg(rgb(t::NEUTRAL_3))
                .children(images::revealing(src.as_deref(), picture.clone(), &data.image_palette, sized, |i| i.size_full().rounded_t(px(15.0 * imessage::scale())).object_fit(gpui::ObjectFit::Cover)))
        });
        let open = url.to_string();
        return Some(
            imessage::rich_link(media, title.clone(), links::hostname_of(url), own, tail)
                .id(("link-card", (ix * 8 + n) as u64))
                .cursor_pointer()
                .on_release(cx.listener(move |_, _, _, cx| cx.open_url(&open)))
                .into_any_element(),
        );
    }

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
                .children(images::revealing(src.as_deref(), picture.clone(), &data.image_palette, sized, |i| i.size_full().rounded(px(t::radius_sm())).object_fit(gpui::ObjectFit::Cover))),
        );
    }

    let mut inner = div().flex().flex_col().flex_1().min_w(px(0.0)).child(main);
    if layout == Layout::Large && show_image {
        let tallest = if large(view) { 300.0 } else { 200.0 };
        let r = t::inner(t::radius_md());
        let widest = crate::embeds::max_width(large(view)) - 2.0;
        let frame = div().w_full().overflow_hidden().flex().items_center().justify_center().bg(rgb(t::NEUTRAL_3)).rounded_b(r);
        inner = match sized.filter(|_| reserve) {
            // The empty line keeps the card as wide before the picture lands as after.
            Some((w, h)) => {
                let shape = w as f32 / h as f32;
                let wide = widest.min(tallest * shape).round();
                inner.child(div().w(px(wide)).max_w_full()).child(
                    frame
                        .h(px((wide / shape).round()))
                        .children(images::revealing(src.as_deref(), picture, &data.image_palette, sized, |i| i.size_full().rounded_b(r).object_fit(gpui::ObjectFit::Cover))),
                )
            }
            None => inner.child(frame.max_h(px(tallest)).children(images::revealing(src.as_deref(), picture, &[], None, |i| i.w_full().rounded_b(r)))),
        };
    }

    let open = url.to_string();
    let card = crate::fade::fill(div().id(("link-card", (ix * 8 + n) as u64)), rgb(t::NEUTRAL_2), rgb(t::NEUTRAL_3))
            .border(rgb(t::NEUTRAL_5), rgb(t::NEUTRAL_7))
            .max_w(px(crate::embeds::max_width(large(view))))
            .overflow_hidden()
            .rounded(px(t::radius_md()))
            .flex()
            .border_1()
            .cursor_pointer()
            .child(inner)
            .on_release(
                cx.listener(move |_, _, _, cx| cx.open_url(&open)),
            );
    Some(card.into_any_element())
}

fn card_detail(text: String) -> gpui::Div {
    div()
        .text_size(px(12.5))
        .text_color(rgb(t::NEUTRAL_11))
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(text)
}

pub(crate) fn provider_logo(url: &str, colour: u32) -> Option<std::sync::Arc<gpui::Image>> {
    static CACHE: std::sync::Mutex<Vec<(&'static str, u32, std::sync::Arc<gpui::Image>)>> = std::sync::Mutex::new(Vec::new());
    let id = gryt_core::links::provider_for(url)?.id;
    let path = gryt_core::link_logos::provider_logo(id)?;
    let mut held = CACHE.lock().expect("logo cache");
    if let Some((_, _, image)) = held.iter().find(|(i, c, _)| *i == id && *c == colour) {
        return Some(image.clone());
    }
    let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{}" fill="#{colour:06x}"><path d="{path}"/></svg>"##, gryt_core::link_logos::VIEW_BOX);
    let image = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()));
    held.push((id, colour, image.clone()));
    Some(image)
}

fn card_site(url: &str, site_name: Option<&str>, accent: u32) -> AnyElement {
    let label = gryt_core::links::provider_for(url)
        .map(|p| p.label.to_string())
        .or_else(|| site_name.map(str::to_string))
        .unwrap_or_else(|| gryt_core::links::hostname_of(url));
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(match provider_logo(url, accent) {
            Some(logo) => gpui::img(logo).size(px(15.0)).into_any_element(),
            None => icons::icon(icons::LINK_SIMPLE_BOLD, 15.0, accent).into_any_element(),
        })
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

fn card_skeleton(url: &str, view: &Shared) -> AnyElement {
    let _ = view;
    let accent = gryt_core::links::accent(url, None).unwrap_or(t::ACCENT_9);
    // Each bar sits in a box the height of the line it stands for, so the card does not grow when it lands.
    let bar = |w: f32, h: f32, line: f32| {
        div().h(px(line)).flex().items_center().child(
            div()
                .w(gpui::relative(w))
                .h(px(h))
                .rounded(px(t::radius_sm()))
                .bg(rgba(t::NEUTRAL_A4)),
        )
    };
    div()
        .max_w(px(crate::embeds::max_width(large(view))))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .flex()
        .bg(rgb(t::NEUTRAL_2))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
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
                .child(bar(0.7, 15.0, 14.0 * 1.35))
                .child(bar(0.9, 12.0, 13.0 * 1.4))
                .child(bar(0.6, 12.0, 13.0 * 1.4)),
        )
        .into_any_element()
}

const MENU_ITEM_ICON: f32 = 14.0;

pub(crate) fn menu_item(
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
        .on_pick(
            cx.listener(move |this, _, window, cx| {
                on(this, window, cx);
                this.close_menu();
                cx.notify();
            }),
        )
        .into_any_element()
}

pub(crate) fn menu_rule() -> AnyElement {
    div()
        .my_1()
        .h(px(1.0))
        .bg(rgb(t::BORDER))
        .into_any_element()
}

// What a file offers on a right-click, on its message and in the lightbox.
fn file_items(view: &Shared, file: &str, picture: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let local = images::local_allowed(file);
    let Some(url) = local.then(|| file.to_string()).or_else(|| view.file_url(file, false)) else { return Vec::new() };
    let mut items = Vec::new();
    if picture {
        let from = url.clone();
        items.push(menu_item(
            "menu-copy-image",
            icons::IMAGE_FILL,
            tr("Copy Image").into(),
            t::TEXT,
            move |this, _, cx| {
                let why = match images::cache().get(&from) {
                    None => tr("The image hasn\u{2019}t loaded yet."),
                    Some(image) if crate::picture_copy::copy(&image, cx).is_none() => tr("Couldn\u{2019}t copy the image."),
                    Some(_) => return,
                };
                crate::toasts::push(&mut this.shared.lock().expect("ui state"), crate::toasts::line("copy-image", why, crate::toasts::Tone::Bad, crate::now_ms()));
            },
            cx,
        ));
    }
    let (save, name) = (file.to_string(), crate::sealed_files::name_of(view, file));
    items.push(menu_item("menu-save", icons::DOWNLOAD_SIMPLE_FILL, tr("Save As").into(), t::TEXT, move |this, _, cx| crate::sealed_files::save_as(this, &save, &name, cx), cx));
    if !local && !url.starts_with(crate::sealed_files::PREFIX) {
        let copy = url.clone();
        items.push(menu_item(
            "menu-copy-link",
            icons::COPY_FILL,
            tr("Copy Link").into(),
            t::TEXT,
            move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone())),
            cx,
        ));
        items.push(menu_rule());
        items.push(menu_item("menu-open", icons::ARROW_SQUARE_OUT_FILL, tr("Open in Browser").into(), t::TEXT, move |_, _, cx| cx.open_url(&url), cx));
    }
    items
}

fn report_item(view: &Shared, m: &crate::Message, cx: &mut Context<Client>) -> Option<AnyElement> {
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let mls_row = view.panel == Panel::Messages && view.dm_open.is_some() && view.mls.is_some() && !view.dm_group;
    // The server has no copy of an MLS row, so it takes the reporter's, and only when server:info says so.
    let reportable = !mls_row || (view.mls_reports && !mine && !m.waiting && !m.failed);
    let id = m.message_id.clone();
    (reportable && view.may_here("report_messages")).then(|| menu_item("menu-report", icons::FLAG_FILL, tr("Report").into(), t::TEXT, move |this, _, _| this.report_message(&id), cx))
}

pub fn lightbox_menu(view: &Shared, file: &str, picture: bool, at: gpui::Point<gpui::Pixels>, cx: &mut Context<Client>) -> AnyElement {
    let mut items = file_items(view, file, picture, cx);
    if let Some(m) = view.messages.iter().find(|m| m.files().iter().any(|a| a.file_id == file)) {
        items.extend(report_item(view, m, cx));
    }
    // A press that shuts the menu shouldn't also zoom or shut the lightbox.
    div().absolute().inset_0().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(menu_layer(at, |d, _| d.children(items), cx)).into_any_element()
}

fn menu_layer(at: gpui::Point<gpui::Pixels>, fill: impl FnOnce(gpui::Div, &mut Context<Client>) -> gpui::Div, cx: &mut Context<Client>) -> gpui::Stateful<gpui::Div> {
    let shut = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Client>| {
        this.close_menu();
        cx.notify();
    };
    crate::ui::backdrop("menu-backdrop").on_mouse_down(MouseButton::Left, cx.listener(shut)).on_mouse_down(MouseButton::Right, cx.listener(shut)).child(crate::ui::edge_padded(
        at + gpui::point(px(2.0), px(2.0)),
        gpui::Anchor::TopLeft,
        fill(
            div()
                .flex()
                .flex_col()
                .min_w(px(180.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(crate::probe::probe(MENU_PANEL))
                .p_2()
                .rounded(px(t::radius_popup()))
                .map(crate::ui::glass)
                .text_color(rgb(t::TEXT)),
            cx,
        ),
    ))
}

pub fn context_menu(view: &Shared, search: &gpui::Entity<crate::composer::Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let menu = view.menu.clone()?;
    let m = view
        .messages
        .iter()
        .find(|m| m.message_id == menu.message)
        .cloned()?;
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let may_moderate = view.may_here("manage_messages");
    let can_react = may_react(view, &m);
    let pinned = m.is_pinned();

    let id = m.message_id.clone();
    let body = m.body().to_string();
    let (reply_id, edit_id, pin_id, delete_id) = (id.clone(), id.clone(), id.clone(), id.clone());

    let mut items: Vec<AnyElement> = Vec::new();

    if menu.go_to {
        let go = id.clone();
        items.push(menu_item("menu-go-to", icons::ARROW_RIGHT_BOLD, tr(gryt_core::storage::GO_TO).into(), t::TEXT, move |this, _, _| this.jump_to_message(&go), cx));
        items.push(menu_rule());
    }
    if let Some(file) = menu.file.as_deref() {
        let of_file = file_items(view, file, m.files().iter().any(|a| a.file_id == file && a.is_image()), cx);
        if !of_file.is_empty() {
            items.extend(of_file);
            items.push(menu_rule());
        }
    }

    items.extend(gryt_core::links::extract_urls(&body).iter().find_map(|url| crate::gifs::favorite_item(view, url, cx)));
    if let Some(selected) = crate::text_select::copied_in(&id) {
        items.push(menu_item(
            "menu-copy-selection",
            icons::COPY_FILL,
            tr("Copy").into(),
            t::TEXT,
            move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(selected.clone())),
            cx,
        ));
    }
    if !body.is_empty() {
        items.push(menu_item(
            "menu-copy",
            icons::COPY_FILL,
            tr("Copy Message").into(),
            t::TEXT,
            move |_, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(body.clone())),
            cx,
        ));
    }
    let chain = menu.chain;
    items.push(menu_item(
        "menu-reply",
        icons::ARROW_BEND_UP_LEFT_FILL,
        tr("Reply").into(),
        t::TEXT,
        move |this, window, cx| this.reply_from(chain, &reply_id, window, cx),
        cx,
    ));
    if let Some(label) = crate::thread_panel::offered(view, &id, chain) {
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
    if may_moderate {
        items.push(menu_item(
            "menu-pin",
            if pinned { icons::PUSH_PIN_SLASH_FILL } else { icons::PUSH_PIN_FILL },
            if pinned { tr("Unpin Message").into() } else { tr("Pin Message").into() },
            t::TEXT,
            move |this, _, _| this.pin(&pin_id, !pinned),
            cx,
        ));
    }
    if mine && !m.waiting && !m.failed && !m.body().is_empty() && m.readable() && view.may_here("edit_own_messages") {
        items.push(menu_item(
            "menu-edit",
            icons::PENCIL_SIMPLE_FILL,
            tr("Edit Message").into(),
            t::TEXT,
            move |this, window, cx| this.start_edit(&edit_id, window, cx),
            cx,
        ));
    }
    items.extend(report_item(view, &m, cx));
    if may_moderate || (mine && view.may_here("delete_own_messages")) {
        items.push(menu_item(
            "menu-delete",
            icons::TRASH_SIMPLE_FILL,
            tr("Delete Message").into(),
            t::DANGER_11,
            move |this, _, _| this.request_delete(&delete_id),
            cx,
        ));
    }

    Some(
        menu_layer(menu.at, |d, cx| {
            d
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
                                    .text_size(px(t::TEXT_SM))
                                    .child(src.starts_with(':').then(|| reaction_face(&src, 20.0, view, cx)).flatten().unwrap_or_else(|| src.clone().into_any_element()))
                                    .on_pick(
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
                                    .when(menu.emoji, |d| d.bg(rgb(t::SURFACE_RAISED)))
                                    .gap_2()
                                    .child(icons::icon(icons::SMILEY_WINK_FILL, 16.0, t::NEUTRAL_10))
                                    .child(icons::icon(icons::CARET_RIGHT_BOLD, 12.0, t::MUTED))
                                    .on_pick(
                                        cx.listener(move |this, _, window, cx| {
                                            this.toggle_menu_picker(window, cx);
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .child(menu_rule()))
                    .children(items)
            }, cx)
            .children(menu.emoji.then(|| nested_picker(view, &id, search, scroll, cx)).flatten())
            .into_any_element(),
    )
}

const MENU_PANEL: &str = "menu-panel";
const PICKER_WIDTH: f32 = 440.0;

fn nested_picker(view: &Shared, id: &str, search: &gpui::Entity<crate::composer::Composer>, scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> Option<AnyElement> {
    let panel = crate::probe::bounds(MENU_PANEL)?;
    let room = view.window_width() as f32 - f32::from(panel.right());
    let (at, anchor) = if room >= PICKER_WIDTH + 12.0 {
        (gpui::point(panel.right() + px(4.0), panel.top()), gpui::Anchor::TopLeft)
    } else {
        (gpui::point(panel.left() - px(4.0), panel.top()), gpui::Anchor::TopRight)
    };
    Some(
        gpui::deferred(
            gpui::anchored()
                .position(at)
                .anchor(anchor)
                .snap_to_window_with_margin(px(8.0))
                .child(
                    div()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(picker(id, view, search, scroll, cx))
                        .child(crate::ui::popup_mark()),
                ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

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
        .border_color(rgba(0xffffff33))
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0xffffff1a)))
        .child(icons::icon(glyph, 18.0, 0xf2f2f5))
}

const COLLAPSED_MAX_LINES: usize = 20;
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
            d.child(tr("Show less"))
        } else {
            let (one, more) = (msg("Show {number} more line"), msg("Show {number} more lines"));
            let (text, at) = gryt_core::spans!(if hidden == 1 { one } else { more }, number = hidden);
            d.child(gpui::StyledText::new(text).with_highlights(vec![(at[0].clone(), gpui::HighlightStyle { color: Some(rgb(t::NEUTRAL_12).into()), ..Default::default() })]))
        })
        .child(icons::icon(
            if open { icons::FOLD_CHEVRON_UP } else { icons::FOLD_CHEVRON_DOWN },
            10.0,
            t::NEUTRAL_11,
        ))
        .on_release(
            cx.listener(move |this, _, _, cx| {
                this.toggle_fold(ix);
                cx.notify();
            }),
        )
        .into_any_element()
}

pub fn name_tag(tag: &str, em: f32) -> AnyElement {
    div()
        .id("name-tag")
        .tooltip(crate::ui::tip(tr(gryt_core::name_tags::TAG_TIP)))
        .flex_none()
        .font_family(t::font_ui_mono())
        .text_size(px(em * 0.85))
        .line_height(gpui::relative(1.5))
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(t::NEUTRAL_10))
        .child(tag.to_string())
        .into_any_element()
}

pub fn bot_tag(id: impl Into<gpui::ElementId>, ink: gpui::Rgba, small: bool) -> AnyElement {
    let em = if small { 9.28 } else { 9.92 };
    let (y, x) = if small { (0.13, 0.3) } else { (0.16, 0.36) };
    div()
        .id(id)
        .aria_label(tr("This account is a bot"))
        .tooltip(crate::ui::tip(tr("A bot. Its permissions were granted by a server admin.")))
        .flex()
        .flex_none()
        .items_center()
        .px(px(em * x))
        .py(px(em * y))
        .rounded(px(t::radius_sm()))
        .bg(gpui::Rgba { a: ink.a * 0.16, ..ink })
        .border_1()
        .border_color(gpui::Rgba { a: ink.a * 0.32, ..ink })
        .text_size(px(em))
        .line_height(px(em))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(ink)
        .child(tr("BOT"))
        .into_any_element()
}

fn webhook_tag() -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .px(px(5.0))
        .h(px(16.0))
        .rounded(px(t::radius_sm()))
        .bg(rgb(t::ACCENT_9))
        .text_size(px(10.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::ON_ACCENT))
        .child(tr("BOT"))
        .into_any_element()
}

fn loading_older_line() -> AnyElement {
    div()
        .flex()
        .justify_center()
        .py_2()
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr("Loading older messages...")))
        .into_any_element()
}

fn edited_note(ix: usize, m: &Message) -> AnyElement {
    div()
        .id(("edited", ix))
        .when_some(m.edited_at_ms(), |d, ms| d.tooltip(crate::ui::tip(trf!("Edited {when}", when = crate::locale_stamp(ms)))))
        .text_size(px(10.0))
        .line_height(gpui::relative(1.5))
        .text_color(rgb(t::NEUTRAL_8))
        .child(crate::ui::lift("(edited)"))
        .into_any_element()
}

pub fn row(
    ix: usize,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let row = row_of(crate::text_select::Panel::Main, &view.messages, ix, view, actions, cx);
    if ix == 0 && view.loading_older {
        return div().flex().flex_col().w_full().child(loading_older_line()).child(row).into_any_element();
    }
    if ix == 0 && view.exhausted {
        if let Some(poster) = crate::poster::here(view).and_then(|c| crate::poster::draw(view, c, cx)) {
            return div().flex().flex_col().w_full().child(poster).child(row).into_any_element();
        }
    }
    let after_marker = ix.checked_sub(1).and_then(|p| view.messages.get(p)).is_some_and(|p| view.new_marker.as_deref() == Some(p.message_id.as_str()));
    if !after_marker {
        return row;
    }
    div().flex().flex_col().w_full().child(labelled_divider(tr("New"), t::DANGER_8, t::DANGER)).child(row).into_any_element()
}

pub fn row_of(
    panel: crate::text_select::Panel,
    messages: &[Message],
    ix: usize,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let _panel = crate::text_select::in_panel(panel);
    let Some(m) = messages.get(ix).cloned() else {
        return div().into_any_element();
    };
    let day = m.created_at_ms().and_then(crate::local_day);
    let prev_day = ix
        .checked_sub(1)
        .and_then(|p| messages.get(p))
        .and_then(|p| p.created_at_ms())
        .and_then(crate::local_day);
    let divider = if t::cupertino() {
        imessage::stamp(messages, ix)
    } else if bubbles::on() {
        bubbles::stamp(messages, ix)
    } else {
        (day.is_some() && day != prev_day)
            .then(|| m.created_at_ms().map(|ms| date_separator(&crate::day_label(ms, crate::now_ms()))))
            .flatten()
    };
    let prev = ix.checked_sub(1).and_then(|p| messages.get(p));
    let sealed_from = match (view.panel, view.dm_open.as_deref()) {
        (Panel::Messages, Some(id)) => crate::encrypted_since::since(&view.host, id),
        _ => None,
    };
    let encrypted_here = match (sealed_from, prev.filter(|p| p.sealed.is_none()).and_then(|p| p.created_at_ms()), m.created_at_ms()) {
        (Some(at), Some(before), Some(this)) => before < at && this >= at,
        _ => false,
    };
    let encrypted = encrypted_here.then(|| note_divider(icons::SHIELD_CHECK_FILL, tr(gryt_core::chat_view::ENCRYPTED_FROM)));
    let discord_ends = prev.is_some_and(|p| p.imported_from.is_some()) && m.imported_from.is_none();
    let ends = discord_ends.then(|| note_divider(icons::ARCHIVE_FILL, tr(gryt_core::chat_view::DISCORD_ENDS)));
    let row = row_inner(messages, ix, m, view, actions, cx);
    match (divider, encrypted, ends) {
        (None, None, None) => row,
        (d, s, e) => div().flex().flex_col().w_full().children(d).children(s).children(e).child(row).into_any_element(),
    }
}

fn unencrypted_dot(ix: usize, align_right: bool) -> AnyElement {
    div()
        .id(("not-encrypted", ix as u64))
        .aria_label(tr("Not encrypted"))
        .tooltip(crate::ui::tip(tr(gryt_core::chat_view::NOT_ENCRYPTED_TIP)))
        .absolute()
        .top_0()
        .bottom_0()
        .when(align_right, |d| d.left(px(-17.0)))
        .when(!align_right, |d| d.right(px(-17.0)))
        .w(px(20.0))
        .flex()
        .items_center()
        .justify_center()
        .child(div().size(px(7.0)).rounded_full().bg(rgb(t::DANGER_9)))
        .into_any_element()
}

fn note_divider(icon: &'static str, text: &'static str) -> AnyElement {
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
        .child(div().flex().items_center().gap(px(6.0)).child(icons::icon(icon, 11.0, t::NEUTRAL_10)).child(text))
        .child(rule())
        .into_any_element()
}

// A system line that opens with your own mention reads "You changed the theme".
fn you_first(body: &str, me: &str) -> String {
    let tail = format!("](mention:{me})");
    match body.find(&tail).filter(|_| body.starts_with("[@") && !me.is_empty()) {
        Some(at) if !body[..at].contains(']') => format!("{}{}", tr("You"), &body[at + tail.len()..]),
        _ => body.to_string(),
    }
}

fn date_separator(label: &str) -> AnyElement {
    labelled_divider(label, t::BORDER, t::MUTED)
}

fn labelled_divider(label: &str, line: u32, ink: u32) -> AnyElement {
    let rule = || div().flex_1().h(px(1.0)).bg(rgb(line));
    div()
        .flex()
        .w_full()
        .items_center()
        .gap_3()
        .py_2()
        .pr(px(14.0))
        .relative()
        .child(crate::probe::probe(format!("date-sep:{label}")))
        .child(rule())
        .child(
            crate::dm_pattern::pill_on(div())
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(ink))
                .child(crate::ui::lift(label.to_string())),
        )
        .child(rule())
        .into_any_element()
}

fn role_colour(view: &Shared, sender: Option<&str>) -> Option<u32> {
    let role = &view.members.iter().find(|r| Some(r.id.as_str()) == sender)?.role;
    let hex = view.roles.iter().find(|r| &r.id == role)?.color.clone()?;
    let rgb = u32::from_str_radix(hex.trim_start_matches('#'), 16).ok()?;
    Some(gryt_core::role_color::readable(rgb, !t::is_light()))
}

fn starts_group(messages: &[Message], ix: usize) -> bool {
    let Some(m) = messages.get(ix) else { return false };
    let Some(prev) = ix.checked_sub(1).and_then(|p| messages.get(p)) else { return true };
    let day = |m: &Message| m.created_at_ms().and_then(crate::local_day);
    day(m) != day(prev) || !m.groups_with(prev) || m.reply_to.is_some()
}

static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn twos(messages: &[Message], ix: usize, compact: bool) -> f32 {
    match (messages[ix].is_system_line(), starts_group(messages, ix), compact) {
        (true, ..) => 0.0,
        (false, false, _) => -4.0,
        (false, true, false) => -2.0,
        (false, true, true) => 2.0,
    }
}

thread_local! {
    static BELOW: std::cell::RefCell<(u64, Vec<f32>)> = const { std::cell::RefCell::new((0, Vec::new())) };
}

// GPUI snaps 2px margins to whole device pixels, so rows drift at 125%; this margin carries the remainder.
fn box_bottom(messages: &[Message], ix: usize, compact: bool) -> f32 {
    let scale = f32::from_bits(SCALE.load(std::sync::atomic::Ordering::Relaxed));
    if scale <= 0.0 {
        return -2.0;
    }
    let key = {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (messages.len(), compact, messages.first().map(|m| &m.message_id), messages.last().map(|m| &m.message_id)).hash(&mut h);
        h.finish()
    };
    let below = BELOW.with_borrow_mut(|(at, sums)| {
        if *at != key || sums.len() != messages.len() {
            *sums = vec![0.0; messages.len()];
            for i in (0..messages.len().saturating_sub(1)).rev() {
                sums[i] = sums[i + 1] + twos(messages, i + 1, compact);
            }
            *at = key;
        }
        sums[ix]
    }) * scale;
    let snap = |l: f32| ((l * scale).abs() - 0.5).ceil().copysign(l);
    let want = (below + twos(messages, ix, compact) * scale).round() - below.round();
    let above = snap(-2.0) + if starts_group(messages, ix) { snap(if compact { 6.0 } else { 2.0 }) } else { 0.0 };
    (want - above) / scale
}

// Markdown as this reader sees it: their mentions marked, and channels and roles by name.
pub(crate) fn parsed(text: &str, m: &Message, view: &Shared) -> Vec<markdown::Block> {
    let seen: Vec<(String, String)> = view.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
    let roles: Vec<(String, String, Option<u32>)> = view
        .roles
        .iter()
        .map(|r| {
            let rgb = r.color.as_deref().and_then(|h| u32::from_str_radix(h.trim_start_matches('#'), 16).ok());
            (r.id.clone(), r.name.clone(), rgb.map(|c| gryt_core::role_color::readable(c, !t::is_light())))
        })
        .collect();
    let dm = gryt_core::notification_prefs::is_dm_conversation(&m.conversation_id);
    let held_roles = if dm {
        Vec::new()
    } else {
        gryt_core::permissions::held_role_ids(&view.role, view.role_ids.as_deref())
    };
    let server_base = view.http_base();
    let proxy = |src: &str| view.external_emoji_url(src);
    let ctx = markdown::Ctx {
        me: &view.me,
        host: &view.host,
        channels: &seen,
        suppress_everyone: crate::notify_prefs::suppress_everyone(&view.host),
        revealed: view.revealed.get(&m.message_id).map(Vec::as_slice).unwrap_or(&[]),
        server_base: &server_base,
        members: &view.members,
        roles: &roles,
        held: &held_roles,
        dm,
        external: Some(&proxy),
    };
    markdown::parse_with(text, &ctx)
}

pub(super) enum BarAt {
    // Over the top right corner of a full-width row.
    Over,
    Right,
    // From the left edge while the message is narrower than the bar.
    Left,
}

// The react and reply bar over the message under the pointer.
fn hover_bar(ix: usize, id: &str, held: bool, toolbar: gpui::Div, at: BarAt) -> AnyElement {
    let shown = bar_shown(id, held);
    let id = row_key(id);
    let bar = crate::probe::bounds(&format!("msg-bar:{id}")).map_or(330.0, |b| f32::from(b.size.width));
    let over = crate::probe::bounds(&format!("msg-box:{id}"));
    let from_left = matches!(at, BarAt::Left) && over.is_none_or(|b| f32::from(b.size.width) < bar);
    // In a narrow chat it's moved back in from the edge it would run past.
    let past = over.zip(column()).map_or(0.0, |(b, c)| {
        let past = if from_left { f32::from(b.left() - c.right()) + bar } else { f32::from(c.left() - b.right()) + bar };
        (past + 8.0).max(0.0)
    });
    let bar_id = id.clone();
    div()
        .id(("msg-bar", ix))
        // The bar overhangs the row above. Shown, it keeps that row from taking the bar; hidden, it must not cover that row's hover.
        .when(shown > 0.0, |d| d.block_mouse_except_scroll().on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&bar_id, 2, *on)))
        .absolute()
        .map(|d| match at {
            BarAt::Over => d.top(px(-22.0 - 4.0 * shown)).right(px(12.0)),
            _ if from_left => d.bottom(gpui::relative(1.0)).pb(px(4.0 * shown)).left(px(-past)),
            _ => d.bottom(gpui::relative(1.0)).pb(px(4.0 * shown)).right(px(-past)),
        })
        .opacity(shown.clamp(0.0, 1.0))
        .when(shown <= 0.0, |d| d.invisible())
        .child(crate::ui::scaled(0.9 + 0.1 * shown, toolbar.child(crate::probe::probe(format!("msg-bar:{id}")))))
        .into_any_element()
}

fn bar_shown(id: &str, held: bool) -> f32 {
    let id = row_key(id);
    crate::chat_motion::amount(&format!("bar:{id}"), held || crate::chat_motion::hovered(&id), gryt_core::spring::BOUNCY)
}

// Beside a sender's name: their tag, and whether they're a bot or a webhook.
fn who_tags(ix: usize, m: &Message, view: &Shared) -> Vec<AnyElement> {
    let tag = m.sender_id.as_deref().and_then(|id| view.members.iter().find(|r| r.id == id)).and_then(|r| r.tag.clone());
    let webhook = webhook_cards::from_webhook(m.sender_id.as_deref());
    tag.map(|tag| name_tag(&tag, MD_BODY)).into_iter().chain(m.sender_is_bot.then(|| bot_tag(("bot-tag", ix), rgb(t::TEXT), false))).chain(webhook.then(webhook_tag)).collect()
}

// Where a message came from when nobody sent it here.
fn origin_tags(ix: usize, m: &Message) -> Vec<AnyElement> {
    let discord = m.imported_from.is_some().then(|| {
        div()
            .id(("discord-tag", ix))
            .tooltip(crate::ui::tip(tr(gryt_core::chat_view::DISCORD_TAG_TIP)))
            .px(px(6.0))
            .rounded_full()
            .border_1()
            .border_color(rgb(t::NEUTRAL_7))
            .text_size(px(10.0))
            .font_family(t::font_body_bold())
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(rgb(t::NEUTRAL_10))
            .child(gryt_core::chat_view::DISCORD_TAG)
            .into_any_element()
    });
    let shared = m.shared_by.as_ref().map(|by| {
        div()
            .id(("shared-by", ix))
            .tooltip(crate::ui::tip(trf!("From {name}\u{2019}s copy of this conversation", name = by)))
            .text_size(px(10.0))
            .text_color(rgb(t::NEUTRAL_8))
            .child(trf!("shared by {name}", name = by))
            .into_any_element()
    });
    discord.into_iter().chain(shared).collect()
}

fn row_inner(
    messages: &[Message],
    ix: usize,
    m: Message,
    view: &Shared,
    actions: &tokio::sync::mpsc::UnboundedSender<crate::debug::Request>,
    cx: &mut Context<Client>,
) -> AnyElement {
    let first_in_group = starts_group(messages, ix);
    let system = m.is_system_line();
    let mine = m.sender_id.as_deref().is_some_and(|s| s == view.me);
    let apple = t::cupertino();
    if system && !apple {
        return bubbles::system_row(ix, &m, &view.me, cx);
    }
    let look = crate::message_style::style();
    let compact = look == gryt_core::message_style::Style::Compact;
    let dm_bubble = crate::appearance::dm_look().filter(|_| bubbles::on() && !system).map(|l| if mine { l.sent } else { gryt_core::dm_theme::Fill::Solid { color: l.received } });
    let ink = match (apple, system, &dm_bubble) {
        (true, true, _) => imessage::secondary().into(),
        (true, false, _) => imessage::ink(mine),
        (false, _, Some(f)) => crate::dm_theme_sheet::colour(gryt_core::dm_theme::text(f)),
        (false, _, None) => rgb(t::NEUTRAL_12),
    };
    let align_right = mine && !system && crate::message_style::side() == gryt_core::message_style::Side::Right;
    let group = gpui::SharedString::from(format!("m{ix}"));
    let held = view.hovering.as_deref() == Some(m.message_id.as_str());

    let open = view.unfolded.contains(&m.message_id);
    let flagged: Vec<(usize, usize)> = if !crate::prefs::get(&crate::prefs::BLUR_PROFANITY) {
        Vec::new()
    } else {
        m.profanity_matches.as_deref().unwrap_or_default().iter().map(|r| (r.start, r.end)).collect()
    };
    let marked = crate::smiley_prefs::convert(&markdown::with_profanity(m.body(), &flagged));
    let marked = if system { you_first(&gryt_core::lang::server(&marked), &view.me) } else { marked };
    let seen: Vec<(String, String)> = view
        .channels
        .iter()
        .map(|c| (c.id.clone(), c.name.clone()))
        .collect();
    let invite_only = !(compact && !system && view.tiny()) && gryt_core::links::card_only(m.body());
    let gif_only = !(compact && !system && view.tiny()) && gif_only(&m, view);
    let draws_text = !m.text_fallback && m.poll.is_none() && !m.body().trim().is_empty() && !invite_only && !gif_only;
    let name_colour = role_colour(view, m.sender_id.as_deref()).unwrap_or(if mine { t::ACCENT_11 } else { t::NEUTRAL_12 });
    let mini = compact && !system && view.tiny();
    let lead_time = m.created_at_ms().map(crate::compact_clock).unwrap_or_default();
    let lead_member = m.sender_id.as_deref().filter(|id| view.members.iter().any(|r| r.id == *id));
    let mut lead_inline = false;
    let sealed_note = m.sealed.as_ref().and_then(|_| gryt_core::sealed_message::placeholder(m.sealed_state.unwrap_or(gryt_core::sealed_message::SealedState::Opening)));
    let lines: Vec<AnyElement> = if let Some(note) = sealed_note {
        vec![div().text_size(px(body_px(false))).line_height(leading()).italic().text_color(if dm_bubble.is_some() { ink } else { rgb(t::NEUTRAL_8) }).child(note).into_any_element()]
    } else if !draws_text {
        Vec::new()
    } else if crate::emoji::is_emoji_only(m.body()) {
        let size = crate::display::emoji_size();
        let jumbo = parsed(&marked, &m, view).into_iter().next().filter(|b| !b.line.emoji.is_empty());
        let row = div().text_size(px(size)).line_height(px(size * 1.25));
        vec![match jumbo {
            Some(b) => row.child(line_element_at(ix as u64, &b.line, None, &m.message_id, actions, 1.0)),
            None => row.child(crate::emoji::shortcodes(m.body().trim()).into_owned()),
        }
        .into_any_element()]
    } else if markdown::is_plain(&marked) {
        lead_inline = mini && !m.sender_is_bot;
        marked
            .lines()
            .enumerate()
            .map(|(i, line)| {
                let row = div()
                    .text_size(px(body_px(system)))
                    .line_height(leading())
                    .text_color(ink);
                if i == 0 && lead_inline {
                    let first = led(&markdown::Line { text: line.to_string(), ..Default::default() }, &lead_time, m.who(), name_colour, lead_member);
                    row.child(line_element_at(ix as u64, &first, None, &m.message_id, actions, 1.0)).into_any_element()
                } else {
                    row.child(crate::ui::lift(line.to_string())).into_any_element()
                }
            })
            .collect()
    } else {
        let mut blocks = parsed(&marked, &m, view);
        blocks.retain(|b| b.kind != markdown::Kind::Image || images::cache().get(&b.line.text).is_some());
        if apple && !system {
            blocks.iter_mut().for_each(|b| imessage::restyle(&mut b.line, mine, imessage::code_fill()));
        } else if dm_bubble.is_some() {
            let restyle = |l: &mut markdown::Line| imessage::restyle(l, true, bubbles::code_fill(ink));
            blocks.iter_mut().for_each(|b| {
                restyle(&mut b.line);
                b.cells.iter_mut().flatten().for_each(restyle);
            });
        }
        let code = imessage::code().or_else(|| dm_bubble.as_ref().map(|_| bubbles::code_fill(ink)));
        if let Some(first) = blocks.first_mut().filter(|b| mini && !m.sender_is_bot && b.kind == markdown::Kind::Body) {
            first.line = led(&first.line, &lead_time, m.who(), name_colour, lead_member);
            lead_inline = true;
        }
        let em = body_px(system);
        blocks
            .iter()
            .zip(markdown::gaps(&blocks))
            .enumerate()
            .map(|(b, (blk, gap))| {
                let drawn = block(ix, b, blk, &m.message_id, ink, code, em, actions, large(view), cx);
                if gap > 0.0 { div().mt(px(em * gap)).child(drawn).into_any_element() } else { drawn }
            })
            .collect()
    };
    if system {
        return imessage::system_row(ix, lines);
    }
    let hidden = lines.len().saturating_sub(COLLAPSED_MAX_LINES);
    let hidden = if hidden < WORTH_FOLDING_LINES { 0 } else { hidden };
    let body: Vec<AnyElement> = if open || hidden == 0 {
        lines
    } else {
        lines.into_iter().take(COLLAPSED_MAX_LINES).collect()
    };
    let poll_first = body.is_empty() && m.files().is_empty();

    let id_reply = m.message_id.clone();
    let id_react = m.message_id.clone();
    let id_picker = m.message_id.clone();
    let attachments = m.attachment_count();
    let edited = m.was_edited();
    let can_react = may_react(view, &m);
    let in_chain = view.chain.is_some() && crate::text_select::current_panel() == crate::text_select::Panel::Thread;

    let mut toolbar = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(2.0))
        .px(px(5.0))
        .py(px(3.0))
        .rounded(px(12.0))
        .map(|d| if crate::ui::glassy() { crate::ui::bar_glass(d) } else { d.bg(rgb(t::NEUTRAL_3)).border_1().border_color(rgb(t::NEUTRAL_6)) })
        .shadow_lg()
        .children(crate::reactions::frequent(&view.host, 4).into_iter().filter(|_| can_react).enumerate().map(|(i, src)| {
            let src = src.to_string();
            let on = id_react.clone();
            bar_button(("quick", i as u64), cx).aria_label(trf!("React with {emoji}", emoji = src))
                .child(src.starts_with(':').then(|| reaction_face(&src, 21.0, view, cx)).flatten().unwrap_or_else(|| div().text_size(px(21.0)).child(src.clone()).into_any_element()))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.react(&on, &src);
                        cx.notify();
                    }),
                )
        }))
        .when(can_react, |d| d.child({
            let on = id_picker.clone();
            bar_button("open-picker", cx).aria_label(tr("React with another emoji"))
                .child(icons::icon(icons::SMILEY_WINK_BOLD, 20.0, t::NEUTRAL_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.toggle_picker(&on, window, cx);
                        cx.notify();
                    }),
                )
        }))
        .when(can_react, |d| d.child(
            div()
                .w(px(1.0))
                .h(px(22.0))
                .mx(px(4.0))
                .bg(rgb(t::NEUTRAL_6)),
        ))
        .child({
            let on = id_reply.clone();
            bar_button("reply", cx).aria_label(tr("Reply"))
                .child(icons::icon(
                    icons::ARROW_BEND_UP_LEFT_BOLD,
                    20.0,
                    t::NEUTRAL_11,
                ))
                .on_release(
                    cx.listener(move |this, _, window, cx| {
                        this.reply_from(in_chain, &on, window, cx);
                        cx.notify();
                    }),
                )
        });
    // Finding the chain walks every message, so only the row whose bar shows does it.
    if let Some(label) = (bar_shown(&m.message_id, held) > 0.0).then(|| crate::thread_panel::offered(view, &m.message_id, in_chain)).flatten() {
        let on = m.message_id.clone();
        toolbar = toolbar.child(
            bar_button("thread", cx).aria_label(label)
                .child(icons::icon(icons::CHAT_CIRCLE_BOLD, 20.0, t::NEUTRAL_11))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.open_thread(&on, None);
                        cx.notify();
                    }),
                ),
        );
    }
    let on = m.message_id.clone();
    toolbar = toolbar.child(
        bar_button("more", cx).aria_label(tr("More"))
            .child(icons::icon(icons::DOTS_THREE_BOLD, 20.0, t::NEUTRAL_11))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    crate::ui::menu_pressed(e.position);
                    this.open_menu(e.position, &on, None);
                    cx.notify();
                }),
            ),
    );

    if apple || bubbles::on() {
        let parts = imessage::Parts { body, hidden, open, emoji_only: crate::emoji::is_emoji_only(m.body()), draws_text, toolbar, channels: seen };
        let draw = if apple { imessage::row } else { bubbles::row };
        return draw(messages, ix, &m, parts, view, actions, cx);
    }
    let name_line = first_in_group.then(|| {
            div()
                .flex()
                .when(align_right, |d| d.justify_end())
                .items_baseline()
                .gap_2()
                .mb(px(2.0))
                .child({
                    let name = div()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(role_colour(view, m.sender_id.as_deref()).unwrap_or(if mine {
                            t::ACCENT_11
                        } else {
                            t::NEUTRAL_12
                        })))
                        .child(crate::ui::lift(m.who().to_string()));
                    name_link(&m, view, format!("chat-name:{}", m.message_id), name, cx)
                })
                .children(who_tags(ix, &m, view))
                .child(
                    div()
                        .id(("sent-at", ix))
                        .when_some(m.created_at_ms(), |d, ms| d.tooltip(crate::ui::tip(crate::full_date(ms))))
                        .text_size(px(12.0))
                        .line_height(px(18.0))
                        .text_color(rgb(t::NEUTRAL_11))
                        .child(crate::ui::lift(clock(&m))),
                )
                .children(origin_tags(ix, &m))
                .children(edited.then(|| edited_note(ix, &m)))
        });
    let roles = gryt_core::permissions::held_role_ids(&view.role, view.role_ids.as_deref());
    let mentioned = gryt_core::mentions::mentions_viewer(
        m.body(),
        m.text_fallback,
        m.sender_id.as_deref(),
        Some(view.me.as_str()),
        Some((crate::notify_prefs::suppress_everyone(&view.host), roles.as_slice())),
    );
    let probe_id = m.message_id.clone();
    let marked = view.jump_mark.as_ref().is_some_and(|(id, until)| *id == m.message_id && crate::now_ms() < *until);
    let box_radius = t::radius_md() + 8.0;
    let dim = 1.0 - 0.3 * crate::chat_motion::amount(&format!("failed:{probe_id}"), m.failed, gryt_core::spring::QUICK);
    let wide = !align_right;
    let inner = div()
        .id(("msg-box", ix))
        .relative()
        .opacity(dim)
        .child(crate::probe::probe(format!("msg-box:{}", row_key(&probe_id))))
        .flex()
        .flex_col()
        .when(align_right, |d| d.text_right().items_end())
        .max_w_full()
        .mt(px(-2.0))
        .mb(px(box_bottom(messages, ix, compact)))
        .p_2()
        .rounded(px(t::radius_md() + 8.0))
        .when(mentioned && !held, |d| d.bg(rgba(0x968aff24)))
        .when(held, |d| d.bg(rgb(t::NEUTRAL_4)))
        .children((view.dm_group && gryt_core::chat_view::marked_unencrypted(&m) && !view.dm_open.as_deref().is_some_and(|id| crate::not_encrypted::marks_hidden(&view.host, id))).then(|| unencrypted_dot(ix, align_right)))
        .when(compact, |d| d.children(reply_quote(&m, messages, &seen, cx)))
        .map(|d| {
            if hidden == 0 {
                return d.children(body);
            }
            let fade = gpui::linear_gradient(180.0, gpui::linear_color_stop(gpui::Hsla::from(rgb(t::NEUTRAL_3)).opacity(0.0), 0.0), gpui::linear_color_stop(rgb(t::NEUTRAL_3), 1.0));
            d.child(
                div().flex().child(
                    div()
                        .relative()
                        .min_w_0()
                        .max_w_full()
                        .flex()
                        .flex_col()
                        .children(body)
                        .child(div().flex().child(fold_toggle(ix, hidden, open, cx)))
                        .when(!open, |d| {
                            d.child(div().absolute().left_0().right_0().bottom(px(25.6)).h(px(48.0)).bg(fade))
                        }),
                ),
            )
        })
        .when(m.pinned_at.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_size(px(10.0))
                    .text_color(rgb(t::NEUTRAL_9))
                    .child(icons::icon(icons::PUSH_PIN_FILL, 10.0, t::NEUTRAL_9))
                    .child(crate::ui::lift(tr("pinned"))),
            )
        })
        .when(edited && !first_in_group, |d| d.child(div().flex().child(edited_note(ix, &m))))
        .when(marked, |d| {
            d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).right(px(-4.0)).bottom(px(-4.0)).rounded(px(box_radius + 4.0)).border_2().border_color(rgb(t::ACCENT_11)))
        })
        .children((attachments > 0 && m.files().is_empty()).then(|| {
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::SECONDARY_11))
                .child(trn!(attachments, "{count} file", "{count} files"))
        }))
        .children((!m.files().is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .py(px(2.0))
                .children(attachment_elements(ix, &m, view, cx))
        }))
        .children(m.failed.then(|| failed_line(&m)))
        .children(m.waiting.then(|| div().mt(px(2.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::NEUTRAL_9)).child(tr(gryt_core::chat_view::WAITING_LINE))))
        .children(poll_card(ix, &m, poll_first, view, cx))
        .children(webhook_cards(ix, &m, actions, view, cx))
        .children(link_cards(ix, &m, mine, draws_text, false, view, cx).map(|cards| div().flex().flex_col().gap_1().py(px(2.0)).children(cards)))
        .children(reaction_pills(&m, view, cx))
        .children(thread_button(&m, view, cx))
        // Last, so it paints over link cards and banners in the body.
        .child(hover_bar(ix, &probe_id, held, toolbar, if wide { BarAt::Over } else { BarAt::Right }));
    let hover_id = row_key(&probe_id);
    let content = div()
        .flex()
        .flex_col()
        .self_stretch()
        .mx(px(-8.0))
        .when(align_right, |d| d.items_end())
        .when(!align_right && !wide, |d| d.items_start())
        .child(
            div()
                .flex()
                .flex_col()
                .when(align_right, |d| d.items_end())
                .max_w_full()
                .when(wide, |d| d.w_full())
                .id(("msg-hover", ix))
                .on_hover(move |on: &bool, _, _| crate::chat_motion::set_hovered(&hover_id, 1, *on))
                .child(crate::fade::over(inner, rgb(t::NEUTRAL_4), None).lit(crate::chat_motion::on_bar(&row_key(&probe_id)))),
        );

    let has_text = !m.body().trim().is_empty();
    let mut content = Some(content);
    let column = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .children(name_line.filter(|_| !compact))
        .children(if compact { None } else { content.take() });

    let mut lead_name = Some(name_link(&m, view, format!("chat-name:{}", m.message_id), div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(name_colour)).child(m.who().to_string()), cx));
    let mut lead_row = || {
        div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .when(align_right, |d| d.flex_row_reverse())
            .child(div().text_size(px(11.0)).text_color(rgb(t::NEUTRAL_9)).child(lead_time.clone()))
            .children(lead_name.take())
            .children(m.sender_is_bot.then(|| bot_tag(("bot-tag", ix), rgb(t::TEXT), false)))
    };
    let mini_row = (compact && mini).then(|| {
        div()
            .flex()
            .flex_col()
            .w_full()
            .mt(px(if first_in_group { 6.0 } else { 0.0 }))
            .when(align_right, |d| d.items_end())
            .when(!align_right, |d| d.items_start())
            .when(!lead_inline, |d| d.child(lead_row()))
            .children(content.take())
    });
    let mut compact_name = Some(name_link(&m, view, format!("chat-name:{}", m.message_id), div().flex_none().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(name_colour)).child(m.who().to_string()), cx));
    let compact_row = (compact && !mini).then(|| {
        div()
            .flex()
            .w_full()
            .gap(px(8.0))
            .when(align_right, |d| d.flex_row_reverse())
            .mt(px(if first_in_group { 6.0 } else { 0.0 }))
            .when(has_text, |d| d.items_baseline())
            .when(!has_text, |d| d.items_start())
            .child(compact_time(&m, align_right))
            .children(compact_name.take())
            .children(m.sender_is_bot.then(|| bot_tag(("bot-tag", ix), rgb(t::TEXT), false)))
            .child(div().flex().flex_col().flex_1().min_w(px(0.0)).children(content.take()))
    });

    let cozy_row = (!compact).then(|| {
        if first_in_group {
            div()
                .flex()
                .gap_3()
                .items_start()
                .w_full()
                .when(align_right, |d| d.flex_row_reverse())
                .child(avatar(&m, view, 51.0, cx))
                .child(column)
        } else {
            div()
                .flex()
                .w_full()
                .when(align_right, |d| d.pr(px(63.0)))
                .when(!align_right, |d| d.pl(px(63.0)))
                .child(column)
        }
    });

    let reply = (!compact && !align_right).then(|| reply_row(&m, messages, &seen, view, cx)).flatten();
    let hovered = div().flex().flex_col().w_full().children(reply).children(cozy_row).children(compact_row).children(mini_row);

    let menu_for = m.message_id.clone();
    div()
        .id(ix)
        .role(gpui::Role::ListItem)
        .group(group)
        .relative()
        .child(crate::probe::probe(format!("msg-row:{probe_id}")))
        .flex()
        .flex_col()
        .w_full()
        .pr(px(14.0))
        .when(ix + 1 == messages.len(), |d| d.pb(px(2.0)))
        // Padding, not margin: `list` measures an item without its root's margin.
        .pt(px(if !compact && first_in_group { 12.0 } else { 0.0 }))
        .child(hovered)
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                this.open_menu(e.position, &menu_for, None);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn gif_only(m: &Message, view: &Shared) -> bool {
    use gryt_core::links;
    let in_mls_dm = view.panel == crate::Panel::Messages && view.dm_open.is_some() && view.mls.is_some();
    if in_mls_dm || view.token.is_empty() || !links::link_only(m.body()) || !view.may_here("use_link_previews") {
        return false;
    }
    let urls = links::extract_urls(m.body());
    urls.first().is_some_and(|url| !crate::embeds::is_dismissed(&m.message_id, url) && shows_gif(url, view))
}

// Here or on its way. A link that leads nowhere stays readable.
fn shows_gif(url: &str, view: &Shared) -> bool {
    gryt_core::links::is_gif(url) && match previews::cache().get(&view.http_base(), &view.token, url) {
        Some(data) => gif(&data, view).is_some(),
        None => !previews::cache().refused(&view.http_base(), url),
    }
}

// Where a gif is fetched from, and its size.
fn gif(data: &gryt_core::links::Preview, view: &Shared) -> Option<(String, (u32, u32))> {
    let src = view.preview_image_url(data.image_id.as_deref()?)?;
    let sized = data.image_width.zip(data.image_height).filter(|&(w, h)| w > 0 && h > 0)?;
    (images::cache().state(&src) != Some("failed")).then_some((src, sized))
}

pub(crate) fn link_cards(ix: usize, m: &Message, mine: bool, draws_text: bool, tail_last: bool, view: &Shared, cx: &mut Context<Client>) -> Option<Vec<AnyElement>> {
    let in_mls_dm = view.panel == crate::Panel::Messages && view.dm_open.is_some() && view.mls.is_some();
    let previews = !in_mls_dm && (!m.waiting && draws_text || gif_only(m, view)) && view.may_here("use_link_previews");
    let found = if m.text_fallback || m.poll.is_some() { Vec::new() } else { gryt_core::links::extract_urls(m.body()) };
    let invites: Vec<_> = found.iter().filter_map(|u| Some((u, gryt_core::add_server::posted_invite(u)?))).take(2).collect();
    let themes: Vec<_> = found.iter().filter(|u| gryt_core::theme::library::is_theme_link(u)).take(2).collect();
    let urls: Vec<_> = if previews { found.iter().filter(|u| !invites.iter().any(|(i, _)| i == u) && !themes.contains(u)).cloned().collect() } else { Vec::new() };
    let last = urls.len().min(4).saturating_sub(1);
    let mut cards: Vec<AnyElement> = invites.iter().enumerate().map(|(n, (url, i))| crate::invite_card::card(ix, n, url, &i.host, &i.code, mine, cx)).collect();
    let who = m.sender_id.as_deref().and_then(|id| view.members.iter().find(|r| r.id == id)).map(|r| r.name.clone()).or_else(|| m.sender_nickname.clone());
    cards.extend(themes.iter().enumerate().map(|(n, url)| crate::theme_card::card(ix, invites.len() + n, url, who.as_deref(), mine, cx)));
    cards.extend(urls.iter().take(4).enumerate().filter_map(|(n, url)| embed(ix, n, m, mine, url, tail_last && n == last, view, cx)));
    (!cards.is_empty()).then_some(cards)
}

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
                            .map(|d| crate::ui::bar_glass_or(d, t::NEUTRAL_3, t::NEUTRAL_6))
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
                            .child(div().child(tr("Jump to present")))
                            .child(icons::icon(icons::ARROW_DOWN_BOLD, 12.0, t::NEUTRAL_12)),
                    )
                    .on_release(
                        cx.listener(|this, _, _, cx| {
                            this.jump_to_present();
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

fn welcome(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let channel = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref());
    let name = channel
        .map(|c| crate::emoji::shortcodes(&c.name).into_owned())
        .unwrap_or_else(|| "channel".to_string());
    let voice = channel.is_some_and(|c| c.kind == "voice");
    let dm = open_dm_title(view).map(|n| crate::emoji::shortcodes(&n).into_owned());
    let copy = dm.as_ref().and(view.dm_open.as_ref()).and_then(|id| Some((id.clone(), *view.dm_copy.get(id)?)));
    let (title, line, history) = match &dm {
        Some(peer) if copy.is_some() => (
            trf!("You and {peer}.", peer),
            if matches!(copy, Some((_, crate::mls_desktop::Copy::Asking))) { tr(gryt_core::chat_view::DM_COPY_ASKING) } else { tr(gryt_core::chat_view::DM_COPY_MISSING) }.to_string(),
            gryt_core::chat_view::dm_history_line(&view.server),
        ),
        Some(peer) => (
            trf!("You and {peer}.", peer),
            if view.dm_group && view.dm_seal != gryt_core::dm_privacy::Decision::Seal { tr(gryt_core::chat_view::DM_EMPTY_CLEAR_LINE) } else { tr(gryt_core::chat_view::DM_EMPTY_LINE) }.to_string(),
            gryt_core::chat_view::dm_history_line(&view.server),
        ),
        None => (
            trf!("{channel} is open.", channel = format!("{}{name}", if voice { "" } else { "#" })),
            tr("There\u{2019}s nothing to catch up on. Start wherever you like.").to_string(),
            tr("The first message begins the history.").to_string(),
        ),
    };
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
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
                            t::ACCENT_11,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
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
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(t::TEXT_LG))
                                .text_color(rgb(t::MUTED))
                                .when(matches!(copy, Some((_, crate::mls_desktop::Copy::Asking))), |d| d.child(crate::ui::spinner("dm-copy-asking", 16.0)))
                                .child(div().min_w(px(0.0)).child(line)),
                        )
                        .children(copy.filter(|(_, c)| *c == crate::mls_desktop::Copy::Missing).map(|(conversation_id, _)| {
                            div().mt_4().flex().child(crate::ui::button("dm-copy-again", crate::ui::Tone::Primary, crate::ui::Size::Small).child(tr("Try again")).on_release(cx.listener(move |this, _, _, cx| {
                                let mut st = this.shared.lock().expect("ui state");
                                st.dm_copy.insert(conversation_id.clone(), crate::mls_desktop::Copy::Asking);
                                if let Some(mls) = &st.mls {
                                    let _ = mls.send(crate::mls_desktop::Job::AskOwn { conversation_id: conversation_id.clone() });
                                }
                                cx.notify();
                            })))
                        })),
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

pub(crate) fn open_dm_title(view: &Shared) -> Option<String> {
    if view.panel != Panel::Messages || view.mls.is_none() {
        return None;
    }
    let id = view.dm_open.as_deref()?;
    let held = crate::dm_feeds::store().for_host(&view.host);
    Some(held.iter().find(|c| c.conversation_id == id).map(gryt_core::dm::conversation_title).unwrap_or_else(|| tr("Direct message").into()))
}

pub(crate) fn dm_peer(view: &Shared) -> Option<String> {
    let id = view.dm_open.as_deref()?;
    let c = crate::dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id)?;
    (!c.is_group()).then(|| c.other.map(|o| o.server_user_id)).flatten()
}

fn dm_header_parts(view: &Shared, cx: &mut Context<Client>) -> Option<(AnyElement, AnyElement)> {
    let id = view.dm_open.as_deref().filter(|_| view.panel == Panel::Messages && view.mls.is_some())?;
    let c = crate::dm_feeds::store().for_host(&view.host).into_iter().find(|c| c.conversation_id == id)?;
    // The phone app's header: the name with the server under it, and round buttons.
    let side = 36.0;
    let face = if c.is_group() {
        crate::group_face::face(view, &c, side)
    } else {
        let who = c.other.clone().unwrap_or_default();
        let picture = view.avatar_url(&who.server_user_id).and_then(|url| images::cache().get(&url));
        let status = view.members.iter().find(|m| m.id == who.server_user_id).map(|m| m.presence.clone()).filter(|p| !p.is_empty());
        div()
            .relative()
            .flex_none()
            .child(crate::ui::avatar_for(&who.nickname, who.avatar_worn.as_deref(), picture, side))
            .children(status.map(|p| {
                div().absolute().right(px(-1.0)).bottom(px(-1.0)).p(px(2.5)).rounded_full().bg(rgb(t::NEUTRAL_3)).child(div().size(px(9.0)).rounded(px(4.5)).bg(rgb(t::presence_colour(&p))))
            }))
            .into_any_element()
    };
    let server = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let clear = c.is_group() && view.dm_seal != gryt_core::dm_privacy::Decision::Seal;
    let warning = clear.then(|| {
        let badge = div()
            .id("dm-header-encrypted")
            .flex()
            .items_center()
            .gap_1()
            .text_color(rgb(t::DANGER_11))
            .child(icons::icon(icons::SHIELD_SLASH_FILL, 11.0, t::DANGER_11))
            .child(tr("Not encrypted"));
        div().flex().flex_none().items_center().gap(px(6.0)).child("\u{b7}").child(crate::not_encrypted::badge(badge, view, &c, &server, cx))
    });
    let subtitle = div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(6.0))
        .text_size(px(13.0))
        .line_height(px(17.0))
        .text_color(rgb(t::NEUTRAL_11))
        .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(server.clone()))
        .children(warning)
        .into_any_element();
    Some((face, subtitle))
}

fn in_call_pill(view: &Shared, id: &str, on: fn(&mut Client), cx: &mut Context<Client>) -> AnyElement {
    let since = view.state.session_starts.get(id).copied().or(view.call_since);
    let seconds = gryt_core::call_clock::elapsed(since, crate::now_ms());
    div()
        .id("in-call-pill")
        .role(gpui::Role::Button)
        .aria_label(tr("Show call"))
        .flex()
        .flex_none()
        .h(px(32.0))
        .items_center()
        .gap(px(6.0))
        .px_3()
        .rounded_full()
        .cursor_pointer()
        .bg(rgb(t::SUCCESS_3))
        .border_1()
        .border_color(rgb(t::SUCCESS_6))
        .text_size(px(13.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::SUCCESS_11))
        .child(icons::icon(icons::PHONE_FILL, 14.0, t::SUCCESS_11))
        .child(trf!("In the call \u{b7} {time}", time = gryt_core::call_clock::session_clock(seconds)))
        .on_release(cx.listener(move |this, _, _, cx| {
            on(this);
            cx.notify();
        }))
        .into_any_element()
}

// In a window too narrow for both, a hidden server call comes back from here.
pub fn server_call_pill(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.in_voice.as_deref().filter(|_| view.shows_switch_to_call())?;
    let on: fn(&mut Client) = if view.panel == Panel::Messages { Client::back_to_call } else { |c| c.show_call() };
    Some(in_call_pill(view, id, on, cx))
}

fn show_own_call(c: &mut Client) {
    let tiny = c.shared.lock().expect("ui state").tiny();
    if tiny { c.open_voice_sheet() } else { c.show_call() }
}

// `start_calls` gates ringing only; answering is `join_voice`.
fn call_action(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if open_dm_title(view).is_none() {
        return server_call_pill(view, cx);
    }
    let id = view.dm_open.clone().filter(|_| open_dm_title(view).is_some())?;
    if view.in_voice.as_deref() == Some(id.as_str()) {
        return Some(in_call_pill(view, &id, show_own_call, cx));
    }
    if let Some(pill) = server_call_pill(view, cx) {
        return Some(pill);
    }
    if !(view.can("send_direct_messages") && view.can("start_calls")) {
        return None;
    }
    if view.outgoing_call.as_ref().is_some_and(|r| r.conversation_id == id) {
        return Some(
            crate::ui::button("dm-call-cancel", crate::ui::Tone::Primary, crate::ui::Size::Small)
                .child(crate::ui::lift(tr("Cancel")))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.stop_call(&id);
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    Some(round("dm-call", tr("Call"), icons::PHONE_FILL, t::TEXT, move |this, _, _| this.start_call(&id), cx))
}

fn header(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let dm = open_dm_title(view);
    let tiny_dm = view.tiny() && dm.is_some();
    let dm_parts = dm_header_parts(view, cx);
    let dm_open = dm_parts.is_some();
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
    let description = channel.map(|c| c.description.clone()).unwrap_or_default();
    // At a phone's width a channel's header is the phone's too: the server's picture, the name and what it's for.
    let parts = match channel.filter(|_| view.tiny()) {
        Some(_) => {
            let about = div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.5)).line_height(px(16.0)).text_color(rgb(t::NEUTRAL_11)).child(crate::emoji::shortcodes(description.trim()).into_owned());
            Some((crate::phone_size::channel_face(view), if description.trim().is_empty() { div().into_any_element() } else { about.into_any_element() }))
        }
        None => dm_parts,
    };
    let of_channel = channel.is_some();
    let lead = div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap_2()
        .children(crate::phone_size::back(view, cx))
        .children(parts.is_none().then(|| {
            div()
                .flex_none()
                .text_size(px(16.0))
                .text_color(rgb(t::NEUTRAL_11))
                .child(match channel {
                    Some(c) => crate::channel_look::glyph(c, 18.0, crate::poster::tint(c).unwrap_or(t::NEUTRAL_11)),
                    None if dm.is_some() && !tiny_dm => icons::icon(icons::USER_FILL, 18.0, t::NEUTRAL_11),
                    None => icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 18.0, t::NEUTRAL_11),
                })
        }))
        .child(match parts {
            Some((face, subtitle)) => div()
                .id("dm-info-toggle")
                .role(gpui::Role::Button)
                .aria_label(tr("Conversation info"))
                .flex()
                .min_w(px(0.0))
                .items_center()
                .gap(px(10.0))
                .cursor_pointer()
                .on_release(cx.listener(move |this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    if of_channel { st.channel_sheet = Some(crate::channel_sheet::Page::About) } else { crate::dm_info::toggle(&mut st) }
                    drop(st);
                    cx.notify();
                }))
                .child(face)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(17.0)).line_height(px(22.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::NEUTRAL_12)).child(match channel {
                                    Some(c) => channel_name(&c.name, &view.http_base(), true),
                                    None => title.clone().into_any_element(),
                                }))
                                .child(icons::icon(icons::CARET_RIGHT_BOLD, 12.0, t::NEUTRAL_11)),
                        )
                        .child(subtitle),
                )
                .into_any_element(),
            None => div()
                .flex_none()
                .min_w(px(0.0))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .line_height(px(28.0))
                .map(|d| if t::cupertino() {
                    d.text_size(px(15.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD)
                } else {
                    d.text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
                })
                .text_color(rgb(t::NEUTRAL_12))
                .child(match channel {
                    Some(c) => channel_name(&c.name, &view.http_base(), true),
                    None => title.into_any_element(),
                })
                .into_any_element(),
        })
        .children((!view.tiny()).then(|| crate::create_channel::beside_the_name(&description)).flatten());
    let buttons = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        // Cupertino: trailing toolbar items share one glass capsule, as in Apple's Mac toolbars.
        .when(t::cupertino(), |d| d.px_1().py(px(3.0)).rounded_full().map(crate::ui::bar_glass))
        .when(dm_open, |d| d.gap_2())
        .children(call_action(view, cx))
        .children((!view.tiny()).then(|| {
            let colour = if view.panel == Panel::Search || view.dm_search { t::ACCENT_11 } else if dm_open { t::TEXT } else { t::NEUTRAL_11 };
            let press = |this: &mut Client, _: &mut Window, _: &mut Context<Client>| {
                if this.shared.lock().expect("ui state").panel == Panel::Messages {
                    crate::search_panel::toggle_dm(this);
                } else {
                    this.open_panel(Panel::Search);
                }
            };
            if dm_open { round("search-panel", tr("Search"), icons::MAGNIFYING_GLASS_BOLD, colour, press, cx) } else { action("search-panel", tr("Search"), icons::MAGNIFYING_GLASS_BOLD, colour, press, cx) }
        }))
        .children((!dm_open).then(|| {
            div()
                .relative()
                .child(action(
                    "pins-panel",
                    tr("Pinned messages"),
                    icons::PINNED_MESSAGES,
                    t::NEUTRAL_11,
                    |this, _, _| crate::panels::toggle_pins(this),
                    cx,
                ))
                .when(view.panel == Panel::Pins && !view.tiny(), |d| d.child(gpui::deferred(crate::panels::pins_popover(view, cx)).with_priority(1)))
        }))
        .children((channel.is_some() && !view.tiny()).then(|| {
            div()
                .relative()
                .child(action(
                    "chat-more",
                    tr("More"),
                    icons::DOTS_THREE_BOLD,
                    t::NEUTRAL_11,
                    |this, _, _| {
                        if crate::now_ms() - MORE_CLOSED.load(std::sync::atomic::Ordering::Relaxed) < 100 {
                            return;
                        }
                        let mut st = this.shared.lock().expect("ui state");
                        st.more_menu = !st.more_menu;
                    },
                    cx,
                ))
                .when(view.more_menu, |d| d.child(gpui::deferred(more_menu(view, cx)).with_priority(1)))
        }));
    match channel.filter(|c| crate::poster::has_strip(c)) {
        Some(c) => crate::poster::strip(view, c, lead.into_any_element(), buttons.into_any_element()),
        None => div()
            .flex()
            .min_w(px(0.0))
            .items_center()
            .gap_2()
            .map(|d| if dm_open { d.pb_2() } else { d.mb_4().pb_3() })
            .when(!t::cupertino() && !dm_open, |d| d.border_b_1().border_color(rgb(t::NEUTRAL_6)))
            .child(lead.when(crate::ui::over_picture(), |d| d.px_3().py(px(5.0)).rounded_full().map(crate::ui::bar_glass)))
            .child(div().flex_1().min_w(px(0.0)).self_stretch().when(crate::titlebar::flush(), window_drag))
            .child(buttons)
            .into_any_element(),
    }
}

// The flush Cupertino window has no title bar, so the header's empty stretch moves the window like the sidebar's top strip.
fn window_drag(d: gpui::Div) -> gpui::Div {
    d.on_mouse_down(gpui::MouseButton::Left, |e, window, _| if e.click_count == 2 { window.zoom_window() } else { window.start_window_move() })
}

static MORE_CLOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(crate) fn close_more(c: &Client) {
    MORE_CLOSED.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
    c.shared.lock().expect("ui state").more_menu = false;
    crate::sidebar_menu::close_sub();
}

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
    let mut items = vec![side_item("more-channels", icons::SIDEBAR_SIMPLE_FILL, Side::Left, view.left_fold.pinned, tr("Hide channels"), tr("Keep channels open"), cx)];
    if view.can("view_members") {
        items.push(side_item("more-members", icons::SIDEBAR_SIMPLE_FILL_MIRRORED, Side::Right, view.right_fold.pinned, tr("Hide members"), tr("Keep members open"), cx));
    }
    items.push(crate::sidebar_menu::rule());
    if let Some(open) = view.open.clone() {
        items.push(crate::sidebar_menu::level_menu(view, view.host.clone(), gryt_core::notification_prefs::Scope::Channel(open), None, cx));
    }
    div()
        .id("chat-more-menu")
        .absolute()
        .top(px(32.0))
        .right_0()
        .flex()
        .flex_col()
        .min_w(px(240.0))
        .p_2()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::glass)
        .text_color(rgb(t::TEXT))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            close_more(this);
            cx.notify();
        }))
        .children(items)
        .into_any_element()
}

// As the web rows' `background 0.1s ease` when the picked row moves.
pub(crate) fn picked_bg(key: &str, on: bool) -> gpui::Rgba {
    let a = crate::call_motion::glide(key, if on { 1.0 } else { 0.0 }, 100.0, crate::now_ms(), |p| t::cubic_bezier(0.25, 0.1, 0.25, 1.0, p));
    gpui::Rgba { a, ..rgb(t::NEUTRAL_4) }
}

#[derive(Default)]
struct Suggest {
    scroll: gpui::ScrollHandle,
    item: Option<usize>,
    glide: Option<(f32, f32, i64)>,
}

thread_local! {
    static SUGGEST: std::cell::RefCell<std::collections::HashMap<&'static str, Suggest>> = Default::default();
}

// The wheel glide's decay (UIScrollView's .fast, tau 0.0995 s), so following the highlight feels like a wheel notch.
const SUGGEST_TAU_MS: f32 = 99.5;

// The highlight only moves on arrow keys, so following it never pulls the list from under the mouse.
pub(crate) fn suggest_scroll(key: &'static str, item: Option<usize>) -> gpui::ScrollHandle {
    SUGGEST.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.entry(key).or_default();
        let scroll = st.scroll.clone();
        let Some(item) = item else {
            *st = Suggest { scroll: scroll.clone(), ..Default::default() };
            scroll.set_offset(gpui::point(px(0.0), px(0.0)));
            return scroll;
        };
        let now = crate::now_ms();
        let at = f32::from(scroll.offset().y);
        if st.item.replace(item) != Some(item) {
            if let Some(row) = scroll.bounds_for_item(item) {
                let mid = |b: gpui::Bounds<gpui::Pixels>| f32::from(b.origin.y + b.size.height / 2.0);
                let to = (at - (mid(row) - mid(scroll.bounds()))).clamp(-f32::from(scroll.max_offset().y), 0.0);
                st.glide = Some((to, at, now));
            }
        }
        if let Some((to, last, since)) = st.glide {
            if (at - last).abs() > 0.5 {
                st.glide = None;
            } else {
                let step = if gryt_core::spring::reduced() { 1.0 } else { 1.0 - (-((now - since) as f32) / SUGGEST_TAU_MS).exp() };
                let y = if (to - at).abs() < 0.5 { to } else { at + (to - at) * step };
                scroll.set_offset(gpui::point(scroll.offset().x, px(y)));
                st.glide = (y != to).then_some((to, y, now));
                crate::wake();
            }
        }
        scroll
    })
}

// Rows sit 4px inside the frame, so their radius is the frame's less 4 to stay concentric.
pub(crate) fn suggest_frame(bar: &'static str, scroll: &gpui::ScrollHandle, list: gpui::Stateful<gpui::Div>) -> AnyElement {
    div()
        .absolute()
        .bottom_full()
        .left_0()
        .right_0()
        .mb(px(4.0))
        .rounded(px(t::radius_lg()))
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
        .shadow_lg()
        .child(list.w_full().when(crate::ui::overflows(scroll), |l| l.pr(px(8.0 + crate::ui::SCROLLBAR + 4.0))))
        .children(crate::ui::scrollbar_inset(bar, scroll, t::radius_lg()))
        .into_any_element()
}

pub(crate) fn mention_suggestions(
    composer: &gpui::Entity<crate::composer::Composer>,
    view: &Shared,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let (hits, at, sigil, query) = {
        let c = composer.read(cx);
        let (sigil, query) = match c.mention_query() {
            Some((sigil, query, _)) => (sigil, query),
            None => {
                suggest_scroll("mention-autocomplete", None);
                return None;
            }
        };
        (c.mentions(), c.highlighted(), sigil, query)
    };
    if hits.is_empty() {
        suggest_scroll("mention-autocomplete", None);
        return None;
    }
    let scroll = suggest_scroll("mention-autocomplete", Some(at + usize::from(query.is_empty())));
    let composer = composer.clone();
    let title = if sigil == '#' { tr("Channels") } else { tr("Members") };

    Some(suggest_frame(
        "mention-autocomplete-bar",
        &scroll,
        div()
            .id("mention-autocomplete")
            .p(px(4.0))
            .max_h(px(280.0))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .rounded(px(t::radius_lg()))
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
                let picture = (hit.kind == gryt_core::mention_bar::Kind::Member)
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
                    .rounded(px(t::radius_lg() - 4.0))
                    .cursor_pointer()
                    .bg(picked_bg(&format!("mention-hit-{ix}"), ix == at))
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
                            .bg(rgb(hit.colour.unwrap_or(t::ACCENT_5)))
                            .text_size(px(12.0))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(if hit.colour.is_some() { t::NEUTRAL_1 } else { t::ACCENT_11 }))
                            .child(match picture {
                                Some(image) => gpui::img(image)
                                    .size_full()
                                    .rounded_full()
                                    .object_fit(gpui::ObjectFit::Cover)
                                    .into_any_element(),
                                None if hit.kind == gryt_core::mention_bar::Kind::Member => crate::ui::owl_fill_for(&hit.name, view.worn_of(&hit.id)),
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
                    .on_pick(
                        cx.listener(move |_, _, window, cx| {
                            composer.update(cx, |c, cx| c.pick_mention(ix, window, cx));
                            cx.notify();
                        }),
                    )
            })),
    ))
}

pub(crate) fn emoji_suggestions(
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let (customs, hits, at) = {
        let c = composer.read(cx);
        (c.custom_suggestions(), c.suggestions(), c.highlighted())
    };
    if customs.is_empty() && hits.is_empty() {
        suggest_scroll("emoji-autocomplete", None);
        return None;
    }
    let scroll = suggest_scroll("emoji-autocomplete", Some(at));
    let offset = customs.len();
    let composer = composer.clone();
    Some(suggest_frame(
        "emoji-autocomplete-bar",
        &scroll,
        div()
            .id("emoji-autocomplete")
            .p(px(4.0))
            .max_h(px(280.0))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .rounded(px(t::radius_lg()))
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
                    .rounded(px(t::radius_lg() - 4.0))
                    .cursor_pointer()
                    .bg(picked_bg(&format!("custom-hit-{ix}"), ix == at))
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
                                    .id("emoji-hit-face")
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
                            .child(tr("custom")),
                    )
                    .on_pick(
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
                    .rounded(px(t::radius_lg() - 4.0))
                    .cursor_pointer()
                    .bg(picked_bg(&format!("emoji-hit-{ix}"), ix == at))
                    .text_size(px(MD_BODY))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.0))
                            .text_size(px(20.0))
                            .child(crate::emoji_pack::picture(hit.emoji, 20.0, cx).unwrap_or_else(|| hit.emoji.into_any_element())),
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
                    .on_pick(
                        cx.listener(move |_, _, window, cx| {
                            composer.update(cx, |c, cx| c.pick_suggestion(ix, window, cx));
                            cx.notify();
                        }),
                    )
            })),
    ))
}

pub fn composing_banner(view: &Shared, panel: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let answered = if panel {
        let id = view.chain.as_ref()?.reply.as_deref()?;
        view.messages.iter().find(|m| m.message_id == id)
    } else {
        view.replying_to.as_ref()
    };
    let (lead, who, tail) = if !panel && view.editing.is_some() {
        (
            tr("Editing message"),
            None,
            Some(tr("press Escape to cancel").to_string()),
        )
    } else if let Some(m) = answered {
        let channels: Vec<(String, String)> = view
            .channels
            .iter()
            .map(|c| (c.id.clone(), c.name.clone()))
            .collect();
        (
            tr("Replying to"),
            Some(m.who().to_string()),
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
            .bg(rgb(t::NEUTRAL_4))
            .rounded(px(t::radius_md()))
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
                    .on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.cancel_composing(panel);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

fn emoji_group_icon(label: &str) -> &'static str {
    match label {
        "People" => icons::HAND_WAVING_BOLD,
        "Animals & Nature" => icons::PAW_PRINT_BOLD,
        "Food & Drink" => icons::FORK_KNIFE_BOLD,
        "Travel & Places" => icons::AIRPLANE_TILT_BOLD,
        "Activities" => icons::SOCCER_BALL_BOLD,
        "Objects" => icons::LIGHTBULB_BOLD,
        "Symbols" => icons::HEART_BOLD,
        "Flags" => icons::FLAG_BOLD,
        _ => icons::SMILEY_BOLD,
    }
}

pub(crate) fn format_icon(format: gryt_core::format_bar::Format) -> &'static str {
    use crate::icons;
    use gryt_core::format_bar::Format;
    match format {
        Format::Bold => icons::TEXT_B_BOLD,
        Format::Italic => icons::TEXT_ITALIC_BOLD,
        Format::Strike => icons::TEXT_STRIKETHROUGH_BOLD,
        Format::Code => icons::CODE_REGULAR,
        Format::Link => icons::LINK_SIMPLE_BOLD,
        Format::H1 => icons::TEXT_HONE_BOLD,
        Format::H2 => icons::TEXT_HTWO_BOLD,
        Format::H3 => icons::TEXT_HTHREE_BOLD,
        Format::List => icons::LIST_BULLETS_BOLD,
        Format::Olist => icons::LIST_NUMBERS_BOLD,
        Format::Quote => icons::QUOTES_BOLD,
    }
}

pub(crate) fn format_bar(
    composer: &gpui::Entity<crate::composer::Composer>,
    window: &gpui::Window,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    use gryt_core::format_bar;
    let field = composer.read(cx).link_field.clone();
    let editing = field.as_ref().is_some_and(|f| f.read(cx).focus_handle.is_focused(window));
    let (text, selection) = link_settle(composer, field.as_ref(), editing, window, cx);
    let open = !selection.is_empty() || editing;
    let v = crate::chat_motion::amount("format-bar", open, gryt_core::spring::SNAPPY);
    let (text, selection) = FORMAT_BAR.with(|g| g.hold(open.then_some((text, selection)), v))?;
    let in_link = !selection.is_empty() && format_bar::link_at(&text, selection.clone()).is_some();
    let w = crate::chat_motion::amount("format-link", in_link || editing, gryt_core::spring::SNAPPY);
    let field_focus = field.as_ref().map(|f| f.read(cx).focus_handle.clone());
    let link_row = field.filter(|_| w > 0.0).map(|field| {
        div().absolute().bottom_full().left_0().pb(px(6.0)).child(
            div()
                .relative()
                .top(px(8.0 * (1.0 - w)))
                .opacity(w.clamp(0.0, 1.0))
                .flex()
                .items_center()
                .px(px(6.0))
                .py(px(4.0))
                .rounded(px(t::radius_control()))
                .map(|d| crate::ui::bar_glass_or(d, t::NEUTRAL_4, t::NEUTRAL_7))
                .shadow_lg()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .w(px(260.0))
                        .h(px(30.0))
                        .px(px(12.0))
                        .rounded(px(t::radius_control()))
                        .bg(rgb(t::NEUTRAL_2))
                        .text_color(rgb(t::NEUTRAL_12))
                        .when(editing, |d| d.shadow(vec![gpui::BoxShadow { color: rgb(t::ACCENT_8).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }]))
                        .child(field),
                ),
        )
    });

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
        .map(|d| crate::ui::bar_glass_or(d, t::NEUTRAL_4, t::NEUTRAL_7))
        .shadow_lg()
        .when_some(field_focus, |d, focus| {
            d.on_mouse_down_out(move |_, window, cx| {
                if focus.is_focused(window) {
                    window.blur(cx);
                }
            })
        })
        .children(link_row);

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
            let button = div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(30.0))
                .rounded(px(t::radius_control()))
                .when(on, |d| d.bg(rgba(0x9184ff34)))
                .id(gpui::SharedString::from(format!("fmt-{}", format.label())))
                .cursor_pointer();
            row = row.child(
                crate::fade::over(button, rgb(t::NEUTRAL_6), Some(rgb(t::NEUTRAL_12).into()))
                    .child(icons::icon(
                        format_icon(format),
                        16.0,
                        if on { t::ACCENT_11 } else { t::NEUTRAL_11 },
                    ))
                    .when(open, |d| {
                        d.on_release(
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
        div()
            .absolute()
            .top(px(1.0))
            .left(px(crate::composer::plus_size() + crate::composer::plus_gap() + 1.0))
            .w(px(0.0))
            .h(px(0.0))
            .child(crate::ui::scaled_from(0.94 + 0.06 * v, (0.0, 1.0), bar))
            .into_any_element(),
    )
}

fn link_settle(
    composer: &gpui::Entity<crate::composer::Composer>,
    field: Option<&gpui::Entity<crate::composer::Composer>>,
    editing: bool,
    window: &gpui::Window,
    cx: &mut Context<Client>,
) -> (String, std::ops::Range<usize>) {
    use gryt_core::format_bar::link_at;
    let read = |cx: &mut Context<Client>| {
        let c = composer.read(cx);
        (c.text().to_string(), c.selection(), c.new_link(), c.link_editing, c.focus_handle.is_focused(window))
    };
    let (text, selection, pending, was_editing, typing_here) = read(cx);
    let link = link_at(&text, selection.clone()).filter(|_| !selection.is_empty());
    if let Some(bracket) = pending {
        let moved = link.as_ref().map(|l| l.bracket) != Some(bracket);
        let left = was_editing && !typing_here;
        if !editing && (moved || left) {
            composer.update(cx, |c, cx| c.drop_new_link(cx));
        }
    }
    if was_editing != editing {
        composer.update(cx, |c, _| c.link_editing = editing);
    }
    let (text, selection, ..) = read(cx);
    if let (Some(field), Some(link)) = (field, link_at(&text, selection.clone()).filter(|_| !selection.is_empty())) {
        let url = &text[link.url.clone()];
        let typed = field.read(cx).text().to_string();
        if editing && typed != url {
            composer.update(cx, |c, cx| c.set_link_url(&link, &typed, cx));
            let (text, selection, ..) = read(cx);
            return (text, selection);
        }
        if !editing {
            crate::composer::Composer::sync(field, url, cx);
        }
    }
    (text, selection)
}

thread_local! {
    static FORMAT_BAR: crate::chat_motion::Ghost<(String, std::ops::Range<usize>)> = const { crate::chat_motion::Ghost::new() };
    static TYPING: crate::chat_motion::Ghost<(String, Option<(String, String)>)> = const { crate::chat_motion::Ghost::new() };
    static THREAD_TYPING: crate::chat_motion::Ghost<(String, Option<(String, String)>)> = const { crate::chat_motion::Ghost::new() };
}

fn typing_line(view: &Shared) -> Option<AnyElement> {
    let now = view.typing_line().map(|label| (label, view.typing.first().cloned()));
    typing_row(view, "typing-line", now, &TYPING)
}

pub fn thread_typing_line(view: &Shared) -> Option<AnyElement> {
    let now = view.thread_typing_line().map(|label| (label, view.thread_typing.first().cloned()));
    typing_row(view, "thread-typing-line", now, &THREAD_TYPING)
}

type Typers = (String, Option<(String, String)>);

fn typing_row(view: &Shared, key: &'static str, now: Option<Typers>, ghost: &'static std::thread::LocalKey<crate::chat_motion::Ghost<Typers>>) -> Option<AnyElement> {
    let v = crate::chat_motion::amount(key, now.is_some(), gryt_core::spring::QUICK);
    let (label, first) = ghost.with(|g| g.hold(now, v))?;
    let first = first.map(|(id, name)| {
        let worn = view.members.iter().find(|m| m.id == id).and_then(|m| m.worn.clone());
        let picture = view.avatar_url(&id).and_then(|url| images::cache().get(&url));
        crate::ui::avatar_for(&name, worn.as_deref(), picture, 16.0).flex_none()
    });
    let full = crate::probe::bounds(key).map_or(22.0, |b| f32::from(b.size.height));
    let line = div()
        .relative()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .pt(px(2.0))
        .px(px(12.0))
        .pb(px(4.0))
        .child(crate::probe::probe(key))
        .children(first)
        // Messages pass behind it, so without a theme's pill it has one of the chat's own colour.
        .child(match crate::dm_pattern::pill() { Some(_) => crate::dm_pattern::pill_on(div()), None => div().px(px(10.0)).py(px(2.0)).rounded_full().bg(gpui::Hsla::from(rgb(t::NEUTRAL_3)).opacity(0.94)) }.text_size(px(13.0)).text_color(rgb(t::NEUTRAL_11)).child(label));
    Some(div().flex_none().overflow_hidden().h(px(full * v.clamp(0.0, 1.0))).opacity(v.clamp(0.0, 1.0)).child(line).into_any_element())
}

#[allow(clippy::too_many_arguments)]
const CARD_PAD: f32 = 12.0;

pub(crate) fn card(flush: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .id("conversation")
        .role(gpui::Role::Main)
        .aria_label(tr("Conversation"))
        .relative()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .p(px(CARD_PAD))
        .when(!flush, |d| d.rounded(px(t::radius_lg())))
        .map(|d| if crate::ui::over_picture() { d } else if t::cupertino() { d.bg(imessage::transcript()) } else { d.bg(rgb(t::NEUTRAL_3)) })
}

fn mute_line(view: &Shared) -> Option<AnyElement> {
    let now = crate::now_ms();
    let mute = view.text_mutes.mute_for(&view.host, now as f64)?;
    let at = mute.until.map(|u| crate::mute_lifts_at(u as i64, now));
    Some(
        crate::dm_pattern::pill_on(div().px_1())
            .mb(px(6.0))
            .flex()
            .items_start()
            .gap(px(6.0))
            .text_size(px(t::TEXT_XS))
            .line_height(px(t::TEXT_XS * 1.375))
            .text_color(rgb(t::NEUTRAL_11))
            .child(div().flex_none().mt(px(1.0)).child(icons::icon(icons::PROHIBIT_FILL, 13.0, t::NEUTRAL_11)))
            .child(gryt_core::text_mute::mute_line(at.as_deref()))
            .into_any_element(),
    )
}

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
    let retry = crate::ui::button("history-retry", crate::ui::Tone::Neutral, crate::ui::Size::XSmall).child(tr("Try again")).on_release(job(|| crate::mls_desktop::Job::RetryArchive));
    let clear = crate::ui::button("history-clear", crate::ui::Tone::Danger, crate::ui::Size::XSmall).child(tr(mn::CLEAR_LOCAL_HISTORY)).on_release(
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
                    .child(tr("Gryt couldn't open your local history on this device. Until then, you can't send messages here. Nothing has been deleted.")),
            )
            .child(div().flex().flex_wrap().gap_2().child(retry).child(clear))
            .into_any_element(),
    )
}

pub fn delete_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::chat_view as cv;
    let id = view.delete_confirm.clone()?;
    let replies = view.thread_summaries.reply_count(&id).unwrap_or(0);
    let on_confirm = cx.listener(move |this, _, _, cx| {
        this.shared.lock().expect("ui state").delete_confirm = None;
        this.delete(&id);
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").delete_confirm = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("delete-message-confirm", tr(cv::DELETE_TITLE), tr("Delete"), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(cv::delete_description(replies)).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

fn may_react(view: &Shared, m: &Message) -> bool {
    let mls_row = view.panel == Panel::Messages && view.dm_open.is_some() && view.mls.is_some() && !view.dm_group;
    view.may_here("add_reactions") && !(mls_row && (m.waiting || m.failed))
}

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
    let mut c = crate::confirm_dialog::Confirm::new("clear-history-confirm", tr(mn::CLEAR_CONFIRM_TITLE), tr("Clear local history"), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(tr(mn::CLEAR_CONFIRM_TEXT)).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

fn mls_notice_line(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    use gryt_core::mls_notice::{self as mn, Action};
    let id = view.dm_open.as_ref().filter(|_| view.panel == crate::Panel::Messages && view.mls.is_some())?;
    let problems = view.dm_problems_of(id);
    let peer = open_dm_title(view).unwrap_or_else(|| "them".into());
    let other = dm_peer(view);
    let (text, actions) = mn::dm_line(other.as_ref().and_then(|o| view.key_states.get(o)), &problems, &peer)?;
    let buttons = actions.into_iter().enumerate().map(|(i, (label, action))| {
        let (conversation_id, name, other) = (id.clone(), peer.clone(), other.clone());
        crate::ui::button(("mls-notice-action", i), if i == 0 { crate::ui::Tone::Primary } else { crate::ui::Tone::Neutral }, crate::ui::Size::XSmall)
            .child(label)
            .on_release(cx.listener(move |this, _, _, cx| {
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

pub fn set_thread_placeholder(view: &Shared, composer: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) {
    let Some(open) = view.thread.as_ref() else { return };
    let channel = view.channels.iter().find(|c| c.id == open.thread.conversation_id);
    let answers = channel.map(|c| &c.answers);
    let may_post = gryt_core::permissions::can_in(answers, |p| view.can(p), "send_messages");
    let may_send = may_post && view.text_mutes.mute_for(&view.host, crate::now_ms() as f64).is_none();
    let text = if may_post { tr(gryt_core::chat_view::THREAD_PLACEHOLDER) } else { tr(gryt_core::chat_view::READ_ONLY_LINE) };
    let current = composer.read(cx);
    if current.placeholder() != text || current.disabled() == may_send {
        composer.update(cx, |c, cx| {
            c.set_placeholder(text);
            c.set_disabled(!may_send);
            cx.notify();
        });
    }
}

fn voice_text_hidden(view: &Shared) -> bool {
    let call = view.in_voice.as_deref().filter(|id| view.open.as_deref() == Some(*id) && view.channels.iter().any(|c| c.id == *id));
    let text = call.is_some_and(|id| view.channels.iter().any(|c| c.id == id && c.text_in_voice));
    gryt_core::chat_view::voice_text_hidden(
        call.is_some(),
        view.voice_state == gryt_core::voice_lifecycle::Connection::Connected,
        text,
    )
}

fn set_placeholder(
    view: &Shared,
    channel: Option<&crate::ChannelRow>,
    composer: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) {
    let name = if view.server.is_empty() { view.host.clone() } else { view.server.clone() };
    let offline = gryt_core::chat_view::connection_line(false, view.failed, &name);
    let may_send = view.may_here("send_messages") && view.text_mutes.mute_for(&view.host, crate::now_ms() as f64).is_none();
    let may_read = view.may_here("read_messages");
    let dm = open_dm_title(view);
    let channel_name = dm.clone().or_else(|| channel.map(|c| crate::emoji::shortcodes(&c.name).into_owned()));
    let plan = gryt_core::plan_mode::plan_line(view.plan_mode.as_deref(), crate::plan_mode::owner(view), &name).filter(|_| dm.is_none());
    let state = gryt_core::chat_view::Placeholder {
        offline_line: offline.as_deref(),
        plan_line: plan.as_deref(),
        voice_text_hidden: voice_text_hidden(view),
        may_read,
        may_send,
        wait_seconds: view.rate_limited_until.map_or(0, |until| ((until - crate::now_ms()).max(0) as f64 / 1000.0).ceil() as u32),
        channel_name: channel_name.as_deref(),
        dm: dm.is_some(),
        in_clear: false,
    };
    let asked = crate::message_requests::standing(view).filter(|_| dm.is_some()).and_then(|(s, name)| s.text_refusal(&name, ""));
    let text = asked.unwrap_or_else(|| gryt_core::chat_view::placeholder_for(&state));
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
    page: &crate::readme::Fields,
    list: gpui::ListState,
    new_below: u64,
    far: bool,
    window: &gpui::Window,
    cx: &mut Context<Client>,
) -> AnyElement {
    let empty = view.messages.is_empty();
    let hidden = voice_text_hidden(view);
    let channel = view
        .channels
        .iter()
        .find(|c| Some(c.id.as_str()) == view.open.as_deref())
        .filter(|_| open_dm_title(view).is_none());
    let forum = channel.is_some_and(|c| c.layout.as_deref() == Some("forum"));
    let palette = channel.map(|c| c.forum_tags.clone()).unwrap_or_default();
    if let Some((channel, book)) = channel.and_then(|c| Some((c, c.readme.as_ref()?))) {
        crate::poster::track(view, None, empty);
        return crate::readme::pane(view, channel, book, page, window, cx);
    }
    if forum {
        let may_post = view.may_here("send_messages");
        crate::poster::track(view, None, empty);
        return card(view.tiny())
            .child(header(view, cx))
            .children(crate::server_notice::panel(view, cx))
            .child(crate::forum::view(view, &palette, crate::now_ms(), may_post, cx))
            .children(crate::forum::composer(view, &palette, topic_title, topic_body, cx))
            .into_any_element();
    }
    set_placeholder(view, channel, composer, cx);
    crate::poster::track(view, Some(&list), empty);
    let floating = !hidden && !empty;
    // Over a picture the messages pass behind the header too. A poster fills the header itself, so it keeps its own row.
    let under_header = crate::dm_pattern::over_art() && !hidden && !t::cupertino() && !channel.is_some_and(crate::poster::has_strip);
    let mut jump = jump_to_present(new_below, view.present.is_some() || far, cx);
    let lines: Vec<AnyElement> = [composing_banner(view, false, cx), mute_line(view), local_history_line(view, cx), mls_notice_line(view, cx).filter(|_| !view.dm_archive_failed), crate::storage_full::banner(view, cx)].into_iter().flatten().collect();
    let lock = crate::readme::lock(view, cx);
    let tall = !lines.is_empty() || lock.is_some();
    let mut dock = Some(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .pt_3()
            .children(lines)
            .children(typing_line(view))
            .map(|d| match lock {
                Some(lock) => d.child(lock),
                None => d.child(
                div()
                    .relative()
                    .w_full()
                    .child(crate::probe::probe("composer"))
                    .child(composer.clone())
                    .children(emoji_suggestions(composer, cx))
                    .children(mention_suggestions(composer, view, cx))
                    .children(format_bar(composer, window, cx)),
                ),
            }),
    );
    // The header's Encrypted badge already covers a fully encrypted DM.
    let one_way = open_dm_title(view).is_some() && gryt_core::dm_privacy::shape(view.dm_seal, view.dm_peer_in_clear.as_deref()) == gryt_core::dm_privacy::Shape::OneWay;
    let header = div().flex_none().relative().child(header(view, cx)).children(crate::server_notice::panel(view, cx)).children(one_way.then(|| div().px_1().child(crate::dm_privacy::notice(view))));
    let (above, over) = if under_header { (None, Some(header)) } else { (Some(header), None) };
    card(view.tiny())
        .children(crate::dm_pattern::behind_card(view.tiny(), HEADER_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) as f32))
        .children(above)
        .child(if hidden {
            div().flex_1().into_any_element()
        } else if empty {
            div()
                .relative()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .pb_4()
                .children(crate::dm_pattern::behind_messages())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_4()
                        .map(|d| match open_dm_title(view).is_none().then(|| crate::cloud_away::welcome(view, cx)).flatten() {
                            Some(greeting) => d.child(greeting),
                            None => match crate::poster::here(view).and_then(|c| crate::poster::draw(view, c, cx)) {
                                Some(poster) => d.w_full().child(poster),
                                None => d.child(welcome(view, cx)),
                            }
                            .children(open_dm_title(view).is_none().then(|| crate::discord_link::offer(view, cx)).flatten()),
                        }),
                )
                .into_any_element()
        } else {
            if let Some(first) = view.messages.first() {
                crate::ui::messages_shown(&first.conversation_id, view.messages.iter().map(|m| m.message_id.as_str()));
            }
            let end = if floating { dock_room() } else { 0.0 };
            let bar = crate::ui::list_scrollbar("messages-bar", &list, end).map(|b| div().absolute().top_0().left_0().right(px(BAR_INSET)).bottom(px(end)).child(b));
            let room = if bar.is_some() { crate::ui::SCROLLBAR + BAR_INSET } else { 0.0 };
            let frozen = crate::panel_motion::chat_width(crate::probe::bounds(MESSAGES_PROBE).map(|b| (f32::from(b.size.width), f32::from(b.right()) - view.middle_left())));
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .when(under_header, |d| d.mt(px(-CARD_PAD)))
                .when(frozen.is_some(), |d| d.overflow_hidden())
                .child(crate::probe::probe(MESSAGES_PROBE))
                .children(crate::dm_pattern::behind_messages())
                .child(
                    gpui::list(
                        list,
                        cx.processor(|this, ix: usize, window, cx| {
                            SCALE.store(window.scale_factor().to_bits(), std::sync::atomic::Ordering::Relaxed);
                            let view = row_view(this);
                            let actions = this.actions.clone();
                            let drawn = row(ix, &view, &actions, cx);
                            match view.messages.get(ix) {
                                Some(m) => crate::ui::message_enters(&m.conversation_id, &m.message_id, view.messages.len() - ix, drawn),
                                None => drawn,
                            }
                        }),
                    )
                    .flex_1()
                    .when_some(frozen, |l, w| l.w(px(w)).flex_shrink_0())
                    .pr(px(room))
                    .when(floating, |l| l.pb(px(dock_room())))
                    .when(under_header, |l| l.pt(px(4.0 + HEADER_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) as f32))),
                )
                .children(bar)
                .children(floating.then(|| floating_dock(jump.take(), dock.take(), view.tiny(), tall)).flatten())
                .into_any_element()
        })
        .children(jump)
        .children(dock)
        .children(over.map(|h| {
            let bar = div().absolute().top_0().left_0().right_0().occlude().child(crate::dm_pattern::header_bar(view.tiny()));
            bar.child(h.px(px(CARD_PAD)).pt(px(CARD_PAD))).child(measured(&HEADER_HEIGHT))
        }))
        .into_any_element()
}

static HEADER_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(60);
static DOCK_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const BAR_INSET: f32 = 3.0;

thread_local!(static ROW_VIEW: std::cell::RefCell<Option<(u64, std::rc::Rc<Shared>)>> = const { std::cell::RefCell::new(None) });

// `shown` clones every conversation's cache, so the rows of one frame share a single copy instead of one each.
fn row_view(this: &Client) -> std::rc::Rc<Shared> {
    let frame = crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed);
    ROW_VIEW.with(|held| {
        let mut held = held.borrow_mut();
        match &*held {
            Some((f, view)) if *f == frame => view.clone(),
            _ => {
                let view = std::rc::Rc::new(crate::shown(this.shared.lock().expect("ui state").clone()));
                *held = Some((frame, view.clone()));
                view
            }
        }
    })
}
pub(crate) const MESSAGES_PROBE: &str = "messages-column";

fn dock_room() -> f32 {
    match DOCK_HEIGHT.load(std::sync::atomic::Ordering::Relaxed) {
        0 => 72.0,
        h => h as f32 + 16.0,
    }
}

fn measured(into: &'static std::sync::atomic::AtomicU32) -> impl IntoElement {
    gpui::canvas(
        move |b, window, _| {
            let h = f32::from(b.size.height).round() as u32;
            if into.swap(h, std::sync::atomic::Ordering::Relaxed) != h {
                window.refresh();
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

// The messages pass behind the message box, down to its middle. Cupertino's floats on glass, like Music's player bar.
fn floating_dock(jump: Option<AnyElement>, dock: Option<gpui::Div>, flush: bool, tall: bool) -> Option<AnyElement> {
    let dock = dock?;
    let measure = measured(&DOCK_HEIGHT);
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(if t::cupertino() { 8.0 } else { 0.0 }))
            .flex()
            .flex_col()
            .children(jump)
            .child(if t::cupertino() { crate::ui::bar_glass(dock.relative().p(px(6.0)).rounded(px(22.0))).child(measure) } else { div().relative().child(crate::dm_pattern::dock_ground(flush, tall)).child(dock.relative().child(measure)) })
            .into_any_element(),
    )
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
        assert_eq!(gallery_at(&gallery, "busy"), (vec!["busy".to_string()], 0));
        assert!(message_gallery(&files, false).is_empty());
    }
}

#[cfg(test)]
mod emoji_group_tests {
    #[test]
    fn a_channel_name_keeps_the_servers_own_emojis() {
        let own = ["party", "fire"].map(|n| crate::custom_emoji::Custom { name: n.into(), url: String::new() });
        assert_eq!(super::channel_text(":party: chat :fire: :heart:", &own), (":party: chat :fire: \u{2764}\u{fe0f}".to_string(), true));
        assert_eq!(super::channel_text("plain: a:b", &own), ("plain: a:b".to_string(), false));
    }

    #[test]
    fn every_emoji_group_has_its_own_icon() {
        let icons: std::collections::HashSet<&str> = gryt_core::emoji::GROUPS.iter().map(|g| super::emoji_group_icon(g.label.english())).collect();
        assert_eq!(icons.len(), gryt_core::emoji::GROUPS.len());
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

#[cfg(test)]
mod you_first_tests {
    #[test]
    fn only_a_leading_mention_of_me_becomes_you() {
        assert_eq!(super::you_first("[@Mira](mention:u1) changed the theme", "u1"), "You changed the theme");
        assert_eq!(super::you_first("[@Kari](mention:u2) changed the theme", "u1"), "[@Kari](mention:u2) changed the theme");
        assert_eq!(super::you_first("[@Kari](mention:u2) added [@Mira](mention:u1)", "u1"), "[@Kari](mention:u2) added [@Mira](mention:u1)");
    }
}

#[cfg(test)]
mod tests {
    use super::led;
    use crate::markdown::Line;

    #[test]
    fn the_mini_mode_name_links_to_a_member_and_the_body_links_move_after_it() {
        let body = Line { text: "see x".into(), links: vec![(4..5, "https://a.test".into())], ..Default::default() };
        let out = led(&body, "9:41", "Kari", 0, Some("u1"));
        assert_eq!(out.text, "9:41 Kari see x");
        assert_eq!(out.links, vec![(5..9, "mention:u1".to_string()), (14..15, "https://a.test".to_string())]);
        assert_eq!(led(&body, "9:41", "Kari", 0, None).links, vec![(14..15, "https://a.test".to_string())]);
    }
}
