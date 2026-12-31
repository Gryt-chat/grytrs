use std::path::PathBuf;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use gryt_core::browser_backgrounds::{self as bb, Background, Pack};
use gryt_core::lang::tr;
use gryt_core::links::PalettePoint;
use gryt_core::session::Command;
use gryt_core::{trf, trn};

use crate::theme::{self as t, rgb};
use crate::ui::{self, Release, Size, Tone};
use crate::{Client, Shared, icons, toasts};

type Art = Arc<gpui::Image>;

#[derive(Default)]
enum Packs {
    #[default]
    Asking,
    Got(Vec<(Pack, Option<Art>)>),
    Failed,
}

#[derive(Default)]
struct Page {
    base: String,
    packs: Packs,
    // Files still to go.
    left: usize,
    adding: HashSet<String>,
    stopping: HashSet<String>,
    failed: HashSet<String>,
    // Single pictures on their way, by pack and place.
    ones: HashSet<(String, usize)>,
    open: Option<String>,
    looks: HashMap<String, Vec<Option<Art>>>,
}

static PAGE: LazyLock<Mutex<Page>> = LazyLock::new(Default::default);

fn art(bytes: Vec<u8>) -> Option<Art> {
    (!bytes.is_empty()).then(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Webp, bytes)))
}

// The server's own picture for this tab, when it has any and it's here.
pub fn for_tab(view: &Shared, tab: u32) -> Option<(String, Option<std::sync::Arc<gpui::Image>>, Vec<PalettePoint>)> {
    let b = view.backgrounds.get(tab as usize % view.backgrounds.len().max(1))?;
    let url = view.file_url(&b.file_id, false)?;
    let picture = crate::images::cache().get(&url);
    Some((url, picture, b.palette.clone()))
}

fn said(this: &Client, got: Result<(usize, usize), String>) {
    let mut st = this.shared.lock().expect("ui state");
    let line = |text: String, tone| toasts::line("browser-backgrounds", text, tone, crate::now_ms());
    match got {
        Ok((0, 0)) => toasts::push(&mut st, line(tr("You have all of those already.").into(), toasts::Tone::Good)),
        Ok((good, bad)) => {
            if good > 0 {
                toasts::push(&mut st, line(trn!(good, "Added {count} picture.", "Added {count} pictures."), toasts::Tone::Good));
            }
            if bad > 0 {
                toasts::push(&mut st, line(trn!(bad, "{count} picture couldn\u{2019}t be added.", "{count} pictures couldn\u{2019}t be added."), toasts::Tone::Bad));
            }
        }
        Err(text) => toasts::push(&mut st, line(text, toasts::Tone::Bad)),
    }
}

fn send(this: &Client, mut paths: Vec<PathBuf>, base: String, token: String, cx: &mut Context<Client>) {
    let all = paths.len();
    paths.retain(|p| bb::mime_of(&p.to_string_lossy()).is_some());
    if paths.len() < all {
        said(this, Err(tr("Use PNG, JPEG, WebP or AVIF pictures, or a zip of them.").into()));
    }
    if paths.is_empty() {
        return;
    }
    PAGE.lock().unwrap().left += paths.len();
    cx.spawn(async move |this, cx| {
        let (mut good, mut bad, mut refused) = (0, 0, None);
        for path in paths {
            let (base, token) = (base.clone(), token.clone());
            let got = cx.background_executor().spawn(async move {
                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                crate::updater::block_on(bb::upload(&base, &token, &name, &bytes))
            });
            match if refused.is_some() { Ok((0, 0)) } else { got.await } {
                Ok((g, b)) => (good, bad) = (good + g, bad + b),
                Err(e) => refused = Some(e),
            }
            PAGE.lock().unwrap().left -= 1;
            let _ = this.update(cx, |_, cx| cx.notify());
        }
        let _ = this.update(cx, |this, cx| {
            if good + bad > 0 || refused.is_none() {
                said(this, Ok((good, bad)));
            }
            if let Some(e) = refused {
                said(this, Err(e));
            }
            cx.notify();
        });
    })
    .detach();
}

fn choose(base: String, token: String, cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let _ = this.update(cx, |this, cx| send(this, paths, base, token, cx));
    })
    .detach();
}

