//! `ServerDiscordTab.tsx`'s `Setup`, and `DiscordBridgeSections.tsx`: step 3's
//! pages (which way, channels, people, start), the channel matches, the
//! Discord people with who each is here, and which members go to Discord.
//! Live uses the last three as well.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use serde_json::{json, Value};

use gryt_core::discord_bridge::{self as db, Bridge, Channels, Person, Preview};

use crate::select::Pick;
use crate::theme::rgb;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

#[derive(Clone)]
pub struct Setup {
    pub page: &'static str,
    pub direction: &'static str,
    pub identity: Option<bool>,
    pub preview: Option<Preview>,
    pub channels: Option<Channels>,
    pub picks: BTreeMap<String, String>,
    pub people: Option<Vec<Person>>,
    /// The person whose switch was turned off, waiting for how.
    pub confirm_off: Option<String>,
    /// Live's Edit matches.
    pub editing: bool,
    pub loaded: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { page: "which", direction: "both", identity: None, preview: None, channels: None, picks: BTreeMap::new(), people: None, confirm_off: None, editing: false, loaded: false }
    }
}

fn muted(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text.into())
}

fn medium(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(text.into())
}

fn button(id: impl Into<gpui::SharedString>, tone: ui::Tone, label: impl Into<gpui::SharedString>, on: impl Fn(&mut Client, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    ui::button(gpui::ElementId::Name(id.into()), tone, ui::Size::Small)
        .child(label.into())
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            on(this, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn radio_row(id: String, on: bool, label: &str, hint: Option<&str>, pick: impl Fn(&mut Client, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .items_start()
        .gap_2()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(crate::appearance::radio(on))
        .child(div().flex().flex_col().child(if hint.is_some() { medium(label.to_string()) } else { div().child(label.to_string()) }).children(hint.map(|h| div().text_color(rgb(t::MUTED)).child(h.to_string()))))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            pick(this, cx);
            cx.notify();
        }))
        .into_any_element()
}

/// `select` keys its open state by a static id, so each row's is made once and kept.
fn key(id: String) -> &'static str {
    thread_local!(static KEYS: std::cell::RefCell<std::collections::HashMap<String, &'static str>> = Default::default());
    KEYS.with(|k| *k.borrow_mut().entry(id.clone()).or_insert_with(|| Box::leak(id.into_boxed_str())))
}

fn members(view: &Shared) -> Vec<(String, String)> {
    view.members.iter().filter(|m| !gryt_core::fake_participants::is_participant_id(&m.id)).map(|m| (m.id.clone(), m.name.clone())).collect()
}

/// `ChannelMatches`: every Discord channel and where it goes here, text then voice.
pub fn channel_matches(s: &Setup, cx: &mut Context<Client>) -> Option<AnyElement> {
    let c = s.channels.as_ref()?;
    let mut col = div().flex().flex_col().gap_2();
    for (kind, heading) in [("text", "TEXT"), ("voice", "VOICE")] {
        let list: Vec<_> = c.discord.iter().filter(|d| d.kind == kind).collect();
        if list.is_empty() {
            continue;
        }
        let rows = list.into_iter().map(|d| {
            let current = s.picks.get(&d.id).cloned().unwrap_or_else(|| "new".into());
            let options: Vec<(String, bool, Pick)> = db::match_options(d, c, &s.picks)
                .into_iter()
                .map(|(label, value)| {
                    let (id, v) = (d.id.clone(), value.clone());
                    (label, value == current, Rc::new(move |c: &mut Client| c.discord_pick_match(&id, &v)) as Pick)
                })
                .collect();
            let label = options.iter().find(|o| o.1).map(|o| o.0.clone()).unwrap_or_default();
            let key = key(format!("discord-match-{}", d.id));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x_3()
                .gap_y_1()
                .px_2()
                .py(px(6.0))
                .text_size(px(t::TEXT_SM))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(format!("{} {}", db::sign(&d.kind), d.name))
                        .children(d.category.as_ref().map(|c| div().text_color(rgb(t::MUTED)).child(format!("\u{a0}\u{b7} {c}")))),
                )
                .child(div().text_color(rgb(t::MUTED)).child("\u{2192}"))
                .child(div().w(px(240.0)).flex_none().child(crate::select::select_small(key, label, options, cx)))
        });
        col = col.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(t::MUTED)).child(heading))
                .child(ui::surface(false).p_1().flex().flex_col().children(rows)),
        );
    }
    Some(col.children(db::only_here(c, &s.picks).map(muted)).child(muted(db::VOICE_NOTE)).into_any_element())
}

