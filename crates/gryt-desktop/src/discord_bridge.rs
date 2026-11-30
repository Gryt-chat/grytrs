//! `ServerDiscordTab.tsx`: the owner's Discord bridge under Integrations. A
//! column at `gap-5`: the logo and title, the step bar, then whatever the
//! bridge's status calls for, and Unlink at the end. It asks the server again
//! every 3 seconds while the bot isn't in yet or history is copying.

use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use serde_json::{json, Value};

use gryt_core::discord_bridge::{self as db, Bridge};

use crate::composer::Composer;
use crate::theme::rgb;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

const BLURPLE: u32 = 0x5865f2;

#[derive(Clone, Default)]
pub struct State {
    pub bridge: Option<Bridge>,
    pub busy: bool,
    pub confirm_unlink: bool,
    pub setup: crate::discord_setup::Setup,
    /// A member picked for a Discord person, sent on the next frame.
    pub pending_link: Option<(String, Option<String>)>,
}

thread_local!(static FIELDS: RefCell<Option<(Entity<Composer>, Entity<Composer>)>> = const { RefCell::new(None) });

thread_local!(static COMBO: RefCell<Option<Entity<Composer>>> = const { RefCell::new(None) });

/// The one field every member picker types into.
pub fn combo() -> Option<Entity<Composer>> {
    COMBO.with(|c| c.borrow().clone())
}

fn fields() -> Option<(Entity<Composer>, Entity<Composer>)> {
    FIELDS.with(|f| f.borrow().clone())
}

fn muted(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text.into())
}

fn medium(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(text.into())
}

fn surface() -> gpui::Div {
    ui::surface(false).flex().flex_col().gap_3()
}

fn step_bar(at: usize) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1()
        .text_size(px(t::TEXT_XS))
        .children(db::STEPS.iter().enumerate().map(|(i, label)| {
            let (bg, ink) = if i < at {
                (t::SUCCESS_3, t::SUCCESS)
            } else if i == at {
                (t::ACCENT, t::ON_ACCENT)
            } else {
                (t::NEUTRAL_5, t::MUTED)
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_color(rgb(if i == at { t::TEXT } else { t::MUTED }))
                .when(i == at, |d| d.font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.0))
                        .rounded_full()
                        .bg(rgb(bg))
                        .text_color(rgb(ink))
                        .child(if i < at { "\u{2713}".to_string() } else { (i + 1).to_string() }),
                )
                .child(*label)
        }))
        .into_any_element()
}

pub fn guild_card(guild: Option<&db::Guild>, line: String) -> AnyElement {
    let name = guild.and_then(|g| g.name.clone()).unwrap_or_else(|| "Discord server".into());
    let picture = guild.and_then(|g| g.icon.as_deref()).and_then(|u| crate::images::cache().get(u));
    ui::surface(false)
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .child(ui::avatar(&name, picture, 40.0).flex_none())
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(div().truncate().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(name))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(line)),
        )
        .into_any_element()
}

/// `<strong>` runs inside muted text.
fn with_bold(parts: &[&str]) -> AnyElement {
    let text: String = parts.concat();
    let mut at = 0;
    let mut bold = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if i % 2 == 1 {
            bold.push(at..at + p.len());
        }
        at += p.len();
    }
    let style = gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() };
    div()
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::MUTED))
        .child(gpui::StyledText::new(text).with_highlights(bold.into_iter().map(|r| (r, style))))
        .into_any_element()
}