// The whole pack, or the picture at one place in it.
fn fetch(pack: String, only: Option<usize>, base: String, token: String, cx: &mut Context<Client>) {
    {
        let mut p = PAGE.lock().unwrap();
        p.failed.remove(&pack);
        let new = match only {
            Some(n) => p.ones.insert((pack.clone(), n)),
            None => p.adding.insert(pack.clone()),
        };
        if !new {
            return;
        }
    }
    cx.spawn(async move |this, cx| {
        let id = pack.clone();
        let got = cx.background_executor().spawn(async move { crate::updater::block_on(bb::add_pack(&base, &token, &id, only)) }).await;
        let _ = this.update(cx, |this, cx| {
            let mut p = PAGE.lock().unwrap();
            match only {
                Some(n) => drop(p.ones.remove(&(pack.clone(), n))),
                None => drop(p.adding.remove(&pack)),
            }
            let stopped = only.is_none() && p.stopping.remove(&pack);
            if got.is_err() && only.is_none() && !stopped {
                p.failed.insert(pack.clone());
            }
            drop(p);
            // What came along is there to see.
            match got {
                Ok((_, bad)) if bad > 0 => said(this, Ok((0, bad))),
                Err(e) if !stopped => said(this, Err(e)),
                _ => {}
            }
            cx.notify();
        });
    })
    .detach();
}

fn ask_packs(base: String, token: String) {
    std::thread::spawn(move || {
        let got = crate::updater::block_on(bb::packs(&base, &token));
        let mut p = PAGE.lock().unwrap();
        if p.base == base {
            p.packs = got.map_or(Packs::Failed, |all| Packs::Got(all.into_iter().map(|mut k| { let cover = art(std::mem::take(&mut k.cover)); (k, cover) }).collect()));
        }
        drop(p);
        crate::wake();
    });
}

fn open(pack: &str, base: &str, token: &str) {
    let mut p = PAGE.lock().unwrap();
    p.open = Some(pack.into());
    if p.looks.contains_key(pack) {
        return;
    }
    p.looks.insert(pack.into(), vec![]);
    let (pack, base, token) = (pack.to_string(), base.to_string(), token.to_string());
    std::thread::spawn(move || {
        let got = crate::updater::block_on(bb::looks(&base, &token, &pack));
        let mut p = PAGE.lock().unwrap();
        if p.base == base {
            match got {
                Some(all) => drop(p.looks.insert(pack, all.into_iter().map(art).collect())),
                None => drop(p.looks.remove(&pack)),
            }
        }
        drop(p);
        crate::wake();
    });
}

fn remove(id: String, ids: Vec<String>, label: String, size: Size, cx: &mut Context<Client>) -> impl IntoElement + use<> {
    ui::button(gpui::SharedString::from(id), Tone::Ghost, size).child(ui::lift(label)).on_release(cx.listener(move |this, _, _, cx| {
        let _ = this.commands.send(Command::RemoveBrowserBackgrounds(ids.clone()));
        cx.notify();
    }))
}

const WIDE: f32 = 176.0;
const CARD: f32 = 260.0;

type Press = Box<dyn Fn(&mut Client, &mut Context<Client>)>;

// A picture with its name, and what the button in its corner does.
fn tile(id: String, name: String, art: Vec<AnyElement>, faint: bool, corner: Option<(&'static str, String, Press)>, cx: &mut Context<Client>) -> AnyElement {
    let button = corner.map(|(icon, label, press)| {
        div()
            .id(gpui::SharedString::from(id))
            .role(gpui::Role::Button)
            .aria_label(label)
            .absolute()
            .top(px(6.0))
            .right(px(6.0))
            .size(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(gpui::black().opacity(0.6))
            .hover(|s| s.bg(gpui::black().opacity(0.85)))
            .child(icons::icon(icon, 12.0, 0xffffff))
            .on_release(cx.listener(move |this, _, _, cx| {
                press(this, cx);
                cx.notify();
            }))
    });
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w(px(WIDE))
        .child(
            div()
                .relative()
                .w_full()
                .h(px(WIDE * 9.0 / 16.0))
                .rounded(px(t::radius_md()))
                .overflow_hidden()
                .bg(rgb(t::NEUTRAL_3))
                .child(div().absolute().inset_0().opacity(if faint { 0.35 } else { 1.0 }).children(art))
                .children(button),
        )
        .child(div().truncate().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(name))
        .into_any_element()
}

fn drawn(picture: Option<&Art>, round: impl Fn(gpui::Img) -> gpui::Img) -> Option<AnyElement> {
    picture.map(|p| round(gpui::img(p.clone()).absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover)).into_any_element())
}

fn own_tile(view: &Shared, b: &Background, cx: &mut Context<Client>) -> AnyElement {
    let url = view.file_url(&b.file_id, false);
    let picture = url.as_deref().and_then(|u| crate::images::cache().get(u));
    let art = crate::images::revealing(url.as_deref(), picture, &b.palette, Some((16, 9)), |i| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(t::radius_md())));
    let name = if b.name.is_empty() { tr("Picture").to_string() } else { b.name.clone() };
    tile(format!("background-remove-{}", b.id), name.clone(), art, false, Some((icons::X_BOLD, trf!("Remove {name}", name = &name), away(vec![b.id.clone()]))), cx)
}

