use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::emoji_files::NameCheck;
use gryt_core::emote_import::{self as core, Emote};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

pub const START_FIELDS: usize = 64;
pub const CONCURRENCY: usize = 2;
pub static IMPORTED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Idle,
    Downloading,
    Uploading,
    Processing,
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
    (0..rows.len()).filter(|&at| wanted(rows, at)).count()
}

pub fn next_to_import(rows: &[Row], retry: bool) -> Option<usize> {
    (0..rows.len()).find(|&at| wanted(rows, at) && (rows[at].status == Status::Idle || (retry && rows[at].status == Status::Error)))
}

pub fn in_flight(rows: &[Row]) -> bool {
    rows.iter().any(|r| matches!(r.status, Status::Downloading | Status::Uploading | Status::Processing))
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

fn checkbox(at: usize, on: bool, blocked: bool, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(("emote-pick", at as u64))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(t::radius_sm()))
        .when(!on, |d| {
            d.border_1()
                .border_color(rgb(t::BORDER))
                .bg(rgb(t::SURFACE_RAISED))
        })
        .when(on, |d| d.bg(rgb(t::ACCENT_9)))
        .when(!blocked, |d| d.cursor_pointer())
        .children(on.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .on_release(
            cx.listener(move |this, _, window, cx| {
                if !blocked {
                    this.toggle_emote(at, window, cx);
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

fn row(
    at: usize,
    item: &Row,
    field: &gpui::Entity<crate::composer::Composer>,
    busy: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let working = matches!(
        item.status,
        Status::Downloading | Status::Uploading | Status::Processing
    );
    let picture = images::cache().get(&item.emote.preview_url);

    let mut preview = div()
        .relative()
        .flex_none()
        .size(px(32.0))
        .rounded(px(t::radius_sm()))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .children(picture.map(|image| {
            gpui::img(image)
                .size(px(32.0))
                .object_fit(gpui::ObjectFit::Contain)
                .when(working, |d| d.opacity(0.45))
        }));

    if working {
        let (label, width) = match item.status {
            Status::Downloading => (format!("DL {}%", item.progress), item.progress),
            Status::Processing => ("PROC".to_string(), 100),
            _ => (format!("{}%", item.progress), item.progress),
        };
        preview = preview.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_end()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.0))
                        .font_family(t::font_body_bold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(0xffffff))
                        .child(label),
                )
                .child(
                    div().w_full().h(px(7.0)).rounded_b(px(t::radius_sm())).bg(rgba(0x00000059)).child(
                        div()
                            .h_full()
                            .w(gpui::relative(f32::from(width) / 100.0))
                            .rounded_bl(px(t::radius_sm()))
                            .bg(rgb(t::ACCENT_9)),
                    ),
                ),
        );
    }

    let mut box_ = div()
        .flex()
        .flex_col()
        .gap_1()
        .flex_1()
        .min_w(px(0.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().flex_1().min_w(px(0.0)).child(field.clone()))
                .children((item.emote.code != item.name).then(|| {
                    div()
                        .flex_none()
                        .max_w(px(100.0))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(item.emote.code.clone())
                })),
        );

    if item.selected {
        if let Some(error) = &item.check.error {
            box_ = box_.child(line(error, t::DANGER_11));
        } else if let Some(warning) = &item.check.warning {
            box_ = box_.child(line(warning, t::TEXT));
        }
        if let (Status::Error, Some(why)) = (item.status, &item.last_error) {
            box_ = box_.child(line(why, t::DANGER_11));
        }
    }

    div()
        .flex()
        .items_center()
        .gap_2()
        .py_1()
        .px_2()
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgba(t::NEUTRAL_A4))
        .when(!item.selected, |d| d.opacity(0.5))
        .child(checkbox(at, item.selected, busy, cx))
        .child(preview)
        .child(box_)
        .children(item.emote.animated.then(|| chip("GIF", true)))
        .into_any_element()
}

fn line(text: &str, colour: u32) -> AnyElement {
    div()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.2))
        .text_color(rgb(colour))
        .child(text.to_string())
        .into_any_element()
}

