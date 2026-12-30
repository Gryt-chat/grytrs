use gryt_core::trn;
use gryt_core::lang::tr;
use gryt_core::trf;
use gpui::{div, prelude::*, px, AnimationExt, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::emoji_files::NameCheck;
use gryt_core::emote_import::{self as core, Emote};
use gryt_core::protocol::EmojiJob;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

pub const START_FIELDS: usize = 64;
pub const CONCURRENCY: usize = 2;
pub const FETCH_CAP: usize = 300;
const PICK_H: f32 = 140.0;
const RUN_H: f32 = 100.0;
const GAP: f32 = 12.0;

thread_local! {
    static GRID: gpui::ScrollHandle = gpui::ScrollHandle::new();
}

pub fn scroll_to(y: f32) {
    GRID.with(|g| g.set_offset(gpui::point(px(0.0), px(-y))));
    crate::wake();
}

// Builds only the rows near the view: a full pack laid out every frame stalls the window and churns the image cache.
fn visible_rows(rows: usize, stride: f32) -> (usize, usize) {
    GRID.with(|g| {
        let top = -f32::from(g.offset().y);
        let height = f32::from(g.bounds().size.height).max(800.0);
        let first = ((top / stride).floor() as usize).saturating_sub(2);
        let last = (((top + height) / stride).ceil() as usize + 2).min(rows);
        (first.min(last), last)
    })
}

fn lazy_grid(items: Vec<usize>, cols: usize, tile_h: f32, mut tile: impl FnMut(usize) -> Option<AnyElement>) -> gpui::Div {
    let stride = tile_h + GAP;
    let rows = items.len().div_ceil(cols);
    let (first, last) = visible_rows(rows, stride);
    let shown = &items[(first * cols).min(items.len())..(last * cols).min(items.len())];
    div()
        .pt(px(first as f32 * stride))
        .pb(px(rows.saturating_sub(last) as f32 * stride))
        .child(div().grid().grid_cols(cols as u16).gap(px(GAP)).children(shown.iter().filter_map(|&at| tile(at))))
}
pub static IMPORTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Downloading,
    Uploading,
    Processing,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub emote: Emote,
    pub selected: bool,
    pub name: String,
    pub check: NameCheck,
    pub status: Status,
    pub progress: u8,
    pub last_error: Option<String>,
    pub finished_at: i64,
    pub job: Option<String>,
}

pub fn settle(rows: &mut [Row], existing: &[String]) {
    let picked: Vec<String> = rows
        .iter()
        .filter(|r| r.selected)
        .map(|r| r.name.clone())
        .collect();
    for row in rows.iter_mut() {
        if !row.selected {
            row.check = NameCheck::default();
            continue;
        }
        let at = picked.iter().position(|n| *n == row.name).unwrap_or(0);
        row.check = core::check_name(&row.name, existing, &picked, at);
    }
}

fn wanted(rows: &[Row], at: usize) -> bool {
    let r = &rows[at];
    let beats = |j: usize, o: &Row| (o.emote.animated && !r.emote.animated) || (o.emote.animated == r.emote.animated && j < at);
    r.selected && r.check.error.is_none() && !rows.iter().enumerate().any(|(j, o)| j != at && o.selected && o.check.error.is_none() && o.name == r.name && beats(j, o))
}

pub fn importable(rows: &[Row]) -> usize {
    (0..rows.len()).filter(|&at| wanted(rows, at) && rows[at].status != Status::Done).count()
}

pub fn next_to_import(rows: &[Row], retry: bool) -> Option<usize> {
    (0..rows.len()).find(|&at| wanted(rows, at) && (rows[at].status == Status::Idle || (retry && rows[at].status == Status::Error)))
}

pub fn in_flight(rows: &[Row]) -> bool {
    rows.iter().any(|r| matches!(r.status, Status::Downloading | Status::Uploading | Status::Processing))
}

// Once an import has started, the grid shows only what it's taking.
pub fn started(rows: &[Row]) -> bool {
    rows.iter().any(|r| r.status != Status::Idle)
}

