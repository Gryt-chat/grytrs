use std::path::PathBuf;
use std::sync::Mutex;

use gpui::{AnyElement, Context, FontWeight, div, prelude::*, px};
use gryt_core::browser_backgrounds::{self as bb, Background, Pack};
use gryt_core::lang::tr;
use gryt_core::links::PalettePoint;
use gryt_core::session::Command;
use gryt_core::{trf, trn};

use crate::theme::{self as t, rgb};
use crate::ui::{self, Release, Size, Tone};
use crate::{Client, Shared, icons, toasts};

#[derive(Default)]
struct Page {
    // What this server can fetch by itself, once it has said so.
    packs: Option<(String, Vec<Pack>)>,
    // Files still to go, the pack that's being fetched, or neither.
    left: usize,
    fetching: Option<String>,
}

static PAGE: Mutex<Page> = Mutex::new(Page { packs: None, left: 0, fetching: None });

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

fn fetch(pack: String, base: String, token: String, cx: &mut Context<Client>) {
    PAGE.lock().unwrap().fetching = Some(pack.clone());
    cx.spawn(async move |this, cx| {
        let got = cx.background_executor().spawn(async move { crate::updater::block_on(bb::add_pack(&base, &token, &pack)) }).await;
        PAGE.lock().unwrap().fetching = None;
        let _ = this.update(cx, |this, cx| {
            said(this, got);
            cx.notify();
        });
    })
    .detach();
}

fn packs_of(base: &str) -> Vec<Pack> {
    let mut page = PAGE.lock().unwrap();
    if let Some((_, packs)) = page.packs.as_ref().filter(|(b, _)| b == base) {
        return packs.clone();
    }
    page.packs = Some((base.into(), vec![]));
    let base = base.to_string();
    std::thread::spawn(move || {
        let packs = crate::updater::block_on(bb::packs(&base));
        PAGE.lock().unwrap().packs = Some((base, packs));
        crate::wake();
    });
    vec![]
}

fn remove(id: String, ids: Vec<String>, label: String, tone: Tone, cx: &mut Context<Client>) -> impl IntoElement + use<> {
    ui::button(gpui::SharedString::from(id), tone, Size::XSmall).child(ui::lift(label)).on_release(cx.listener(move |this, _, _, cx| {
        let _ = this.commands.send(Command::RemoveBrowserBackgrounds(ids.clone()));
        cx.notify();
    }))
}

const WIDE: f32 = 176.0;

fn tile(view: &Shared, b: &Background, cx: &mut Context<Client>) -> AnyElement {
    let url = view.file_url(&b.file_id, false);
    let picture = url.as_deref().and_then(|u| crate::images::cache().get(u));
    let art = crate::images::revealing(url.as_deref(), picture, &b.palette, Some((16, 9)), |i| i.absolute().inset_0().size_full().object_fit(gpui::ObjectFit::Cover).rounded(px(t::radius_md())));
    let ids = vec![b.id.clone()];
    let name = if b.name.is_empty() { tr("Picture").to_string() } else { b.name.clone() };
    div()
        .flex()
        .flex_col()
        .gap_1()
        .w(px(WIDE))
        .child(
            div().relative().w_full().h(px(WIDE * 9.0 / 16.0)).rounded(px(t::radius_md())).overflow_hidden().bg(rgb(t::NEUTRAL_3)).children(art).child(
                div()
                    .id(gpui::SharedString::from(format!("background-remove-{}", b.id)))
                    .role(gpui::Role::Button)
                    .aria_label(trf!("Remove {name}", name = &name))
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
                    .child(icons::icon(icons::X_BOLD, 12.0, 0xffffff))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        let _ = this.commands.send(Command::RemoveBrowserBackgrounds(ids.clone()));
                        cx.notify();
                    })),
            ),
        )
        .child(div().truncate().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(name))
        .into_any_element()
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let muted = |text: &'static str| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text);
    let page = div().flex().flex_col().w_full().gap_4();
    if !view.browser.available {
        return page.child(muted(tr("This server doesn\u{2019}t have the shared browser."))).into_any_element();
    }
    let (base, token) = (view.http_base(), view.token.clone());
    let packs = packs_of(&base);
    let (left, fetching) = {
        let p = PAGE.lock().unwrap();
        (p.left, p.fetching.clone())
    };
    let mut buttons = div().flex().flex_wrap().items_center().gap_2().child({
        let (base, token) = (base.clone(), token.clone());
        ui::button("backgrounds-choose", Tone::Primary, Size::Small).child(ui::lift(tr("Add pictures"))).on_release(cx.listener(move |_, _, _, cx| choose(base.clone(), token.clone(), cx)))
    });
    for pack in packs {
        let (base, token, id) = (base.clone(), token.clone(), pack.id.clone());
        let mb = format!("{:.0}", pack.bytes as f64 / 1e6);
        buttons = buttons.child(ui::button(gpui::SharedString::from(format!("backgrounds-pack-{}", pack.id)), Tone::Neutral, Size::Small).child(ui::lift(trf!("Add {name} ({mb} MB)", name = &pack.name, mb = mb))).on_release(cx.listener(move |_, _, _, cx| {
            if PAGE.lock().unwrap().fetching.is_none() {
                fetch(id.clone(), base.clone(), token.clone(), cx);
            }
            cx.notify();
        })));
    }
    let doing = match (left, &fetching) {
        (0, None) => None,
        (0, Some(_)) => Some(tr("Getting the pictures\u{2026}").to_string()),
        (n, _) => Some(trn!(n, "{count} file left", "{count} files left")),
    };
    let have = view.backgrounds.len();
    page.child(muted(tr("The pictures behind a new tab in the shared browser. Everyone on the server gets the same ones.")))
        .child(buttons.children(doing.map(|text| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).child(text))))
        .when(have == 0, |d| d.child(muted(tr("None yet, so the app shows the ones it comes with."))))
        .children(bb::groups(&view.backgrounds).into_iter().map(|(group, list)| {
            let name = if group.is_empty() { tr("Other pictures").to_string() } else { group.to_string() };
            let ids: Vec<String> = list.iter().map(|b| b.id.clone()).collect();
            let head = div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(FontWeight::MEDIUM).text_color(rgb(t::TEXT)).child(name))
                .child(div().flex_1().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(list.len().to_string()))
                .child(remove(format!("backgrounds-remove-{group}"), ids, tr("Remove all").into(), Tone::Ghost, cx));
            div().flex().flex_col().gap_2().child(head).child(div().flex().flex_wrap().gap_3().children(list.into_iter().map(|b| tile(view, b, cx))))
        }))
        .into_any_element()
}
