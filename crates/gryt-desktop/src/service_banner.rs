use gryt_core::lang::tr;
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};
use gryt_core::service_status::{self as ss, Banner, Glyph, Tone};
use gryt_core::update_toast::{self as ut, Phase};

pub const HEIGHT: f32 = t::ICON_XS + 8.0 + 1.0;
const TRAFFIC_LIGHTS_WIDTH: f32 = 76.0;

const DISMISSED_KEY: &str = "serviceStatusDismissed";

static BAR_TICK: std::sync::Mutex<Option<(u32, std::time::Instant)>> = std::sync::Mutex::new(None);

// The bar's target moves every 0.5 s at most and the bar springs to it, rather than stepping each percent.
fn bar_target(p: u32) -> u32 {
    let mut tick = BAR_TICK.lock().expect("update bar");
    let now = std::time::Instant::now();
    match tick.as_mut() {
        Some((held, at)) if p >= *held && p < 100 && now.duration_since(*at).as_secs_f32() < 0.5 => *held,
        _ => {
            *tick = Some((p, now));
            p
        }
    }
}

fn dismissed() -> &'static std::sync::Mutex<Option<String>> {
    static DISMISSED: std::sync::OnceLock<std::sync::Mutex<Option<String>>> = std::sync::OnceLock::new();
    DISMISSED.get_or_init(|| {
        let stored = crate::user_store_file::read().get(DISMISSED_KEY, serde_json::Value::Null);
        std::sync::Mutex::new(stored.as_str().map(str::to_string))
    })
}

pub fn shown(view: &Shared) -> Option<&Banner> {
    let banner = view.service_banner.as_ref()?;
    let (message, ..) = ss::content(banner);
    (dismissed().lock().expect("dismissed").as_deref() != Some(message)).then_some(banner)
}

fn with_alpha(colour: u32, alpha: u32) -> u32 {
    (colour << 8) | alpha
}