pub fn resolve(st: &mut Shared, at: usize, status: Status) {
    if let Some(row) = st.import_emotes.get_mut(at) {
        row.status = status;
        row.progress = 0;
        row.finished_at = crate::now_ms();
        if status == Status::Done {
            IMPORTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    st.importing = in_flight(&st.import_emotes) || next_to_import(&st.import_emotes, false).is_some();
    if !st.importing {
        let n = IMPORTED.swap(0, std::sync::atomic::Ordering::Relaxed);
        if n > 0 && !st.import_open {
            crate::toasts::push(st, crate::toasts::line("emote-batch", trn!(n, "Imported {count} emoji!", "Imported {count} emojis!"), crate::toasts::Tone::Good, crate::now_ms()));
        }
    }
}

fn outcome(row: &Row, jobs: &[EmojiJob]) -> Option<(Status, Option<String>)> {
    let job = jobs.iter().find(|j| row.status == Status::Processing && row.job.as_ref() == Some(&j.job_id))?;
    match job.status.as_str() {
        "done" => Some((Status::Done, None)),
        "error" => Some((Status::Error, Some(job.error_message.as_deref().map(gryt_core::lang::server).unwrap_or_else(|| tr("Processing failed").into())))),
        "superseded" => Some((Status::Error, Some(tr("Replaced by a newer upload").into()))),
        _ => None,
    }
}

// The server's queue snapshot settles the tiles still processing: ready flashes, failed gets its reason.
pub fn on_queue(st: &mut Shared, jobs: &[EmojiJob]) {
    for at in 0..st.import_emotes.len() {
        if let Some((status, why)) = outcome(&st.import_emotes[at], jobs) {
            st.import_emotes[at].last_error = why;
            resolve(st, at, status);
        }
    }
}

fn in_run(rows: &[Row], at: usize) -> bool {
    rows[at].status != Status::Idle || wanted(rows, at)
}

pub fn short_reason(why: &str) -> &str {
    let w = why.to_lowercase();
    if w.contains("failed to fetch") {
        tr("Couldn't download")
    } else if w.contains("staging failed") || w.contains("connection") || w.contains("os error") {
        tr("Connection closed")
    } else {
        why.split(':').next().unwrap_or(why)
    }
}

pub fn matching<'a>(rows: &'a [Row], filter: &str) -> Vec<(usize, &'a Row)> {
    if filter.is_empty() {
        return rows.iter().enumerate().collect();
    }
    let q = filter.to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            r.emote.code.to_lowercase().contains(&q) || r.name.to_lowercase().contains(&q)
        })
        .collect()
}

fn checkbox(on: bool, fill: u32) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(t::radius_sm()))
        .when(!on, |d| d.border(px(1.5)).border_color(rgb(t::NEUTRAL_9)))
        .when(on, |d| d.bg(rgb(fill)))
        .children(on.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}

fn clip(item: &Row, size: f32) -> Option<AnyElement> {
    let video = matches!(item.emote.image_type.as_str(), "webm" | "mp4");
    video.then(|| {
        let under = div().absolute().size_full().flex().items_center().justify_center().child(icons::icon(icons::FILE_VIDEO_FILL, size * 0.6, t::NEUTRAL_9));
        let over = div().absolute().size_full().child(crate::member_card::card_video(&item.emote.preview_url, None, |i| i));
        div().relative().size(px(size)).child(under).child(over).into_any_element()
    })
}