fn token_form(b: &Bridge, label: &'static str, busy: bool, cx: &mut Context<Client>) -> AnyElement {
    let field = |name: &'static str, f: Option<Entity<Composer>>, help: Option<&'static str>| {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(medium(name))
            .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).children(f))
            .children(help.map(|h| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(h)))
    };
    let (app, token) = fields().unzip();
    div()
        .flex()
        .flex_col()
        .gap_3()
        .when(!b.configured, |d| d.child(field(db::APP_ID, app, None)))
        .child(field(label, token, Some(db::TOKEN_HELP)))
        .child(
            div().flex().child(
                ui::button("discord-connect", ui::Tone::Primary, ui::Size::Small)
                    .when(busy, |d| d.opacity(0.5))
                    .child(if b.configured { db::RECONNECT } else { db::CONNECT })
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.discord_connect(cx);
                        cx.notify();
                    })),
            ),
        )
        .into_any_element()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.discord;
    if s.pending_link.is_some() {
        let me = cx.entity();
        cx.defer(move |cx| me.update(cx, |c, cx| c.discord_take_link(cx)));
    }
    let Some(b) = s.bridge.clone() else {
        return div().flex().justify_center().p_8().child(ui::spinner("discord-loading", 20.0)).into_any_element();
    };
    let header = div()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(icons::icon(icons::DISCORD_LOGO, 20.0, BLURPLE))
                .child(div().text_size(px(16.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(db::TITLE)),
        )
        .child(muted(db::INTRO))
        .child(step_bar(b.step()));
    let mut col = div().flex().flex_col().gap_5().child(header);

    if !b.configured {
        let portal = db::STEP_PORTAL;
        let link = div()
            .id("discord-portal")
            .cursor_pointer()
            .text_color(rgb(t::ACCENT))
            .underline()
            .child(portal[1])
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.open_url(db::PORTAL_URL)));
        let steps = div()
            .flex()
            .flex_col()
            .gap_1()
            .pl_5()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(t::MUTED))
            .child(div().flex().flex_wrap().child("1. ").child(portal[0]).child(link).child(portal[2]))
            .child(div().flex().child("2. ").child(with_bold(&db::INTENTS)))
            .child(div().child(format!("3. {}", db::STEP_COPY)));
        return col
            .child(surface().gap_2().p_4().child(medium(db::MAKE_APP)).child(steps))
            .child(token_form(&b, db::BOT_TOKEN, s.busy, cx))
            .into_any_element();
    }

    let guild = b.guild_name();
    match b.status.as_str() {
        "connecting" => {
            col = col.child(div().flex().items_center().gap_2().child(ui::spinner("discord-connecting", 14.0)).child(muted(db::CONNECTING)));
        }
        "token_invalid" => {
            col = col.child(surface().p_4().child(medium(db::TOKEN_INVALID)).child(muted(db::TOKEN_INVALID_BODY)).child(token_form(&b, db::NEW_BOT_TOKEN, s.busy, cx)));
        }
        "intents_missing" => {
            let mut parts = db::INTENTS.to_vec();
            parts.push(db::THEN_RECONNECT);
            col = col.child(surface().p_4().child(medium(db::INTENTS_OFF)).child(with_bold(&parts)).child(token_form(&b, db::BOT_TOKEN, s.busy, cx)));
        }
        "waiting_for_invite" | "removed" => {
            let title = if b.status == "removed" { db::removed(&guild) } else { db::ADD_BOT.into() };
            let (open, copy) = (b.invite_url.clone(), b.invite_url.clone());
            col = col.child(
                surface()
                    .p_4()
                    .child(medium(title))
                    .child(muted(db::INVITE_BODY))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                ui::button("discord-open-invite", ui::Tone::Primary, ui::Size::Small)
                                    .child(icons::icon(icons::DISCORD_LOGO, 16.0, t::ON_ACCENT))
                                    .child(db::OPEN_INVITE)
                                    .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(&open))),
                            )
                            .child(ui::button("discord-copy-invite", ui::Tone::Ghost, ui::Size::Small).child(db::COPY_LINK).on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                                    let mut st = this.shared.lock().expect("ui state");
                                    toasts::push(&mut st, toasts::line("discord-invite", db::INVITE_COPIED, toasts::Tone::Good, crate::now_ms()));
                                }),
                            )),
                    )
                    .child(div().flex().items_center().gap_2().child(ui::spinner("discord-waiting", 14.0)).child(muted(db::WAITING_FOR_BOT))),
            );
        }
        _ => {}
    }

    if b.status == "linked" {
        match b.copy.status.as_str() {
            "running" | "paused" | "failed" => col = col.child(copying(&b, &guild, s.busy, cx)),
            "done" => col = col.child(live(view, &b, cx)).child(crate::discord_setup::live_sections(view, &b, cx)),
            _ => col = col.child(crate::discord_setup::setup(view, &b, cx)),
        }
    }

    col.child(unlink(s, cx)).into_any_element()
}

