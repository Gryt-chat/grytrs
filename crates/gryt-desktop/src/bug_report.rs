//! `ReportDialog`: the bug report and feedback form, and its "thanks"
//! screen. The report it posts goes to `packages/reports`, not to a server.

use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::bug_report as br;
use std::sync::OnceLock;
use std::time::Instant;

/// The form while it's open. Keyed on the kind, so switching starts clean.
#[derive(Debug, Clone)]
pub struct Form {
    pub kind: br::Kind,
    /// `logs !== null`: captured when the box is ticked, not at send.
    pub logs: Option<Vec<String>>,
    pub show_attached: bool,
    pub show_json: bool,
    pub sending: bool,
    /// What went wrong, and the text it went wrong on. Typing clears it.
    pub error: Option<(String, String)>,
    pub sent: bool,
    pub screen: Option<br::Screen>,
}

impl Form {
    pub fn new(kind: br::Kind, screen: Option<br::Screen>) -> Self {
        Self {
            kind,
            logs: None,
            show_attached: false,
            show_json: false,
            sending: false,
            error: None,
            sent: false,
            screen,
        }
    }
}

static STARTED: OnceLock<Instant> = OnceLock::new();

/// `sessionUptimeSec` counts from here. Called once at startup.
pub fn mark_started() {
    let _ = STARTED.set(Instant::now());
}

/// `installId()`: random per install, kept in a file. Unwritable storage
/// gives nothing rather than a fresh id every time.
pub fn install_id() -> Option<String> {
    let base = crate::local_store::config_base()?;
    let path = base.join("gryt-rs").join("report-install-id");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let existing = existing.trim().to_string();
        if !existing.is_empty() {
            return Some(existing);
        }
    }
    let fresh = br::random_uuid();
    std::fs::create_dir_all(path.parent()?).ok()?;
    std::fs::write(&path, &fresh).ok()?;
    Some(fresh)
}

/// `useDiagnostics()`, from what the port knows. What it can't know is left
/// out rather than guessed.
pub fn diagnostics(view: &Shared, form: &Form) -> br::Diagnostics {
    br::Diagnostics {
        version: Some(env!("CARGO_PKG_VERSION").to_string()),
        install_id: install_id(),
        platform: br::platform(std::env::consts::OS).map(str::to_string),
        screen: form.screen,
        engine: Some("gpui".into()),
        server_version: view.version.clone().filter(|v| !v.is_empty()),
        connected: (!view.host.is_empty()).then_some(!view.failed),
        voice_active: Some(view.in_voice.is_some()),
        session_uptime_sec: STARTED.get().map(|s| s.elapsed().as_secs()),
        logs: form.logs.clone().unwrap_or_default(),
        ..Default::default()
    }
}

pub fn dialog(
    view: &Shared,
    field: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> Option<AnyElement> {
    let form = view.bug_report.as_ref()?;
    let popup = div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(512.0))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT));
    let popup = if form.sent { sent(popup, form.kind, cx) } else { body(popup, view, form, field, cx) };
    Some(
        div()
            .id("bug-report")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .backdrop_blur(px(t::BACKDROP_BLUR))
            .child(popup)
            .into_any_element(),
    )
}

fn title() -> gpui::Div {
    div()
        .text_size(px(t::TEXT_BASE))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
}

fn description(text: &'static str) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text)
}