fn away(ids: Vec<String>) -> Press {
    Box::new(move |this, _| drop(this.commands.send(Command::RemoveBrowserBackgrounds(ids.clone()))))
}

fn muted(text: impl IntoElement) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text)
}

fn title(text: String) -> gpui::Div {
    div().text_size(px(t::TEXT_BASE)).font_family(t::font_body_semibold()).font_weight(FontWeight::SEMIBOLD).text_color(rgb(t::TEXT)).child(text)
}

// How much of a pack is here, in words, and the button that goes with it.
fn standing(view: &Shared, pack: &Pack, base: &str, token: &str, cx: &mut Context<Client>) -> (gpui::Div, AnyElement, Option<f32>) {
    let ids: Vec<String> = pack.have(&view.backgrounds).iter().map(|b| b.id.clone()).collect();
    let (have, all) = (ids.len(), pack.pictures.len());
    let (adding, failed) = {
        let p = PAGE.lock().unwrap();
        (p.adding.contains(&pack.id) && !p.stopping.contains(&pack.id), p.failed.contains(&pack.id))
    };
    let small = |text: String, ink: u32| div().text_size(px(t::TEXT_SM)).text_color(rgb(ink)).child(text);
    let id = gpui::SharedString::from(format!("backgrounds-pack-{}", pack.id));
    if adding {
        let name = pack.id.clone();
        let stop = ui::button(id, Tone::Ghost, Size::Small).child(ui::lift(tr("Stop"))).on_release(cx.listener(move |this, _, _, cx| {
            PAGE.lock().unwrap().stopping.insert(name.clone());
            let _ = this.commands.send(Command::StopBrowserBackgrounds(name.clone()));
            cx.notify();
        }));
        let text = if have == 0 { tr("Downloading\u{2026}").to_string() } else { trf!("{have} of {all}", have = have, all = all) };
        return (small(text, t::MUTED), stop.into_any_element(), Some(have as f32 / all.max(1) as f32));
    }
    if have > 0 && !failed {
        let text = if have == all { tr("On this server").to_string() } else { trf!("{have} of {all} on this server", have = have, all = all) };
        return (small(text, t::SUCCESS_11), remove(format!("backgrounds-pack-{}", pack.id), ids, tr("Remove").into(), Size::Small, cx).into_any_element(), None);
    }
    let (base, token, name) = (base.to_string(), token.to_string(), pack.id.clone());
    let add = ui::button(id, Tone::Neutral, Size::Small).child(ui::lift(if failed { tr("Try again") } else { tr("Add") })).on_release(cx.listener(move |_, _, _, cx| {
        fetch(name.clone(), None, base.clone(), token.clone(), cx);
        cx.notify();
    }));
    let text = if failed { small(tr("Couldn\u{2019}t get it").into(), t::DANGER_11) } else { small(trn!(all, "{count} picture", "{count} pictures"), t::MUTED) };
    (text, add.into_any_element(), None)
}

// The shape of a card until the packs are here.
fn bones(width: f32) -> AnyElement {
    let bone = |w: f32, h: f32| div().w(px(w)).h(px(h)).rounded(px(t::radius_sm())).bg(rgb(t::NEUTRAL_6));
    div()
        .flex()
        .flex_col()
        .w(px(width))
        .rounded(px(t::radius_md() + 4.0))
        .overflow_hidden()
        .bg(rgb(t::NEUTRAL_4))
        .opacity(crate::skeletons::pulse(crate::now_ms()))
        .child(div().w_full().h(px(width * 9.0 / 16.0)).bg(rgb(t::NEUTRAL_5)))
        .child(div().flex().flex_col().gap_2().px_3().py_3().child(bone(width * 0.5, 14.0)).child(bone(width * 0.3, 11.0)))
        .into_any_element()
}

