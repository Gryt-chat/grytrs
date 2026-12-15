use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use gryt_core::emoji_files::{self, NameCheck};

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{icons, Client, Shared};

pub const ROWS: usize = 12;
pub const CONCURRENCY: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Pending,
    Uploading,
    Processing,
    Done,
    Error,
}

#[derive(Debug, Clone)]
pub struct Pending {
    pub id: u64,
    pub path: PathBuf,
    pub filename: String,
    pub size: u64,
    pub name: String,
    pub check: NameCheck,
    pub status: Status,
    pub progress: u8,
}

impl Pending {
    pub fn new(path: PathBuf) -> Option<Self> {
        let filename = path.file_name()?.to_string_lossy().to_string();
        let size = std::fs::metadata(&path).ok()?.len();
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Some(Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            name: emoji_files::derive_name(&filename),
            path,
            filename,
            size,
            check: NameCheck::default(),
            status: Status::Pending,
            progress: 0,
        })
    }
}

pub fn say(shared: &std::sync::Arc<std::sync::Mutex<Shared>>, name: &str, text: String, tone: crate::toasts::Tone) {
    let mut st = shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line(&format!("emoji-{name}"), text, tone, crate::now_ms()));
    drop(st);
    crate::wake();
}

pub fn refused(status: u16, body: &[u8]) -> String {
    crate::emoji_list::refusal(status, &serde_json::from_slice(body).unwrap_or(serde_json::Value::Null))
}

pub fn settle(list: &mut Vec<Pending>, existing: &[String]) {
    let mut seen: Vec<String> = Vec::new();
    let mut kept: Vec<Pending> = Vec::new();
    for item in list.drain(..) {
        if let Some(at) = seen.iter().position(|n| *n == item.name) {
            seen.remove(at);
            kept.remove(at);
        }
        seen.push(item.name.clone());
        kept.push(item);
    }
    let batch: Vec<String> = kept.iter().map(|p| p.name.clone()).collect();
    for (at, item) in kept.iter_mut().enumerate() {
        item.check = emoji_files::check_name(&item.name, existing, &batch, at);
    }
    *list = kept;
}

pub fn uploadable(list: &[Pending]) -> usize {
    list.iter()
        .filter(|p| p.check.error.is_none() && p.status == Status::Pending)
        .count()
}

pub fn next_to_send(list: &[Pending]) -> Option<u64> {
    list.iter()
        .find(|p| p.check.error.is_none() && p.status == Status::Pending)
        .map(|p| p.id)
}

pub fn in_flight(list: &[Pending]) -> bool {
    list.iter().any(|p| matches!(p.status, Status::Uploading | Status::Processing))
}

pub struct Unpacked {
    pub paths: Vec<PathBuf>,
    pub non_image: usize,
    pub dropped: usize,
    pub note: Option<String>,
    pub label: String,
}

pub static QUEUED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn skipped_line(selection: &emoji_files::Skipped, zip_non_image: usize, zip_dropped: usize, max_bytes: u64) -> Option<String> {
    let total = selection.total() + zip_non_image + zip_dropped;
    if total == 0 {
        return None;
    }
    let mb = (max_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
    let parts: Vec<String> = [
        (selection.too_large, format!("{} too large (>{mb} MB)", selection.too_large)),
        (selection.unsupported, format!("{} unsupported", selection.unsupported)),
        (zip_dropped, format!("{zip_dropped} zip entries too large/empty")),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, text)| text)
    .collect();
    Some(format!("Skipped {total} item(s). {}", parts.join(", ")))
}

