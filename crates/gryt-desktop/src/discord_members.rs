//! `DiscordMemberSection` and `DiscordOnlyBadge`: people still on Discord, under the members, with
//! the status Discord gives them, a Discord badge on each face and a plain card instead of a profile.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use crate::theme::{self as t, rgb};
use crate::{icons, images, probe, Client, Shared};

const DISCORD_BLUE: u32 = 0x5865f2;
/// What `view.card` holds for one of these, so the card and the rows share Gryt's popover.
const CARD_PREFIX: &str = "discord:";

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub status: String,
}

/// Each server's list, by host, as `/api/discord/people` last answered.
static PEOPLE: Mutex<Option<HashMap<String, Vec<Person>>>> = Mutex::new(None);

/// `STATUS`: the line under the name, its colour, and where it sorts.
fn status(s: &str) -> (Option<&'static str>, u32, u8) {
    match s {
        "online" => (None, t::SUCCESS_9, 0),
        "idle" => (Some("Idle"), t::WARNING_9, 1),
        "dnd" => (Some("Do not disturb"), t::DANGER_9, 2),
        _ => (None, t::NEUTRAL_9, 3),
    }
}

pub fn parse(body: &serde_json::Value) -> Vec<Person> {
    let s = |p: &serde_json::Value, k: &str| p.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    body.get("people").and_then(|p| p.as_array()).into_iter().flatten().map(|p| Person { id: s(p, "discordUserId"), name: s(p, "name"), avatar: s(p, "avatar"), status: s(p, "status") }).collect()
}

pub fn set(host: &str, people: Vec<Person>) {
    PEOPLE.lock().unwrap().get_or_insert_with(HashMap::new).insert(host.to_string(), people);
    crate::wake();
}

fn of(host: &str) -> Vec<Person> {
    let mut people = PEOPLE.lock().unwrap().as_ref().and_then(|m| m.get(host).cloned()).unwrap_or_default();
    people.sort_by(|a, b| status(&a.status).2.cmp(&status(&b.status).2).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    people
}

/// The fetch the section's effect makes, on join and on each `discord:people`.
pub fn load(st: &Shared) {
    if !st.discord_bridge || st.token.is_empty() {
        return;
    }
    let (host, url, token) = (st.host.clone(), format!("{}/api/discord/people", st.http_base()), st.token.clone());
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        let Ok(r) = rt.block_on(gryt_core::http::send("GET", &url, 1024 * 1024, Some(&token), None)) else { return };
        if r.status != 200 {
            return;
        }
        if let Ok(body) = serde_json::from_slice(&r.body) {
            set(&host, parse(&body));
        }
    });
}

fn face(p: &Person, side: f32) -> gpui::Div {
    let frame = crate::ui::avatar_frame(side);
    match images::cache().get(&p.avatar) {
        Some(image) => frame.child(gpui::img(image).size(px(side)).rounded(px(t::radius_full()))),
        None => frame.child(p.name.chars().next().map(String::from).unwrap_or_default()),
    }
}

/// The 14px (11 compact) Discord circle where a status dot would sit, ringed in the rail's colour.
fn badge(size: f32) -> AnyElement {
    div()
        .absolute()
        .right(px(-2.0))
        .bottom(px(-2.0))
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(t::radius_full()))
        .bg(rgb(DISCORD_BLUE))
        .shadow(vec![gpui::BoxShadow { color: rgb(t::NEUTRAL_3).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }])
        .child(icons::icon(icons::DISCORD_LOGO, (size * 0.62).round(), 0xffffff))
        .into_any_element()
}

fn row(p: &Person, view: &Shared, compact: bool, cx: &mut Context<Client>) -> AnyElement {
    let key = format!("{CARD_PREFIX}{}", p.id);
    let open = view.card.as_deref() == Some(key.as_str());
    let (label, colour, _) = status(&p.status);
    let offline = p.status == "offline";
    let side = if compact { 24.0 } else { 32.0 };
    let avatar = div()
        .relative()
        .flex_none()
        .child(face(p, side).text_size(px(if compact { 10.0 } else { t::TEXT_XS })).when(offline, |d| d.opacity(0.4)))
        .child(badge(if compact { 11.0 } else { 14.0 }));
    let base = div()
        .id(gpui::SharedString::from(key.clone()))
        .role(gpui::Role::Button)
        .aria_label(format!("{}, only on Discord", p.name))
        .aria_expanded(open)
        .relative()
        .child(probe::probe(format!("member-row:{key}")))
        .cursor_pointer()
        .when(open, |d| d.bg(rgb(t::NEUTRAL_4)))
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.toggle_card(&key);
            cx.notify();
        }));
    if compact {
        return base.flex().justify_center().rounded_full().child(avatar).into_any_element();
    }
    base.flex()
        .items_center()
        .gap_2()
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(12.0))
        .child(avatar)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(1.0))
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::TEXT)).when(offline, |d| d.opacity(0.7)).child(crate::ui::lift(p.name.clone())))
                .children(label.map(|l| div().text_size(px(t::TEXT_XS)).line_height(px(t::TEXT_XS * 1.2)).text_color(rgb(colour)).child(l))),
        )
        .into_any_element()
}

