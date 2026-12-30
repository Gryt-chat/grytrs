use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{BTreeMap, HashSet};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::dm_theme::DmTheme;
use gryt_core::server_theme::{self as st, Choice, Follow};
use gryt_core::theme::document::GrytTheme;
use serde_json::{Map, Value};

use crate::local_store::{get_item, set_item};
use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{ui, Client, Shared};

const FOLLOW_KEY: &str = "serverThemes.follow";
const CHOICES_KEY: &str = "serverThemes.choices";
const KNOWN_KEY: &str = "serverThemes.known";

static PARSED: Mutex<BTreeMap<String, Option<GrytTheme>>> = Mutex::new(BTreeMap::new());
static CHATS: Mutex<BTreeMap<String, Option<DmTheme>>> = Mutex::new(BTreeMap::new());
static LATER: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static SEEN: Mutex<Option<(String, String, Option<String>)>> = Mutex::new(None);

fn object(key: &str) -> Map<String, Value> {
    get_item(key).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

pub fn parse(raw: &str) -> Option<GrytTheme> {
    let mut cache = PARSED.lock().expect("server themes");
    cache.entry(raw.to_string()).or_insert_with(|| st::read(raw)).clone()
}

pub fn follow() -> Follow {
    Follow::from_key(&get_item(FOLLOW_KEY).unwrap_or_default())
}

pub fn set_follow(f: Follow) {
    set_item(FOLLOW_KEY, f.key().into());
}

pub fn choice(host: &str) -> Option<Choice> {
    object(CHOICES_KEY).get(host).and_then(Value::as_str).and_then(Choice::from_key)
}

pub fn set_choice(host: &str, c: Option<Choice>) {
    let mut m = object(CHOICES_KEY);
    match c {
        Some(c) => m.insert(host.into(), c.key().into()),
        None => m.remove(host),
    };
    set_item(CHOICES_KEY, Value::Object(m).to_string());
}

pub struct Known {
    pub host: String,
    pub name: String,
    pub theme: GrytTheme,
}

pub fn known() -> Vec<Known> {
    object(KNOWN_KEY)
        .into_iter()
        .filter_map(|(host, v)| {
            let theme = parse(v.get("theme")?.as_str()?)?;
            Some(Known { name: v.get("name").and_then(Value::as_str).unwrap_or(&host).to_string(), host, theme })
        })
        .collect()
}

pub fn has_theme(host: &str) -> bool {
    object(KNOWN_KEY).contains_key(host)
}

pub fn wearing(host: &str) -> bool {
    has_theme(host) && st::wears(follow(), choice(host)) == Some(true)
}

fn remember(host: &str, name: &str, raw: Option<&str>) {
    let now = (host.to_string(), name.to_string(), raw.map(String::from));
    let mut seen = SEEN.lock().expect("server theme seen");
    if seen.as_ref() == Some(&now) {
        return;
    }
    *seen = Some(now);
    let mut m = object(KNOWN_KEY);
    let entry = raw.filter(|r| parse(r).is_some()).map(|r| serde_json::json!({ "name": name, "theme": r }));
    if m.get(host) == entry.as_ref() {
        return;
    }
    match entry {
        Some(e) => m.insert(host.into(), e),
        None => m.remove(host),
    };
    set_item(KNOWN_KEY, Value::Object(m).to_string());
}

fn offered(s: &Shared) -> Option<GrytTheme> {
    if s.host.is_empty() {
        return None;
    }
    remember(&s.host, &s.server, s.server_theme.as_deref());
    parse(s.server_theme.as_deref()?)
}

pub fn worn(s: &Shared) -> Option<GrytTheme> {
    offered(s).filter(|_| st::wears(follow(), choice(&s.host)) == Some(true))
}

// The chat theme that comes with it, worn in every channel.
pub fn worn_chat(s: &Shared) -> Option<DmTheme> {
    worn(s)?;
    chat(s.server_theme.as_deref()?)
}

// What the chat wears when the conversation has nothing of its own: the server's theme if it's worn, else the member's.
pub fn everyday_chat(s: &Shared) -> Option<DmTheme> {
    if s.panel != crate::Panel::Messages && worn(s).is_some() { worn_chat(s) } else { crate::appearance::own_chat() }
}

pub fn chat(raw: &str) -> Option<DmTheme> {
    let mut cache = CHATS.lock().expect("server chat themes");
    cache.entry(raw.to_string()).or_insert_with(|| st::chat(raw)).clone()
}

fn later(host: &str) -> bool {
    LATER.lock().expect("server theme later").as_ref().is_some_and(|l| l.contains(host))
}

fn put_off(host: &str) {
    LATER.lock().expect("server theme later").get_or_insert_with(HashSet::new).insert(host.to_string());
}

pub fn choose_from_menu(host: &str, on: bool) {
    if on && follow() == Follow::Never {
        set_follow(Follow::Ask);
    }
    set_choice(host, Some(if on { Choice::Use } else { Choice::Mine }));
}

fn name_of(s: &Shared) -> String {
    if s.server.is_empty() { s.host.clone() } else { s.server.clone() }
}

fn tile(theme: &GrytTheme, label: impl Into<gpui::SharedString>, width: f32, light: bool) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .child(div().rounded(px(t::radius_md())).overflow_hidden().border_1().border_color(rgb(t::BORDER)).child(crate::theme_library::preview(theme, width, light)))
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(label.into()))
}