pub fn sweep_unpacked() {
    let prefix = format!("gryt-emoji-zip-{}-", std::process::id());
    let Ok(entries) = std::fs::read_dir(crate::local_store::private_temp()) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn unpack_zip(zip: &std::path::Path, max_bytes: u64) -> Unpacked {
    let label = zip.file_name().unwrap_or_default().to_string_lossy().to_string();
    let read = std::fs::File::open(zip)
        .map_err(|e| e.to_string())
        .and_then(|f| gryt_core::zip::Zip::open(Box::new(f)).map_err(|e| e.to_string()))
        .and_then(|z| emoji_files::images_from_zip(&z, max_bytes).map_err(|e| e.to_string()));
    let found = match read {
        Ok(found) => found,
        Err(e) => {
            eprintln!("emoji    cannot read {label}: {e}");
            return Unpacked { paths: Vec::new(), non_image: 0, dropped: 0, note: Some(format!("\"{label}\": failed to read archive.")), label };
        }
    };
    let (non_image, dropped) = (found.skipped_non_image, found.skipped_too_large + found.skipped_empty);
    if found.images.is_empty() {
        return Unpacked { paths: Vec::new(), non_image, dropped, note: Some(format!("\"{label}\": no valid images found in archive.")), label };
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = crate::local_store::private_temp().join(format!(
        "gryt-emoji-zip-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("emoji    cannot unpack {label}: {e}");
        return Unpacked { paths: Vec::new(), non_image, dropped, note: Some(format!("\"{label}\": failed to read archive.")), label };
    }
    let paths = found
        .images
        .into_iter()
        .filter_map(|image| {
            let at = dir.join(std::path::Path::new(&image.name).file_name()?);
            std::fs::write(&at, &image.bytes).ok().map(|_| at)
        })
        .collect();
    Unpacked { paths, non_image, dropped, note: None, label }
}

fn row(
    at: usize,
    id: u64,
    item: &Pending,
    field: &gpui::Entity<crate::composer::Composer>,
    busy: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let working = matches!(item.status, Status::Uploading | Status::Processing);
    let mut preview = div()
        .relative()
        .flex_none()
        .size(px(32.0))
        .rounded(px(t::radius_sm()))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_3))
        .child(
            gpui::img(item.path.clone())
                .size(px(32.0))
                .object_fit(gpui::ObjectFit::Contain)
                .when(working, |d| d.opacity(0.45)),
        );

    if working {
        let label = if item.status == Status::Processing {
            "Converting\u{2026}".to_string()
        } else {
            format!("{}%", item.progress)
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
                    div()
                        .w_full()
                        .h(px(7.0))
                        .rounded_b(px(t::radius_sm()))
                        .bg(rgba(0x00000059))
                        .child(
                            div()
                                .h_full()
                                .w(gpui::relative(f32::from(item.progress) / 100.0))
                                .rounded_bl(px(t::radius_sm()))
                                .bg(rgb(t::ACCENT_9)),
                        ),
                ),
        );
    }

    let mut box_ = div().flex().flex_col().gap_1().flex_1().min_w(px(0.0));
    box_ = box_.child(field.clone());
    if let Some(error) = &item.check.error {
        box_ = box_.child(
            div()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.2))
                .text_color(rgb(t::DANGER_11))
                .child(error.clone()),
        );
    } else if let Some(warning) = &item.check.warning {
        box_ = box_.child(
            div()
                .text_size(px(t::TEXT_XS))
                .line_height(px(t::TEXT_XS * 1.2))
                .text_color(rgb(t::TEXT))
                .child(warning.clone()),
        );
    }

    let blocked = busy || item.check.error.is_some() || item.status == Status::Uploading;
    div()
        .flex()
        .items_center()
        .gap_2()
        .py_1()
        .px_2()
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(rgba(t::NEUTRAL_A4))
        .child(preview)
        .child(box_)
        .children((item.status == Status::Error).then(|| {
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::DANGER_11))
                .child("Failed")
        }))
        .child(
            ui::icon_button(("emoji-send", at as u64), Tone::Ghost, Size::XSmall)
                .aria_label("Upload")
                .when(blocked, |d| d.opacity(0.4))
                .child(icons::icon(icons::UPLOAD_SIMPLE_FILL, 14.0, t::MUTED))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if !blocked {
                            this.upload_emoji(id, false, cx);
                        }
                        cx.notify();
                    }),
                ),
        )
        .child(
            ui::icon_button(("emoji-drop", at as u64), Tone::Danger, Size::XSmall)
                .aria_label("Remove")
                .when(busy, |d| d.opacity(0.4))
                .child(icons::icon(icons::X_BOLD, 14.0, t::DANGER_11))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        if !busy {
                            this.remove_pending(id, window, cx);
                        }
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

pub struct Fields<'a> {
    pub names: &'a [gpui::Entity<crate::composer::Composer>],
    pub import_url: &'a gpui::Entity<crate::composer::Composer>,
    pub import_filter: &'a gpui::Entity<crate::composer::Composer>,
    pub import_names: &'a [gpui::Entity<crate::composer::Composer>],
    pub rename: &'a gpui::Entity<crate::composer::Composer>,
}