/// `DiscordPeople`: each with a sync switch and the member they are here.
pub fn people(view: &Shared, s: &Setup, cx: &mut Context<Client>) -> Option<AnyElement> {
    let people = s.people.as_ref()?;
    if people.is_empty() {
        return Some(muted(db::NOBODY).into_any_element());
    }
    let all = members(view);
    let taken: Vec<&str> = people.iter().filter_map(|p| p.linked_to.as_deref()).collect();
    let rows = people.iter().map(|p| {
        let id = p.discord_user_id.clone();
        let name = p.name.clone().unwrap_or_else(|| "Discord user".into());
        let picture = p.avatar.as_deref().and_then(|u| crate::images::cache().get(u));
        let mut options: Vec<(String, bool, Pick)> = vec![{
            let id = id.clone();
            (db::NOT_LINKED.to_string(), p.linked_to.is_none(), Rc::new(move |c: &mut Client| c.discord_link_person(&id, None)) as Pick)
        }];
        for (mid, nick) in all.iter().filter(|(mid, _)| p.linked_to.as_deref() == Some(mid.as_str()) || !taken.contains(&mid.as_str())) {
            let (id, mid2) = (id.clone(), mid.clone());
            options.push((nick.clone(), p.linked_to.as_deref() == Some(mid.as_str()), Rc::new(move |c: &mut Client| c.discord_link_person(&id, Some(&mid2)))));
        }
        let current = options.iter().find(|o| o.1).map(|o| o.0.clone()).unwrap_or_default();
        let key = key(format!("discord-person-{id}"));
        let (sync, flip) = (p.sync, id.clone());
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_3()
            .gap_y_1()
            .px_2()
            .py(px(6.0))
            .text_size(px(t::TEXT_SM))
            .child(ui::switch(gpui::SharedString::from(format!("discord-sync-{id}")), sync).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                if sync {
                    this.shared.lock().expect("ui state").discord.setup.confirm_off = Some(flip.clone());
                } else {
                    this.discord_sync_person(&flip, true, false, cx);
                }
                cx.notify();
            })))
            .child(ui::avatar(&name, picture, 24.0).flex_none())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .when(!sync, |d| d.text_color(rgb(t::MUTED)).line_through())
                    .child(div().flex().items_center().gap(px(6.0)).child(name.clone()).child(icons::icon(icons::DISCORD_LOGO, 12.0, 0x5865f2)))
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(db::person_line(p))),
            )
            .child(div().w(px(224.0)).flex_none().child(match crate::discord_bridge::combo() {
                Some(q) => crate::select::combobox_small(key, current, &q, db::NO_MEMBER, options, cx),
                None => crate::select::select_small(key, current, options, cx),
            }));
        if s.confirm_off.as_deref() == Some(id.as_str()) {
            let (a, b) = (id.clone(), id.clone());
            row = row.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .pl(px(48.0))
                    .child(muted(db::stop_syncing(p.name.as_deref())))
                    .child(button(format!("discord-stop-keep-{id}"), ui::Tone::Ghost, "Stop, keep what\u{2019}s here", move |c, cx| c.discord_sync_person(&a, false, false, cx), cx))
                    .child(button(format!("discord-stop-remove-{id}"), ui::Tone::Danger, "Stop and remove their messages", move |c, cx| c.discord_sync_person(&b, false, true, cx), cx))
                    .child(button(format!("discord-stop-cancel-{id}"), ui::Tone::Ghost, "Cancel", |c, _| c.shared.lock().expect("ui state").discord.setup.confirm_off = None, cx)),
            );
        }
        row
    });
    Some(ui::surface(false).p_1().flex().flex_col().children(rows).into_any_element())
}

