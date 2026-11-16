//! `EmoteImport`, `EmoteRow` and `useEmoteImport`: paste a BetterTTV or
//! emoji.gg link, pick what to take, and stage each one.
//!
//! The listing and every file go through the Gryt server's own proxy routes,
//! which is what the sources in `@gryt/core` build the paths for.

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::emoji_files::NameCheck;
use gryt_core::emote_import::{self as core, Emote};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, images, Client, Shared};

/// How many rows exist at once, for the same reason the upload box has a
/// ceiling: each row's name field is an entity made with the window. A
/// listing longer than this is cut and says so.
pub const ROWS: usize = 64;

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

/// `revalidateAll`: only the selected rows are checked, and against each
/// other rather than against the whole listing.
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

/// `validSelectedCount`: what the Import button counts.
pub fn importable(rows: &[Row]) -> usize {
    rows.iter()
        .filter(|r| r.selected && r.check.error.is_none())
        .count()
}

/// `filteredEmotes`: the code or the name, case-insensitively.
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

/// `Checkbox`: 20px at radius-sm, a neutral outline until it is ticked, and
/// then the accent fill with a 12px bold tick.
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
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, window, cx| {
                if !blocked {
                    this.toggle_emote(at, window, cx);
                }
                cx.notify();
            }),
        )
        .into_any_element()
}

/// `EmoteRow`. Half opacity while it is not picked, which is what tells the
/// two apart at a glance.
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
                    div().w_full().h(px(7.0)).bg(rgba(0x00000059)).child(
                        div()
                            .h_full()
                            .w(gpui::relative(f32::from(width) / 100.0))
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
                // The source's own code, where the shortcode is not it.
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
            // `color="yellow"` there is an attribute rather than a class, so
            // a warning reads as ordinary text.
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

/// `Chip`: a pill at radius-control with 12px of padding and a hairline.
/// `primary` takes the accent's own three steps; `neutral` the border and
/// the raised surface.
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

/// The whole "Import from a link" box.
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
                .child("A BetterTTV user or emote, or an emoji.gg user, pack or emoji."),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w(px(0.0)).child(url.clone()))
                .child(
                    ui::button("emote-fetch", Tone::Neutral, Size::XSmall)
                        .when(fetching || busy, |d| d.opacity(0.4))
                        .child(if fetching { "Fetching..." } else { "Fetch" })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if !fetching && !busy {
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
                        // `tone="success"` there, which is the success scale's
                        // own 6, 3 and 11 rather than the accent's.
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
                                .when(busy, |d| d.opacity(0.4))
                                .child(crate::ui::lift("Select all"))
                                .on_mouse_down(
                                    MouseButton::Left,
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
                                .when(busy, |d| d.opacity(0.4))
                                .child(crate::ui::lift("Deselect all"))
                                .on_mouse_down(
                                    MouseButton::Left,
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

        // The filter only appears once the listing is long enough to want it.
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
                    .children(shown.iter().enumerate().filter_map(|(slot, (at, item))| {
                        fields.get(slot).map(|field| row(*at, item, field, busy, cx))
                    })),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("emote-clear", Tone::Neutral, Size::XSmall)
                            .when(busy, |d| d.opacity(0.4))
                            .child(icons::icon(icons::X_BOLD, 14.0, t::TEXT))
                            .child(crate::ui::lift("Clear"))
                            .on_mouse_down(
                                MouseButton::Left,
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
                            .when(busy || valid == 0, |d| d.opacity(0.4))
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
                            .on_mouse_down(
                                MouseButton::Left,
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

/// `fetchListing`: ask our own server, and read whichever shape the source
/// sends. Answers the title, the emotes, and a note where the listing was
/// cut short at the server's end.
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
            // A single emote answers `{emote: {...}}` without its own id, so
            // the id comes from the path we asked on.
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
    // The server stops after a fixed number of profile pages, and says so
    // rather than handing over a short list that looks complete.
    let note = (data.get("truncated") == Some(&serde_json::Value::Bool(true))).then(|| {
        "That profile has more than this import will read in one go \u{2014} the newest are listed."
            .to_string()
    });
    Some((title, emotes, note))
}

/// `downloadAsFileWithProgress` and then `stageEmojiViaXhr`: the file comes
/// through our server, which is what holds it to the size limit, and then
/// goes back up as a staged upload.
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
    // No progress on the way down: the body is read in one go here, where
    // the web client reads the stream. The bar jumps 0 to 100.
    let got = rt.block_on(gryt_core::http::get_with(file_url, 8 * 1024 * 1024, bearer));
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

    match rt.block_on(gryt_core::http::send_watched(
        "POST",
        &format!("{base}/api/emojis/stage"),
        64 * 1024,
        bearer,
        Some(&body),
        Some(&watch),
    )) {
        Ok(r) if (200..300).contains(&r.status) => true,
        Ok(r) => {
            fail(shared, at, format!("Staging answered {}", r.status));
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
    if let Some(row) = st.import_emotes.get_mut(at) {
        row.last_error = Some(why);
    }
}