fn card(view: &Shared, pack: &Pack, cover: Option<&Art>, width: f32, base: &str, token: &str, cx: &mut Context<Client>) -> AnyElement {
    let (text, button, done) = standing(view, pack, base, token, cx);
    let round = t::radius_md() + 4.0;
    let (b, k, id) = (base.to_string(), token.to_string(), pack.id.clone());
    let bar = done.map(|k| {
        div().absolute().left(px(12.0)).right(px(12.0)).bottom(px(12.0)).h(px(6.0)).rounded_full().bg(gpui::black().opacity(0.6)).child(div().h_full().rounded_full().map(|d| if k > 0.0 { d.w(gpui::relative(k)) } else { d.w_full().opacity(crate::skeletons::pulse(crate::now_ms()) * 0.6) }).bg(rgb(t::ACCENT_9)))
    });
    div()
        .flex()
        .flex_col()
        .w(px(width))
        .rounded(px(round))
        .bg(rgb(t::NEUTRAL_4))
        .child(
            div()
                .id(gpui::SharedString::from(format!("backgrounds-open-{}", pack.id)))
                .role(gpui::Role::Button)
                .aria_label(trf!("Open {name}", name = &pack.name))
                .relative()
                .w_full()
                .h(px(width * 9.0 / 16.0))
                .cursor_pointer()
                .child(div().absolute().inset_0().opacity(if done.is_some() { 0.45 } else { 1.0 }).children(drawn(cover, |i| i.rounded_t(px(round)))))
                .children(bar)
                .on_release(cx.listener(move |_, _, _, cx| {
                    open(&id, &b, &k);
                    cx.notify();
                })),
        )
        .child(
            div().flex().items_center().gap_2().px_3().pt_2().pb_3().child(div().flex().flex_col().flex_1().min_w_0().child(title(pack.name.clone()).truncate()).child(text)).child(button),
        )
        .into_any_element()
}