/// `MembersToDiscord`: everyone's on until the owner switches them off.
pub fn members_to_discord(view: &Shared, b: &Bridge, cx: &mut Context<Client>) -> Option<AnyElement> {
    let all = members(view);
    if all.is_empty() {
        return None;
    }
    let rows = all.into_iter().map(|(id, nick)| {
        let off = b.excluded_members.contains(&id);
        let flip = id.clone();
        div()
            .id(gpui::SharedString::from(format!("discord-member-{id}")))
            .flex()
            .items_center()
            .gap_3()
            .px_2()
            .py_1()
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .child(ui::switch(gpui::SharedString::from(format!("discord-member-switch-{id}")), !off))
            .child(div().when(off, |d| d.text_color(rgb(t::MUTED)).line_through()).child(nick))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.discord_sync_member(&flip, off, cx);
                cx.notify();
            }))
    });
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(medium(db::TO_DISCORD_TITLE))
            .child(muted(db::TO_DISCORD_BODY))
            .child(ui::surface(false).p_2().flex().flex_col().gap_1().children(rows))
            .into_any_element(),
    )
}

fn sync_new(b: &Bridge, cx: &mut Context<Client>) -> AnyElement {
    let on = b.sync_new_channels.unwrap_or(true);
    div()
        .id("discord-setup-sync-new")
        .flex()
        .items_center()
        .gap_3()
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .child(ui::switch("discord-setup-sync-new-switch", on))
        .child(div().flex().flex_col().child(medium(db::SYNC_NEW)).child(div().text_color(rgb(t::MUTED)).child(db::SYNC_NEW_HINT)))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.discord_settings(json!({ "syncNewChannels": !on }), cx);
            cx.notify();
        }))
        .into_any_element()
}

