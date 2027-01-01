use gryt_core::lang::{msg, tr};
use gryt_core::trf;
use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, Context, Window};
use gryt_core::protocol::{Attachment, Message};
use gryt_core::protocol::events as ev;
use gryt_core::readme::{self as core, Book, Page, Part, Switches};
use gryt_core::session::Command;
use gryt_session::state::{PageEdit, ReadmeMenu};
use serde_json::{json, Value};

use crate::markdown::Kind;
use crate::theme::rgb;
use crate::ui::{Release, Size, Tone};
use crate::{chat, icons, server_pictures as pictures, theme as t, toasts, ui, Client, Shared};

type Field = gpui::Entity<crate::composer::Composer>;

pub struct Fields {
    pub title: Field,
    pub body: Field,
    pub actions: Actions,
    pub draft: Option<Draft>,
}

// A page being edited together: who else is in it, and whether it says something other than what's published.
pub struct Draft {
    pub faces: Vec<(gpui::SharedString, u32, String)>,
    pub differs: bool,
    pub published: (String, String),
}

type Actions = tokio::sync::mpsc::UnboundedSender<crate::debug::Request>;

const READ_W: f32 = 680.0;
const TOC_W: f32 = 190.0;
const EM: f32 = 16.0;
const BANNER_H: f32 = 180.0;
const PANE: &str = "readme-pane";
// Ids of what a page draws, clear of the message list's.
const IX: usize = 20_000;

// The press that closes the menu is also the button's own when it lands there.
static MENU_CLOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

thread_local! {
    static SCROLL: RefCell<(String, gpui::ScrollHandle)> = Default::default();
    static RULES: RefCell<Vec<(Field, Field)>> = const { RefCell::new(Vec::new()) };
    static LISTS: RefCell<std::collections::HashMap<String, &'static str>> = RefCell::new(std::collections::HashMap::new());
}

// drag_list names its lists with static strings, and each readme channel needs its own.
fn page_list(channel_id: &str) -> &'static str {
    LISTS.with(|l| *l.borrow_mut().entry(channel_id.to_string()).or_insert_with(|| Box::leak(format!("readme-pages-{channel_id}").into_boxed_str())))
}

fn rule_rows() -> Vec<(Field, Field)> {
    RULES.with(|r| r.borrow().clone())
}

// What the page will hold: on a rules page the rows are written back in as a numbered list.
fn page_text(body: &Field, rules: bool, cx: &gpui::App) -> String {
    let text = body.read(cx).wire_text();
    if !rules {
        return text;
    }
    let rows: Vec<(String, String)> = rule_rows().iter().map(|(t, d)| (t.read(cx).wire_text(), d.read(cx).wire_text())).collect();
    core::join_rules(&text, &rows)
}

pub fn glyph(page: &Page) -> &'static str {
    if page.is_rules() { icons::LIST_CHECKS_FILL } else { icons::FILE_TEXT_FILL }
}

pub fn may_edit(view: &Shared) -> bool {
    view.can("manage_channels")
}

fn icon_text(id: impl Into<gpui::ElementId>, tone: Tone, icon: &'static str, text: impl Into<gpui::SharedString>) -> crate::fade::Fade {
    let ink = match tone {
        Tone::Primary => t::ON_ACCENT,
        Tone::Danger => t::DANGER_11,
        _ => t::TEXT,
    };
    ui::button(id, tone, Size::Small).gap_2().child(icons::icon(icon, 15.0, ink)).child(ui::lift(text.into()))
}

fn clip(d: gpui::Div) -> gpui::Div {
    d.min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap()
}

fn bold(d: gpui::Div) -> gpui::Div {
    d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD)
}

// Under the channel in the list while it's open, one row a page.
pub fn rows(view: &Shared, channel: &crate::ChannelRow, cx: &mut Context<Client>) -> Option<AnyElement> {
    let book = channel.readme.as_ref()?;
    let here = view.open.as_deref() == Some(channel.id.as_str()) && view.panel != crate::Panel::Messages;
    let edit = may_edit(view);
    let must = view.agree_first.as_ref().map(|g| g.page_id.as_str());
    // The rules page gets its row even alone or from elsewhere, or the badge asking to agree has nowhere to show.
    let gated = must.is_some_and(|m| book.pages.iter().any(|p| p.id == m));
    let open = gated || (here && (book.pages.len() > 1 || edit));
    let ease = |p| t::cubic_bezier(0.4, 0.0, 0.2, 1.0, p);
    crate::reveal::reveal_tween(&format!("readme-{}", channel.id), open, 180.0, ease, 0.0, || page_rows(view, channel, book, here, here || !gated, must, cx))
}

fn page_rows(view: &Shared, channel: &crate::ChannelRow, book: &Book, here: bool, every: bool, must: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    let edit = may_edit(view);
    let picked = view.readme.picked.get(&channel.id).and_then(|p| p.as_deref());
    let writing_new = view.readme.edit.as_ref().is_some_and(|e| e.channel_id == channel.id && e.page_id.is_none());
    let shown = (here && !writing_new).then(|| book.shown(picked)).flatten().and_then(|at| book.pages.get(at)).map(|p| p.id.clone());
    let row = |id: gpui::SharedString, on: bool| {
        crate::fade::fill(div().id(id).role(gpui::Role::Button), if on { rgb(t::NEUTRAL_4) } else { gpui::transparent_black().into() }, rgb(t::NEUTRAL_4))
            .text(rgb(if on { t::TEXT } else { t::MUTED }), rgb(t::TEXT))
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .min_h(px(32.0))
            .px(px(10.0))
            .rounded(px(t::radius_sm()))
            .text_size(px(t::TEXT_SM))
            .cursor_pointer()
    };
    let list = page_list(&channel.id);
    let order: Vec<(String, bool)> = book.pages.iter().map(|p| (p.id.clone(), p.nested)).collect();
    let n = order.len();
    let held = crate::drag_list::held(list);
    let commit = {
        let (channel_id, order) = (channel.id.clone(), order.clone());
        move |this: &mut Client, h: crate::drag_list::Held, cx: &mut Context<Client>| {
            let next = core::drop_page(&order, h.from, h.over, h.side);
            if next != order {
                this.reorder_pages(&channel_id, next);
            }
            cx.notify();
        }
    };
    crate::drag_list::list_with(list, div().id(gpui::SharedString::from(format!("readme-pages-{}", channel.id))), commit, cx)
        .flex()
        .flex_col()
        .gap(px(2.0))
        .w_full()
        .mt_1()
        .ml(px(16.0))
        .pl(px(8.0))
        .pr(px(16.0))
        .border_l_2()
        .border_color(rgb(t::BORDER))
        .children(book.pages.iter().enumerate().filter(|(_, p)| every || must == Some(p.id.as_str())).map(|(ix, p)| {
            let on = shown.as_deref() == Some(p.id.as_str());
            let (channel_id, id) = (channel.id.clone(), p.id.clone());
            let nested = match &held {
                Some(h) if h.from == ix => core::lands_nested(&order, h.from, h.over, h.side),
                _ => p.nested,
            };
            let indent = crate::call_motion::glide(&format!("readme-nest-{}", p.id), if nested { 26.0 } else { 10.0 }, 160.0, crate::now_ms(), |q| t::cubic_bezier(0.0, 0.0, 0.2, 1.0, q));
            let drawn = row(format!("readme-row-{}", p.id).into(), on)
                .pl(px(indent))
                .when(on, |d| d.font_family(t::font_body_semibold()))
                .child(icons::icon(glyph(p), 15.0, if on { t::TEXT } else { t::MUTED }))
                .child(clip(div().flex_1()).child(ui::lift(crate::emoji::shortcodes(&p.title).into_owned())))
                .children((must == Some(p.id.as_str())).then(|| div().flex_none().child(ui::badge(1, true))))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.open_page(&channel_id, Some(id.clone()));
                    cx.notify();
                }))
                .into_any_element();
            let span = core::carried(&order, ix);
            let keys: Vec<String> = order[ix..ix + span].iter().map(|(id, _)| id.clone()).collect();
            crate::drag_list::row_with(list, crate::drag_list::Axis::Y, ix, n, keys, edit, drawn, crate::sidebar_drag::lift, cx)
        }))
        .children((edit && every).then(|| {
            let channel_id = channel.id.clone();
            row(format!("readme-new-{}", channel.id).into(), here && writing_new).child(icons::icon(icons::PLUS_BOLD, 14.0, t::MUTED)).child(ui::lift(tr("New page"))).on_release(cx.listener(move |this, _, window, cx| {
                this.edit_page(&channel_id, None, window, cx);
                cx.notify();
            }))
        }))
        .into_any_element()
}