fn pick_tile(at: usize, item: &Row, field: &gpui::Entity<crate::composer::Composer>, replaces: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let picture = images::cache().get(&item.emote.preview_url);
    let old = replaces.filter(|_| item.selected && item.check.error.is_none()).and_then(|url| images::cache().get(url));
    let note = if !item.selected {
        None
    } else if let Some(error) = &item.check.error {
        Some((error.clone(), t::DANGER_11))
    } else {
        item.check.warning.clone().or_else(|| old.is_some().then(|| tr("Replaces old").into())).map(|w| (w, t::WARNING_12))
    };
    let warned = item.selected && item.check.error.is_none() && (item.check.warning.is_some() || old.is_some());
    let (border, fill, badge) = if warned {
        (t::WARNING_8, t::WARNING_3, t::WARNING_9)
    } else if item.selected {
        (t::ACCENT_9, t::ACCENT_3, t::ACCENT_9)
    } else {
        (t::NEUTRAL_5, t::NEUTRAL_3, t::ACCENT_9)
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .min_w_0()
        .h(px(PICK_H))
        .p(px(10.0))
        .rounded(px(t::radius_field()))
        .border(px(1.5))
        .border_color(rgb(border))
        .bg(rgb(fill))
        .overflow_hidden()
        .when(!item.selected, |d| d.opacity(0.5))
        .child(
            div()
                .id(("emote-pick", at as u64))
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .h(px(64.0))
                .cursor_pointer()
                .child(div().absolute().top_0().left_0().child(checkbox(item.selected, badge)))
                .children(item.emote.animated.then(|| {
                    div()
                        .absolute()
                        .top_0()
                        .right_0()
                        .px(px(6.0))
                        .rounded(px(t::radius_control()))
                        .bg(rgb(t::NEUTRAL_6))
                        .text_size(px(10.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::MUTED))
                        .child(item.emote.image_type.to_uppercase())
                }))
                .children(old.map(|image| {
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(gpui::img(image).id("emote-old").size(px(28.0)).object_fit(gpui::ObjectFit::Contain).opacity(0.6))
                        .child(icons::icon(icons::ARROW_RIGHT_BOLD, 14.0, t::WARNING_11))
                }))
                .children(clip(item, 52.0))
                .children(picture.map(|image| gpui::img(image).id("emote-new").size(px(52.0)).object_fit(gpui::ObjectFit::Contain)))
                .on_release(cx.listener(move |this, _, window, cx| {
                    this.toggle_emote(at, window, cx);
                    cx.notify();
                })),
        )
        .child(div().min_w_0().overflow_hidden().child(field.clone()))
        .children(note.map(|(text, colour)| div().truncate().child(line(&text, colour))))
        .into_any_element()
}

fn run_tile(at: usize, item: &Row, now: i64) -> AnyElement {
    let calm = gryt_core::spring::reduced();
    let processing = item.status == Status::Processing;
    let faded = matches!(item.status, Status::Idle | Status::Downloading | Status::Uploading);
    let failed = item.status == Status::Error;
    let waiting = item.status == Status::Idle;
    let why = item.last_error.clone().filter(|_| failed);
    let caption = why.as_deref().map(short_reason).unwrap_or(&item.name).to_string();
    let picture = images::cache().get(&item.emote.preview_url).map(|image| {
        gpui::img(image)
            .id(("emote-run-face", at as u64))
            .size_full()
            .object_fit(gpui::ObjectFit::Contain)
            .when(faded, |i| i.opacity(0.22).grayscale(true))
            .when(failed, |i| i.opacity(0.45).grayscale(true))
    });
    let base = div().size(px(56.0)).flex().items_center().justify_center().children(clip(item, 56.0).map(|c| div().when(faded, |d| d.opacity(0.22)).when(failed, |d| d.opacity(0.45)).child(c))).children(picture);
    let picture: AnyElement = if processing && !calm {
        base.with_animation(
            ("emote-pulse", at as u64),
            gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
            |d, v| d.size(px(56.0 * (0.84 + 0.24 * (0.5 - 0.5 * (v * std::f32::consts::TAU).cos())))),
        )
        .into_any_element()
    } else {
        base.into_any_element()
    };
    let white = (item.status == Status::Done && !calm && now - item.finished_at < 1000)
        .then(|| images::cache().get(&item.emote.preview_url))
        .flatten()
        .and_then(|image| silhouette(&item.emote.preview_url, &image));
    let cover = white.map(|white| {
        div()
            .absolute()
            .size(px(56.0))
            .child(gpui::img(white).size_full().object_fit(gpui::ObjectFit::Contain))
            .with_animation(
                ("emote-cover", at as u64),
                gpui::Animation::new(std::time::Duration::from_millis(650)),
                |d, v| d.opacity(if v < 0.25 { 1.0 } else { 1.0 - (v - 0.25) / 0.75 }),
            )
    });
    div()
        .id(("emote-run", at as u64))
        .h(px(RUN_H))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .min_w_0()
        .when_some(why, |d, why| d.tooltip(ui::tip(why)))
        .child(
            div()
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .size(px(76.0))
                .child(picture)
                .children(cover)
                .children(failed.then(|| {
                    div()
                        .absolute()
                        .right(px(2.0))
                        .bottom(px(2.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.0))
                        .rounded(px(999.0))
                        .bg(rgb(t::DANGER_9))
                        .text_size(px(13.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::NEUTRAL_1))
                        .child("!")
                })),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_size(px(11.0))
                .font_family(t::font_mono())
                .text_color(rgb(if failed { t::DANGER_11 } else if waiting { t::NEUTRAL_9 } else { t::MUTED }))
                .child(caption),
        )
        .into_any_element()
}

// A white copy keeping the emote's own alpha, so the finish flash has its shape rather than a square.
fn silhouette(url: &str, source: &gpui::Image) -> Option<std::sync::Arc<gpui::Image>> {
    static WHITE: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, Option<std::sync::Arc<gpui::Image>>>>> =
        std::sync::LazyLock::new(Default::default);
    let mut made = WHITE.lock().expect("silhouettes");
    made.entry(url.to_string())
        .or_insert_with(|| {
            let mut rgba = crate::images::decode(&source.bytes)?.to_rgba8();
            for p in rgba.pixels_mut() {
                p.0[..3].fill(255);
            }
            let mut png = std::io::Cursor::new(Vec::new());
            rgba.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Some(std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png.into_inner())))
        })
        .clone()
}

