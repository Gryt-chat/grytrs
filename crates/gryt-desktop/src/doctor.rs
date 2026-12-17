use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::doctor::{self, Check, CheckId, Status};

use crate::{icons, theme as t, ui, Client, Shared};

const PROBE_TIMEOUT_MS: u64 = 4000;

struct Probe {
    ok: bool,
    latency_ms: u64,
    error: Option<String>,
    service: Option<String>,
}

async fn probe(url: &str) -> Probe {
    let at = std::time::Instant::now();
    let wait = std::time::Duration::from_millis(PROBE_TIMEOUT_MS);
    let got = tokio::time::timeout(wait, gryt_core::http::get(url, 64 * 1024)).await;
    let latency_ms = at.elapsed().as_millis() as u64;
    match got {
        Err(_) => Probe {
            ok: false,
            latency_ms,
            error: Some("timed out".into()),
            service: None,
        },
        Ok(Err(e)) => Probe {
            ok: false,
            latency_ms,
            error: Some(e.0),
            service: None,
        },
        Ok(Ok(r)) => {
            let service = serde_json::from_slice::<serde_json::Value>(&r.body)
                .ok()
                .and_then(|v| v.get("service")?.as_str().map(str::to_string));
            Probe {
                ok: r.status == 200,
                latency_ms,
                error: (r.status != 200).then(|| format!("answered {}", r.status)),
                service,
            }
        }
    }
}

async fn upgrade(url: &str) -> Result<u64, String> {
    let at = std::time::Instant::now();
    let wait = std::time::Duration::from_millis(PROBE_TIMEOUT_MS);
    match tokio::time::timeout(wait, tokio_tungstenite::connect_async(url)).await {
        Err(_) => Err("timed out".into()),
        Ok(Err(e)) => Err(e.to_string()),
        Ok(Ok((stream, _))) => {
            drop(stream);
            Ok(at.elapsed().as_millis() as u64)
        }
    }
}

pub type Results = Arc<Mutex<Vec<Check>>>;

fn set(results: &Results, id: CheckId, patch: impl FnOnce(&mut Check)) {
    let mut held = results.lock().expect("doctor");
    if let Some(check) = held.iter_mut().find(|c| c.id == id) {
        patch(check);
    }
    crate::wake();
}