fn copying(b: &Bridge, guild: &str, busy: bool, cx: &mut Context<Client>) -> AnyElement {
    let status = b.copy.status.as_str();
    let progress = b.copy.progress.clone();
    let mut card = surface().p_4().child(
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(medium(db::copying_title(guild, status == "paused")).flex_1())
            .when(status != "failed", |d| {
                let pause = status == "running";
                d.child(
                    ui::button("discord-pause", ui::Tone::Ghost, ui::Size::Small)
                        .when(busy, |d| d.opacity(0.5))
                        .child(if pause { "Pause" } else { "Resume" })
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                            this.discord_call("POST", "/copy/pause", Some(json!({ "paused": pause })), cx);
                            cx.notify();
                        })),
                )
            }),
    );
    card = card.child(muted(db::COPY_BODY));
    if let Some(p) = &progress {
        if status == "running" && p.channels_total > 0 {
            card = card.child(crate::server_home::bar(p.channels_done as f32 / p.channels_total as f32 * 100.0, t::ACCENT));
        }
        if !p.channels.is_empty() {
            card = card.child(div().flex().flex_col().gap_1().text_size(px(t::TEXT_SM)).children(p.channels.iter().map(|c| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(0.0)).truncate().child(format!("#{}", c.name)))
                    .child(div().text_color(rgb(t::MUTED)).child(db::channel_state(c, p.current_channel.as_deref())))
            })));
        }
        card = card.child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(db::copy_totals(p)));
    }
    if status == "failed" {
        let direction = b.direction().to_string();
        card = card.child(
            div().flex().flex_wrap().items_center().gap_2().child(muted(db::COPY_FAILED)).child(
                ui::button("discord-retry", ui::Tone::Primary, ui::Size::Small).child(db::TRY_AGAIN).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.discord_call("POST", "/copy", Some(json!({ "direction": direction })), cx);
                        cx.notify();
                    }),
                ),
            ),
        );
    }
    card.into_any_element()
}

fn switch_row(id: String, on: bool, label: &'static str, hint: Option<&'static str>, flip: impl Fn(&mut Client, bool, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(ui::switch(gpui::SharedString::from(format!("{label}-switch")), on))
        .child(
            div()
                .flex()
                .flex_col()
                .child(if hint.is_some() { medium(label) } else { div().child(label) })
                .children(hint.map(|h| div().text_color(rgb(t::MUTED)).child(h))),
        )
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            flip(this, !on, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn live(view: &Shared, b: &Bridge, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.discord.setup;
    let linked = s.channels.as_ref().map_or(0, |c| db::linked(&c.discord, &s.picks));
    let direction = b.direction().to_string();
    let radios = div().flex().flex_col().gap_2().children(db::DIRECTIONS.iter().map(|&(value, label, _)| {
        div()
            .id(gpui::SharedString::from(format!("discord-direction-{value}")))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .child(crate::appearance::radio(direction == value))
            .child(label)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.discord_settings(json!({ "direction": value }), cx);
                cx.notify();
            }))
    }));
    let off = b.sync_off.clone();
    let kinds = div().flex().flex_wrap().gap_2().children(db::SYNC_KINDS.iter().map(|&(kind, label)| {
        let off = off.clone();
        div()
            .w(px(180.0))
            .child(switch_row(format!("discord-kind-{kind}"), !off.iter().any(|k| k == kind), label, None, move |this, on, cx| {
                this.discord_settings(json!({ "syncOff": db::toggle_off(&off, kind, on) }), cx);
            }, cx))
    }));
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(guild_card(b.guild.as_ref(), db::live_line(b, linked, crate::now_ms())))
        .child(div().flex().flex_col().gap_2().child(medium(db::WHICH_WAY)).child(radios))
        .child(div().flex().flex_col().gap_2().child(medium(db::WHAT_CROSSES)).child(kinds))
        .into_any_element()
}