pub fn tab(view: &Shared, fields: &Fields<'_>, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(pane(view, fields.names, cx))
        .children(queue(view))
        .child(crate::emote_import::pane(
            view,
            fields.import_url,
            fields.import_filter,
            fields.import_names,
            cx,
        ))
        .child(crate::emoji_list::pane(view, fields.rename, cx))
        .into_any_element()
}

pub fn pane(
    view: &Shared,
    fields: &[gpui::Entity<crate::composer::Composer>],
    cx: &mut Context<Client>,
) -> AnyElement {
    let list = view.pending_emojis.clone();
    let busy = view.uploading;
    let count = uploadable(&list);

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
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(rgb(t::TEXT))
                        .child("Upload new emojis"),
                )
                .child(
                    ui::button("emoji-choose", Tone::Neutral, Size::XSmall)
                        .map(|b| if busy { crate::ui::off(b) } else { b })
                        .child(crate::ui::lift("Choose files"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                if !busy {
                                    this.choose_emoji_files(window, cx);
                                }
                                cx.notify();
                            }),
                        ),
                ),
        );

    if let Some(line) = &view.emoji_skipped {
        box_ = box_.child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::TEXT))
                .child(line.clone()),
        );
    }

    if !list.is_empty() {
        box_ = box_
            .child(
                div()
                    .id("emoji-pending")
                    .flex()
                    .flex_col()
                    .gap_2()
                    .max_h(px(300.0))
                    .overflow_y_scroll()
                    .children(list.iter().enumerate().filter_map(|(at, item)| {
                        fields
                            .get(at)
                            .map(|field| row(at, item.id, item, field, busy, cx))
                    })),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        ui::button("emoji-clear", Tone::Neutral, Size::XSmall)
                            .map(|b| if busy { crate::ui::off(b) } else { b })
                            .child(crate::ui::lift("Clear all"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    if !busy {
                                        this.clear_pending(window, cx);
                                    }
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        ui::button("emoji-upload-all", Tone::Primary, Size::XSmall)
                            .map(|b| if busy || count == 0 { crate::ui::off(b) } else { b })
                            .child(if busy {
                                "Uploading...".to_string()
                            } else {
                                format!("Upload all ({count})")
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    if !busy && count > 0 {
                                        this.upload_all_emoji(cx);
                                    }
                                    cx.notify();
                                }),
                            ),
                    ),
            );
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .flex()
                .flex_wrap()
                .child("Upload custom emojis for this server. Members can use them with\u{a0}")
                .child(div().font_family(t::font_mono()).child(":name:"))
                .child("\u{a0}syntax."),
        )
        .child(box_)
        .into_any_element()
}