// Where the message box was, until they've agreed.
pub fn lock(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let gate = view.agree_first.clone()?;
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .w_full()
            .py_2()
            .pl_4()
            .pr_2()
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::ACCENT_3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icons::icon(icons::LIST_CHECKS_FILL, 20.0, t::ACCENT_11))
                    .child(div().font_family(t::font_body_semibold()).text_size(px(t::TEXT_SM)).child(tr("Agree to the rules to write here."))),
            )
            .child(ui::button("readme-read-rules", Tone::Primary, Size::Small).child(ui::lift(tr("Read the rules"))).on_release(cx.listener(move |this, _, _, cx| {
                this.open_page(&gate.channel_id, Some(gate.page_id.clone()));
                cx.notify();
            })))
            .into_any_element(),
    )
}

pub fn pane(view: &Shared, channel: &crate::ChannelRow, book: &Book, fields: &Fields, window: &Window, cx: &mut Context<Client>) -> AnyElement {
    let editing = view.readme.edit.as_ref().filter(|e| e.channel_id == channel.id);
    let picked = view.readme.picked.get(&channel.id).and_then(|p| p.as_deref());
    let at = book.shown(picked);
    let page = at.and_then(|at| book.pages.get(at));
    let width = crate::probe::bounds(PANE).map_or(900.0, |b| f32::from(b.size.width));
    let key = format!("{}:{}:{}", channel.id, page.map_or("", |p| p.id.as_str()), editing.is_some());
    let scroll = SCROLL.with_borrow_mut(|s| {
        if s.0 != key {
            *s = (key, gpui::ScrollHandle::new());
        }
        s.1.clone()
    });
    let body = match (editing, page) {
        (Some(edit), _) => editor(view, edit, fields, width, cx),
        (None, Some(page)) => article(view, channel, book, at.unwrap_or(0), page, width, &scroll, &fields.actions, cx),
        (None, None) if book.pages.is_empty() => empty(view, channel, cx),
        (None, None) => front(view, channel, book, width, f32::from(window.viewport_size().height), cx),
    };
    let header = header(view, channel, book, page, editing, fields.draft.as_ref(), f32::from(window.viewport_size().height), cx);
    chat::card(view.tiny())
        .child(header)
        .children(crate::server_notice::panel(view, cx))
        .child(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .child(crate::probe::probe(PANE))
                .child(div().id("readme-scroll").flex_1().min_h(px(0.0)).overflow_y_scroll().track_scroll(&scroll).child(body))
                .children(ui::scrollbar("readme-bar", &scroll)),
        )
        .into_any_element()
}

fn header(view: &Shared, channel: &crate::ChannelRow, book: &Book, page: Option<&Page>, editing: Option<&PageEdit>, draft: Option<&Draft>, tall: f32, cx: &mut Context<Client>) -> AnyElement {
    let name = crate::emoji::shortcodes(&channel.name).into_owned();
    let id = channel.id.clone();
    let crumb = match editing {
        Some(e) if e.page_id.is_none() => Some(tr("New page").to_string()),
        _ => page.filter(|_| book.has_front()).map(|p| crate::emoji::shortcodes(&p.title).into_owned()),
    };
    let title = |text: String, dim: bool| bold(clip(div())).text_size(px(t::TEXT_LG)).line_height(px(28.0)).text_color(rgb(if dim { t::NEUTRAL_11 } else { t::NEUTRAL_12 })).child(text);
    let back = cx.listener(move |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut Window, cx| {
        this.open_page(&id, None);
        cx.notify();
    });
    let lead = div()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .gap_2()
        .children(crate::phone_size::back(view, cx))
        .child(crate::channel_look::glyph(channel, 18.0, crate::poster::tint(channel).unwrap_or(t::NEUTRAL_11)))
        .map(|d| match crumb {
            Some(at) => d
                .child(div().id("readme-front").flex_none().cursor_pointer().child(title(name, true)).on_release(back))
                .child(icons::icon(icons::CARET_RIGHT_BOLD, 13.0, t::NEUTRAL_10))
                .child(title(at, false)),
            None => d.child(title(name, false)),
        });
    let tools = div().relative().flex().flex_none().items_center().gap_2();
    let tools = match editing {
        _ if !may_edit(view) => tools,
        Some(edit) => tools
            .children(edit.page_id.is_some().then(|| {
                icon_text("readme-delete", Tone::Danger, icons::TRASH_SIMPLE_FILL, tr("Delete page")).on_release(cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").readme.confirm_delete = true;
                    cx.notify();
                }))
            }))
            .children(draft.map(|d| faces(d, view)))
            .children(draft.filter(|d| d.differs).map(|d| {
                let published = d.published.clone();
                icon_text("readme-discard", Tone::Neutral, icons::ARROW_COUNTER_CLOCKWISE_BOLD, tr("Discard changes")).on_release(cx.listener(move |this, _, window, cx| {
                    this.discard_draft(published.clone(), window, cx);
                    cx.notify();
                }))
            }))
            .child(ui::button("readme-cancel", Tone::Neutral, Size::Small).child(ui::lift(if draft.is_some() { tr("Close") } else { tr("Cancel") })).on_release(cx.listener(|this, _, _, cx| {
                this.shared.lock().expect("ui state").readme.edit = None;
                cx.notify();
            })))
            .child(ui::button("readme-save", Tone::Primary, Size::Small).child(ui::lift(if edit.saving { tr("Publishing\u{2026}") } else { tr("Publish") })).on_release(cx.listener(|this, _, _, cx| {
                this.save_page(cx);
                cx.notify();
            }))),
        None => {
            let (channel_id, page_id) = (channel.id.clone(), page.map(|p| p.id.clone()));
            let has = !book.pages.is_empty();
            tools
                .children(has.then(|| {
                    icon_text("readme-settings", Tone::Ghost, icons::SLIDERS_HORIZONTAL_FILL, tr("Page settings")).on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                        if crate::now_ms() - MENU_CLOSED.load(std::sync::atomic::Ordering::Relaxed) < 100 {
                            return;
                        }
                        ui::menu_pressed(e.position);
                        let mut st = this.shared.lock().expect("ui state");
                        st.readme.menu = st.readme.menu.is_none().then_some(ReadmeMenu::Page);
                        drop(st);
                        cx.stop_propagation();
                        cx.notify();
                    }))
                }))
                .children(page.filter(|p| p.draft == Some(true)).map(|_| div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr("Unpublished changes"))))
                .children(page_id.map(|id| {
                    icon_text("readme-edit", Tone::Neutral, icons::PENCIL_SIMPLE_FILL, tr("Edit")).on_release(cx.listener(move |this, _, window, cx| {
                        this.edit_page(&channel_id, Some(&id), window, cx);
                        cx.notify();
                    }))
                }))
                .children(view.readme.menu.filter(|_| has).map(|tab| gpui::deferred(menu(view, channel, book, page, tab, tall, cx)).with_priority(1)))
        }
    };
    div()
        .flex()
        .items_center()
        .gap_2()
        .pb_3()
        .when(!t::cupertino(), |d| d.border_b_1().border_color(rgb(t::NEUTRAL_6)))
        .child(lead)
        .children(crate::chat::server_call_pill(view, cx))
        .child(tools)
        .into_any_element()
}

