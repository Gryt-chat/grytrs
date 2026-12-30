use gryt_core::trn;
use gryt_core::lang::tr;
use gryt_core::trf;
use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::emoji_files;

use crate::theme as t;
use crate::ui::{self, Size, Tone};
use crate::{Client, Shared};

pub fn refused(status: u16, body: &[u8]) -> String {
    crate::emoji_list::refusal(status, &serde_json::from_slice(body).unwrap_or(serde_json::Value::Null))
}

pub struct Unpacked {
    pub paths: Vec<PathBuf>,
    pub non_image: usize,
    pub dropped: usize,
    pub note: Option<String>,
    pub label: String,
}

pub fn skipped_line(selection: &emoji_files::Skipped, zip_non_image: usize, zip_dropped: usize, max_bytes: u64) -> Option<String> {
    let total = selection.total() + zip_non_image + zip_dropped;
    if total == 0 {
        return None;
    }
    let mb = (max_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0;
    let parts: Vec<String> = [
        (selection.too_large, trn!(selection.too_large, "{count} too large (>{max} MB)", "{count} too large (>{max} MB)", max = mb)),
        (selection.unsupported, trn!(selection.unsupported, "{count} unsupported", "{count} unsupported")),
        (zip_dropped, trn!(zip_dropped, "{count} zip entry too large/empty", "{count} zip entries too large/empty")),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(_, text)| text)
    .collect();
    Some(trn!(total, "Skipped {count} item. {reasons}", "Skipped {count} items. {reasons}", reasons = parts.join(", ")))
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
            return Unpacked { paths: Vec::new(), non_image: 0, dropped: 0, note: Some(trf!("\"{file}\": failed to read archive.", file = label)), label };
        }
    };
    let (non_image, dropped) = (found.skipped_non_image, found.skipped_too_large + found.skipped_empty);
    if found.images.is_empty() {
        return Unpacked { paths: Vec::new(), non_image, dropped, note: Some(trf!("\"{file}\": no valid images found in archive.", file = label)), label };
    }
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = crate::local_store::private_temp().join(format!(
        "gryt-emoji-zip-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("emoji    cannot unpack {label}: {e}");
        return Unpacked { paths: Vec::new(), non_image, dropped, note: Some(trf!("\"{file}\": failed to read archive.", file = label)), label };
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

pub struct Fields<'a> {
    pub rename: &'a gpui::Entity<crate::composer::Composer>,
}

pub fn tab(view: &Shared, fields: &Fields<'_>, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(pane(view, cx))
        .child(crate::emote_import::pane(view, cx))
        .child(crate::emoji_list::pane(view, fields.rename, cx))
        .into_any_element()
}

pub fn pane(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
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
                        .child(tr("Upload new emojis")),
                )
                .child(
                    ui::button("emoji-choose", Tone::Neutral, Size::XSmall)
                        .child(crate::ui::lift(tr("Choose files")))
                        .on_release(cx.listener(|this, _, window, cx| {
                            this.choose_emoji_files(window, cx);
                            cx.notify();
                        })),
                ),
        );

    if let Some(line) = &view.emoji_skipped {
        box_ = box_.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::TEXT)).child(line.clone()));
    }

    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                .child(ui::line_with(
                    gryt_core::spans!("Upload custom emojis for this server. Members can use them with\u{a0}{code}\u{a0}syntax.", code = ":name:"),
                    [div().font_family(t::font_mono()).child(":name:").into_any_element()],
                )),
        )
        .child(box_)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skipped_toast_names_what_was_left_out() {
        let mut selection = emoji_files::Skipped::default();
        assert_eq!(skipped_line(&selection, 0, 0, 5 * 1024 * 1024), None);
        selection.too_large = 1;
        selection.unsupported = 2;
        assert_eq!(
            skipped_line(&selection, 4, 3, 5 * 1024 * 1024).as_deref(),
            Some("Skipped 10 items. 1 too large (>5 MB), 2 unsupported, 3 zip entries too large/empty")
        );
    }

    #[test]
    fn a_refusal_reads_the_servers_own_words() {
        assert_eq!(refused(413, br#"{"message":"Too big."}"#), "Too big.");
        assert_eq!(refused(500, b"<html>"), "HTTP 500");
    }
}