pub fn queue(view: &Shared) -> Option<AnyElement> {
    let jobs = view.emoji_jobs.clone();
    if jobs.is_empty() {
        return None;
    }
    let n = jobs.len();
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded(px(t::radius_sm()))
            .border_1()
            .border_color(rgba(0xfbbf2421))
            .bg(rgba(0xfbbf240d))
            .child(
                div()
                    .text_size(px(t::TEXT_SM))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(rgb(t::TEXT))
                    .child(format!(
                        "Processing {n} emoji{}\u{2026}",
                        if n == 1 { "" } else { "s" }
                    )),
            )
            .children(jobs.into_iter().map(|job| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(t::TEXT))
                            .child(format!(":{}:", job.name)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px_3()
                            .py_1()
                            .rounded(px(t::radius_control()))
                            .border_1()
                            .border_color(rgb(t::BORDER))
                            .bg(rgb(t::SURFACE_RAISED))
                            .text_size(px(t::TEXT_XS))
                            .font_family(t::font_body_semibold())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(t::TEXT))
                            .child(job.status),
                    )
            }))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending(name: &str) -> Pending {
        Pending {
            id: 0,
            path: PathBuf::from(format!("/tmp/{name}.png")),
            filename: format!("{name}.png"),
            size: 10,
            name: name.into(),
            check: NameCheck::default(),
            status: Status::Pending,
            progress: 0,
        }
    }

    #[test]
    fn the_later_of_two_with_one_name_wins() {
        let mut list = vec![pending("cat"), pending("dog"), pending("cat")];
        list[2].size = 99;
        settle(&mut list, &[]);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "dog", "the first cat went, and its place with it");
        assert_eq!(list[1].size, 99);
    }

    #[test]
    fn the_batch_is_checked_against_itself_and_the_server() {
        let mut list = vec![pending("cat"), pending("taken")];
        settle(&mut list, &["taken".to_string()]);
        assert_eq!(list[0].check, NameCheck::default());
        assert!(list[1].check.error.is_none());
        assert!(list[1].check.warning.is_some(), "already there");
    }

    #[test]
    fn the_skipped_toast_names_what_was_left_out() {
        let mut selection = emoji_files::Skipped::default();
        assert_eq!(skipped_line(&selection, 0, 0, 5 * 1024 * 1024), None);
        selection.too_large = 1;
        selection.unsupported = 2;
        assert_eq!(
            skipped_line(&selection, 4, 3, 5 * 1024 * 1024).as_deref(),
            Some("Skipped 10 item(s). 1 too large (>5 MB), 2 unsupported, 3 zip entries too large/empty")
        );
    }

    #[test]
    fn an_upload_in_flight_keeps_the_batch_busy() {
        let mut list = vec![pending("cat"), pending("dog")];
        assert!(!in_flight(&list));
        list[1].status = Status::Processing;
        assert!(in_flight(&list));
    }

    #[test]
    fn a_refusal_reads_the_servers_own_words() {
        assert_eq!(refused(413, br#"{"message":"Too big."}"#), "Too big.");
        assert_eq!(refused(500, b"<html>"), "HTTP 500");
    }

    #[test]
    fn only_a_clean_one_counts_towards_upload_all() {
        let mut list = vec![pending("cat"), pending("dog")];
        list[0].check.error = Some("no".into());
        list[1].status = Status::Error;
        assert_eq!(uploadable(&list), 0, "an error waits for the batch to reset it");
        list[1].status = Status::Pending;
        assert_eq!(uploadable(&list), 1);
        assert_eq!(next_to_send(&list), Some(list[1].id));
    }
}

pub fn stage_one(
    shared: &std::sync::Arc<std::sync::Mutex<Shared>>,
    id: u64,
    path: &std::path::Path,
    filename: &str,
    name: &str,
    base: &str,
    token: &str,
) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        eprintln!("emoji    cannot read {}", path.display());
        say(shared, name, format!(":{name}: \u{2014} Upload failed."), crate::toasts::Tone::Bad);
        return false;
    };
    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(
        &[("name", name)],
        "file",
        filename,
        emoji_files::mime_of(filename),
        &bytes,
        &boundary,
    );
    let body = gryt_core::http::Body {
        content_type: &format!("multipart/form-data; boundary={boundary}"),
        bytes: &form,
    };
    let url = format!("{base}/api/emojis/stage");

    let moved = shared.clone();
    let watch = move |sent: u64, total: u64| {
        let pct = if total == 0 { 100 } else { (sent * 100 / total) as u8 };
        let mut st = moved.lock().expect("ui state");
        if let Some(item) = st.pending_emojis.iter_mut().find(|p| p.id == id) {
            item.progress = pct.min(100);
            if pct >= 100 {
                item.status = Status::Processing;
            }
        }
    };

    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
        return false;
    };
    let bearer = (!token.is_empty()).then_some(token);
    match rt.block_on(gryt_core::http::send_watched(
        "POST",
        &url,
        64 * 1024,
        bearer,
        Some(&body),
        Some(&watch),
    )) {
        Ok(r) if (200..300).contains(&r.status) => {
            say(shared, name, format!("Emoji :{name}: queued for processing."), crate::toasts::Tone::Good);
            true
        }
        Ok(r) => {
            say(shared, name, format!(":{name}: \u{2014} {}", refused(r.status, &r.body)), crate::toasts::Tone::Bad);
            false
        }
        Err(e) => {
            eprintln!("emoji    stage {name}: {e}");
            say(shared, name, format!(":{name}: \u{2014} Upload failed."), crate::toasts::Tone::Bad);
            false
        }
    }
}