// The other people editing, ringed in the colour of their cursor.
fn faces(d: &Draft, view: &Shared) -> gpui::AnyElement {
    div()
        .flex()
        .items_center()
        .gap_1()
        .children(d.faces.iter().enumerate().map(|(i, (name, colour, id))| {
            let member = view.members.iter().find(|m| &m.id == id);
            let picture = member.and_then(|m| m.avatar.as_deref()).and_then(|f| view.file_url(f, true)).and_then(|url| crate::images::cache().get(&url));
            div()
                .id(gpui::SharedString::from(format!("readme-face-{i}")))
                .size(px(26.0))
                .flex_none()
                .rounded_full()
                .border_2()
                .border_color(rgb(*colour))
                .flex()
                .items_center()
                .justify_center()
                .child(ui::avatar_for(name, member.and_then(|m| m.worn.as_deref()), picture, 20.0))
                .tooltip(ui::tip(trf!("{name} is editing", name)))
        }))
        .into_any_element()
}

fn switch_row(id: gpui::SharedString, label: String, note: Option<&'static str>, on: bool, flip: impl Fn(&mut Client, bool) + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .id(id.clone())
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .min_h(px(40.0))
        .px_2()
        .rounded(px(t::radius_sm()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w(px(0.0))
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).child(label))
                .children(note.map(|n| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(n))),
        )
        .child(ui::switch(gpui::SharedString::from(format!("{id}-switch")), on))
        .on_release(cx.listener(move |this, _, _, cx| {
            flip(this, !on);
            cx.notify();
        }))
        .into_any_element()
}

fn menu(view: &Shared, channel: &crate::ChannelRow, book: &Book, page: Option<&Page>, tab: ReadmeMenu, tall: f32, cx: &mut Context<Client>) -> AnyElement {
    let tab = if page.is_none() { ReadmeMenu::All } else { tab };
    let name = crate::emoji::shortcodes(&channel.name).into_owned();
    let id = channel.id.clone();
    let mut items: Vec<AnyElement> = Vec::new();
    if page.is_some() {
        items.push(
            div().flex().mb_1().child(ui::toggle_group()
                .children([(ReadmeMenu::Page, tr("This page")), (ReadmeMenu::All, tr("All pages"))].map(|(which, label)| {
                    ui::toggle(gpui::SharedString::from(format!("readme-tab-{label}")), label, tab == which, false).on_release(cx.listener(move |this, _, _, cx| {
                        this.shared.lock().expect("ui state").readme.menu = Some(which);
                        cx.notify();
                    }))
                })))
                .into_any_element(),
        );
    }
    match page.filter(|_| tab == ReadmeMenu::Page) {
        Some(p) => {
            if p.is_rules() {
                let (id, page) = (id.clone(), p.id.clone());
                items.push(switch_row("readme-gate".into(), tr("Agree before writing").into(), Some(tr("New members can only read until they agree")), p.gate, move |this, on| this.set_readme(&id, json!({ "gate": { "pageId": page, "on": on } })), cx));
            }
            for (key, label) in core::PAGE_SWITCHES {
                let on = book.on(Some(p), key);
                let differs = p.own.get(key).is_some_and(|v| *v != book.on(None, key));
                let (id, page, own) = (id.clone(), p.id.clone(), p.own.clone());
                items.push(switch_row(format!("readme-own-{key}").into(), tr(label).into(), differs.then_some(tr("Only on this page")), on, move |this, on| {
                    let mut own = own.clone();
                    own.insert(key.into(), on);
                    this.set_readme(&id, json!({ "own": { page.clone(): own } }));
                }, cx));
                if key == "pic" && on {
                    items.push(banner_tools(view, channel, book, Some(p), cx));
                }
            }
            items.push(crate::sidebar_menu::rule());
            items.push(order_tools(channel, book, p, cx));
            let book = book.clone();
            let page = p.clone();
            items.push(
                ui::button("readme-apply-all", Tone::Neutral, Size::Small)
                    .w_full()
                    .mt_1()
                    .child(ui::lift(trf!("Apply to all pages in {name}", name)))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        let (after, before) = book.apply_to_all(&page);
                        this.set_readme(&id, json!({ "own": after }));
                        this.shared.lock().expect("ui state").readme.menu = None;
                        this.offer_undo(&id, before);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        None => {
            for (key, label) in core::channel_switches() {
                let on = book.on(None, key);
                let (id, defaults) = (id.clone(), book.defaults.clone());
                items.push(switch_row(format!("readme-all-{key}").into(), label.into(), None, on, move |this, on| {
                    let mut defaults = defaults.clone();
                    defaults.insert(key.into(), on);
                    this.set_readme(&id, json!({ "defaults": defaults }));
                }, cx));
                if key == "cover" && on {
                    items.push(banner_tools(view, channel, book, None, cx));
                }
            }
            items.push(div().px_2().pt_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(trf!("Only in {name}. Pages with their own choice keep it.", name)).into_any_element());
        }
    }
    div()
        .id("readme-menu")
        .absolute()
        .top(px(44.0))
        .right_0()
        .w(px(330.0))
        .max_h(px((tall - 120.0).max(240.0)))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .p_2()
        .rounded(px(t::radius_popup()))
        .map(ui::glass)
        .shadow_lg()
        .occlude()
        .text_color(rgb(t::TEXT))
        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
            MENU_CLOSED.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
            this.shared.lock().expect("ui state").readme.menu = None;
            cx.notify();
        }))
        .children(items)
        .into_any_element()
}

fn banner_tools(view: &Shared, channel: &crate::ChannelRow, book: &Book, page: Option<&Page>, cx: &mut Context<Client>) -> AnyElement {
    let own = page.map_or(book.banner.as_ref(), |p| p.banner.as_ref());
    let picked = own.and_then(|b| b.scene.as_deref());
    let uploaded = own.is_some_and(|b| b.file.is_some());
    let tint = pictures::tint(view, &view.overview);
    let (channel_id, page_id) = (channel.id.clone(), page.map(|p| p.id.clone()));
    let set = move |this: &mut Client, value: Value| this.set_readme(&channel_id, json!({ "banner": { "pageId": page_id, "value": value } }));
    let upload = (channel.id.clone(), page.map(|p| p.id.clone()));
    div()
        .flex()
        .flex_col()
        .gap_2()
        .px_2()
        .pb_2()
        .child(div().flex().flex_wrap().gap_2().children(gryt_core::invite_scenes::SCENES.iter().map(|s| {
            let set = set.clone();
            div()
                .id(gpui::SharedString::from(format!("readme-scene-{}", s.name)))
                .w(px(92.0))
                .h(px(55.0))
                .p(px(2.0))
                .rounded(px(t::radius_sm()))
                .border_2()
                .border_color(if picked == Some(s.name) { rgb(t::TEXT) } else { gpui::transparent_black().into() })
                .cursor_pointer()
                .tooltip(ui::tip(tr(s.label)))
                .children(pictures::drawn(s.name, tint, 124).map(|p| gpui::img(p).size_full().rounded(px(t::radius_sm() - 2.0)).object_fit(gpui::ObjectFit::Cover)))
                .on_release(cx.listener(move |this, _, _, cx| {
                    set(this, json!({ "scene": s.name }));
                    cx.notify();
                }))
        })))
        .child(
            div()
                .flex()
                .gap_2()
                .child(icon_text("readme-banner-upload", Tone::Neutral, icons::UPLOAD_SIMPLE_REGULAR, if uploaded { tr("Change") } else { tr("Upload your own") }).on_release(cx.listener(move |this, _, _, cx| this.choose_page_banner(upload.clone(), cx))))
                .children(own.is_some().then(|| {
                    ui::button("readme-banner-remove", Tone::Danger, Size::Small).child(ui::lift(tr("Remove"))).on_release(cx.listener(move |this, _, _, cx| {
                        set(this, Value::Null);
                        cx.notify();
                    }))
                })),
        )
        .into_any_element()
}