fn body(
    popup: gpui::Div,
    view: &Shared,
    form: &Form,
    field: &gpui::Entity<crate::composer::Composer>,
    cx: &mut Context<Client>,
) -> gpui::Div {
    let copy = br::copy(form.kind);
    let message = field.read(cx).text().to_string();
    let report = br::build(form.kind, &message, None, &diagnostics(view, form));
    let lines = br::describe(&report);
    let empty = message.trim().is_empty();
    let ready = !empty && !form.sending;
    let icon = match form.kind {
        br::Kind::Bug => icons::BUG_FILL,
        br::Kind::Feedback => icons::CHAT_TEARDROP_DOTS_FILL,
    };

    let attached = div()
        .flex()
        .flex_col()
        .gap_2()
        .when(!lines.is_empty(), |d| {
            d.child(details(
                "bug-report-attached",
                br::SUMMARY_ATTACHED,
                form.show_attached,
                |this| this.toggle_bug_details(false),
                list(&lines),
                cx,
            ))
        })
        .child(details(
            "bug-report-json",
            br::SUMMARY_JSON,
            form.show_json,
            |this| this.toggle_bug_details(true),
            json(&br::pretty(&report)),
            cx,
        ))
        .child(
            div()
                .id("bug-report-logs")
                .w_full()
                .flex()
                .items_start()
                .gap_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(checkbox(form.logs.is_some()))
                .child(div().flex_1().min_w_0().line_height(px(16.0)).child(br::LOGS_LABEL))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.toggle_bug_logs();
                        cx.notify();
                    }),
                ),
        )
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(br::privacy_line(form.logs.is_some())),
        )
        .child({
            // `.gryt-link`: accent-11, underlined at rest in 42% of it, 3px under.
            let url = br::issue_url(&report);
            let (before, link, after) = br::SCREENSHOT;
            div()
                .flex()
                .flex_wrap()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(before)
                .child(
                    div()
                        .id("bug-report-issue")
                        .cursor_pointer()
                        .text_color(rgb(t::ACCENT_11))
                        .underline()
                        .text_decoration_color(gpui::Hsla::from(rgb(t::ACCENT_11)).opacity(0.42))
                        .hover(|d| d.text_decoration_color(rgb(t::ACCENT_11)))
                        .child(link)
                        .on_mouse_down(MouseButton::Left, move |_, _, cx| cx.open_url(&url)),
                )
                .child(after)
        });

    popup
        .child(
            title().child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icons::icon(icon, 18.0, t::TEXT))
                    .child(copy.title),
            ),
        )
        .child(description(copy.description))
        .child(
            div()
                .mt_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(field.clone()),
                )
                .child(attached)
                .children(form.error.clone().filter(|(_, on)| *on == message).map(|(e, _)| {
                    div()
                        .px_4()
                        .py_3()
                        .rounded(px(t::radius_surface()))
                        .border_1()
                        .border_color(rgb(t::DANGER_6))
                        .bg(rgb(t::DANGER_3))
                        .text_color(rgb(t::DANGER_11))
                        .text_size(px(t::TEXT_SM))
                        .child(e)
                }))
                .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_3()
                        .child(
                            ui::button("bug-report-cancel", ui::Tone::Neutral, ui::Size::Small)
                                .child(crate::ui::lift("Cancel"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        this.close_bug_report(window, cx);
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            ui::button("bug-report-send", ui::Tone::Primary, ui::Size::Small)
                                .when(!ready, |d| d.opacity(0.4))
                                .gap(px(6.0))
                                .child(icons::icon(icons::ARROW_CIRCLE_UP_FILL, 14.0, t::ON_ACCENT))
                                .child(if form.sending { br::SENDING } else { copy.send })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        if ready {
                                            this.send_bug_report(cx);
                                        }
                                        cx.notify();
                                    }),
                                ),
                        ),
                ),
        )
}

/// `Sent`. It waits for Done rather than closing itself.
fn sent(popup: gpui::Div, kind: br::Kind, cx: &mut Context<Client>) -> gpui::Div {
    popup
        .child(title().child(br::sent_title(kind)))
        .child(description(br::sent_body(kind)))
        .child(
            div().mt_6().flex().justify_end().child(
                ui::button("bug-report-done", ui::Tone::Primary, ui::Size::Small)
                    .child(crate::ui::lift("Done"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| {
                            this.close_bug_report(window, cx);
                            cx.notify();
                        }),
                    ),
            ),
        )
}

/// A `<details>`: the summary line with its disclosure triangle, and what it
/// hides under it when open.
fn details(
    id: &'static str,
    summary: &'static str,
    open: bool,
    toggle: impl Fn(&Client) + 'static,
    inner: AnyElement,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .px_3()
        .py_2()
        .rounded(px(t::radius_lg()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(2.0))
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::MUTED))
                // `<summary>`'s own disclosure triangle, 12px with its space before the text.
                .child(icons::icon(
                    if open { icons::CARET_DOWN_FILL } else { icons::PLAY_FILL },
                    10.0,
                    t::MUTED,
                ))
                .child(summary)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        toggle(this);
                        cx.notify();
                    }),
                ),
        )
        .when(open, |d| d.child(div().mt_2().child(inner)))
        .into_any_element()
}

/// The `dl`: a muted label column and the values in the code font.
fn list(lines: &[(&'static str, String)]) -> AnyElement {
    let labels = div()
        .flex()
        .flex_col()
        .gap_1()
        .text_color(rgb(t::MUTED))
        .children(lines.iter().map(|(l, _)| div().child(*l)));
    let values = div()
        .flex()
        .flex_col()
        .gap_1()
        .flex_1()
        .min_w_0()
        .font_family(t::font_mono())
        .children(lines.iter().map(|(_, v)| div().child(v.clone())));
    div()
        .flex()
        .gap_3()
        .text_size(px(t::TEXT_XS))
        .child(labels)
        .child(values)
        .into_any_element()
}

/// The `pre`, 256px at most, scrolling past that.
fn json(text: &str) -> AnyElement {
    div()
        .id("bug-report-pre")
        .max_h(px(256.0))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.625))
        .font_family(t::font_mono())
        .children(text.lines().map(|l| {
            let indent = l.len() - l.trim_start().len();
            div().pl(px(indent as f32 * 3.6)).child(l.trim_start().to_string())
        }))
        .into_any_element()
}

/// `Checkbox`: a 20px box on surface-raised at radius-sm, filled with the accent when ticked.
// shortcut: no hover scale or border; give it an id and press_scale when that matters.
pub(crate) fn checkbox(checked: bool) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(20.0))
        .rounded(px(t::radius_sm()))
        .border_1()
        .border_color(if checked { gpui::transparent_black() } else { rgb(t::BORDER).into() })
        .bg(rgb(if checked { t::ACCENT } else { t::SURFACE_RAISED }))
        .children(checked.then(|| icons::icon(icons::CHECK_BOLD, 12.0, t::ON_ACCENT)))
        .into_any_element()
}