/// The section, after the role groups. `compact` is `avatarsOnly`, where the heading is for screen readers.
pub fn section(view: &Shared, compact: bool, after_groups: bool, cx: &mut Context<Client>) -> Option<AnyElement> {
    let people = of(&view.host);
    if !view.discord_bridge {
        return None;
    }
    if people.is_empty() {
        return None;
    }
    let heading = format!("On Discord \u{2014} {}", people.len());
    Some(
        div()
            .flex()
            .flex_col()
            .when(after_groups, |d| if compact { d.mt_2() } else { d.mt_4() })
            .child(
                div()
                    .id("members-discord")
                    .role(gpui::Role::Heading)
                    .aria_level(3)
                    .aria_label(heading.clone())
                    .when(compact, |d| d.h(px(0.0)).overflow_hidden())
                    .when(!compact, |d| {
                        d.flex()
                            .items_center()
                            .gap(px(6.0))
                            .px_1()
                            .pt(px(2.0))
                            .pb(px(6.0))
                            .bg(rgb(t::NEUTRAL_3))
                            .text_size(px(t::TEXT_XS))
                            .line_height(px(16.0))
                            .font_family(t::font_body_bold())
                            .font_weight(gpui::FontWeight::BOLD)
                            .letter_spacing(px(t::TEXT_XS * 0.025))
                            .text_color(rgb(t::MUTED))
                            .child(icons::icon(icons::DISCORD_LOGO, 12.0, t::MUTED))
                            .child(crate::ui::lift(heading.to_uppercase()))
                    }),
            )
            .child(div().flex().flex_col().gap_1().children(people.iter().map(|p| row(p, view, compact, cx))))
            .into_any_element(),
    )
}

/// `DiscordOnlyBadge`'s card: Discord's blue band, the face, and what writing to them does.
pub fn card(view: &Shared) -> Option<AnyElement> {
    let id = view.card.as_deref()?.strip_prefix(CARD_PREFIX)?;
    let p = of(&view.host).into_iter().find(|p| p.id == id)?;
    let shown = status(&p.status).0.unwrap_or(if p.status == "online" { "Online" } else { "Offline" });
    Some(
        div()
            .id("discord-card")
            .flex()
            .flex_col()
            .w(px(288.0))
            .overflow_hidden()
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::NEUTRAL_4))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // GPUI doesn't clip children to the rounding, so the band rounds its own top.
            .child(div().h(px(56.0)).rounded_t(px(t::radius_lg())).bg(rgb(DISCORD_BLUE)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .px_4()
                    .pb_4()
                    .mt(px(-28.0))
                    .child(face(&p, 56.0).text_size(px(18.0)).shadow(vec![gpui::BoxShadow { color: rgb(t::NEUTRAL_4).into(), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(4.0), inset: false }]))
                    .child(div().text_size(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::TEXT)).child(crate::ui::lift(p.name.clone())))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(t::TEXT_SM))
                            .text_color(rgb(t::MUTED))
                            .child(icons::icon(icons::DISCORD_LOGO, 13.0, DISCORD_BLUE))
                            .child(format!("Only on Discord \u{b7} {shown}")),
                    )
                    .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(format!(
                        "{} hasn\u{2019}t joined Gryt. What you write reaches them through the bridge. Once they join and link their Discord account, this becomes their Gryt profile.",
                        p.name
                    ))),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_sort_by_status_then_name() {
        let body = serde_json::json!({"people": [
            {"discordUserId": "1", "name": "Zed", "avatar": "", "status": "online"},
            {"discordUserId": "2", "name": "Bo", "avatar": "", "status": "offline"},
            {"discordUserId": "3", "name": "Al", "avatar": "", "status": "dnd"},
            {"discordUserId": "4", "name": "Cy", "avatar": "", "status": "online"},
        ]});
        set("sort.test", parse(&body));
        let names: Vec<String> = of("sort.test").into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Cy", "Zed", "Al", "Bo"]);
    }
}