fn order_tools(channel: &crate::ChannelRow, book: &Book, page: &Page, cx: &mut Context<Client>) -> AnyElement {
    let at = book.pages.iter().position(|p| p.id == page.id).unwrap_or(0);
    let order: Vec<(String, bool)> = book.pages.iter().map(|p| (p.id.clone(), p.nested)).collect();
    let send = |order: &[(String, bool)]| json!({ "order": order.iter().map(|(id, nested)| json!({ "id": id, "nested": nested })).collect::<Vec<_>>() });
    let moved = |by: isize| {
        let to = at.checked_add_signed(by).filter(|to| *to < order.len())?;
        let mut next = order.clone();
        next.swap(at, to);
        Some(send(&next))
    };
    let button = |id: &'static str, icon: &'static str, label: &'static str, change: Option<Value>, cx: &mut Context<Client>| {
        let channel_id = channel.id.clone();
        change.map(|change| {
            ui::icon_button(id, Tone::Neutral, Size::Small).aria_label(label).tooltip(ui::tip(label)).child(icons::icon(icon, 15.0, t::TEXT)).on_release(cx.listener(move |this, _, _, cx| {
                this.set_readme(&channel_id, change.clone());
                cx.notify();
            }))
        })
    };
    let mut nest = order.clone();
    nest[at].1 = !page.nested;
    let nested = (at > 0).then(|| send(&nest));
    div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py_1()
        .child(div().flex_1().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).child(tr("Place in the list")))
        .children(button("readme-up", icons::ARROW_UP_BOLD, tr("Move up"), moved(-1), cx))
        .children(button("readme-down", icons::ARROW_DOWN_BOLD, tr("Move down"), moved(1), cx))
        .children(button("readme-nest", if page.nested { icons::CARET_LEFT_BOLD } else { icons::CARET_RIGHT_BOLD }, if page.nested { tr("Move out") } else { tr("Put under the page above") }, nested, cx))
        .into_any_element()
}

fn banner(view: &Shared, book: &Book, page: Option<&Page>, height: f32) -> AnyElement {
    let chosen = book.banner_of(page);
    let round = |i: gpui::Img| i.absolute().inset_0().size_full().rounded(px(t::radius_lg())).object_fit(gpui::ObjectFit::Cover);
    let frame = div().relative().w_full().h(px(height)).flex_none().overflow_hidden().rounded(px(t::radius_lg())).bg(rgb(t::NEUTRAL_3));
    if let Some((b, url)) = chosen.and_then(|b| Some((b, view.file_url(b.file.as_deref()?, false)?))) {
        let video = b.mime.as_deref().is_some_and(|m| m.starts_with("video/"));
        let picture = (!video).then(|| crate::images::cache().get(&url)).flatten();
        let size = b.width.zip(b.height).filter(|&(w, h)| w > 0 && h > 0).or(Some((16, 5)));
        return frame
            .children(crate::images::revealing(Some(&url), picture, &b.palette, size, round))
            .when(video, |d| d.child(div().absolute().inset_0().child(crate::member_card::card_video(&url, None, round))))
            .into_any_element();
    }
    let scene = chosen.and_then(|b| b.scene.as_deref()).or(view.overview.invite_scene.as_deref()).unwrap_or(gryt_core::invite_scenes::DEFAULT);
    let picture = pictures::drawn(scene, pictures::tint(view, &view.overview), 900);
    frame.children(picture.map(|p| round(gpui::img(p)))).into_any_element()
}

fn empty(view: &Shared, channel: &crate::ChannelRow, cx: &mut Context<Client>) -> AnyElement {
    let id = channel.id.clone();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_4()
        .pt(px(96.0))
        .child(icons::icon(icons::FILE_TEXT_FILL, 40.0, t::NEUTRAL_8))
        .child(div().text_color(rgb(t::MUTED)).child(tr("There are no pages here yet.")))
        .children(may_edit(view).then(|| {
            icon_text("readme-first", Tone::Primary, icons::PLUS_BOLD, tr("Write the first page")).on_release(cx.listener(move |this, _, window, cx| {
                this.edit_page(&id, None, window, cx);
                cx.notify();
            }))
        }))
        .into_any_element()
}

// 800 wide with 28 around; cards sit two to a row when the panel is wider than 620.
fn front(view: &Shared, channel: &crate::ChannelRow, book: &Book, width: f32, window_h: f32, cx: &mut Context<Client>) -> AnyElement {
    let about = |p: &Page| view.readme.messages.iter().find(|m| m.message_id == p.id).map(|m| words(&core::summary(m.body()), view)).unwrap_or_default();
    let inner = width.min(800.0) - 56.0;
    let card_w = if width > 620.0 { ((inner - 12.0) / 2.0).floor() } else { inner };
    let banner_h = (window_h * 0.26).clamp(150.0, 280.0);
    let cover = book.on(None, "cover");
    div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(800.0))
        .mx_auto()
        .px(px(28.0))
        .pt(px(28.0))
        .pb(px(60.0))
        .children(cover.then(|| div().mb(px(28.0)).child(banner(view, book, None, banner_h))))
        .child(heading(&channel.name, 46.0).line_height(px(55.0)))
        .children((!channel.description.is_empty()).then(|| div().mt_2().max_w(px(653.0)).text_size(px(18.0)).line_height(px(27.0)).text_color(rgb(t::MUTED)).child(crate::emoji::shortcodes(&channel.description).into_owned())))
        .child(div().flex().flex_wrap().gap(px(12.0)).mt(px(28.0)).children(book.pages.iter().map(|p| {
            let (channel_id, id) = (channel.id.clone(), p.id.clone());
            let about = about(p);
            div()
                .id(gpui::SharedString::from(format!("readme-front-{}", p.id)))
                .role(gpui::Role::Button)
                .flex()
                .items_center()
                .gap(px(14.0))
                .w(px(card_w))
                .p_4()
                .rounded(px(16.0))
                .bg(rgb(t::NEUTRAL_4))
                .cursor_pointer()
                .hover(|d| d.bg(rgb(t::NEUTRAL_6)))
                .child(div().flex().flex_none().justify_center().w(px(40.0)).child(icons::icon(glyph(p), 22.0, t::ACCENT_11)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(clip(div()).font_family(t::font_body_semibold()).text_size(px(17.0)).line_height(px(25.5)).text_color(rgb(t::NEUTRAL_12)).child(crate::emoji::shortcodes(&p.title).into_owned()))
                        .children((!about.is_empty()).then(|| clip(div()).text_size(px(14.0)).line_height(px(21.0)).text_color(rgb(t::MUTED)).child(crate::emoji::shortcodes(&about).into_owned()))),
                )
                .child(div().flex_none().w(px(16.0)).child(icons::icon(icons::CARET_RIGHT_BOLD, 16.0, t::MUTED)))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.open_page(&channel_id, Some(id.clone()));
                    cx.notify();
                }))
        })))
        .into_any_element()
}

fn blank() -> Message {
    serde_json::from_value(json!({})).expect("every field has a default")
}

fn words(text: &str, view: &Shared) -> String {
    gryt_core::mentions::plain_text(text, &|id, _| view.channels.iter().find(|c| c.id == id).map(|c| c.name.clone()))
}

fn heading(text: &str, size: f32) -> gpui::Div {
    div().text_size(px(size)).line_height(px(size * 1.15)).font_family(t::font_body_extrabold()).font_weight(gpui::FontWeight::EXTRA_BOLD).text_color(rgb(t::NEUTRAL_12)).child(crate::emoji::shortcodes(text).into_owned())
}

#[allow(clippy::too_many_arguments)]
fn article(view: &Shared, channel: &crate::ChannelRow, book: &Book, at: usize, page: &Page, width: f32, scroll: &gpui::ScrollHandle, actions: &Actions, cx: &mut Context<Client>) -> AnyElement {
    let message = view.readme.messages.iter().find(|m| m.message_id == page.id).cloned();
    let (body, heads) = message.as_ref().map(|m| content(m, page.is_rules(), view, actions, cx)).unwrap_or_default();
    let toc = book.on(Some(page), "toc") && heads.len() > 1 && width > READ_W + TOC_W + 120.0;
    let by = book.on(Some(page), "by").then(|| changed_line(view, page)).flatten();
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .max_w(px(READ_W))
        .children(book.on(Some(page), "pic").then(|| div().mb_6().child(banner(view, book, Some(page), BANNER_H))))
        .child(heading(&page.title, 32.0))
        .children(by.map(|b| div().mt_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(b)))
        .child(div().flex().flex_col().mt_5().children(body))
        .children(agree(view, page, cx))
        .children((book.on(Some(page), "next") && book.pages.len() > 1).then(|| turn(channel, book, at, cx)));
    div()
        .flex()
        .justify_center()
        .gap(px(48.0))
        .px_5()
        .pt_6()
        .pb(px(56.0))
        .child(text)
        .children(toc.then(|| contents(&heads, scroll, cx)))
        .into_any_element()
}