// Everything in one pack, before and after it's added.
fn inside(view: &Shared, pack: &Pack, base: &str, token: &str, cx: &mut Context<Client>) -> AnyElement {
    let (text, button, _) = standing(view, pack, base, token, cx);
    let (looks, ones, adding) = {
        let p = PAGE.lock().unwrap();
        (p.looks.get(&pack.id).cloned().unwrap_or_default(), p.ones.clone(), p.adding.contains(&pack.id))
    };
    let have = pack.have(&view.backgrounds);
    let mut page = div()
        .flex()
        .flex_col()
        .gap_4()
        .child(div().flex().child(
            ui::button("backgrounds-back", Tone::Ghost, Size::Small).child(icons::icon(icons::CARET_LEFT_BOLD, 12.0, t::MUTED)).child(ui::lift(tr("All packs"))).on_release(cx.listener(|_, _, _, cx| {
                PAGE.lock().unwrap().open = None;
                cx.notify();
            })),
        ))
        .child(div().flex().items_center().gap_3().child(div().flex().flex_col().flex_1().child(title(pack.name.clone()).text_size(px(t::TEXT_XL))).child(text)).child(button));
    let mut from = 0;
    while from < pack.pictures.len() {
        let group = &pack.pictures[from].0;
        let to = from + pack.pictures[from..].iter().take_while(|(g, _)| g == group).count();
        if *group != pack.name {
            page = page.child(title(group.clone()).text_size(px(t::TEXT_SM)));
        }
        let mut row = div().flex().flex_wrap().gap_3();
        for n in from..to {
            let name = &pack.pictures[n].1;
            let here = have.iter().find(|b| b.group == *group && b.name == *name);
            let corner: Option<(&'static str, String, Press)> = match here {
                Some(b) => Some((icons::X_BOLD, trf!("Remove {name}", name = name), away(vec![b.id.clone()]))),
                None if have.is_empty() || adding || ones.contains(&(pack.id.clone(), n)) => None,
                None => {
                    let (base, token, id) = (base.to_string(), token.to_string(), pack.id.clone());
                    Some((icons::PLUS_BOLD, trf!("Add {name}", name = name), Box::new(move |_, cx| fetch(id.clone(), Some(n), base.clone(), token.clone(), cx))))
                }
            };
            let art = drawn(looks.get(n).and_then(Option::as_ref), |i| i.rounded(px(t::radius_md()))).into_iter().collect();
            row = row.child(tile(format!("background-{}-{n}", pack.id), name.clone(), art, here.is_none() && !have.is_empty(), corner, cx));
        }
        page = page.child(row);
        from = to;
    }
    page.into_any_element()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let page = div().flex().flex_col().w_full().gap_4();
    if !view.browser.available {
        return page.child(muted(tr("This server doesn\u{2019}t have the shared browser."))).into_any_element();
    }
    let (base, token) = (view.http_base(), view.token.clone());
    let (left, shown, failed, open) = {
        let mut p = PAGE.lock().unwrap();
        if p.base != base {
            *p = Page { base: base.clone(), ..Default::default() };
            ask_packs(base.clone(), token.clone());
        }
        let shown = if let Packs::Got(all) = &p.packs { all.clone() } else { vec![] };
        (p.left, shown, matches!(p.packs, Packs::Failed), p.open.clone())
    };
    if let Some((pack, _)) = shown.iter().find(|(p, _)| Some(&p.id) == open.as_ref()) {
        return inside(view, pack, &base, &token, cx);
    }
    let packs: Vec<Pack> = shown.iter().map(|(p, _)| p.clone()).collect();
    let own = bb::own(&view.backgrounds, &packs);
    let choose_button = {
        let (base, token) = (base.clone(), token.clone());
        ui::button("backgrounds-choose", Tone::Primary, Size::Small).child(ui::lift(tr("Add pictures"))).on_release(cx.listener(move |_, _, _, cx| choose(base.clone(), token.clone(), cx)))
    };
    let going = (left > 0).then(|| muted(trn!(left, "{count} file left", "{count} files left")));
    let head = div().flex().items_center().gap_3().child(title(tr("Your own pictures").into())).child(muted(if own.is_empty() { String::new() } else { own.len().to_string() }).flex_1()).children(going).child(choose_button);
    let several = own.iter().any(|b| !b.group.is_empty());
    let mine = bb::groups(&own).into_iter().map(|(group, list)| {
        let ids: Vec<String> = list.iter().map(|b| b.id.clone()).collect();
        let name = if group.is_empty() { tr("Other pictures").to_string() } else { group.to_string() };
        let head = several.then(|| div().flex().items_center().gap_2().child(title(name).text_size(px(t::TEXT_SM))).child(muted(list.len().to_string()).flex_1()).child(remove(format!("backgrounds-remove-{group}"), ids, tr("Remove all").into(), Size::XSmall, cx)));
        div().flex().flex_col().gap_2().children(head).child(div().flex().flex_wrap().gap_3().children(list.into_iter().map(|b| own_tile(view, b, cx)))).into_any_element()
    });
    let mine: Vec<AnyElement> = mine.collect();
    // The page keeps clear of its own scrollbar.
    let room = crate::server_settings::page_width(view) - 16.0;
    let across = ((room + 14.0) / (CARD + 14.0)).floor().max(1.0);
    let width = ((room - 14.0 * (across - 1.0)) / across).floor();
    let waiting = shown.is_empty() && !failed;
    let cards: Vec<AnyElement> = shown.iter().map(|(p, cover)| card(view, p, cover.as_ref(), width, &base, &token, cx)).collect();
    let again = failed.then(|| {
        div().flex().items_center().gap_3().child(muted(tr("Couldn\u{2019}t get the packs.")).flex_1()).child(ui::button("backgrounds-packs-again", Tone::Neutral, Size::Small).child(ui::lift(tr("Try again"))).on_release(cx.listener(move |_, _, _, cx| {
            PAGE.lock().unwrap().packs = Packs::Asking;
            ask_packs(base.clone(), token.clone());
            cx.notify();
        })))
    });
    page.child(muted(tr("The pictures behind a new tab in the shared browser. Everyone on the server gets the same ones.")))
        .child(head)
        .children(mine)
        .child(title(tr("Packs").into()))
        .children(again)
        .child(div().flex().flex_wrap().gap(px(14.0)).children(cards).children(waiting.then(|| (0..9).map(|_| bones(width)).collect::<Vec<_>>()).into_iter().flatten()))
        .child(div().flex().flex_wrap().gap_1().child(muted(tr("Want your own art in a pack?"))).child(
            muted(tr("Send it in on GitHub")).id("backgrounds-repo").role(gpui::Role::Link).cursor_pointer().underline().text_color(rgb(t::ACCENT_11)).on_release(cx.listener(|_, _, _, cx| cx.open_url(bb::REPO))),
        ))
        .into_any_element()
}