pub fn run(results: Results, host: String, connected: bool, sfu_hosts: Vec<String>, shared: Arc<Mutex<Shared>>, commands: tokio::sync::mpsc::UnboundedSender<gryt_core::session::Command>) {
    *results.lock().expect("doctor") = doctor::initial_checks();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            set(&results, CheckId::ServerHttp, |c| c.status = Status::Running);
            let health = probe(&format!("{}/health", doctor::http_base(&host))).await;
            set(&results, CheckId::ServerHttp, |c| {
                if health.ok {
                    c.status = Status::Pass;
                    c.detail = Some(format!("{host} answered in {} ms", health.latency_ms));
                } else {
                    c.status = Status::Fail;
                    c.detail = Some(format!(
                        "{host} {}. Chat and joining go over this address, so nothing \
                         will work until it does.",
                        health.error.clone().unwrap_or_else(|| "did not answer".into())
                    ));
                    c.help = Some(doctor::help_server());
                }
            });

            set(&results, CheckId::ServerSocket, |c| {
                c.status = if connected { Status::Pass } else { Status::Fail };
                c.detail = Some(
                    if connected {
                        "Chat and presence are connected."
                    } else {
                        "Not connected. Chat will not work either, so this is the thing \
                         to fix first."
                    }
                    .into(),
                );
                c.help = (!connected).then(doctor::help_server);
            });

            if !health.ok {
                for id in [CheckId::SfuHttp, CheckId::SfuWs, CheckId::Media] {
                    set(&results, id, |c| {
                        c.status = Status::Skipped;
                        c.detail =
                            Some("Not tested, because the server itself could not be reached."
                                .into());
                    });
                }
                skip_media(&results);
                return;
            }

            set(&results, CheckId::SfuHttp, |c| c.status = Status::Running);
            if sfu_hosts.is_empty() {
                set(&results, CheckId::SfuHttp, |c| {
                    c.status = Status::Fail;
                    c.detail = Some("This server advertises no address for voice at all.".into());
                    c.help = Some(doctor::help_sfu());
                });
                set(&results, CheckId::SfuWs, |c| {
                    c.status = Status::Skipped;
                    c.detail = Some("Not tested, because there is no address to try.".into());
                });
                skip_media(&results);
                return;
            }

            let mut addresses = Vec::new();
            for raw in &sfu_hosts {
                let ws = doctor::sfu_ws_url(raw);
                let got = probe(&doctor::health_url_for(&ws)).await;
                if doctor::is_gryt_server_address(raw, &host, got.service.as_deref()) {
                    addresses.push(doctor::Address {
                        address: raw.clone(),
                        ok: false,
                        latency_ms: Some(got.latency_ms),
                        error: Some("this is the Gryt server, not the SFU".into()),
                    });
                    continue;
                }
                addresses.push(doctor::Address {
                    address: raw.clone(),
                    ok: got.ok,
                    latency_ms: Some(got.latency_ms),
                    error: got.error,
                });
            }
            let reachable: Vec<&doctor::Address> =
                addresses.iter().filter(|a| a.ok).collect();
            let misconfigured = addresses
                .iter()
                .any(|a| a.error.as_deref().is_some_and(|e| e.contains("Gryt server")));
            let first_ok = reachable.first().map(|a| a.address.clone());
            let total = addresses.len();
            let ok_count = reachable.len();

            set(&results, CheckId::SfuHttp, |c| {
                c.addresses = addresses.clone();
                if ok_count == 0 && misconfigured {
                    c.status = Status::Fail;
                    c.detail = Some(
                        "SFU_PUBLIC_HOST points at this Gryt server. Voice needs the SFU's \
                         own address, usually its own hostname."
                            .into(),
                    );
                    c.help = Some(doctor::help_sfu());
                } else if ok_count == 0 {
                    c.status = Status::Fail;
                    c.detail = Some(
                        if total == 1 {
                            "The only address advertised for voice cannot be reached from here."
                                .to_string()
                        } else {
                            format!(
                                "None of the {total} addresses advertised for voice can be \
                                 reached from here."
                            )
                        },
                    );
                    c.help = Some(doctor::help_sfu());
                } else {
                    c.status = if ok_count == total { Status::Pass } else { Status::Warn };
                    c.detail = Some(doctor::signalling_detail(ok_count, total));
                }
            });

            match first_ok {
                None => set(&results, CheckId::SfuWs, |c| {
                    c.status = Status::Skipped;
                    c.detail =
                        Some("Not tested, because no address answered over http.".into());
                }),
                Some(raw) => {
                    set(&results, CheckId::SfuWs, |c| c.status = Status::Running);
                    let url = doctor::sfu_ws_url(&raw);
                    let got = upgrade(&url).await;
                    set(&results, CheckId::SfuWs, |c| match got {
                        Ok(ms) => {
                            c.status = Status::Pass;
                            c.detail = Some(format!("{url} accepted a connection in {ms} ms"));
                        }
                        Err(e) => {
                            c.status = Status::Fail;
                            c.detail = Some(format!(
                                "{url} answers over http but refused the upgrade: {e}"
                            ));
                            c.help = Some(doctor::help_sfu());
                        }
                    });
                }
            }

            if !connected || ok_count == 0 {
                skip_media(&results);
                return;
            }
            test_room(&results, &shared, &commands).await;
        });
    });
}

fn finish(results: &Results, id: CheckId, status: Status, detail: &str) {
    set(results, id, |check| {
        check.status = status;
        check.detail = Some(detail.into());
    });
}