fn line(text: &str, colour: u32) -> AnyElement {
    div()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.2))
        .text_color(rgb(colour))
        .child(text.to_string())
        .into_any_element()
}

fn chip(text: impl Into<String>, (border, fill, ink): (u32, u32, u32)) -> AnyElement {
    div()
        .flex_none()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(ink))
        .child(text.into())
        .into_any_element()
}

const PLAIN: (u32, u32, u32) = (t::BORDER, t::SURFACE_RAISED, t::TEXT);
const GOOD: (u32, u32, u32) = (t::SUCCESS_6, t::SUCCESS_3, t::SUCCESS_11);

// The two finish buttons take the success and warning colours, which ui::Tone doesn't have.
fn pill(
    id: &'static str,
    (border, fill, ink): (u32, u32, u32),
    label: String,
    on: impl Fn(&mut Client, &mut gpui::Window, &mut Context<Client>) + 'static,
    cx: &mut Context<Client>,
) -> AnyElement {
    let base = div()
        .id(id)
        .role(gpui::Role::Button)
        .flex()
        .items_center()
        .min_h(px(Size::Small.min_h()))
        .px(px(Size::Small.px()))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(fill))
        .text_size(px(Size::Small.text()))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(ink))
        .cursor_pointer()
        .child(label);
    let rest = gpui::Hsla::from(rgb(fill));
    crate::fade::over(base, rgba(t::NEUTRAL_A4), None)
        .fills(rest, gpui::Hsla { l: (rest.l + 0.06).min(1.0), ..rest })
        .on_release(cx.listener(move |this, _, window, cx| {
            on(this, window, cx);
            cx.notify();
        }))
        .into_any_element()
}

pub fn pane(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .p_3()
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgba(t::NEUTRAL_A5))
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child(tr("Import from a link")),
                )
                .child(line(tr(core::SOURCES), t::MUTED)),
        )
        .child(
            ui::button("emote-import-open", Tone::Neutral, Size::XSmall)
                .child(crate::ui::lift(if view.importing { "Importing..." } else { "Import..." }))
                .on_release(cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").import_open = true;
                    cx.notify();
                })),
        )
        .into_any_element()
}