fn changed_line(view: &Shared, page: &Page) -> Option<String> {
    let ms = page.changed_at.as_deref().and_then(gryt_core::protocol::iso_to_ms)?;
    let when = gryt_core::forum::relative_time(ms, crate::now_ms()).unwrap_or_else(|| crate::short_month_date(ms));
    let who = page.changed_by.as_deref().and_then(|id| view.members.iter().find(|m| m.id == id)).map(|m| format!(" by {}", m.name)).unwrap_or_default();
    let when = if when.ends_with(|c: char| c.is_ascii_lowercase()) && when.starts_with(|c: char| c.is_ascii_digit()) { format!("{when} ago") } else { when };
    Some(trf!("Changed {when}{who}", when, who))
}

fn contents(heads: &[String], scroll: &gpui::ScrollHandle, cx: &mut Context<Client>) -> AnyElement {
    let top = f32::from(scroll.bounds().top());
    let past = |i: &usize| crate::probe::bounds(&format!("readme-head-{i}")).is_some_and(|b| f32::from(b.top()) <= top + 90.0);
    let now = (0..heads.len()).rev().find(past).unwrap_or(0);
    div()
        .w(px(TOC_W))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(div().pb_1().px_3().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr("On this page")))
        .children(heads.iter().enumerate().map(|(i, h)| {
            let scroll = scroll.clone();
            div()
                .id(("readme-toc", i))
                .px_3()
                .py_1()
                .border_l_2()
                .border_color(if i == now { rgb(t::ACCENT_11) } else { rgb(t::NEUTRAL_5) })
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(if i == now { t::TEXT } else { t::MUTED }))
                .cursor_pointer()
                .hover(|d| d.text_color(rgb(t::TEXT)))
                .child(h.clone())
                .on_release(cx.listener(move |_, _, _, cx| {
                    if let Some(b) = crate::probe::bounds(&format!("readme-head-{i}")) {
                        let offset = scroll.offset();
                        scroll.set_offset(gpui::point(offset.x, (offset.y - (b.top() - scroll.bounds().top()) + px(16.0)).min(px(0.0))));
                    }
                    cx.notify();
                }))
        }))
        .into_any_element()
}

fn turn(channel: &crate::ChannelRow, book: &Book, at: usize, cx: &mut Context<Client>) -> AnyElement {
    let (before, after) = book.turn(at);
    let name = |to: Option<usize>| crate::emoji::shortcodes(to.and_then(|i| book.pages.get(i)).map_or(channel.name.as_str(), |p| p.title.as_str())).into_owned();
    let go = |to: Option<usize>| {
        let (channel_id, id) = (channel.id.clone(), to.and_then(|i| book.pages.get(i)).map(|p| p.id.clone()));
        move |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut Window, cx: &mut Context<Client>| {
            this.open_page(&channel_id, id.clone());
            cx.notify();
        }
    };
    let last = at + 1 >= book.pages.len();
    div()
        .flex()
        .items_end()
        .justify_between()
        .gap_4()
        .mt(px(48.0))
        .pt_5()
        .border_t_1()
        .border_color(rgb(t::NEUTRAL_5))
        .child(match before {
            Some(to) => div()
                .id("readme-before")
                .flex()
                .items_center()
                .gap_2()
                .min_w(px(0.0))
                .cursor_pointer()
                .text_color(rgb(t::MUTED))
                .hover(|d| d.text_color(rgb(t::TEXT)))
                .child(icons::icon(icons::CARET_LEFT_BOLD, 13.0, t::MUTED))
                .child(clip(div()).child(name(to)))
                .on_release(cx.listener(go(to)))
                .into_any_element(),
            None => div().into_any_element(),
        })
        .child(
            div()
                .id("readme-after")
                .flex()
                .flex_col()
                .items_end()
                .min_w(px(0.0))
                .cursor_pointer()
                .hover(|d| d.text_color(rgb(t::ACCENT_11)))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(if last { tr("Back to") } else { tr("Next") }))
                .child(bold(div().flex().items_center().gap_2().min_w(px(0.0))).text_size(px(20.0)).child(clip(div()).child(name(after))).child(icons::icon(icons::CARET_RIGHT_BOLD, 16.0, t::ACCENT_11)))
                .on_release(cx.listener(go(after))),
        )
        .into_any_element()
}

fn agree(view: &Shared, page: &Page, cx: &mut Context<Client>) -> Option<AnyElement> {
    view.agree_first.as_ref().filter(|g| g.page_id == page.id)?;
    let id = page.id.clone();
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_4()
            .mt_6()
            .p_4()
            .rounded(px(t::radius_lg()))
            .bg(rgb(t::ACCENT_3))
            .child(div().flex_1().min_w(px(200.0)).text_size(px(t::TEXT_SM)).line_height(px(21.0)).child(tr("To use this server, you must agree to the rules.")))
            .child(ui::button("readme-agree", Tone::Primary, Size::Medium).child(ui::lift(tr("I agree"))).on_release(cx.listener(move |this, _, _, cx| {
                let _ = this.commands.send(Command::Readme(ev::README_AGREE, json!({ "pageId": id })));
                cx.notify();
            })))
            .into_any_element(),
    )
}

// A page's text as chat draws it, and the headings on the way.
fn content(m: &Message, rules: bool, view: &Shared, actions: &Actions, cx: &mut Context<Client>) -> (Vec<AnyElement>, Vec<String>) {
    let mut out: Vec<AnyElement> = Vec::new();
    let mut heads: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    let one = |text: Option<String>, file: Option<&Attachment>| {
        let mut one = m.clone();
        (one.text, one.poll) = (text, None);
        one.enriched_attachments = Some(file.into_iter().cloned().collect());
        one
    };
    let gap = |e: AnyElement| div().my_2().child(e).into_any_element();
    for (n, part) in core::parts(m.body(), rules).into_iter().enumerate() {
        let ix = IX + n * 4;
        match part {
            Part::Text(text) => out.extend(text_blocks(&text, m, ix, &mut heads, view, actions, cx)),
            Part::Link(url) => match chat::link_cards(ix, &one(Some(url.clone()), None), false, true, false, view, cx) {
                Some(cards) => out.extend(cards.into_iter().map(gap)),
                None => out.extend(text_blocks(&url, m, ix, &mut heads, view, actions, cx)),
            },
            Part::File(id) => {
                if let Some(f) = m.files().iter().find(|f| f.file_id == id) {
                    out.extend(chat::attachment_elements(ix, &one(None, Some(f)), view, cx).into_iter().map(gap));
                }
                placed.push(id);
            }
            Part::Rules(list) => out.push(rule_list(&list, m, ix, view, actions, cx)),
        }
    }
    let mut rest = one(None, None);
    rest.enriched_attachments = Some(m.files().iter().filter(|f| !placed.contains(&f.file_id)).cloned().collect());
    out.extend(chat::attachment_elements(IX + 4000, &rest, view, cx).into_iter().map(gap));
    out.extend(chat::poll_card(IX + 4001, m, false, view, cx).map(gap));
    (out, heads)
}

fn text_blocks(text: &str, m: &Message, ix: usize, heads: &mut Vec<String>, view: &Shared, actions: &Actions, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let blocks = chat::parsed(text, m, view);
    let gaps = crate::markdown::gaps(&blocks);
    blocks
        .iter()
        .zip(gaps)
        .enumerate()
        .map(|(b, (block, gap))| {
            let head = matches!(block.kind, Kind::Heading(_));
            let drawn = chat::block(ix, b, block, &m.message_id, rgb(t::NEUTRAL_12), chat::imessage::code(), if head { EM * 1.2 } else { EM }, actions, true, cx);
            // The first block after a video or a file has no block above it to keep clear of.
            let gap = if head && (gap > 0.0 || ix > IX) { gap.max(1.6) } else { gap };
            let drawn = if block.kind == Kind::Table { div().flex().child(drawn).into_any_element() } else { drawn };
            let at = head.then(|| {
                heads.push(block.line.text.clone());
                crate::probe::probe(format!("readme-head-{}", heads.len() - 1))
            });
            div().relative().when(gap > 0.0, |d| d.mt(px(EM * gap))).children(at).child(drawn).into_any_element()
        })
        .collect()
}