// A theme made from pictures is shown as its pictures, since the colours alone say little.
fn pictured(s: &Shared, label: impl Into<gpui::SharedString>, width: f32, light: bool) -> Option<gpui::Div> {
    let image = chat(s.server_theme.as_deref()?)?.image?;
    let url = s.file_url(image.dark.as_ref().filter(|_| !light).unwrap_or(&image.file), false)?;
    let cover = |i: gpui::Img| i.absolute().inset_0().size_full().rounded(px(t::radius_md())).object_fit(gpui::ObjectFit::Cover);
    let shown = crate::images::revealing(Some(&url), crate::images::cache().get(&url), &[], Some((8, 5)), cover);
    Some(
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .child(div().relative().w(px(width)).h(px(width * 0.625)).rounded(px(t::radius_md())).border_1().border_color(rgb(t::BORDER)).children(shown))
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(label.into())),
    )
}

pub fn prompt(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let server = offered(view)?;
    let host = view.host.clone();
    if st::wears(follow(), choice(&host)).is_some() || later(&host) || view.server_settings_open {
        return None;
    }
    let own = crate::appearance::own_theme();
    let light = !crate::appearance::is_dark();
    let name = name_of(view);
    let pick = |id: usize, label: &'static str, tone: ui::Tone, act: Box<dyn Fn(&str)>, cx: &mut Context<Client>| {
        let h = host.clone();
        ui::button(("server-theme-prompt", id), tone, ui::Size::Small).child(label).on_release(cx.listener(move |_, _, _, cx| {
            act(&h);
            cx.refresh_windows();
        }))
    };
    let buttons = div()
        .mt_4()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap_3()
        .child(pick(0, tr(st::NEVER), ui::Tone::Neutral, Box::new(|_| set_follow(Follow::Never)), cx))
        .child(pick(1, tr(st::NOT_THIS), ui::Tone::Neutral, Box::new(|h| set_choice(h, Some(Choice::Mine))), cx))
        .child(pick(2, tr(st::YES), ui::Tone::Primary, Box::new(|h| set_choice(h, Some(Choice::Use))), cx));
    let body = crate::confirm_dialog::popup(560.0, st::ask(&name).into())
        .child(div().flex().gap_3().child(tile(&own, tr(st::YOURS), 254.0, light)).child(pictured(view, name.clone(), 254.0, light).unwrap_or_else(|| tile(&st::over(&own, &server), name, 254.0, light))))
        .child(buttons)
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(st::LATER)));
    let h = host.clone();
    crate::confirm_dialog::escape_closes(cx, move |_, _, cx| {
        put_off(&h);
        cx.refresh_windows();
    });
    Some(crate::confirm_dialog::backdrop("server-theme-prompt", body))
}

