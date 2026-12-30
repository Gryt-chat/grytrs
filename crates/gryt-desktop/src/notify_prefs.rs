use gryt_core::lang::tr;
use gryt_core::trf;
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};
use gryt_core::notification_prefs::{self as np, Level, Placement, Prefs, Scope};
use std::sync::{Mutex, MutexGuard};

use crate::{theme as t, ui, Client, Shared};

static PREFS: Mutex<Prefs> = Mutex::new(Prefs { global: Level::All, servers: std::collections::BTreeMap::new() });
static OPEN: Mutex<Option<String>> = Mutex::new(None);

const KEY: &str = "gryt_notification_prefs";
static LOADED: std::sync::Once = std::sync::Once::new();

pub fn prefs() -> MutexGuard<'static, Prefs> {
    LOADED.call_once(|| {
        if let Some(raw) = crate::local_store::get_item(KEY) {
            *PREFS.lock().expect("notification prefs") = np::parse_stored(&raw);
        }
    });
    PREFS.lock().expect("notification prefs")
}

pub fn save() {
    let json = np::stored_json(&prefs());
    crate::local_store::set_item(KEY, json);
}

pub fn placement(st: &Shared, channel_id: &str) -> Placement {
    Placement {
        channel_id: channel_id.to_string(),
        parent: st.sidebar.iter().find(|i| i.channel_id.as_deref() == Some(channel_id)).and_then(|i| i.parent_item_id.clone()),
        default_level: st.channels.iter().find(|c| c.id == channel_id).and_then(|c| c.level.as_deref()).and_then(Level::parse),
    }
}

pub fn muted(st: &Shared, channel_id: &str) -> bool {
    prefs().is_muted(&st.host, Some(&placement(st, channel_id)))
}

static FLAGS: Mutex<std::collections::BTreeMap<String, bool>> = Mutex::new(std::collections::BTreeMap::new());

fn flag(prefix: &str, host: &str) -> bool {
    let key = format!("{prefix}{host}");
    *FLAGS.lock().expect("flags").entry(key.clone()).or_insert_with(|| crate::local_store::get_item(&key).as_deref() == Some("1"))
}

fn set_flag(prefix: &str, host: &str, on: bool) {
    let key = format!("{prefix}{host}");
    if on {
        crate::local_store::set_item(&key, "1".into());
    } else {
        crate::local_store::remove_item(&key);
    }
    FLAGS.lock().expect("flags").insert(key, on);
}

pub fn hide_muted(host: &str) -> bool {
    flag("gryt_sidebar_hide_muted:", host)
}

pub fn set_hide_muted(host: &str, on: bool) {
    set_flag("gryt_sidebar_hide_muted:", host, on);
}

pub fn suppress_everyone(host: &str) -> bool {
    flag("gryt_suppress_everyone:", host)
}

pub fn set_suppress_everyone(host: &str, on: bool) {
    set_flag("gryt_suppress_everyone:", host, on);
}

pub fn hidden_rows(st: &Shared, items: &[gryt_core::sidebar::Item]) -> Option<(std::collections::BTreeSet<String>, usize)> {
    if !hide_muted(&st.host) {
        return None;
    }
    let keep: Vec<String> = st
        .open
        .iter()
        .chain(st.in_voice.iter())
        .cloned()
        .chain(st.mentions.iter().filter(|(_, n)| **n > 0).map(|(id, _)| id.clone()))
        .collect();
    let defaults: Vec<(String, Option<Level>)> =
        st.channels.iter().map(|c| (c.id.clone(), c.level.as_deref().and_then(Level::parse))).collect();
    Some(np::hidden_muted_rows(&prefs(), &st.host, items, &defaults, &keep))
}

pub fn rail_counts(st: &Shared) -> (usize, usize) {
    let direct: std::collections::HashSet<String> = crate::dm_feeds::store().for_host(&st.host).into_iter().map(|c| c.conversation_id).collect();
    let threads = st.thread_unread_in();
    let unread = st.unread.iter().map(|(id, n)| (id.as_str(), *n)).chain(threads);
    let prefs = prefs();
    gryt_core::unread::rail_totals(unread, &st.mentions, |id| direct.contains(id), |id| prefs.conversation_setting(&st.host, id, Some(&placement(st, id))))
}

pub fn dm_unread(st: &Shared) -> Vec<(String, usize)> {
    let prefs = prefs();
    crate::dm_feeds::store()
        .for_host(&st.host)
        .into_iter()
        .filter(|c| prefs.conversation_setting(&st.host, &c.conversation_id, None) != Level::None)
        .map(|c| {
            let marked = usize::from(crate::dm_menu::marked_unread(&st.host, &c.conversation_id));
            (st.unread.get(&c.conversation_id).copied().unwrap_or(0).max(marked), c.conversation_id)
        })
        .filter(|(n, _)| *n > 0)
        .map(|(n, id)| (id, n))
        .collect()
}

fn intern(id: String) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().expect("select ids");
    if let Some(found) = seen.iter().find(|s| **s == id) {
        return found;
    }
    let leaked: &'static str = Box::leak(id.into_boxed_str());
    seen.push(leaked);
    leaked
}