/// Step 3. An empty server just becomes a copy, so it skips matching channels and choosing a name.
pub fn setup(view: &Shared, b: &Bridge, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.discord.setup;
    let Some(preview) = s.preview.clone() else { return ui::spinner("discord-setup-loading", 18.0) };
    let empty = !preview.has_messages;
    let pages = db::setup_pages(empty);
    let index = pages.iter().position(|p| *p == s.page).unwrap_or(0);
    let back = (index > 0).then(|| {
        let to = pages[index - 1];
        button("discord-back", ui::Tone::Ghost, "Back", move |c, _| c.shared.lock().expect("ui state").discord.setup.page = to, cx)
    });
    let next = |label: &'static str, cx: &mut Context<Client>| {
        let to = pages.get(index + 1).copied().unwrap_or("start");
        button("discord-next", ui::Tone::Primary, label, move |c, _| c.shared.lock().expect("ui state").discord.setup.page = to, cx)
    };
    let guild = b.guild.as_ref().and_then(|g| g.name.clone());
    let mut col = div().flex().flex_col().gap_4().child(crate::discord_bridge::guild_card(b.guild.as_ref(), db::guild_line(b.guild.as_ref())));
    match pages[index] {
        "which" => {
            let radios = db::DIRECTIONS.iter().map(|&(value, label, hint)| {
                radio_row(format!("discord-setup-{value}"), s.direction == value, label, Some(hint), move |c, _| c.shared.lock().expect("ui state").discord.setup.direction = value, cx)
            });
            col = col
                .child(div().flex().flex_col().gap_2().child(medium(db::WHICH_WAY)).children(radios).child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(db::LATER)))
                .child(div().flex().gap_2().child(next(if empty { "Next: people" } else { "Next: channels" }, cx)));
        }
        "channels" => {
            col = col
                .child(div().flex().flex_col().gap_1().child(medium(db::MATCH_TITLE)).child(muted(db::MATCH_BODY)))
                .children(channel_matches(s, cx))
                .child(sync_new(b, cx))
                .child(div().flex().gap_2().children(back).child(next("Next: people", cx)));
        }
        "members" => {
            col = col
                .child(div().flex().flex_col().gap_1().child(medium(db::LINK_TITLE)).child(muted(db::LINK_BODY)))
                .children(people(view, s, cx))
                .children((s.direction != "to_gryt").then(|| members_to_discord(view, b, cx)).flatten())
                .child(div().flex().gap_2().children(back).child(next("Next", cx)));
        }
        _ => {
            let linked = s.channels.as_ref().map_or(0, |c| db::linked(&c.discord, &s.picks));
            let card = if empty {
                ui::surface(false)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(px(t::TEXT_SM))
                    .child(medium("What comes over"))
                    .child(muted(db::becomes_copy(guild.as_deref())))
                    .children(db::comes_over(&preview, guild.as_deref(), linked).into_iter().map(|l| div().child(l)))
            } else {
                let theirs = s.identity == Some(true);
                ui::surface(false)
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .text_size(px(t::TEXT_SM))
                    .child(medium("Before you start"))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(medium("Name and icon"))
                            .child(muted(db::keep_or_take(&preview, guild.as_deref())))
                            .child(radio_row("discord-keep-mine".into(), !theirs, "Keep mine", None, |c, _| c.shared.lock().expect("ui state").discord.setup.identity = Some(false), cx))
                            .child(radio_row("discord-use-theirs".into(), theirs, "Use Discord\u{2019}s", None, |c, _| c.shared.lock().expect("ui state").discord.setup.identity = Some(true), cx)),
                    )
                    .child(div().flex().flex_col().gap_1().child(medium("Copy the history")).child(muted(db::HISTORY_BODY)))
                    .child(div().flex().flex_col().gap_1().child(medium("Custom emoji")).child(muted(db::emoji_line(&preview))))
            };
            col = col.child(card).child(muted(db::WAIT_BIG)).child(
                div()
                    .flex()
                    .gap_2()
                    .children(back)
                    .child(button("discord-start", ui::Tone::Primary, if empty { "Start copying" } else { "Start linking" }, |c, cx| c.discord_start(cx), cx)),
            );
        }
    }
    col.into_any_element()
}

/// Live's channel and people sections.
pub fn live_sections(view: &Shared, b: &Bridge, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.discord.setup;
    let (linked, total) = s.channels.as_ref().map_or((0, 0), |c| (db::linked(&c.discord, &s.picks), c.discord.len()));
    let editing = s.editing;
    let channels = div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().flex().text_size(px(t::TEXT_SM)).child(medium("Channels")).child(div().text_color(rgb(t::MUTED)).child(db::channels_summary(linked, total - linked))))
                .child(button("discord-edit-matches", ui::Tone::Ghost, if editing { "Close" } else { "Edit matches" }, move |c, _| c.shared.lock().expect("ui state").discord.setup.editing = !editing, cx)),
        )
        .child(muted(db::CHANNELS_BODY))
        .when(editing, |d| {
            d.children(channel_matches(s, cx)).child(div().flex().child(button("discord-save-matches", ui::Tone::Primary, "Save matches", |c, cx| c.discord_save_matches(false, cx), cx)))
        })
        .child(sync_new(b, cx));
    div()
        .flex()
        .flex_col()
        .gap_5()
        .child(channels)
        .child(div().flex().flex_col().gap_2().child(medium("People")).child(muted(db::PEOPLE_BODY)).children(people(view, s, cx)))
        .children((b.direction() != "to_gryt").then(|| members_to_discord(view, b, cx)).flatten())
        .into_any_element()
}