fn rule_list(list: &[(String, String)], m: &Message, ix: usize, view: &Shared, actions: &Actions, cx: &mut Context<Client>) -> AnyElement {
    let line = |text: &str, at: usize, em: f32, ink: u32, cx: &mut Context<Client>| {
        chat::parsed(text, m, view).iter().enumerate().map(|(b, block)| chat::block(ix, at + b, block, &m.message_id, rgb(ink), chat::imessage::code(), em, actions, true, cx)).collect::<Vec<_>>()
    };
    div()
        .flex()
        .flex_col()
        .my_2()
        .gap(px(12.0))
        .children(list.iter().enumerate().map(|(n, (title, about))| {
            div()
                .flex()
                .items_start()
                .gap(px(14.0))
                .p_4()
                .rounded(px(16.0))
                .bg(rgb(t::NEUTRAL_4))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(40.0))
                        .rounded_full()
                        .bg(rgb(t::ACCENT_5))
                        .font_family(t::font_body_extrabold())
                        .font_weight(gpui::FontWeight::EXTRA_BOLD)
                        .text_size(px(16.5))
                        .text_color(rgb(t::NEUTRAL_12))
                        .child((n + 1).to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .flex_1()
                        .min_w(px(0.0))
                        .children(line(&format!("**{}**", title.replace("**", "")), n * 2 + 1, 17.0, t::NEUTRAL_12, cx))
                        .when(!about.is_empty(), |d| d.children(line(about, n * 2 + 2, 15.0, t::MUTED, cx))),
                )
        }))
        .into_any_element()
}

fn rules_rows(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let rows = rule_rows();
    let mut list = div().flex().flex_col().gap_2();
    for (i, (rule, about)) in rows.iter().enumerate() {
        list = list.child(
            div()
                .flex()
                .gap_3()
                .p_3()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .child(div().w(px(20.0)).pt(px(10.0)).text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(format!("{}", i + 1)))
                .child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w(px(0.0))
                        .child(rule.clone())
                        .child(about.clone())
                        .children(chat::mention_suggestions(about, view, cx)),
                )
                .child(
                    ui::icon_button(gpui::SharedString::from(format!("readme-rule-remove-{i}")), Tone::Neutral, Size::Small)
                        .aria_label(tr("Remove this rule"))
                        .tooltip(ui::tip(tr("Remove this rule")))
                        .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                        .on_release(cx.listener(move |this, _, _, cx| {
                            this.remove_rule(i);
                            cx.notify();
                        })),
                ),
        );
    }
    list.child(div().flex().child(icon_text("readme-rule-add", Tone::Neutral, icons::PLUS_BOLD, tr("Add rule")).on_release(cx.listener(|this, _, window, cx| {
        this.add_rule(window, cx);
        cx.notify();
    }))))
    .into_any_element()
}

fn editor(view: &Shared, edit: &PageEdit, fields: &Fields, width: f32, cx: &mut Context<Client>) -> AnyElement {
    let (title, body) = (&fields.title, &fields.body);
    let wide = width > 940.0;
    let has_poll = edit.poll.is_some();
    let live = body.read(cx).live;
    let mut shown = view.readme.messages.iter().find(|m| Some(&m.message_id) == edit.page_id.as_ref()).cloned().unwrap_or_else(blank);
    shown.conversation_id = edit.channel_id.clone();
    if shown.message_id.is_empty() {
        shown.message_id = "readme-draft".into();
    }
    shown.text = Some(if live { String::new() } else { page_text(body, edit.rules, cx) });
    shown.enriched_attachments = Some(edit.files.clone());
    if edit.poll_changed {
        shown.poll = edit.poll.as_ref().and_then(gryt_core::polls::preview);
    }
    let kinds = fields.draft.is_none().then(|| ui::toggle_group()).map(|g| g.children([(false, tr("Page")), (true, tr("Rules"))].map(|(rules, label)| {
        ui::toggle(gpui::SharedString::from(format!("readme-kind-{label}")), label, edit.rules == rules, false).on_release(cx.listener(move |this, _, window, cx| {
            this.set_page_kind(rules, window, cx);
            cx.notify();
        }))
    })));
    let modes = ui::toggle_group().children([(true, tr("Live")), (false, tr("Markdown"))].map(|(on, label)| {
        let body = body.clone();
        ui::toggle(gpui::SharedString::from(format!("readme-mode-{label}")), label, live == on, false).on_release(cx.listener(move |_, _, window, cx| {
            body.update(cx, |b, cx| {
                b.live = on;
                cx.notify();
            });
            let focus = body.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            cx.notify();
        }))
    }));
    let insert = |id: &'static str, icon: &'static str, label: &'static str, text: &'static str, cx: &mut Context<Client>| {
        let body = body.clone();
        ui::icon_button(id, Tone::Neutral, Size::Small).aria_label(label).tooltip(ui::tip(label)).child(icons::icon(icon, 16.0, t::TEXT)).on_release(cx.listener(move |_, _, window, cx| {
            body.update(cx, |b, cx| b.start_line(text, window, cx));
            let focus = body.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            cx.notify();
        }))
    };
    let (text, selection) = { let b = body.read(cx); (b.text().to_string(), b.selection()) };
    let group = |g: usize| div().flex().items_center().gap(px(2.0)).when(g > 0, |d| d.pl(px(6.0)).border_l_1().border_color(rgb(t::NEUTRAL_6)));
    let mut formats = div().flex().flex_wrap().items_center().gap(px(6.0));
    for (g, formats_in) in gryt_core::format_bar::GROUPS.iter().enumerate() {
        let mut row = group(g);
        for format in formats_in.iter().copied() {
            let on = gryt_core::format_bar::active(&text, selection.clone(), format);
            let body = body.clone();
            row = row.child(
                ui::icon_button(gpui::SharedString::from(format!("readme-fmt-{}", format.label())), Tone::Neutral, Size::Small)
                    .aria_label(format.label())
                    .tooltip(ui::tip(format.label()))
                    .when(on, |d| d.bg(crate::theme::rgba(0x9184ff34)))
                    .child(icons::icon(chat::format_icon(format), 16.0, if on { t::ACCENT_11 } else { t::TEXT }))
                    .on_release(cx.listener(move |_, _, window, cx| {
                        body.update(cx, |b, cx| b.format(format, window, cx));
                        let focus = body.read(cx).focus_handle.clone();
                        window.focus(&focus, cx);
                        cx.notify();
                    })),
            );
        }
        formats = formats.child(row);
    }
    formats = formats.child(
        group(4)
            .child(insert("readme-code", icons::CODE_BLOCK_BOLD, tr("Code block"), "```\n\n```", cx))
            .child(insert("readme-table", icons::TABLE_BOLD, tr("Table"), tr("| Column | Column |\n| --- | --- |\n| | |"), cx))
            .child(insert("readme-rule", icons::MINUS_BOLD, tr("Divider"), "---\n", cx)),
    );
    let tools = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(icon_text("readme-file", Tone::Neutral, icons::PLUS_BOLD, tr("Add a file")).on_release(cx.listener(|this, _, _, cx| this.choose_page_files(cx))))
        .child(icon_text("readme-poll", if has_poll { Tone::Danger } else { Tone::Neutral }, icons::CHART_BAR_FILL, if has_poll { tr("Remove the poll") } else { tr("Poll") }).on_release(cx.listener(move |this, _, window, cx| {
            if has_poll {
                if let Some(e) = &mut this.shared.lock().expect("ui state").readme.edit {
                    (e.poll, e.poll_changed) = (None, true);
                }
            } else {
                this.open_poll(window, cx);
            }
            cx.notify();
        })))
        .children((edit.uploading > 0).then(|| div().flex().items_center().gap_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(ui::spinner("readme-upload", 16.0)).child(tr("Uploading\u{2026}"))));
    let write = div()
        .flex()
        .flex_col()
        .gap_4()
        .flex_1()
        .min_w(px(0.0))
        .children(kinds.map(|k| div().flex().child(k)))
        .child(div().flex().items_center().gap_3().child(div().flex_1().min_w(px(0.0)).child(title.clone())).child(div().flex_none().child(modes)))
        .child(formats)
        .child(
            div()
                .relative()
                .child(body.clone())
                .children(chat::emoji_suggestions(body, cx))
                .children(chat::mention_suggestions(body, view, cx)),
        )
        .children(edit.rules.then(|| rules_rows(view, cx)))
        .child(tools);
    let (drawn, _) = content(&shown, edit.rules, view, &fields.actions, cx);
    if live {
        return div()
            .flex()
            .flex_col()
            .gap_4()
            .px_4()
            .pt_5()
            .pb(px(48.0))
            .max_w(px(READ_W + 32.0))
            .on_action(cx.listener(|this, _: &crate::composer::Undo, window, cx| this.draft_history(false, window, cx)))
            .on_action(cx.listener(|this, _: &crate::composer::Redo, window, cx| this.draft_history(true, window, cx)))
            .child(write)
            .children((!drawn.is_empty()).then(|| div().flex().flex_col().children(drawn)))
            .into_any_element();
    }
    let name = title.read(cx).text().trim().to_string();
    let preview = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .overflow_hidden()
        .when(wide, |d| d.pl_6().border_l_1().border_color(rgb(t::NEUTRAL_5)))
        .when(!wide, |d| d.pt_5().border_t_1().border_color(rgb(t::NEUTRAL_5)))
        .children((!name.is_empty()).then(|| heading(&name, 32.0)))
        .child(div().flex().flex_col().mt_4().children(drawn));
    div()
        .flex()
        .when(!wide, |d| d.flex_col())
        .items_start()
        .gap_6()
        .px_4()
        .pt_5()
        .pb(px(48.0))
        .on_action(cx.listener(|this, _: &crate::composer::Undo, window, cx| this.draft_history(false, window, cx)))
        .on_action(cx.listener(|this, _: &crate::composer::Redo, window, cx| this.draft_history(true, window, cx)))
        .child(write.when(!wide, |d| d.w_full()))
        .child(preview.when(!wide, |d| d.w_full()))
        .into_any_element()
}