fn small_select(id: String, level: Option<Level>, host: String, scope: Scope, cx: &mut Context<Client>) -> AnyElement {
    let open = OPEN.lock().expect("open select").as_deref() == Some(id.as_str());
    let key = id.clone();
    let options = np::CHOICES.iter().map(|(label, l)| (label.to_string(), l.map(|l| l.as_str().to_string()))).collect();
    div()
        .w(px(160.0))
        .flex_none()
        .child(crate::create_channel::menu(
            intern(id),
            np::choice_label(level).to_string(),
            options,
            open,
            std::rc::Rc::new(move |_, on| *OPEN.lock().expect("open select") = on.then(|| key.clone())),
            std::rc::Rc::new(move |_, picked| {
                prefs().set_level(&host, &scope, picked.as_deref().and_then(Level::parse));
                save();
                *OPEN.lock().expect("open select") = None;
            }),
            cx,
        ))
        .into_any_element()
}

fn row(icon: Option<AnyElement>, name: String, line: String, select: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_3()
        .px_2()
        .py(px(6.0))
        .rounded(px(t::radius_md()))
        .children(icon)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(ui::lift(name)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(ui::lift(line))),
        )
        .child(select)
        .into_any_element()
}

fn quiet(text: &'static str) -> AnyElement {
    div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(text).into_any_element()
}

pub fn page(view: &Shared, group: impl Fn(&'static str, &'static str) -> gpui::Div, cx: &mut Context<Client>) -> AnyElement {
    let p = prefs().clone();
    let levels = ui::toggle_group().children(np::GLOBAL_LEVELS.iter().map(|(label, level)| {
        let level = *level;
        ui::toggle(gpui::SharedString::from(format!("global-{}", level.as_str())), tr(*label), p.global == level, false).on_release(
            cx.listener(move |_, _, _, cx| {
                prefs().global = level;
                save();
                cx.notify();
            }),
        )
    }));

    let servers: Vec<AnyElement> = view
        .rail_servers
        .iter()
        .map(|(host, name)| {
            let own = p.own_level(host, &Scope::Server);
            let line = if np::global_overrules(p.global, own.unwrap_or_default()) { np::overruled_by(p.global).to_string() } else { host.clone() };
            let icon = gpui::img(crate::owls::for_server(name)).size(px(t::AVATAR_SM)).flex_none().rounded(px(t::radius_md())).into_any_element();
            row(Some(icon), name.clone(), line, small_select(format!("notify-server-{host}"), own, host.clone(), Scope::Server, cx))
        })
        .collect();

    let mut overrides = Vec::new();
    for (host, name) in &view.rail_servers {
        let Some(entry) = p.servers.get(host) else { continue };
        let here = *host == view.host;
        for (id, level) in &entry.folders {
            let label = if here { view.sidebar.iter().find(|i| &i.id == id).and_then(|i| i.label.clone()) } else { None };
            overrides.push(row(None, label.unwrap_or_else(|| "A folder".into()), trf!("Folder on {name}", name), small_select(format!("notify-f-{host}-{id}"), Some(*level), host.clone(), Scope::Folder(id.clone()), cx)));
        }
        for (id, level) in &entry.channels {
            let label = if here { view.channels.iter().find(|c| &c.id == id).map(|c| format!("#{}", c.name)) } else { None };
            overrides.push(row(None, label.unwrap_or_else(|| "A channel".into()), name.clone(), small_select(format!("notify-c-{host}-{id}"), Some(*level), host.clone(), Scope::Channel(id.clone()), cx)));
        }
    }

    let rule = || div().h(px(1.0)).bg(rgb(t::BORDER));
    div()
        .flex()
        .flex_col()
        .gap_8()
        .pb_4()
        .child(crate::user_settings::plain_heading(tr(np::TITLE)))
        .child(group(tr(np::LEVEL_TITLE), tr(np::LEVEL_TEXT)).child(levels))
        .child(rule())
        .child(group(tr(np::PER_SERVER_TITLE), tr(np::PER_SERVER_TEXT)).child(if servers.is_empty() { quiet(tr(np::NO_SERVERS)) } else { div().flex().flex_col().gap_1().children(servers).into_any_element() }))
        .child(rule())
        .child(group(tr(np::OVERRIDES_TITLE), tr(np::OVERRIDES_TEXT)).child(if overrides.is_empty() { quiet(tr(np::NO_OVERRIDES)) } else { div().flex().flex_col().gap_1().children(overrides).into_any_element() }))
        .child(rule())
        .child(crate::user_settings::toggle("desktop-notifications", tr(np::DESKTOP_TITLE), tr(np::DESKTOP_TEXT), crate::os_notify::on(crate::os_notify::DESKTOP_KEY), |_, on| {
            crate::user_store_file::set(crate::os_notify::DESKTOP_KEY, serde_json::json!(on));
        }, cx))
        .child(rule())
        .child(crate::user_settings::toggle("notification-badge", tr(np::BADGE_TITLE), tr(np::BADGE_TEXT), crate::os_notify::on(crate::os_notify::BADGE_KEY), |_, on| {
            crate::user_store_file::set(crate::os_notify::BADGE_KEY, serde_json::json!(on));
            if !on {
                crate::os_notify::clear();
            }
        }, cx))
        .child(rule())
        .child(crate::sound_settings::row("message-sound", &crate::sounds::MESSAGE_SOUND, tr("Message sound"), tr("Play a sound when a new message arrives while the app is not focused"), cx))
        .child(rule())
        .child(crate::sound_settings::row("ringtone", &crate::sounds::RINGTONE, tr("Ringtone"), tr("Play a sound while somebody is calling you"), cx))
        .into_any_element()
}
