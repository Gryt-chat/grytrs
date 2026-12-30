use std::sync::Mutex;

use gpui::{AnyElement, Context, Pixels, Point, prelude::*, px};
use gryt_core::lang::tr;
use gryt_core::shared_input::{Action, TabAsk};

use crate::chat::{menu_item, menu_rule};
use crate::shared_browser::{Tab, act};
use crate::{Client, icons, theme as t, ui};

static OPEN: Mutex<Option<(Point<Pixels>, u32)>> = Mutex::new(None);

pub fn open(at: Point<Pixels>, tab: u32) {
    *OPEN.lock().unwrap() = Some((at, tab));
}

fn shut() {
    *OPEN.lock().unwrap() = None;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pick {
    Ask(TabAsk),
    Mute(bool),
    Close,
    Others,
    Right,
}

// `None` is a line between two groups. Nothing is offered that wouldn't do anything.
fn picks(tabs: &[Tab], id: u32) -> Vec<Option<Pick>> {
    let Some(at) = tabs.iter().position(|t| t.id == id) else { return vec![] };
    let tab = &tabs[at];
    // An older server knows only how to close one.
    let knows = tab.muted.is_some();
    let site = knows && !tab.title.is_empty();
    let mut all = vec![];
    if site {
        all.extend([TabAsk::Reload, TabAsk::Duplicate, TabAsk::CopyLink].map(|a| Some(Pick::Ask(a))));
    }
    if tab.playing || tab.muted == Some(true) {
        all.extend(tab.muted.map(|m| Some(Pick::Mute(!m))));
    }
    if !all.is_empty() {
        all.push(None);
    }
    if knows {
        all.push(Some(Pick::Ask(TabAsk::Reopen)));
    }
    all.extend((tabs.len() > 1).then_some(Some(Pick::Close)));
    all.extend((tabs.len() > 1).then_some(Some(Pick::Others)));
    all.extend((at + 1 < tabs.len()).then_some(Some(Pick::Right)));
    all
}

// The tabs a pick closes.
fn closes(tabs: &[Tab], id: u32, pick: Pick) -> Vec<u32> {
    let at = tabs.iter().position(|t| t.id == id).unwrap_or(tabs.len());
    tabs.iter().enumerate().filter(|(i, _)| match pick { Pick::Close => *i == at, Pick::Others => *i != at, Pick::Right => *i > at, _ => false }).map(|(_, t)| t.id).collect()
}

pub fn menu(host: u32, track: u8, tabs: &[Tab], cx: &mut Context<Client>) -> Option<AnyElement> {
    let (at, id) = (*OPEN.lock().unwrap())?;
    let picks = picks(tabs, id);
    if picks.is_empty() {
        return None;
    }
    let rows: Vec<AnyElement> = picks
        .into_iter()
        .map(|p| {
            let Some(pick) = p else { return menu_rule() };
            let (key, icon, label) = match pick {
                Pick::Ask(TabAsk::Reload) => ("tab-reload", icons::ARROWS_CLOCKWISE_BOLD, tr("Reload")),
                Pick::Ask(TabAsk::Duplicate) => ("tab-duplicate", icons::COPY_FILL, tr("Duplicate")),
                Pick::Ask(TabAsk::CopyLink) => ("tab-copy-link", icons::LINK_FILL, tr("Copy link")),
                Pick::Ask(TabAsk::Reopen) => ("tab-reopen", icons::ARROW_COUNTER_CLOCKWISE_BOLD, tr("Reopen closed tab")),
                Pick::Mute(true) => ("tab-mute", icons::SPEAKER_SLASH_FILL, tr("Mute this tab")),
                Pick::Mute(false) => ("tab-mute", icons::SPEAKER_HIGH_FILL, tr("Unmute this tab")),
                Pick::Close => ("tab-close", icons::X_BOLD, tr("Close tab")),
                Pick::Others => ("tab-close-others", icons::X_BOLD, tr("Close other tabs")),
                Pick::Right => ("tab-close-right", icons::X_BOLD, tr("Close tabs to the right")),
            };
            let gone = closes(tabs, id, pick);
            menu_item(key, icon, label.to_string(), t::TEXT, move |_, _, _| {
                shut();
                match pick {
                    Pick::Ask(ask) => act(host, track, (0, 0), &Action::Tab { id, ask }),
                    Pick::Mute(on) => act(host, track, (0, 0), &Action::MuteTab { id, on }),
                    _ => gone.iter().for_each(|id| act(host, track, (0, 0), &Action::CloseTab(*id))),
                }
            }, cx)
        })
        .collect();
    let popup = ui::popover("browser-tab-menu").p(px(4.0)).min_w(px(220.0)).occlude().on_mouse_down_out(cx.listener(|_, _, _, cx| {
        shut();
        cx.notify();
    })).children(rows);
    Some(gpui::deferred(ui::edge_padded(at, gpui::Anchor::TopLeft, popup)).with_priority(2).into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_offers_only_what_does_something() {
        let tab = |id: u32, title: &str, playing: bool, muted: Option<bool>| Tab { id, title: title.into(), playing, muted, ..Default::default() };
        let tabs = [tab(1, "One", false, Some(false)), tab(2, "Two", true, Some(false)), tab(3, "", false, Some(false))];
        let ask = |a| Some(Pick::Ask(a));
        assert_eq!(picks(&tabs, 2), [ask(TabAsk::Reload), ask(TabAsk::Duplicate), ask(TabAsk::CopyLink), Some(Pick::Mute(true)), None, ask(TabAsk::Reopen), Some(Pick::Close), Some(Pick::Others), Some(Pick::Right)]);
        assert_eq!(picks(&tabs, 3), [ask(TabAsk::Reopen), Some(Pick::Close), Some(Pick::Others)], "an empty tab at the end");
        assert_eq!(picks(&tabs[..1], 1).last(), Some(&ask(TabAsk::Reopen)), "the last tab stays");
        assert_eq!(picks(&[tab(1, "One", true, None), tab(2, "Two", false, None)], 1), [Some(Pick::Close), Some(Pick::Others), Some(Pick::Right)], "an older server");
        assert_eq!((closes(&tabs, 2, Pick::Others), closes(&tabs, 1, Pick::Right), closes(&tabs, 3, Pick::Close)), (vec![1, 3], vec![2, 3], vec![3]));
    }
}