fn skip_media(results: &Results) {
    for id in [CheckId::Media, CheckId::Call] {
        set(results, id, |c| {
            if c.status == Status::Pending {
                c.status = Status::Skipped;
                c.detail = Some("A server connection and a reachable voice service are required.".into());
            }
        });
    }
}

async fn test_room(results: &Results, shared: &Arc<Mutex<Shared>>, commands: &tokio::sync::mpsc::UnboundedSender<gryt_core::session::Command>) {
    use tokio::time::{timeout, Duration};
    let (reply, rx) = tokio::sync::oneshot::channel();
    let skip = {
        let st = shared.lock().expect("ui state");
        let mut waiting = st.doctor_reply.lock().expect("doctor reply");
        if !st.doctor_open || st.token.is_empty() || st.failed {
            Some("Open Doctor while connected to test voice.")
        } else if st.in_voice.is_some() {
            Some("Leave your current call before testing voice.")
        } else if waiting.as_ref().is_some_and(|tx| !tx.is_closed()) {
            Some("Another voice check is running.")
        } else {
            *waiting = Some(reply);
            None
        }
    };
    if let Some(why) = skip {
        for id in [CheckId::Media, CheckId::Call] {
            finish(results, id, Status::Skipped, why);
        }
        return;
    }
    set(results, CheckId::Call, |c| c.status = Status::Running);
    let fail = |reason: &str| {
        finish(results, CheckId::Call, Status::Fail, reason);
        finish(results, CheckId::Media, Status::Skipped, "The test room could not be joined.");
    };
    if commands.send(gryt_core::session::Command::DoctorRoom).is_err() {
        return fail("Disconnected before requesting a test room.");
    }
    let grant = match timeout(Duration::from_secs(7), rx).await {
        Ok(Ok(Ok(grant))) => grant,
        Ok(Ok(Err(why))) => return fail(&why),
        _ => return fail("The server did not return a test room in time."),
    };
    {
        let st = shared.lock().expect("ui state");
        if !st.doctor_open || st.in_voice.is_some() || st.failed {
            return fail("Test cancelled before joining.");
        }
    }
    let (offer, link) = match timeout(Duration::from_secs(10), gryt_core::sfu::join(&grant)).await {
        Ok(Ok(room)) => room,
        Ok(Err(_)) => return fail("The voice service could not join the temporary room."),
        Err(_) => return fail("The temporary room timed out."),
    };
    set(results, CheckId::Media, |c| c.status = Status::Running);
    let passed = gryt_core::sfu::probe_audio(&offer).await;
    drop(link);
    if passed {
        finish(results, CheckId::Media, Status::Pass, "Encrypted voice packets made a round trip over UDP.");
        finish(results, CheckId::Call, Status::Pass, "Joined a temporary room and verified media without opening the microphone.");
    } else {
        finish(results, CheckId::Media, Status::Fail, "No authenticated UDP response. Voice may need a fallback transport.");
        finish(results, CheckId::Call, Status::Warn, "The test room connected but the UDP media check failed.");
    }
}

fn mark(status: Status) -> AnyElement {
    let (glyph, colour) = match status {
        Status::Pass => (icons::CHECK_CIRCLE_FILL, t::SUCCESS_9),
        Status::Warn => (icons::WARNING_CIRCLE_FILL, t::WARNING_9),
        Status::Fail => (icons::XCIRCLE_FILL, t::DANGER_9),
        Status::Running => return crate::ui::spinner("doctor-running", 16.0),
        Status::Pending | Status::Skipped => (icons::MINUS_CIRCLE_FILL, t::MUTED),
    };
    icons::icon(glyph, 18.0, colour)
}