fn failed(c: &Client, status: u16, body: &[u8], fallback: Option<&str>) -> bool {
    if (200..300).contains(&status) {
        return false;
    }
    let why = fallback.map_or_else(|| db::refusal(body), str::to_string);
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("discord-bridge", why, toasts::Tone::Bad, crate::now_ms()));
    true
}

impl Client {
    /// Step 3 and Live read the channel matches and the people; step 3 also the preview.
    pub fn discord_load(&mut self, preview: bool, cx: &mut Context<Client>) {
        self.shared.lock().expect("ui state").discord.setup.loaded = true;
        if preview {
            crate::discord_bridge::fetch(self, "GET", "/bridge/preview".into(), None, cx, |c, status, body, _| {
                let p = if (200..300).contains(&status) { serde_json::from_slice(&body).unwrap_or_else(|_| Preview::fallback()) } else { Preview::fallback() };
                c.shared.lock().expect("ui state").discord.setup.preview = Some(p);
            });
        }
        crate::discord_bridge::fetch(self, "GET", "/bridge/channels".into(), None, cx, |c, status, body, _| {
            let Some(ch) = (200..300).contains(&status).then(|| serde_json::from_slice::<Channels>(&body).ok()).flatten() else { return };
            let mut st = c.shared.lock().expect("ui state");
            st.discord.setup.picks = ch.picks();
            st.discord.setup.channels = Some(ch);
        });
        self.discord_load_people(cx);
    }

    fn discord_load_people(&mut self, cx: &mut Context<Client>) {
        crate::discord_bridge::fetch(self, "GET", "/bridge/people".into(), None, cx, |c, status, body, _| {
            if !(200..300).contains(&status) {
                return;
            }
            let v: Value = serde_json::from_slice(&body).unwrap_or_default();
            let people = serde_json::from_value(v["people"].clone()).unwrap_or_default();
            c.shared.lock().expect("ui state").discord.setup.people = Some(people);
        });
    }

    pub fn discord_pick_match(&mut self, discord_id: &str, target: &str) {
        self.shared.lock().expect("ui state").discord.setup.picks.insert(discord_id.into(), target.into());
    }

    /// `save`. Then either the copy starts, or Live says it's saved.
    fn discord_save_matches(&mut self, then_start: bool, cx: &mut Context<Client>) {
        let body = {
            let st = self.shared.lock().expect("ui state");
            let s = &st.discord.setup;
            s.channels.as_ref().map(|c| db::matches_body(&c.discord, &s.picks))
        };
        let Some(body) = body else {
            if then_start {
                self.discord_copy(cx);
            }
            return;
        };
        crate::discord_bridge::fetch(self, "PUT", "/bridge/channels".into(), Some(body), cx, move |c, status, body, cx| {
            if failed(c, status, &body, Some(db::MATCHES_REFUSED)) {
                return;
            }
            if then_start {
                c.discord_copy(cx);
            } else {
                let mut st = c.shared.lock().expect("ui state");
                st.discord.setup.editing = false;
                toasts::push(&mut st, toasts::line("discord-matches", db::MATCHES_SAVED, toasts::Tone::Good, crate::now_ms()));
            }
        });
    }

    fn discord_start(&mut self, cx: &mut Context<Client>) {
        self.discord_save_matches(true, cx);
    }

    fn discord_copy(&mut self, cx: &mut Context<Client>) {
        let (direction, identity) = {
            let st = self.shared.lock().expect("ui state");
            let s = &st.discord.setup;
            let empty = s.preview.as_ref().is_some_and(|p| !p.has_messages);
            (s.direction, empty || s.identity == Some(true))
        };
        self.discord_call("POST", "/copy", Some(json!({ "direction": direction, "identity": identity })), cx);
    }