pub fn strip(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let banner = shown(view)?;
    let (message, glyph, tone, link) = ss::content(banner);
    let (nine, eleven) = match tone {
        Tone::Danger => (t::DANGER_9, t::DANGER_11),
        Tone::Warning => (t::WARNING_9, t::WARNING_11),
        Tone::Accent => (t::ACCENT_9, t::ACCENT_11),
    };
    let icon = match glyph {
        Glyph::Warning => icons::WARNING_FILL,
        Glyph::WarningCircle => icons::WARNING_CIRCLE_FILL,
        Glyph::Info => icons::INFO_FILL,
        Glyph::CheckCircle => icons::CHECK_CIRCLE_FILL,
    };
    let text = if link { format!("{message} {}", tr(ss::STATUS_LINK)) } else { message.to_string() };
    let mut styled = gpui::StyledText::new(text.clone());
    let mut body: AnyElement;
    if link {
        let range = message.len() + 1..text.len();
        styled = styled
            .with_highlights(vec![(
                range.clone(),
                gpui::HighlightStyle {
                    font_weight: Some(gpui::FontWeight::MEDIUM),
                    underline: Some(gpui::UnderlineStyle { thickness: px(1.0), color: Some(rgb(eleven).into()), wavy: false }),
                    ..Default::default()
                },
            )])
            .with_font_family_overrides(vec![(range.clone(), t::font_body_medium().into())]);
        body = gpui::InteractiveText::new("status-link", styled)
            .on_click(vec![range], |_, _, cx| cx.open_url(ss::STATUS_PAGE))
            .into_any_element();
    } else {
        body = styled.into_any_element();
    }
    let message = message.to_string();
    body = div().text_size(px(t::TEXT_XS)).text_color(rgb(eleven)).child(body).into_any_element();
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .px_3()
            // The flush Cupertino window draws the native traffic lights over this strip's left end.
            .when(cfg!(target_os = "macos") && crate::titlebar::flush(), |d| d.pl(px(TRAFFIC_LIGHTS_WIDTH)))
            .py_1()
            .bg(rgba(with_alpha(nine, 0x1a)))
            .border_b_1()
            .border_color(rgba(with_alpha(nine, 0x33)))
            .child(icons::icon(icon, 14.0, eleven))
            .child(body)
            .child(
                ui::icon_button("status-dismiss", ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label(tr("Dismiss"))
                    .ml_auto()
                    .flex_none()
                    .child(icons::icon(icons::X_REGULAR, 12.0, t::MUTED))
                    .on_release(
                        cx.listener(move |_, _, _, cx| {
                            *dismissed().lock().expect("dismissed") = Some(message.clone());
                            crate::user_store_file::set(DISMISSED_KEY, message.clone().into());
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

pub fn update_card(shown: &ut::Shown, cx: &mut Context<Client>) -> AnyElement {
    let (mut plain, action) = ut::subtitle(shown);
    if action.is_some() {
        plain.push_str(" \u{b7} ");
    }
    let phase = shown.phase;
    let pill = div()
        .px(px(8.0))
        .py(px(3.2))
        .rounded_full()
        .bg(rgb(t::ACCENT_3))
        .text_color(rgb(t::ACCENT_11))
        .font_family(t::font_mono())
        .text_size(px(11.52))
        .child(shown.version.clone());
    let close = div()
        .id("update-dismiss")
        .flex()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded_full()
        .cursor_pointer()
        .child(icons::icon(icons::X_BOLD, 12.0, t::MUTED))
        .on_release(
            cx.listener(|this, _, _, cx| {
                if let Some(s) = this.shared.lock().expect("ui state").update_toast.as_mut() {
                    s.dismissed = true;
                }
                cx.notify();
            }),
        );
    let bar = (shown.phase == Phase::Downloading)
        .then_some(shown.percent)
        .flatten()
        .map(|p| {
            let (f, moving) = crate::display::follow("update-bar", 0, f64::from(bar_target(p.min(100))) / 100.0, gryt_core::spring::PANEL);
            div()
                .relative()
                .mt_2()
                .w_full()
                .h(px(6.0))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(t::SURFACE_RAISED))
                .child(div().h_full().rounded_full().bg(rgb(t::ACCENT)).w(gpui::relative(f as f32)))
                .child(crate::display::keep_drawing(moving).absolute())
        });
    let subtitle = div()
        .mt(px(4.8))
        .flex()
        .flex_wrap()
        .text_size(px(12.48))
        .text_color(rgb(t::MUTED))
        .child(plain)
        .children(action.map(|label| {
            div()
                .id("update-action")
                .cursor_pointer()
                .font_family(t::font_body_medium())
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(rgb(t::ACCENT_11))
                .underline()
                .child(label)
                .on_release(cx.listener(move |_this, _, _, cx| {
                    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
                    match phase {
                        Phase::Ready => crate::updater::restart_now(),
                        _ => crate::updater::download_now(),
                    }
                    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
                    let _ = phase;
                    cx.notify();
                }))
        }));
    div()
        .w(px(350.0))
        .px(px(10.0))
        .py_2()
        .rounded(px(8.0))
        .map(|d| crate::ui::glass_or(d, t::NEUTRAL_2, t::NEUTRAL_6))
        .shadow_lg()
        .text_size(px(t::TEXT_SM))
        .line_height(px(t::TEXT_SM * 1.4))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().min_w_0().font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(ut::TITLE)))
                .child(div().flex().flex_none().items_center().gap_2().child(pill).child(close)),
        )
        .children(bar)
        .child(subtitle)
        .into_any_element()
}

pub fn feed(st: &mut Shared, status: ut::Status, now: i64) {
    if status == ut::Status::UpToDate {
        crate::toasts::push(st, crate::toasts::line("update-none", tr(ut::UP_TO_DATE), crate::toasts::Tone::Plain, now));
        return;
    }
    if let Some(next) = ut::next_shown(st.update_toast.as_ref(), &status) {
        st.update_toast = Some(next);
    }
}