fn unlink(s: &State, cx: &mut Context<Client>) -> AnyElement {
    let buttons = if s.confirm_unlink {
        div()
            .flex()
            .gap_2()
            .child(ui::button("discord-unlink-yes", ui::Tone::Danger, ui::Size::Small).child("Unlink").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").discord.confirm_unlink = false;
                    this.discord_call("DELETE", "", None, cx);
                    cx.notify();
                }),
            ))
            .child(ui::button("discord-unlink-no", ui::Tone::Ghost, ui::Size::Small).child("Cancel").on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").discord.confirm_unlink = false;
                    cx.notify();
                }),
            ))
    } else {
        div().flex().child(ui::button("discord-unlink", ui::Tone::Ghost, ui::Size::Small).child("Unlink\u{2026}").on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").discord.confirm_unlink = true;
                cx.notify();
            }),
        ))
    };
    div()
        .flex()
        .flex_col()
        .gap_2()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .pt_4()
        .child(medium(db::UNLINK))
        .child(muted(db::UNLINK_BODY))
        .child(buttons)
        .into_any_element()
}

/// One call to `/api/discord{path}` off the UI thread: the status and the body.
pub fn fetch(c: &Client, method: &'static str, path: String, body: Option<Value>, cx: &mut Context<Client>, then: impl FnOnce(&mut Client, u16, Vec<u8>, &mut Context<Client>) + 'static) {
    let (base, token) = {
        let st = c.shared.lock().expect("ui state");
        (st.http_base(), st.token.clone())
    };
    if base.is_empty() {
        return;
    }
    let (done, wait) = tokio::sync::oneshot::channel::<(u16, Vec<u8>)>();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let bytes = body.map(|b| b.to_string());
        let sent = bytes.as_deref().map(|b| gryt_core::http::Body::json(b.as_bytes()));
        let url = format!("{base}/api/discord{path}");
        let got = rt.block_on(gryt_core::http::send(method, &url, 1 << 20, (!token.is_empty()).then_some(token.as_str()), sent.as_ref()));
        let _ = done.send(got.map(|r| (r.status, r.body)).unwrap_or((0, Vec::new())));
        crate::wake();
    });
    cx.spawn(async move |this, cx| {
        if let Ok((status, body)) = wait.await {
            let _ = this.update(cx, |c, cx| {
                then(c, status, body, cx);
                cx.notify();
            });
        }
    })
    .detach();
}

impl Client {
    /// The page on mount: the bridge, and the fields its forms use.
    pub fn open_discord(&mut self, cx: &mut Context<Client>) {
        if fields().is_none() {
            let (a, b) = (self.target.clone(), self.target.clone());
            let pair = (cx.new(move |cx| Composer::field(cx, a, db::APP_ID_PLACEHOLDER)), cx.new(move |cx| Composer::masked(cx, b, "")));
            FIELDS.with(|f| *f.borrow_mut() = Some(pair));
            let c = self.target.clone();
            COMBO.with(|f| *f.borrow_mut() = Some(cx.new(move |cx| Composer::bare(cx, c, db::NOT_LINKED))));
        }
        self.discord_call("GET", "", None, cx);
    }

