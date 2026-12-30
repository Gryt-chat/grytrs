use gryt_core::lang::tr;
use crate::{theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::rgb;
use gryt_core::terms as tm;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

static AGREED: AtomicBool = AtomicBool::new(false);
static READ: Once = Once::new();

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(base.join("gryt-rs").join("terms-agreement.json"))
}

pub fn agreed() -> bool {
    if cfg!(debug_assertions) {
        return true;
    }
    READ.call_once(|| {
        let held = path().and_then(|p| std::fs::read_to_string(p).ok());
        if tm::covers(held.as_deref().and_then(tm::parse_agreement).as_ref(), tm::TERMS_VERSION) {
            AGREED.store(true, Ordering::Relaxed);
        }
    });
    AGREED.load(Ordering::Relaxed)
}

pub fn agree() {
    AGREED.store(true, Ordering::Relaxed);
    let iso = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    if let Some(p) = path() {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, tm::agreement_json(&iso));
    }
}

fn link(id: &'static str, label: &'static str, url: &'static str, cx: &mut Context<Client>) -> impl IntoElement {
    div()
        .id(id)
        .cursor_pointer()
        .text_color(rgb(t::ACCENT_11))
        .underline()
        .child(label)
        .on_release(cx.listener(move |_, _, _, cx| cx.open_url(url)))
}

pub fn prompt(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    view.terms_queued.as_ref()?;
    let (text, at) = gryt_core::spans!(tm::PLEASE_AGREE, terms = tr(tm::TERMS_LINK), guidelines = tr(tm::GUIDELINES_LINK));
    let mut links = [
        (at[0].clone(), link("terms-link", tr(tm::TERMS_LINK), tm::TERMS_URL, cx).into_any_element()),
        (at[1].clone(), link("guidelines-link", tr(tm::GUIDELINES_LINK), tm::GUIDELINES_URL, cx).into_any_element()),
    ];
    links.sort_by_key(|l| l.0.start);
    let mut line = div().flex().flex_wrap();
    let mut from = 0;
    for (r, link) in links {
        line = line.child(text[from..r.start].to_string()).child(link);
        from = r.end;
    }
    let line = line.child(text[from..].to_string());
    let card = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .map(crate::ui::dialog)
        .text_color(rgb(t::TEXT))
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(tm::TITLE)))
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .line_height(px(24.0))
                .text_color(rgb(t::MUTED))
                .child(line)
                .child(div().mt_2().child(tr(tm::ABUSE))),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap_3()
                .child(ui::button("terms-no", ui::Tone::Neutral, ui::Size::Small).child(tr(tm::NOT_NOW)).on_release(
                    cx.listener(|this, _, _, cx| {
                        this.shared.lock().expect("ui state").terms_queued = None;
                        cx.notify();
                    }),
                ))
                .child(ui::button("terms-yes", ui::Tone::Primary, ui::Size::Small).child(tr(tm::AGREE)).on_release(
                    cx.listener(|this, _, window, cx| {
                        this.agree_to_terms(window, cx);
                        cx.notify();
                    }),
                )),
        );
    Some(
        crate::ui::scrim("terms-prompt")
            .child(card)
            .into_any_element(),
    )
}