fn chip(text: impl Into<String>, primary: bool) -> AnyElement {
    let (border, fill, ink) = if primary {
        (t::ACCENT_6, t::ACCENT_3, t::ACCENT_11)
    } else {
        (t::BORDER, t::SURFACE_RAISED, t::TEXT)
    };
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

pub fn pane(
    view: &Shared,
    url: &gpui::Entity<crate::composer::Composer>,
    filter: &gpui::Entity<crate::composer::Composer>,
    fields: &[gpui::Entity<crate::composer::Composer>],
    cx: &mut Context<Client>,
) -> AnyElement {
    let rows = view.import_emotes.clone();
    let busy = view.importing;
    let fetching = view.import_fetching;
    let empty = url.read(cx).text().trim().is_empty();
    let picked = rows.iter().filter(|r| r.selected).count();
    let valid = importable(&rows);
    let text = filter.read(cx).text().trim().to_string();
    let shown = matching(&rows, &text);

    let mut box_ = div()
        .flex()
        .flex_col()
        .gap_3()
        .p_3()
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgba(t::NEUTRAL_A5))
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child("Import from a link"),
        )
        .child(
            div()
                .mt(px(-6.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(gryt_core::emote_import::SOURCES),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w(px(0.0)).child(url.clone()))
                .child(
                    ui::button("emote-fetch", Tone::Neutral, Size::XSmall)
                        .map(|b| if fetching || busy || empty { crate::ui::off(b) } else { b })
                        .child(if fetching { "Fetching..." } else { "Fetch" })
                        .on_release(
                            cx.listener(move |this, _, window, cx| {
                                if !fetching && !busy && !empty {
                                    this.fetch_emotes(window, cx);
                                }
                                cx.notify();
                            }),
                        ),
                ),
        );

    if let Some(problem) = &view.import_problem {
        box_ = box_.child(line(problem, t::DANGER_11));
    }

    if !rows.is_empty() {
        let n = rows.len();
        box_ = box_.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(view.import_title.clone().map(|title| {
                            div()
                                .text_size(px(t::TEXT_XS))
                                .text_color(rgb(t::MUTED))
                                .child(title)
                        }))
                        .child(chip(
                            format!("{n} emote{}", if n == 1 { "" } else { "s" }),
                            false,
                        ))
                        .child(
                            div()
                                .flex_none()
                                .px_3()
                                .py_1()
                                .rounded(px(t::radius_control()))
                                .border_1()
                                .border_color(rgb(t::SUCCESS_6))
                                .bg(rgb(t::SUCCESS_3))
                                .text_size(px(t::TEXT_XS))
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .text_color(rgb(t::SUCCESS_11))
                                .child(format!("{picked} selected")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            ui::button("emote-all", Tone::Ghost, Size::XSmall)
                                .map(|b| if busy { crate::ui::off(b) } else { b })
                                .child(crate::ui::lift("Select all"))
                                .on_release(
                                    cx.listener(move |this, _, window, cx| {
                                        if !busy {
                                            this.toggle_all_emotes(true, window, cx);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button("emote-none", Tone::Ghost, Size::XSmall)
                                .map(|b| if busy { crate::ui::off(b) } else { b })
                                .child(crate::ui::lift("Deselect all"))
                                .on_release(
                                    cx.listener(move |this, _, window, cx| {
                                        if !busy {
                                            this.toggle_all_emotes(false, window, cx);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        );

        if n > 10 {
            box_ = box_.child(
                div()
                    .relative()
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
            );
        }

        box_ = box_
            .child(
                div()
                    .id("emote-rows")
                    .flex()
                    .flex_col()
                    .gap_1()
                    .max_h(px(400.0))
                    .overflow_y_scroll()
                    .children(shown.iter().filter_map(|(at, item)| fields.get(*at).map(|field| row(*at, item, field, busy, cx)))),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("emote-clear", Tone::Neutral, Size::XSmall)
                            .map(|b| if busy { crate::ui::off(b) } else { b })
                            .child(icons::icon(icons::X_BOLD, 14.0, t::TEXT))
                            .child(crate::ui::lift("Clear"))
                            .on_release(
                                cx.listener(move |this, _, window, cx| {
                                    if !busy {
                                        this.clear_import(window, cx);
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        ui::button("emote-import", Tone::Primary, Size::XSmall)
                            .map(|b| if busy || valid == 0 { crate::ui::off(b) } else { b })
                            .child(icons::icon(
                                icons::DOWNLOAD_SIMPLE_FILL,
                                14.0,
                                t::ON_ACCENT,
                            ))
                            .child(if busy {
                                "Importing...".to_string()
                            } else {
                                format!("Import {valid} emoji{}", if valid == 1 { "" } else { "s" })
                            })
                            .on_release(
                                cx.listener(move |this, _, _, cx| {
                                    if !busy && valid > 0 {
                                        this.import_emotes(cx);
                                    }
                                    cx.notify();
                                }),
                            ),
                    ),
            );
    }

    box_.into_any_element()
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
        "That profile has more than this import will read in one go \u{2014} the newest are listed."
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
    let got = rt.block_on(gryt_core::http::get_downloading(file_url, 8 * 1024 * 1024, bearer, &reading));
    let (bytes, mime) = match got {
        Ok(r) if (200..300).contains(&r.status) => {
            let mime = if r.content_type.is_empty() {
                format!("image/{image_type}")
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
    // A dropped connection gets two more tries, a few seconds apart; an answer from the server is final.
    for wait in [2, 5] {
        if sent.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(wait));
        sent = rt.block_on(gryt_core::http::send_watched("POST", &url, 64 * 1024, bearer, Some(&body), Some(&watch)));
    }
    match sent {
        Ok(r) if (200..300).contains(&r.status) => {
            crate::emoji_upload::say(shared, name, format!(":{name}: queued for processing."), crate::toasts::Tone::Good);
            true
        }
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

fn fail(shared: &std::sync::Arc<std::sync::Mutex<Shared>>, at: usize, why: String) {
    eprintln!("emote    {why}");
    let mut st = shared.lock().expect("ui state");
    let Some(row) = st.import_emotes.get_mut(at) else { return };
    let name = row.name.clone();
    row.last_error = Some(why.clone());
    drop(st);
    crate::emoji_upload::say(shared, &name, format!(":{name}: \u{2014} {why}"), crate::toasts::Tone::Bad);
}