pub fn settings(cx: &mut Context<Client>) -> AnyElement {
    let now = follow();
    let radios = st::FOLLOWS.map(|(f, label)| {
        div()
            .id(gpui::SharedString::from(format!("server-theme-follow-{}", f.key())))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(t::TEXT_SM))
            .line_height(px(20.0))
            .cursor_pointer()
            .child(ui::radio(gpui::SharedString::from(format!("server-theme-follow-{}-dot", f.key())), now == f))
            .child(tr(label))
            .on_release(cx.listener(move |_, _, _, cx| {
                set_follow(f);
                cx.refresh_windows();
            }))
    });
    let light = !crate::appearance::is_dark();
    let rows: Vec<AnyElement> = known()
        .into_iter()
        .enumerate()
        .map(|(i, k)| {
            let mine = choice(&k.host);
            let picks = st::CHOICES.iter().enumerate().map(|(j, (c, label))| {
                let (host, c) = (k.host.clone(), *c);
                let tone = if mine == c { ui::Tone::Primary } else { ui::Tone::Neutral };
                ui::button(("server-theme-choice", i * 3 + j), tone, ui::Size::Small).child(tr(*label)).on_release(cx.listener(move |_, _, _, cx| {
                    set_choice(&host, c);
                    cx.refresh_windows();
                }))
            });
            let n = if light { &k.theme.light } else { &k.theme.dark };
            let hues = if light { k.theme.light_hue.as_ref().unwrap_or(&k.theme.hue) } else { &k.theme.hue };
            let swatches = [n.get("bg"), n.get("surface"), hues.get("accent"), n.get("text")]
                .into_iter()
                .flatten()
                .filter_map(|c| crate::member_card::css_colour(c))
                .map(|c| div().size(px(14.0)).rounded(px(4.0)).border_1().border_color(rgb(t::BORDER)).bg(c));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .px_3()
                .py_2()
                .when(i > 0, |d| d.border_t_1().border_color(rgb(t::BORDER)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(120.0))
                        .flex()
                        .flex_col()
                        .text_size(px(t::TEXT_SM))
                        .line_height(px(20.0))
                        .child(k.name.clone())
                        .children(k.theme.name.clone().map(|n| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(n))),
                )
                .child(div().flex().gap_1().children(swatches))
                .child(div().flex().gap_1().children(picks))
                .into_any_element()
        })
        .collect();
    let off = now == Follow::Never;
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr(st::GROUP)))
        .child(div().flex().flex_col().gap_2().children(radios))
        .when(!rows.is_empty(), |d| {
            d.child(div().pt_2().text_size(px(t::TEXT_SM)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(tr(st::LISTED)))
                .child(div().rounded(px(t::radius_surface())).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE)).when(off, |d| d.opacity(0.5)).children(rows))
        })
        .into_any_element()
}

struct Chooser {
    light: bool,
    picked: Option<GrytTheme>,
}

static CHOOSER: Mutex<Option<Chooser>> = Mutex::new(None);

fn named(theme: &GrytTheme, name: &str) -> GrytTheme {
    GrytTheme { name: Some(name.to_string()), ..theme.clone() }
}

pub fn overview(view: &Shared, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let server = view.server_theme.as_deref().and_then(parse);
    let own = crate::appearance::own_theme();
    let mut section = crate::server_overview::section(tr(st::OVERVIEW));
    if let Some(server) = &server {
        let worn = st::over(&own, server);
        let name = server.name.clone().unwrap_or_else(|| name_of(view));
        let show = |label: String, light: bool| pictured(view, label.clone(), 200.0, light).unwrap_or_else(|| tile(&worn, label, 200.0, light));
        section = section.child(div().flex().gap_3().child(show(trf!("{name}, dark", name), false)).child(show(trf!("{name}, light", name), true)));
    }
    let choose = ui::button("server-theme-choose", ui::Tone::Neutral, ui::Size::Small).child(tr(st::CHOOSE));
    let mut buttons = div().flex().flex_wrap().gap_2().child(if can_edit {
        choose.on_release(cx.listener(|_, _, _, cx| {
            *CHOOSER.lock().expect("server theme chooser") = Some(Chooser { light: !crate::appearance::is_dark(), picked: None });
            cx.refresh_windows();
        }))
    } else {
        ui::off(choose)
    });
    if can_edit {
        let (from, name) = (view.server_theme.as_deref().and_then(chat), name_of(view));
        buttons = buttons.child(ui::button("server-theme-make", ui::Tone::Neutral, ui::Size::Small).child(tr(crate::dm_theme_custom::TITLE)).on_release(cx.listener(move |_, _, _, cx| {
            crate::dm_theme_custom::open(from.as_ref(), name.clone(), crate::dm_theme_custom::Pane::Pictures, true);
            cx.refresh_windows();
        })));
    }
    if server.is_some() && can_edit {
        buttons = buttons.child(ui::button("server-theme-remove", ui::Tone::Danger, ui::Size::Small).child(tr(st::REMOVE)).on_release(cx.listener(|this, _, _, cx| {
            let mut patch = Map::new();
            patch.insert("theme".into(), Value::Null);
            this.save_overview(patch);
            cx.refresh_windows();
        })));
    }
    section
        .child(buttons)
        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(st::MEMBERS_PICK)))
        .into_any_element()
}