fn row(check: &Check, cx: &mut Context<Client>) -> AnyElement {
    let dimmed = matches!(check.status, Status::Pending | Status::Skipped);
    let help = check.help.clone();
    div()
        .flex()
        .items_start()
        .gap_2()
        .py_2()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().flex_none().mt(px(2.0)).child(mark(check.status)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap_1()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .when(dimmed, |d| d.text_color(rgb(t::MUTED)))
                        .child(check.label),
                )
                .children(check.detail.clone().map(|detail| {
                    div()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(detail)
                }))
                .children((!check.addresses.is_empty()).then(|| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .mt_1()
                        .font_family(t::font_mono())
                        .text_size(px(t::TEXT_XS))
                        .children(check.addresses.iter().map(|a| {
                            let tail = match (a.ok, a.latency_ms, &a.error) {
                                (true, Some(ms), _) => format!("{} \u{2014} {ms} ms", a.address),
                                (false, _, Some(e)) => format!("{} \u{2014} {e}", a.address),
                                _ => a.address.clone(),
                            };
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(rgb(if a.ok {
                                            t::SUCCESS_9
                                        } else {
                                            t::DANGER_9
                                        }))
                                        .child(if a.ok { "reachable" } else { "unreachable" }),
                                )
                                .child(
                                    div()
                                        .min_w(px(0.0))
                                        .text_color(rgb(t::MUTED))
                                        .child(tail),
                                )
                        }))
                }))
                .children(help.map(|(label, href)| {
                    div()
                        .id(gpui::SharedString::from(format!("doctor-help-{label}")))
                        .flex()
                        .items_center()
                        .gap_1()
                        .mt_1()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::ACCENT_11))
                        .underline()
                        .cursor_pointer()
                        .child(label)
                        .child(icons::icon(icons::ARROW_SQUARE_OUT_FILL, 11.0, t::ACCENT_11))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, _, cx| cx.open_url(&href)),
                        )
                }))
        )
        .into_any_element()
}

pub fn dialog(view: &Shared, results: &Results, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.doctor_open {
        return None;
    }
    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.shared.lock().expect("ui state").doctor_open = false);
    let checks = results.lock().expect("doctor").clone();
    let worst = doctor::summarise(&checks).cloned();

    Some(
        crate::ui::backdrop("doctor-backdrop")
            .flex()
            .items_center()
            .justify_center()
            .child(crate::ui::backdrop_fill(0x06070ab8))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(520.0))
                    .max_w_full()
                    .gap_3()
                    .p(px(20.0))
                    .rounded(px(t::radius_popup()))
                    .map(|d| t::glass_bg(d, "menu", t::SURFACE))
                    .border_1()
                    .border_color(rgb(t::BORDER))
                    .text_color(rgb(t::TEXT))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(18.0))
                                    .font_family(t::font_body_bold())
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .child("Check the connection"),
                            )
                            .child(
                                div()
                                    .id("doctor-close")
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(28.0))
                                    .rounded(px(t::radius_control()))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                                    .child(icons::icon(icons::X_BOLD, 16.0, t::MUTED))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.shared.lock().expect("ui state").doctor_open =
                                                false;
                                            cx.notify();
                                        }),
                                    ),
                            ),
                    )
                    .children(worst.and_then(|c| c.detail).map(|detail| {
                        div()
                            .px_3()
                            .py_2()
                            .rounded(px(t::radius_md()))
                            .bg(rgba((t::WARNING_9 << 8) | 0x12))
                            .border_1()
                            .border_color(rgba((t::WARNING_9 << 8) | 0x21))
                            .text_size(px(t::TEXT_SM))
                            .child(detail)
                    }))
                    .child(div().flex().flex_col().children(
                        checks.iter().map(|check| row(check, cx)),
                    ))
                    .child(
                        div().flex().justify_end().child(
                            ui::button("doctor-again", ui::Tone::Neutral, ui::Size::Small)
                                .child(crate::ui::lift("Run again"))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| {
                                        this.run_doctor();
                                        cx.notify();
                                    }),
                                ),
                        ),
                    ),
            )
            .into_any_element(),
    )
}