    /// `call`: a bridge route that answers with the bridge. A refusal toasts the server's words.
    pub fn discord_call(&mut self, method: &'static str, path: &str, body: Option<Value>, cx: &mut Context<Client>) {
        self.shared.lock().expect("ui state").discord.busy = method != "GET";
        fetch(self, method, format!("/bridge{path}"), body, cx, |c, status, body, cx| {
            let mut st = c.shared.lock().expect("ui state");
            st.discord.busy = false;
            if !(200..300).contains(&status) {
                toasts::push(&mut st, toasts::line("discord-bridge", db::refusal(&body), toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            let Ok(b) = serde_json::from_slice::<Bridge>(&body) else { return };
            let waiting = b.waiting();
            let setup = b.status == "linked" && b.copy.status == "idle";
            let load = (setup || (b.status == "linked" && b.copy.status == "done")) && !st.discord.setup.loaded;
            if !b.configured {
                st.discord.setup = Default::default();
            }
            st.discord.bridge = Some(b);
            drop(st);
            if load {
                c.discord_load(setup, cx);
            }
            if waiting {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
                    let _ = this.update(cx, |c, cx| {
                        let shown = {
                            let st = c.shared.lock().expect("ui state");
                            st.server_settings_open && crate::server_settings::shown(&st) == Some("discord")
                        };
                        if shown {
                            c.discord_call("GET", "", None, cx);
                        }
                    });
                })
                .detach();
            }
        });
    }

    pub fn discord_settings(&mut self, body: Value, cx: &mut Context<Client>) {
        self.discord_call("PUT", "/settings", Some(body), cx);
    }

    fn discord_connect(&mut self, cx: &mut Context<Client>) {
        let Some((app, token)) = fields() else { return };
        let configured_id = self.shared.lock().expect("ui state").discord.bridge.as_ref().filter(|b| b.configured).map(|b| b.application_id.clone());
        let id = configured_id.unwrap_or_else(|| app.read(cx).text().trim().to_string());
        let secret = token.read(cx).text().trim().to_string();
        let body = json!({ "applicationId": id, "botToken": secret });
        self.shared.lock().expect("ui state").discord.busy = true;
        fetch(self, "PUT", "/bridge".into(), Some(body), cx, move |c, status, body, cx| {
            let mut st = c.shared.lock().expect("ui state");
            st.discord.busy = false;
            if !(200..300).contains(&status) {
                toasts::push(&mut st, toasts::line("discord-bridge", db::refusal(&body), toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            drop(st);
            token.update(cx, |f, cx| f.set_text_quietly("", cx));
            c.discord_call("GET", "", None, cx);
        });
    }

    /// `settings discord app <id>|token <t>|connect|unlink|yes|pause|resume|retry|direction <d>|kind <k> on|off|new on|off`.
    pub fn discord_debug(&mut self, args: &[&str], cx: &mut Context<Client>) {
        let set = |f: Option<Entity<Composer>>, text: String, cx: &mut Context<Client>| {
            if let Some(f) = f {
                f.update(cx, |f, cx| f.set_text_quietly(text, cx));
            }
        };
        let off = self.shared.lock().expect("ui state").discord.bridge.as_ref().map(|b| b.sync_off.clone()).unwrap_or_default();
        match args {
            ["app", id] => set(fields().map(|f| f.0), id.to_string(), cx),
            ["token", tk] => set(fields().map(|f| f.1), tk.to_string(), cx),
            ["connect"] => self.discord_connect(cx),
            ["unlink"] => self.shared.lock().expect("ui state").discord.confirm_unlink = true,
            ["yes"] => self.discord_call("DELETE", "", None, cx),
            ["pause"] => self.discord_call("POST", "/copy/pause", Some(json!({ "paused": true })), cx),
            ["resume"] => self.discord_call("POST", "/copy/pause", Some(json!({ "paused": false })), cx),
            ["retry"] => self.discord_call("POST", "/copy", Some(json!({ "direction": "both" })), cx),
            ["direction", d] => self.discord_settings(json!({ "direction": d }), cx),
            ["kind", k, on] => self.discord_settings(json!({ "syncOff": db::toggle_off(&off, k, *on == "on") }), cx),
            ["new", on] => self.discord_settings(json!({ "syncNewChannels": *on == "on" }), cx),
            _ if self.discord_setup_debug(args, cx) => {}
            _ => println!("discord  usage: app <id>|token <t>|connect|unlink|yes|pause|resume|retry|direction <d>|kind <k> on|off|new on|off"),
        }
    }
}