pub fn chooser(cx: &mut Context<Client>) -> Option<AnyElement> {
    let (light, picked) = CHOOSER.lock().expect("server theme chooser").as_ref().map(|c| (c.light, c.picked.clone()))?;
    let own = crate::appearance::own_theme();
    let card = |i: usize, theme: GrytTheme, cx: &mut Context<Client>| {
        let on = picked.as_ref().is_some_and(|p| p == &theme);
        let label = theme.name.clone().unwrap_or_default();
        let shown = st::over(&own, &theme);
        div()
            .id(("server-theme-card", i))
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .p_1()
            .rounded(px(t::radius_md()))
            .border_2()
            .border_color(if on { rgb(t::TEXT) } else { gpui::transparent_black().into() })
            .cursor_pointer()
            .child(div().rounded(px(t::radius_sm())).overflow_hidden().child(crate::theme_library::preview(&shown, 164.0, light)))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(label))
            .on_release(cx.listener(move |_, _, _, cx| {
                if let Some(c) = CHOOSER.lock().expect("server theme chooser").as_mut() {
                    c.picked = Some(theme.clone());
                }
                cx.refresh_windows();
            }))
    };
    let kicker = |text: &'static str| div().pt_2().text_size(px(t::TEXT_XS)).line_height(px(16.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::MUTED)).child(text);
    let grid = || div().flex().flex_wrap().gap_2();
    let mine: Vec<GrytTheme> = crate::theme_library::saved().themes.iter().map(|e| named(&e.theme, &e.name)).collect();
    let gryt: Vec<GrytTheme> = gryt_core::theme::presets::presets().iter().map(|p| named(&p.theme, &p.name)).collect();
    let mut i = 0;
    let mut list = div().id("server-theme-chooser-list").flex().flex_col().gap_1().max_h(px(460.0)).overflow_y_scroll();
    if !mine.is_empty() {
        let mut g = grid();
        for theme in mine {
            g = g.child(card(i, theme, cx));
            i += 1;
        }
        list = list.child(kicker(tr(st::YOUR_THEMES))).child(g);
    }
    let mut g = grid();
    for theme in gryt {
        g = g.child(card(i, theme, cx));
        i += 1;
    }
    list = list.child(kicker(tr(st::GRYT_THEMES))).child(g);
    let mode = |id: usize, label: &'static str, want: bool, cx: &mut Context<Client>| {
        let tone = if light == want { ui::Tone::Primary } else { ui::Tone::Neutral };
        ui::button(("server-theme-mode", id), tone, ui::Size::Small).child(label).on_release(cx.listener(move |_, _, _, cx| {
            if let Some(c) = CHOOSER.lock().expect("server theme chooser").as_mut() {
                c.light = want;
            }
            cx.refresh_windows();
        }))
    };
    let apply = ui::button(("server-theme-chooser", 1usize), ui::Tone::Primary, ui::Size::Small).child(tr(st::APPLY));
    let apply = match picked {
        Some(theme) => apply.on_release(cx.listener(move |this, _, _, cx| {
            let mut patch = Map::new();
            patch.insert("theme".into(), st::stored(&theme).into());
            this.save_overview(patch);
            *CHOOSER.lock().expect("server theme chooser") = None;
            cx.refresh_windows();
        })),
        None => ui::off(apply),
    };
    let body = crate::confirm_dialog::popup(600.0, tr(st::CHOOSE).into())
        .child(div().flex().gap_1().child(mode(0, tr("Dark"), false, cx)).child(mode(1, tr("Light"), true, cx)))
        .child(list)
        .child(div().flex().justify_end().gap_3().child(ui::button(("server-theme-chooser", 0usize), ui::Tone::Neutral, ui::Size::Small).child(tr("Cancel")).on_release(cx.listener(|_, _, _, cx| {
            *CHOOSER.lock().expect("server theme chooser") = None;
            cx.refresh_windows();
        }))).child(apply));
    crate::confirm_dialog::escape_closes(cx, |_, _, cx| {
        *CHOOSER.lock().expect("server theme chooser") = None;
        cx.refresh_windows();
    });
    Some(crate::confirm_dialog::backdrop("server-theme-chooser", body))
}

#[cfg(test)]
mod tests {
    #[test]
    fn junk_parses_to_nothing_and_is_cached() {
        assert!(super::parse("not a theme").is_none());
        assert!(super::PARSED.lock().unwrap().contains_key("not a theme"));
    }
}