    pub fn discord_link_person(&mut self, discord_id: &str, member: Option<&str>) {
        let pending = (discord_id.to_string(), member.map(str::to_string));
        self.shared.lock().expect("ui state").discord.pending_link = Some(pending);
        crate::wake();
    }

    /// `link`, run from the next frame since a select's pick has no `cx`.
    pub fn discord_take_link(&mut self, cx: &mut Context<Client>) {
        let Some((id, member)) = self.shared.lock().expect("ui state").discord.pending_link.take() else { return };
        let (method, body) = match &member {
            Some(m) => ("PUT", Some(json!({ "serverUserId": m }))),
            None => ("DELETE", None),
        };
        crate::discord_bridge::fetch(self, method, format!("/bridge/people/{id}"), body, cx, |c, status, body, cx| {
            failed(c, status, &body, None);
            c.discord_load_people(cx);
        });
    }

    pub fn discord_sync_person(&mut self, discord_id: &str, sync: bool, remove: bool, cx: &mut Context<Client>) {
        self.shared.lock().expect("ui state").discord.setup.confirm_off = None;
        let body = json!({ "kind": "discord", "id": discord_id, "sync": sync, "removeCopied": remove });
        crate::discord_bridge::fetch(self, "PUT", "/bridge/sync".into(), Some(body), cx, |c, status, body, cx| {
            failed(c, status, &body, Some(db::FAILED));
            c.discord_load_people(cx);
        });
    }

    fn discord_sync_member(&mut self, member: &str, sync: bool, cx: &mut Context<Client>) {
        let body = json!({ "kind": "gryt", "id": member, "sync": sync });
        crate::discord_bridge::fetch(self, "PUT", "/bridge/sync".into(), Some(body), cx, |c, status, body, cx| {
            failed(c, status, &body, Some(db::FAILED));
            c.discord_call("GET", "", None, cx);
        });
    }

    /// `settings discord page <p>|way <d>|identity mine|theirs|match <discord id> <target>|link <discord id> <member|none>|sync <discord id> on|off|keep|remove|member <id> on|off|start|save|edit`.
    pub fn discord_setup_debug(&mut self, args: &[&str], cx: &mut Context<Client>) -> bool {
        let mut st = self.shared.lock().expect("ui state");
        let s = &mut st.discord.setup;
        match args {
            ["page", p] => s.page = db::setup_pages(false).iter().find(|x| *x == p).copied().unwrap_or("which"),
            ["way", d] => s.direction = db::DIRECTIONS.iter().find(|x| x.0 == *d).map_or("both", |x| x.0),
            ["identity", w] => s.identity = Some(*w == "theirs"),
            ["edit"] => s.editing = !s.editing,
            ["pick", ix, query @ ..] => {
                if let Some(p) = ix.parse::<usize>().ok().and_then(|i| s.people.as_ref()?.get(i)) {
                    crate::select::open(key(format!("discord-person-{}", p.discord_user_id)));
                    if let Some(q) = crate::discord_bridge::combo() {
                        let text = query.join(" ");
                        q.update(cx, |q, cx| q.set_text_quietly(text, cx));
                    }
                }
            }
            ["match", d, target] => {
                s.picks.insert(d.to_string(), target.to_string());
            }
            _ => {
                drop(st);
                match args {
                    ["link", d, "none"] => self.discord_link_person(d, None),
                    ["link", d, m] => self.discord_link_person(d, Some(m)),
                    ["sync", d, "on"] => self.discord_sync_person(d, true, false, cx),
                    ["sync", d, "keep"] => self.discord_sync_person(d, false, false, cx),
                    ["sync", d, "remove"] => self.discord_sync_person(d, false, true, cx),
                    ["member", m, on] => self.discord_sync_member(m, *on == "on", cx),
                    ["start"] => self.discord_start(cx),
                    ["save"] => self.discord_save_matches(false, cx),
                    _ => return false,
                }
            }
        }
        true
    }
}