pub fn dialog(
    view: &Shared,
    url: &gpui::Entity<crate::composer::Composer>,
    filter: &gpui::Entity<crate::composer::Composer>,
    fields: &[gpui::Entity<crate::composer::Composer>],
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    if !view.import_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, window, cx| c.close_import(window, cx));
    let rows = &view.import_emotes;
    let busy = view.importing;
    let fetching = view.import_fetching;
    let empty = url.read(cx).text().trim().is_empty();
    let running = started(rows);
    let picked = rows.iter().filter(|r| r.selected).count();
    let valid = importable(rows);
    let text = filter.read(cx).text().trim().to_string();
    let now = crate::now_ms();

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(t::TEXT_LG))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(if view.import_local { tr("Upload emoji") } else { tr("Import from a link") }),
        )
        .child(
            ui::icon_button("emote-import-close", Tone::Ghost, Size::XSmall)
                .aria_label(tr("Close"))
                .child(icons::icon(icons::X_REGULAR, 16.0, t::MUTED))
                .on_release(cx.listener(|this, _, window, cx| this.close_import(window, cx))),
        );

    let link = div()
        .flex()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w(px(0.0)).child(url.clone()))
        .child(
            ui::button("emote-fetch", Tone::Neutral, Size::Small)
                .map(|b| if fetching || busy || empty { crate::ui::off(b) } else { b })
                .child(if fetching { "Fetching..." } else { tr("Fetch") })
                .on_release(cx.listener(move |this, _, window, cx| {
                    if !fetching && !busy && !empty {
                        this.fetch_emotes(window, cx);
                    }
                    cx.notify();
                })),
        );

    let toolbar = (!rows.is_empty()).then(|| {
        let n = rows.len();
        div()
            .flex()
            .items_center()
            .gap_2()
            .children(view.import_title.clone().map(|title| line(&title, t::MUTED)))
            .map(|d| {
                if running {
                    d.child(chip({ let picked = (0..n).filter(|&at| in_run(rows, at)).count(); trn!(picked, "{count} picked", "{count} picked") }, PLAIN))
                } else {
                    d.child(chip(if view.import_local { trn!(n, "{count} file", "{count} files") } else { trn!(n, "{count} found", "{count} found") }, PLAIN)).child(chip(trn!(picked, "{count} selected", "{count} selected"), GOOD))
                }
            })
            .child(div().flex_1())
            .when(!running && n > 10, |d| {
                d.child(
                    div()
                        .relative()
                        .w(px(180.0))
                        .child(filter.clone())
                        .child(
                            div()
                                .absolute()
                                .left(px(12.0))
                                .top_0()
                                .bottom_0()
                                .flex()
                                .items_center()
                                .child(icons::icon(icons::MAGNIFYING_GLASS_BOLD, 14.0, t::MUTED)),
                        ),
                )
            })
            .when(!running, |d| {
                d.child(
                    ui::button("emote-all", Tone::Ghost, Size::XSmall)
                        .child(crate::ui::lift(tr("Select all")))
                        .on_release(cx.listener(|this, _, window, cx| this.toggle_all_emotes(true, window, cx))),
                )
                .child(
                    ui::button("emote-none", Tone::Ghost, Size::XSmall)
                        .child(crate::ui::lift(tr("Select none")))
                        .on_release(cx.listener(|this, _, window, cx| this.toggle_all_emotes(false, window, cx))),
                )
            })
    });

    let grid = div().id("emote-grid").size_full().pr(px(14.0)).overflow_y_scroll().track_scroll(&GRID.with(|g| g.clone())).map(|d| {
        if rows.is_empty() {
            d.child(line(tr(core::SOURCES), t::MUTED))
        } else if running {
            let ids = (0..rows.len()).filter(|&at| in_run(rows, at)).collect();
            d.child(div().pt(px(6.0)).child(lazy_grid(ids, 8, RUN_H, |at| Some(run_tile(at, &rows[at], now)))))
        } else {
            let ids = matching(rows, &text).into_iter().map(|(at, _)| at).collect();
            let current = crate::custom_emoji::cache().get(&view.http_base());
            let replaces = |name: &str| current.iter().find(|c| c.name == name).map(|c| c.url.clone());
            d.child(lazy_grid(ids, 6, PICK_H, |at| fields.get(at).map(|field| pick_tile(at, &rows[at], field, replaces(&rows[at].name).as_deref(), cx))))
        }
    });

    let total = (0..rows.len()).filter(|&at| in_run(rows, at)).count();
    let done = rows.iter().filter(|r| r.status == Status::Done).count();
    let failed = rows.iter().filter(|r| r.status == Status::Error).count();
    let finished = running && !busy;
    let summary = match (finished, failed) {
        (true, 0) => format!("{done} imported"),
        (true, f) => trf!("{done} imported \u{b7} {failed} failed", done, failed = f),
        (false, 0) => trf!("{done} of {total} imported", done, total),
        (false, f) => trf!("{done} of {total} imported \u{b7} {failed} failed", done, total, failed = f),
    };
    let share = (done + failed) as f32 / total.max(1) as f32;

    let footer = div()
        .flex()
        .items_center()
        .gap_3()
        .pt(px(14.0))
        .border_t_1()
        .border_color(rgb(t::NEUTRAL_5))
        .when(running, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .w(px(260.0))
                    .child(div().text_size(px(t::TEXT_SM)).child(summary))
                    .child(
                        div().h(px(6.0)).rounded(px(999.0)).bg(rgb(t::NEUTRAL_6)).overflow_hidden().child(
                            div()
                                .h_full()
                                .w(gpui::relative(share))
                                .rounded(px(999.0))
                                .bg(rgb(if finished && failed == 0 { t::SUCCESS_9 } else { t::ACCENT_9 })),
                        ),
                    ),
            )
        })
        .child(div().flex_1())
        .map(|d| {
            if !running {
                d.when(!rows.is_empty(), |d| {
                    d.child(
                        ui::button("emote-cancel", Tone::Neutral, Size::Small)
                            .child(crate::ui::lift(tr("Cancel")))
                            .on_release(cx.listener(|this, _, window, cx| this.finish_import(window, cx))),
                    )
                    .child(
                        ui::button("emote-import", Tone::Primary, Size::Small)
                            .map(|b| if valid == 0 { crate::ui::off(b) } else { b })
                            .child(icons::icon(icons::DOWNLOAD_SIMPLE_FILL, 14.0, t::ON_ACCENT))
                            .child(if view.import_local { trn!(valid, "Upload {count} emoji", "Upload {count} emoji") } else { trn!(valid, "Import {count} emoji", "Import {count} emoji") })
                            .on_release(cx.listener(move |this, _, _, cx| {
                                if valid > 0 {
                                    this.import_emotes(cx);
                                }
                                cx.notify();
                            })),
                    )
                })
            } else if busy {
                d.child(ui::button("emote-busy", Tone::Primary, Size::Small).map(crate::ui::off).child(tr("Importing...")))
            } else {
                d.when(failed > 0, |d| {
                    d.child(pill(
                        "emote-retry",
                        (t::WARNING_8, t::WARNING_2, t::WARNING_11),
                        trf!("Retry {failed} failed", failed),
                        |c, _, cx| c.import_emotes(cx),
                        cx,
                    ))
                })
                .child(pill("emote-done", (t::SUCCESS_9, t::SUCCESS_9, t::NEUTRAL_1), tr("Done").into(), |c, w, cx| c.finish_import(w, cx), cx))
            }
        });

    let popup = div()
        .id("emote-import-popup")
        .flex()
        .flex_col()
        .gap(px(14.0))
        .w(px(820.0))
        .max_w_full()
        .h(gpui::relative(0.86))
        .max_h(px(820.0))
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .child(header)
        .when(!view.import_local, |d| d.child(link))
        .children(view.import_problem.as_deref().map(|p| line(p, t::DANGER_11)))
        .children(view.import_note.as_deref().map(|p| line(p, t::MUTED)))
        .children(toolbar)
        .child(
            div().relative().flex_1().min_h(px(0.0)).child(grid).children(GRID.with(|g| crate::ui::scrollbar("emote-grid-bar", g))),
        )
        .child(footer);

    Some(crate::ui::scrim("emote-import-dialog").child(popup).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emote(code: &str, animated: bool) -> Emote {
        Emote {
            id: code.into(),
            code: code.into(),
            image_type: if animated { "gif".into() } else { "png".into() },
            animated,
            preview_url: String::new(),
            file_url: String::new(),
        }
    }

    fn row_for(code: &str, selected: bool) -> Row {
        Row {
            name: core::sanitize_name(code),
            emote: emote(code, false),
            selected,
            check: NameCheck::default(),
            status: Status::Idle,
            progress: 0,
            last_error: None,
            finished_at: 0,
            job: None,
        }
    }

    #[test]
    fn only_the_picked_rows_are_checked() {
        let mut rows = vec![row_for("cat", true), row_for("cat", false)];
        settle(&mut rows, &[]);
        assert_eq!(rows[0].check, NameCheck::default(), "no twin among the picked");
        assert_eq!(rows[1].check, NameCheck::default(), "not picked, not checked");

        rows[1].selected = true;
        settle(&mut rows, &[]);
        assert!(rows[0].check.warning.is_some(), "now they collide");
    }

    #[test]
    fn of_two_picked_twins_only_the_animated_one_goes_up() {
        let mut rows = vec![row_for("cat", true), row_for("cat", true), row_for("cat", true)];
        rows[1].emote.animated = true;
        settle(&mut rows, &[]);
        assert_eq!(importable(&rows), 1);
        assert_eq!(next_to_import(&rows, false), Some(1));
        rows[1].emote.animated = false;
        assert_eq!(next_to_import(&rows, false), Some(0), "between stills the first listed wins");
    }

    #[test]
    fn a_failed_row_is_retried_only_on_a_fresh_click() {
        let mut rows = vec![row_for("cat", true), row_for("dog", true)];
        rows[0].status = Status::Error;
        assert_eq!(next_to_import(&rows, false), Some(1));
        assert_eq!(next_to_import(&rows, true), Some(0));
        rows[1].status = Status::Downloading;
        assert!(in_flight(&rows));
    }

    #[test]
    fn the_import_button_counts_the_clean_picked_ones() {
        let mut rows = vec![row_for("cat", true), row_for("dog", true)];
        rows[1].check.error = Some("no".into());
        assert_eq!(importable(&rows), 1);
        rows[0].selected = false;
        assert_eq!(importable(&rows), 0);
    }

    #[test]
    fn a_done_row_leaves_the_count_and_the_queue() {
        let mut rows = vec![row_for("cat", true), row_for("dog", true)];
        rows[0].status = Status::Done;
        assert_eq!(importable(&rows), 1);
        assert_eq!(next_to_import(&rows, true), Some(1));
        assert!(started(&rows));
        assert!(in_run(&rows, 0), "a finished one stays in the grid");
    }

    #[test]
    fn a_failure_gets_a_short_reason() {
        assert_eq!(short_reason("Staging failed: An existing connection was forcibly closed by the remote host. (os error 10054)"), "Connection closed");
        assert_eq!(short_reason("Failed to fetch emote file (404)"), "Couldn't download");
        assert_eq!(short_reason("Over 5 MB"), "Over 5 MB");
    }

    #[test]
    fn the_flash_is_white_in_the_emote_shape() {
        let mut src = image::RgbaImage::new(2, 1);
        src.put_pixel(0, 0, image::Rgba([200, 30, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        src.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let white = silhouette("test://dot", &gpui::Image::from_bytes(gpui::ImageFormat::Png, png.into_inner())).unwrap();
        let out = image::load_from_memory(&white.bytes).unwrap().to_rgba8();
        assert_eq!(out.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(out.get_pixel(1, 0).0[3], 0, "transparent stays transparent");
    }

    #[test]
    fn the_stage_answer_says_whether_to_wait_for_processing() {
        assert_eq!(staged_job(br#"{"jobs":[{"ok":true,"job_id":"j1","name":"cat","status":"queued"}]}"#), Ok(Some("j1".into())));
        assert_eq!(staged_job(br#"{"jobs":[{"ok":false,"name":"cat","message":"Invalid emoji name."}]}"#), Err("Invalid emoji name.".into()));
        assert_eq!(staged_job(br#"{"ok":true}"#), Ok(None), "no job, already in");
    }

    #[test]
    fn a_processing_tile_settles_on_its_own_job() {
        let job = |id: &str, status: &str| EmojiJob { job_id: id.into(), name: "cat".into(), status: status.into(), error_message: None };
        let mut row = row_for("cat", true);
        row.status = Status::Processing;
        row.job = Some("j2".into());
        assert_eq!(outcome(&row, &[job("j2", "processing"), job("j1", "done")]), None, "an older cat is not this one");
        assert_eq!(outcome(&row, &[job("j2", "done")]), Some((Status::Done, None)));
        assert_eq!(outcome(&row, &[job("j2", "error")]), Some((Status::Error, Some("Processing failed".into()))));
        row.status = Status::Uploading;
        assert_eq!(outcome(&row, &[job("j2", "done")]), None, "still uploading");
    }

    #[test]
    fn the_filter_reads_the_code_and_the_name() {
        let mut rows = vec![row_for("peepoHappy", true), row_for("catJAM", true)];
        rows[0].name = "renamed".into();
        assert_eq!(matching(&rows, "").len(), 2);
        assert_eq!(matching(&rows, "jam").len(), 1, "the code, case-insensitively");
        assert_eq!(matching(&rows, "renam").len(), 1, "and the name");
        assert_eq!(matching(&rows, "peepo")[0].0, 0, "the row keeps its place");
    }
}

pub fn fetch_listing(
    url: &str,
    token: &str,
    base: &str,
    source: core::Source,
    fixed_title: Option<&'static str>,
) -> Option<(Option<String>, Vec<Emote>, Option<String>)> {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return None;
    };
    let bearer = (!token.is_empty()).then_some(token);
    let got = rt.block_on(gryt_core::http::get_with(url, 4 * 1024 * 1024, bearer));
    let body = match got {
        Ok(r) if (200..300).contains(&r.status) => r.body,
        Ok(r) => {
            eprintln!("emote    {url} answered {}", r.status);
            return None;
        }
        Err(e) => {
            eprintln!("emote    {url}: {e}");
            return None;
        }
    };
    let Ok(data) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return None;
    };

    let mut emotes = Vec::new();
    match source {
        core::Source::Bttv => {
            if let Some(one) = data.get("emote") {
                let id = url.rsplit('/').next().unwrap_or_default();
                let mut raw = one.clone();
                if raw.get("id").is_none() {
                    raw["id"] = serde_json::Value::String(id.to_string());
                }
                if let Some(e) = core::bttv_emote(&raw, base) {
                    emotes.push(e);
                }
            }
            for key in ["channelEmotes", "sharedEmotes"] {
                let Some(list) = data.get(key).and_then(|v| v.as_array()) else {
                    continue;
                };
                emotes.extend(list.iter().filter_map(|raw| core::bttv_emote(raw, base)));
            }
        }
        core::Source::EmojiGg => {
            if let Some(list) = data.get("emotes").and_then(|v| v.as_array()) {
                emotes.extend(list.iter().filter_map(|raw| core::emojigg_emote(raw, base)));
            }
        }
    }

    let title = fixed_title.map(str::to_string).or_else(|| {
        data.get("title")
            .or_else(|| data.get("username"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    });
    let note = (data.get("truncated") == Some(&serde_json::Value::Bool(true))).then(|| {
        tr("That profile has more than this import will read in one go \u{2014} the newest are listed.")
            .to_string()
    });
    Some((title, emotes, note))
}

pub fn take_one(
    shared: &std::sync::Arc<std::sync::Mutex<Shared>>,
    at: usize,
    file_url: &str,
    name: &str,
    image_type: &str,
    base: &str,
    token: &str,
) -> bool {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return false;
    };
    let bearer = (!token.is_empty()).then_some(token);
    let downloaded = shared.clone();
    let reading = move |got: u64, total: u64| {
        let pct = if total == 0 { 100 } else { (got * 100 / total) as u8 };
        let mut st = downloaded.lock().expect("ui state");
        if let Some(row) = st.import_emotes.get_mut(at) {
            row.progress = pct.min(100);
        }
    };
    let got = if images::local_allowed(file_url) {
        std::fs::read(file_url).map(|body| gryt_core::http::Response { status: 200, content_type: String::new(), retry_after: None, location: None, body }).map_err(|e| e.to_string())
    } else {
        rt.block_on(gryt_core::http::get_downloading(file_url, 8 * 1024 * 1024, bearer, &reading)).map_err(|e| e.to_string())
    };
    let (bytes, mime) = match got {
        Ok(r) if (200..300).contains(&r.status) => {
            let mime = if r.content_type.is_empty() {
                gryt_core::emoji_files::mime_of(&format!("a.{image_type}")).to_string()
            } else {
                r.content_type.split(';').next().unwrap_or("").to_string()
            };
            (r.body, mime)
        }
        Ok(r) => {
            fail(shared, at, format!("Failed to fetch emote file ({})", r.status));
            return false;
        }
        Err(e) => {
            fail(shared, at, format!("Failed to fetch emote file: {e}"));
            return false;
        }
    };

    let ext = match mime.as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/svg+xml" => "svg",
        "video/webm" => "webm",
        "video/mp4" => "mp4",
        _ => "bin",
    };
    {
        let mut st = shared.lock().expect("ui state");
        if let Some(row) = st.import_emotes.get_mut(at) {
            row.status = Status::Uploading;
            row.progress = 0;
        }
    }

    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(
        &[("name", name)],
        "file",
        &format!("{name}.{ext}"),
        &mime,
        &bytes,
        &boundary,
    );
    let body = gryt_core::http::Body {
        content_type: &format!("multipart/form-data; boundary={boundary}"),
        bytes: &form,
    };

    let moved = shared.clone();
    let watch = move |sent: u64, total: u64| {
        let pct = if total == 0 { 100 } else { (sent * 100 / total) as u8 };
        let mut st = moved.lock().expect("ui state");
        if let Some(row) = st.import_emotes.get_mut(at) {
            row.progress = pct.min(100);
            if pct >= 100 {
                row.status = Status::Processing;
            }
        }
    };

    let url = format!("{base}/api/emojis/stage");
    let mut sent = rt.block_on(gryt_core::http::send_watched("POST", &url, 64 * 1024, bearer, Some(&body), Some(&watch)));
    // Windows loses a refusal sent before the upload finished (os error 10054); a post with no file gets the same answer whole.
    if sent.is_err() {
        let empty = trf!("--{boundary}\r\nContent-Disposition: form-data; name=\"name\"\r\n\r\n{name}\r\n--{boundary}--\r\n", boundary, name);
        let probe = gryt_core::http::Body { content_type: body.content_type, bytes: empty.as_bytes() };
        if let Ok(r) = rt.block_on(gryt_core::http::send_watched("POST", &url, 64 * 1024, bearer, Some(&probe), None)) {
            if !(r.status == 400 && String::from_utf8_lossy(&r.body).contains("file_required")) {
                sent = Ok(r);
            }
        }
    }
    // A dropped connection gets two more tries, a few seconds apart; an answer from the server is final.
    for wait in [2, 5] {
        if sent.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
        sent = rt.block_on(gryt_core::http::send_watched("POST", &url, 64 * 1024, bearer, Some(&body), Some(&watch)));
    }
    match sent {
        Ok(r) if (200..300).contains(&r.status) => match staged_job(&r.body) {
            Ok(job) => {
                if let Some(row) = shared.lock().expect("ui state").import_emotes.get_mut(at) {
                    row.job = job;
                }
                true
            }
            Err(why) => {
                fail(shared, at, why);
                false
            }
        },
        Ok(r) => {
            fail(shared, at, crate::emoji_upload::refused(r.status, &r.body));
            false
        }
        Err(e) => {
            fail(shared, at, format!("Staging failed: {e}"));
            false
        }
    }
}

// No queued job in the answer means the emoji is already in.
fn staged_job(body: &[u8]) -> Result<Option<String>, String> {
    let answer: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let Some(job) = answer["jobs"].get(0) else { return Ok(None) };
    if job["ok"] == false {
        return Err(job["message"].as_str().map_or_else(|| tr("Failed to stage emoji.").into(), gryt_core::lang::server));
    }
    Ok(job["job_id"].as_str().filter(|_| job["status"] == "queued").map(str::to_string))
}

fn fail(shared: &std::sync::Arc<std::sync::Mutex<Shared>>, at: usize, why: String) {
    eprintln!("emote    {why}");
    let mut st = shared.lock().expect("ui state");
    if let Some(row) = st.import_emotes.get_mut(at) {
        row.last_error = Some(why);
    }
}