pub fn delete_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let edit = view.readme.edit.clone().filter(|_| view.readme.confirm_delete)?;
    let title = view.book(&edit.channel_id)?.pages.iter().find(|p| Some(&p.id) == edit.page_id.as_ref())?.title.clone();
    let on_confirm = cx.listener(move |this, _, _, cx| {
        let _ = this.commands.send(Command::Readme(ev::README_DELETE, json!({ "channelId": edit.channel_id, "pageId": edit.page_id })));
        let mut st = this.shared.lock().expect("ui state");
        (st.readme.confirm_delete, st.readme.edit) = (false, None);
        st.readme.picked.insert(edit.channel_id.clone(), None);
        drop(st);
        cx.notify();
    });
    let on_cancel = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").readme.confirm_delete = false;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("readme-delete-confirm", tr("Delete this page?"), tr("Delete"), Box::new(on_confirm), Box::new(on_cancel));
    c.description = Some(div().child(trf!("\u{201c}{title}\u{201d} and its files are deleted for good.", title)).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

impl Client {
    // readme open|edit <page number>, front, new, title|body|file|banner <text>, rules, save, menu page|all|off, set <json>, agree
    pub fn debug_readme(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (verb, rest) = what.split_once(' ').unwrap_or((what, ""));
        let Some((channel, pages)) = ({
            let st = self.shared.lock().expect("ui state");
            let here = st.open.clone().filter(|id| st.book(id).is_some()).or_else(|| st.channels.iter().find(|c| c.readme.is_some()).map(|c| c.id.clone()));
            here.map(|id| (id.clone(), st.book(&id).map(|b| b.pages.iter().map(|p| p.id.clone()).collect::<Vec<_>>()).unwrap_or_default()))
        }) else { return };
        let page = rest.parse::<usize>().ok().and_then(|n| pages.get(n).cloned());
        match verb {
            "open" => self.open_page(&channel, page),
            "front" => self.open_page(&channel, None),
            "edit" => self.edit_page(&channel, page.as_deref(), window, cx),
            "new" => self.edit_page(&channel, None, window, cx),
            "title" => self.readme_title.update(cx, |f, cx| f.set_text(rest.to_string(), window, cx)),
            "body" => self.readme_body.update(cx, |f, cx| f.set_text(rest.replace("\\n", "\n"), window, cx)),
            "file" => self.readme_body.update(cx, |f, cx| f.stage(vec![rest.into()], cx)),
            "banner" => {
                let at = self.shared.lock().expect("ui state").readme.picked.get(&channel).cloned().flatten();
                self.send_page_banner((channel, at), rest.into());
            }
            "rules" => self.shared.lock().expect("ui state").readme.edit.iter_mut().for_each(|e| e.rules = true),
            "save" => self.save_page(cx),
            "menu" => self.shared.lock().expect("ui state").readme.menu = match rest { "page" => Some(ReadmeMenu::Page), "all" => Some(ReadmeMenu::All), _ => None },
            "set" => if let Ok(change) = serde_json::from_str(rest) { self.set_readme(&channel, change) },
            "agree" => { let _ = self.commands.send(Command::Readme(ev::README_AGREE, json!({ "pageId": page }))); }
            _ => {}
        }
        cx.notify();
    }

    pub fn open_page(&mut self, channel_id: &str, page: Option<String>) {
        let away = {
            let mut st = self.shared.lock().expect("ui state");
            st.readme.picked.insert(channel_id.to_string(), page);
            (st.readme.edit, st.readme.menu) = (None, None);
            st.open.as_deref() != Some(channel_id) || st.panel == crate::Panel::Messages
        };
        if away {
            let _ = self.actions.send(crate::debug::Request::Open(channel_id.to_string()));
        }
    }

    // Files picked, dropped or pasted into the page, and the ones that finished going up.
    pub fn page_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(marks) = self.shared.lock().expect("ui state").readme.edit.as_mut().map(|e| std::mem::take(&mut e.marks)) else { return };
        let staged = self.readme_body.update(cx, |b, cx| {
            marks.iter().for_each(|m| b.start_line(&format!("{m}\n"), window, cx));
            std::mem::take(&mut b.staged)
        });
        if !staged.is_empty() {
            crate::attach_upload::to_page(&self.shared, staged);
        }
    }

    pub fn load_pages(&self, channel_id: &str) {
        let _ = self.commands.send(Command::Readme(ev::README_GET, json!({ "channelId": channel_id })));
    }

    // Shown in the new order at once, so the list doesn't jump back while the server answers.
    fn reorder_pages(&self, channel_id: &str, order: Vec<(String, bool)>) {
        let mut st = self.shared.lock().expect("ui state");
        if let Some(book) = st.channels.iter_mut().find(|c| c.id == channel_id).and_then(|c| c.readme.as_mut()) {
            let mut pages = std::mem::take(&mut book.pages);
            for (id, nested) in &order {
                if let Some(at) = pages.iter().position(|p| p.id == *id) {
                    let mut page = pages.remove(at);
                    page.nested = *nested;
                    book.pages.push(page);
                }
            }
            book.pages.append(&mut pages);
        }
        drop(st);
        self.set_readme(channel_id, json!({ "order": order.iter().map(|(id, nested)| json!({ "id": id, "nested": nested })).collect::<Vec<_>>() }));
    }

    pub fn set_readme(&self, channel_id: &str, mut change: Value) {
        change["channelId"] = channel_id.into();
        let _ = self.commands.send(Command::Readme(ev::README_SET, change));
    }

    fn offer_undo(&self, channel_id: &str, before: std::collections::BTreeMap<String, Switches>) {
        let mut toast = toasts::line("readme-all", tr("Every page has the same settings now."), toasts::Tone::Good, crate::now_ms());
        toast.until = crate::now_ms() + 10_000;
        toast.action = Some((tr("Undo").into(), toasts::Action::UndoReadme { channel_id: channel_id.to_string(), own: before }));
        toasts::push(&mut self.shared.lock().expect("ui state"), toast);
    }

    pub fn edit_page(&mut self, channel_id: &str, page_id: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let (title, text, together) = {
            let mut st = self.shared.lock().expect("ui state");
            let page = page_id.and_then(|id| st.book(channel_id)?.pages.iter().find(|p| p.id == id).cloned());
            let message = page_id.and_then(|id| st.readme.messages.iter().find(|m| m.message_id == id).cloned());
            // Saving without the text it came with would empty the page.
            if page_id.is_some() && message.is_none() {
                return self.load_pages(channel_id);
            }
            let message = message.unwrap_or_else(blank);
            st.readme.edit = Some(PageEdit {
                channel_id: channel_id.to_string(),
                page_id: page_id.map(str::to_string),
                rules: page.as_ref().is_some_and(Page::is_rules),
                files: message.files().to_vec(),
                poll: message.poll.is_some().then_some(Value::Null),
                ..Default::default()
            });
            st.readme.menu = None;
            if let Some(id) = page_id {
                st.readme.picked.insert(channel_id.to_string(), Some(id.to_string()));
            }
            let together = page.as_ref().is_some_and(|p| p.draft.is_some());
            (page.map(|p| p.title).unwrap_or_default(), message.body().to_string(), together)
        };
        if self.shared.lock().expect("ui state").open.as_deref() != Some(channel_id) {
            let edit = self.shared.lock().expect("ui state").readme.edit.clone();
            self.open_page(channel_id, page_id.map(str::to_string));
            self.shared.lock().expect("ui state").readme.edit = edit;
        }
        self.readme_title.update(cx, |f, cx| f.set_text(title, window, cx));
        let rules = self.shared.lock().expect("ui state").readme.edit.as_ref().is_some_and(|e| e.rules);
        self.load_page_text(&text, rules, window, cx);
        let focus = if page_id.is_some() { &self.readme_body } else { &self.readme_title }.read(cx).focus_handle.clone();
        window.focus(&focus, cx);
        match page_id.filter(|_| together && !rules) {
            Some(id) => self.join_draft(channel_id, id, cx),
            None => self.end_draft(cx),
        }
    }

    pub fn draft_info(&self, view: &Shared, cx: &gpui::App) -> Option<Draft> {
        let c = self.readme_collab.as_ref().filter(|c| c.ready())?;
        let text = view.readme.messages.iter().find(|m| m.message_id == c.page_id).map(|m| m.body().to_string()).unwrap_or_default();
        let title = view.book(&c.channel_id).and_then(|b| b.pages.iter().find(|p| p.id == c.page_id)).map(|p| p.title.clone()).unwrap_or_default();
        Some(Draft { faces: c.faces(), differs: self.draft_differs(&text, &title, cx), published: (title, text) })
    }

    pub(crate) fn channel_names(&self) -> std::collections::HashMap<String, String> {
        self.shared.lock().expect("ui state").channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect()
    }

    fn set_page_kind(&mut self, rules: bool, window: &mut Window, cx: &mut Context<Self>) {
        let was = self.shared.lock().expect("ui state").readme.edit.as_ref().is_some_and(|e| e.rules);
        if was == rules {
            return;
        }
        let text = page_text(&self.readme_body, was, cx);
        if let Some(e) = &mut self.shared.lock().expect("ui state").readme.edit {
            e.rules = rules;
        }
        self.load_page_text(&text, rules, window, cx);
    }

    // A rules page opens as rows, with whatever else it says left in the text box above them.
    fn load_page_text(&mut self, text: &str, rules: bool, window: &mut Window, cx: &mut Context<Self>) {
        let names = self.channel_names();
        let name = |id: &str| names.get(id).cloned();
        let (intro, list) = if rules { core::split_rules(text) } else { (text.to_string(), Vec::new()) };
        self.readme_body.update(cx, |f, cx| {
            f.min_rows = if rules { 3 } else { 18 };
            f.set_text_with_mentions(&intro, &name, window, cx);
        });
        let mut rows: Vec<(Field, Field)> = list.iter().map(|(t, d)| self.rule_row(t, d, &name, window, cx)).collect();
        if rules && rows.is_empty() {
            rows.push(self.rule_row("", "", &name, window, cx));
        }
        RULES.with(|r| *r.borrow_mut() = rows);
    }

    fn rule_row(&self, title: &str, about: &str, name: &dyn Fn(&str) -> Option<String>, window: &mut Window, cx: &mut Context<Self>) -> (Field, Field) {
        let (a, b) = (self.target.clone(), self.target.clone());
        let rule = cx.new(move |cx| {
            let mut f = crate::composer::Composer::field(cx, a, msg("Rule").english());
            f.max_utf16 = Some(120);
            f
        });
        let description = cx.new(move |cx| crate::composer::Composer::field(cx, b, msg("Description, if it needs one").english()));
        rule.update(cx, |f, cx| f.set_text_with_mentions(title, name, window, cx));
        description.update(cx, |f, cx| f.set_text_with_mentions(about, name, window, cx));
        (rule, description)
    }

    fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.rule_row("", "", &|_| None, window, cx);
        let focus = row.0.read(cx).focus_handle.clone();
        RULES.with(|r| r.borrow_mut().push(row));
        window.focus(&focus, cx);
    }

    fn remove_rule(&mut self, at: usize) {
        RULES.with(|r| {
            let mut rows = r.borrow_mut();
            if at < rows.len() {
                rows.remove(at);
            }
        });
    }

    pub fn save_page(&mut self, cx: &mut Context<Self>) {
        let title = self.readme_title.read(cx).text().trim().to_string();
        let rules = self.shared.lock().expect("ui state").readme.edit.as_ref().is_some_and(|e| e.rules);
        let text = page_text(&self.readme_body, rules, cx);
        let mut st = self.shared.lock().expect("ui state");
        let refuse = |st: &mut Shared, why: &str| toasts::push(st, toasts::line("readme", why, toasts::Tone::Bad, crate::now_ms()));
        let Some(edit) = st.readme.edit.clone().filter(|e| !e.saving) else { return };
        if title.is_empty() {
            return refuse(&mut st, tr("Give the page a title first."));
        }
        if edit.uploading > 0 {
            return refuse(&mut st, tr("Wait until the files are uploaded."));
        }
        let used = core::files_in(&text);
        // Files from before marks existed, or sent by another app, sit after the text and stay.
        let had: Vec<String> = edit.page_id.as_ref().and_then(|id| st.readme.messages.iter().find(|m| m.message_id == *id)).map(|m| {
            let marked = core::files_in(m.body());
            m.files().iter().map(|f| f.file_id.clone()).filter(|f| !marked.contains(f)).collect()
        }).unwrap_or_default();
        let files: Vec<String> = edit.files.iter().map(|f| f.file_id.clone()).filter(|f| used.contains(f) || had.contains(f)).collect();
        let mut page = json!({ "channelId": edit.channel_id, "id": edit.page_id, "title": title, "kind": if edit.rules { "rules" } else { "page" }, "text": text, "attachments": files });
        if edit.poll_changed {
            page["poll"] = edit.poll.clone().unwrap_or(Value::Null);
        }
        if let Some(e) = &mut st.readme.edit {
            e.saving = true;
        }
        let _ = self.commands.send(Command::Readme(ev::README_SAVE, page));
    }

    fn choose_page_files(&self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        let body = self.readme_body.clone();
        cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = body.update(cx, |c, cx| c.stage(paths, cx));
        })
        .detach();
    }

    fn choose_page_banner(&self, at: (String, Option<String>), cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, _| this.send_page_banner(at, path));
        })
        .detach();
    }

    pub fn send_page_banner(&self, (channel_id, page_id): (String, Option<String>), path: std::path::PathBuf) {
        crate::attach_upload::picture(&self.shared, path, {
            let commands = self.commands.clone();
            move |file| {
                if let Some(file) = file {
                    let _ = commands.send(Command::Readme(ev::README_SET, json!({ "channelId": channel_id, "banner": { "pageId": page_id, "value": { "file": file } } })));
                }
            }
        });
    }
}
