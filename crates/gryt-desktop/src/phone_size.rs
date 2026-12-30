use gpui::{div, prelude::*, px, relative, AnyElement, Context, MouseButton};
use gryt_core::lang::tr;
use gryt_core::sidebar::{Kind, Row};
use gryt_core::trf;

use crate::theme::{self as t, rgb};
use crate::ui::Release;
use crate::{icons, pages, ui, ChannelRow, Client, Panel, RailItem, Shared};

// What the phone app draws at a phone's width, for a window that narrow. Sizes are the phone's.
const BAR_HEIGHT: f32 = 60.0;
const BAR_INSET: f32 = 21.0;
const DRAWER: f32 = 0.74;
// The top of every tab, so nothing moves when you switch between them.
pub const HEADER: f32 = 60.0;
pub const TAB_SPACE: f32 = BAR_HEIGHT + BAR_INSET + 20.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Drawer {
    Servers,
    Members,
}

impl Shared {
    // The list a chat or a channel slides over is what's showing.
    pub fn phone_list(&self) -> bool {
        if self.panel == Panel::Messages { self.tiny_list() } else { self.tiny() && (self.tiny_home || self.open.is_none()) }
    }
}

impl Client {
    pub fn phone_back(&self) {
        if self.shared.lock().expect("ui state").panel == Panel::Messages {
            return self.back_to_tiny_list();
        }
        self.shared.lock().expect("ui state").tiny_home = true;
    }

    pub fn phone_drawer(&self, to: Option<Drawer>) {
        self.shared.lock().expect("ui state").tiny_drawer = to;
    }

    fn phone_server(&mut self, host: &str) {
        self.phone_drawer(None);
        if let Some(ix) = self.servers.iter().position(|s| s.host == host) {
            self.leave_dms();
            self.switch_to(ix);
            self.leave_dms();
            self.shared.lock().expect("ui state").tiny_home = true;
        }
    }
}

fn weight(d: gpui::Div, bold: bool) -> gpui::Div {
    if bold { d.font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD) } else { d.font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM) }
}

fn clipped() -> gpui::Div {
    div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap()
}

pub fn round_face(id: &'static str, label: &'static str, glyph: &'static str, size: f32) -> crate::fade::Fade {
    crate::fade::fill(div().id(id).role(gpui::Role::Button).aria_label(label), rgb(t::NEUTRAL_4), rgb(t::NEUTRAL_6))
        .flex()
        .flex_none()
        .size(px(40.0))
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .child(icons::icon(glyph, size, t::TEXT))
}

pub fn round(id: &'static str, label: &'static str, glyph: &'static str, size: f32, press: impl Fn(&mut Client) + 'static, cx: &mut Context<Client>) -> AnyElement {
    round_face(id, label, glyph, size)
        .on_release(cx.listener(move |this, _, _, cx| {
            press(this);
            cx.notify();
        }))
        .into_any_element()
}

pub fn back(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    view.tiny().then(|| round("tiny-back", tr("Back"), icons::CARET_LEFT_BOLD, 20.0, |c| c.phone_back(), cx))
}

fn server_icon(host: &str, name: &str, size: f32) -> gpui::Img {
    let icon = crate::server_icon_for(host).unwrap_or_else(|| crate::owls::for_server(name));
    gpui::img(icon).flex_none().size(px(size)).rounded(px(t::radius_md().min(size * 0.3))).object_fit(gpui::ObjectFit::Cover)
}

pub fn channel_face(view: &Shared) -> AnyElement {
    server_icon(&view.host, &view.server, 32.0).into_any_element()
}

static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn note(on: bool) {
    ON.store(on, std::sync::atomic::Ordering::Relaxed);
}

// For what's drawn without the window's state at hand.
pub fn on() -> bool {
    ON.load(std::sync::atomic::Ordering::Relaxed)
}

const TAB_MS: f32 = 300.0;
const TABS: f32 = 4.0;

// Where the tabs are sliding from and to, as places along the bar, and since when.
thread_local!(static SLIDE: std::cell::Cell<(f32, usize, usize, i64)> = const { std::cell::Cell::new((0.0, 0, 0, 0)) });

fn tab(view: &Shared) -> usize {
    if crate::inbox::is_open() { 2 } else if crate::you::is_open() { 3 } else { usize::from(view.panel == Panel::Messages) }
}

fn tab_place((start, _, to, since): (f32, usize, usize, i64), now: i64) -> f32 {
    let p = if gryt_core::spring::reduced() { 1.0 } else { ((now - since) as f32 / TAB_MS).clamp(0.0, 1.0) };
    start + (to as f32 - start) * t::cubic_bezier(0.0, 0.0, 0.58, 1.0, p)
}

// With the tabs out of sight there's nothing to slide from.
pub fn rest_tabs(view: &Shared) {
    let at = tab(view);
    SLIDE.set((at as f32, at, at, 0));
}

// The four tabs lie side by side, so picking one slides there from the one before. `server` stands in for the channels.
pub fn tabs(view: &Shared, c: &Client, dms_waiting: usize, server: Option<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    let to = tab(view);
    let now = crate::now_ms();
    let was = SLIDE.get();
    if was.2 != to {
        SLIDE.set((tab_place(was, now), was.2, to, now));
    }
    let from = SLIDE.get().1;
    let at = tab_place(SLIDE.get(), now);
    let left = ((to as f32 - at) / (to as f32 - from as f32)).clamp(0.0, 1.0);
    if at != to as f32 {
        crate::ANIMATE_UNTIL.fetch_max(now + 50, std::sync::atomic::Ordering::Relaxed);
    }
    let mut server = server;
    let mut page = |n: usize, cx: &mut Context<Client>| match n {
        0 => server.take().unwrap_or_else(|| server_page(view, cx)),
        1 => crate::dm_space::column(view, cx),
        2 => crate::inbox::page(view, &c.servers, TAB_SPACE, cx),
        _ => crate::you::page(view, &c.settings_search, TAB_SPACE, cx),
    };
    let body = div().relative().flex().flex_1().min_w(px(0.0)).h_full().overflow_hidden().bg(rgb(t::BG));
    let body = if from == to || at == to as f32 {
        body.child(page(to, cx))
    } else {
        let side = if to > from { 1.0 } else { -1.0 };
        let layer = |x: f32| div().absolute().top_0().bottom_0().w_full().flex().left(relative(x));
        body.child(layer(side * (left - 1.0)).child(page(from, cx))).child(layer(side * left).child(page(to, cx)))
    };
    body.child(tab_bar(view, at, dms_waiting, cx)).into_any_element()
}

pub fn leave_own_pages() {
    crate::inbox::show(false, &[]);
    crate::you::show(false);
}

fn count(icon: impl IntoElement, waiting: usize) -> gpui::Div {
    div().relative().child(icon).children((waiting > 0).then(|| div().absolute().top(px(-7.0)).left(px(12.0)).child(ui::badge(waiting, false))))
}

fn tab_bar(view: &Shared, at: f32, dms_waiting: usize, cx: &mut Context<Client>) -> AnyElement {
    let [server, messages, notices, you] = [0, 1, 2, 3].map(|n| tab(view) == n);
    let unseen = crate::inbox::unseen();
    let slot = |id: &'static str, label: String, on: bool| {
        div().id(id).role(gpui::Role::Tab).aria_label(label).aria_selected(on).relative().flex().flex_1().h_full().items_center().justify_center().cursor_pointer()
    };
    let icon = |on: bool, line: &'static str, fill: &'static str| icons::icon(if on { fill } else { line }, 21.0, if on { t::ACCENT_11 } else { t::TEXT });
    let me = view.members.iter().find(|m| m.id == view.me);
    let picture = view.avatar_url(&view.me).and_then(|url| crate::images::cache().get(&url));
    let waiting = if dms_waiting > 0 { trf!("Messages, {count} unread", count = dms_waiting) } else { tr("Messages").into() };
    ui::frosted(div().absolute().left(px(BAR_INSET)).right(px(BAR_INSET)).bottom(px(BAR_INSET)).h(px(BAR_HEIGHT)).rounded_full(), t::NEUTRAL_3, 0.7)
        .flex()
        .occlude()
        .border_1()
        .border_color(rgb(t::BORDER))
        .shadow_lg()
        .child(div().absolute().top_0().bottom_0().left(relative(at / TABS)).w(relative(1.0 / TABS)).p(px(6.0)).child(div().size_full().rounded_full().bg(t::rgba(t::NEUTRAL_A4))))
        .child(slot("tab-server", tr("Server").into(), server).child(icon(server, icons::HOUSE_LINE, icons::HOUSE_LINE_FILL)).on_release(cx.listener(move |this, _, _, cx| {
            if server {
                this.phone_drawer(Some(Drawer::Servers));
            } else {
                leave_own_pages();
                this.leave_dms();
                this.shared.lock().expect("ui state").tiny_home = true;
            }
            cx.notify();
        })))
        .child(
            slot("tab-messages", waiting, messages)
                .child(count(icon(messages, icons::CHAT_TEARDROP_TEXT, icons::CHAT_TEARDROP_TEXT_FILL), dms_waiting))
                .on_release(cx.listener(move |this, _, _, cx| {
                    if !messages {
                        leave_own_pages();
                        this.shared.lock().expect("ui state").panel = Panel::Messages;
                        this.back_to_tiny_list();
                    }
                    cx.notify();
                })),
        )
        .child(
            slot("tab-notices", if unseen > 0 { trf!("Notifications, {count} new", count = unseen) } else { tr("Notifications").into() }, notices)
                .child(count(icon(notices, icons::BELL, icons::BELL_FILL), unseen))
                .on_release(cx.listener(|this, _, _, cx| {
                    let servers = this.shared.lock().expect("ui state").rail_servers.clone();
                    crate::you::show(false);
                    crate::inbox::show(true, &servers);
                    cx.notify();
                })),
        )
        .child(slot("tab-you", tr("You").into(), you).child(ui::avatar_for(me.map_or("", |m| &m.name), view.worn_of(&view.me), picture, 25.0)).on_release(cx.listener(|_, _, _, cx| {
            crate::inbox::show(false, &[]);
            crate::you::show(true);
            cx.notify();
        })))
        .into_any_element()
}

fn header(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    // The card opens the server's menu, so what sits on it keeps its own press.
    let own = |d: gpui::Div, child: AnyElement| d.relative().flex_none().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(child);
    let lead = div()
        .id("tiny-servers")
        .role(gpui::Role::Button)
        .aria_label(tr("Your servers"))
        .cursor_pointer()
        .child(server_icon(&view.host, &view.server, 44.0).when(view.failed, |i| i.opacity(0.6)))
        .on_release(cx.listener(|this, _, _, cx| {
            this.phone_drawer(Some(Drawer::Servers));
            cx.notify();
        }));
    let members = round("tiny-members", tr("Who\u{2019}s about"), icons::USERS_THREE_BOLD, 20.0, |c| c.phone_drawer(Some(Drawer::Members)), cx);
    let online = trf!("{count} online", count = view.members.iter().filter(|m| m.presence != "offline").count());
    let phone = crate::server_card::Phone { lead: own(div(), lead.into_any_element()).into_any_element(), online, tail: own(div(), members).into_any_element() };
    div().flex().flex_none().px_2().pt_2().pb(px(2.0)).child(crate::server_card::card(view, view.window_width() as f32 - 16.0, Some(phone), cx)).into_any_element()
}

// The server with something other than its channels under it, such as why it can't be reached.
pub fn server_with(view: &Shared, body: AnyElement, cx: &mut Context<Client>) -> AnyElement {
    div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().child(header(view, cx)).child(div().flex().flex_1().min_h(px(0.0)).pb(px(BAR_HEIGHT + BAR_INSET)).child(body)).into_any_element()
}

fn server_page(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let rows = crate::list_rows(view);
    let mut list = div().id("phone-channels").role(gpui::Role::Navigation).aria_label(tr("Channels")).size_full().flex().flex_col().gap(px(10.0)).px_4().pt_4().pb(px(TAB_SPACE)).overflow_y_scroll();
    let mut run: Vec<(&Row, &ChannelRow)> = Vec::new();
    let mut blocks: Vec<AnyElement> = Vec::new();
    for row in &rows {
        if row.item.kind == Kind::Channel {
            let id = row.item.channel_id.as_ref().unwrap_or(&row.item.id);
            let Some(channel) = view.channels.iter().find(|c| c.id == *id) else { continue };
            if run.last().is_some_and(|(last, _)| last.depth != row.depth) {
                blocks.push(card(view, std::mem::take(&mut run), cx));
            }
            run.push((row, channel));
            continue;
        }
        if !run.is_empty() {
            blocks.push(card(view, std::mem::take(&mut run), cx));
        }
        blocks.push(match row.item.kind {
            Kind::Folder => folder(view, row, cx),
            Kind::Spacer => div().flex_none().h(px(row.item.spacer_height.unwrap_or(16).clamp(0, 500) as f32)).into_any_element(),
            _ => separator(row.item.label.as_deref().unwrap_or_default()),
        });
    }
    if !run.is_empty() {
        blocks.push(card(view, run, cx));
    }
    list = list.children(blocks);
    div().flex().flex_col().flex_1().min_w(px(0.0)).h_full().child(header(view, cx)).child(ui::with_bar("phone-channels-bar", list).flex_1()).into_any_element()
}

fn separator(label: &str) -> AnyElement {
    let rule = || div().flex_1().h(px(1.0)).bg(rgb(t::BORDER));
    let line = div().flex().flex_none().items_center().gap_3().py(px(6.0)).child(rule());
    if label.is_empty() {
        return line.into_any_element();
    }
    line.child(div().flex_none().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(crate::emoji::shortcodes(label).into_owned())).child(rule()).into_any_element()
}

fn folder(view: &Shared, row: &Row, cx: &mut Context<Client>) -> AnyElement {
    let id = row.item.id.clone();
    let closed = view.collapsed.contains(&id);
    let label = row.item.label.clone().filter(|l| !l.is_empty()).unwrap_or_else(|| tr("Folder").into());
    let inside: Vec<&String> = view.sidebar.iter().filter(|i| i.parent_item_id.as_deref() == Some(id.as_str())).filter_map(|i| i.channel_id.as_ref()).collect();
    let (unread, mentions) = inside.iter().map(|c| waiting(view, c)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let loud = closed && unread + mentions > 0;
    let menu = label.clone();
    let (item, toggle) = (id.clone(), id);
    div()
        .id(gpui::SharedString::from(format!("phone-folder-{item}")))
        .role(gpui::Role::Button)
        .aria_expanded(!closed)
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(6.0))
        .min_h(px(34.0))
        .cursor_pointer()
        .text_size(px(13.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(if loud { t::TEXT } else { t::MUTED }))
        .child(clipped().child(crate::emoji::shortcodes(&label).into_owned()))
        .child(div().h(px(1.0)).min_w(px(8.0)).flex_1().bg(rgb(t::BORDER)))
        .children((closed && !inside.is_empty()).then(|| inside.len().to_string()))
        .children(gryt_core::unread::indicator(unread, mentions).filter(|_| closed).map(|(n, named)| ui::badge(n, named)))
        .child(icons::icon(if closed { icons::CARET_RIGHT_FILL } else { icons::CARET_DOWN_FILL }, 11.0, t::MUTED))
        .on_release(cx.listener(move |this, _, _, cx| {
            this.toggle_folder(&toggle);
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.open_row_menu(crate::sidebar_menu::Open { at: e.position, item_id: item.clone(), channel_id: None, folder: true, name: menu.clone() });
            cx.notify();
        }))
        .into_any_element()
}

fn waiting(view: &Shared, channel: &str) -> (usize, usize) {
    if crate::notify_prefs::muted(view, channel) {
        return (0, 0);
    }
    let threads: usize = view.thread_unread_in().into_iter().filter(|(c, _)| *c == channel).map(|(_, n)| n).sum();
    (view.unread.get(channel).copied().unwrap_or(0) + threads, view.mentions.get(channel).copied().unwrap_or(0))
}

fn card(view: &Shared, channels: Vec<(&Row, &ChannelRow)>, cx: &mut Context<Client>) -> AnyElement {
    let depth = channels.first().map_or(0, |(r, _)| r.depth);
    let last = channels.len() - 1;
    let rows: Vec<AnyElement> = channels
        .into_iter()
        .enumerate()
        .map(|(i, (row, c))| {
            let mut seats: Vec<AnyElement> = crate::connected_user::seats(&view.roster, &c.id).iter().map(|s| crate::connected_user::row(view, s, &c.id, false, 0.0, cx)).collect();
            seats.extend(crate::browser_tile::row(view, &c.id, cx));
            let line = i < last && seats.is_empty();
            let under = (i < last && !seats.is_empty()).then(|| div().h(px(1.0)).bg(rgb(t::BORDER)));
            div().flex().flex_col().child(channel_row(view, row, c, line, (i == 0, i == last && seats.is_empty()), cx)).when(!seats.is_empty(), |d| d.child(div().pl(px(34.0)).pb_2().children(seats))).children(under).into_any_element()
        })
        .collect();
    surface().when(depth > 0, |d| d.ml(px(14.0))).children(rows).into_any_element()
}

fn surface() -> gpui::Div {
    div().flex().flex_col().flex_none().overflow_hidden().rounded(px(t::radius_lg())).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::NEUTRAL_2))
}

pub fn plate_of(rows: Vec<AnyElement>) -> AnyElement {
    surface().p_1().children(rows).into_any_element()
}

pub fn row(id: impl Into<gpui::SharedString>, icon: &'static str, label: &'static str, press: impl Fn(&mut Client, &mut gpui::Window, &mut Context<Client>) + 'static, cx: &mut Context<Client>) -> crate::fade::Fade {
    crate::fade::fill(div().id(id.into()).role(gpui::Role::Button).aria_label(label), gpui::transparent_black(), rgb(t::NEUTRAL_4))
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py(px(14.0))
        .cursor_pointer()
        .child(icons::icon(icon, 22.0, t::TEXT))
        .child(div().flex_1().min_w(px(0.0)).text_size(px(16.0)).line_height(px(20.0)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).text_color(rgb(t::TEXT)).child(label))
        .on_release(cx.listener(move |this, _, window, cx| {
            press(this, window, cx);
            cx.notify();
        }))
}

pub fn plate(rows: Vec<crate::fade::Fade>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    let rows = rows.into_iter().enumerate().map(|(i, r)| ends(r, i == 0, i == last).when(i < last, |r| r.border_b_1().border_color(rgb(t::BORDER))));
    surface().children(rows).into_any_element()
}

// Clipping doesn't follow the card's corners, so the rows at its ends have them too.
fn ends(row: crate::fade::Fade, first: bool, last: bool) -> crate::fade::Fade {
    row.when(first, |d| d.rounded_t(px(t::radius_lg() - 1.0))).when(last, |d| d.rounded_b(px(t::radius_lg() - 1.0)))
}

fn channel_row(view: &Shared, row: &Row, c: &ChannelRow, line: bool, (first, last): (bool, bool), cx: &mut Context<Client>) -> AnyElement {
    let (unread, mentions) = waiting(view, &c.id);
    let live = view.in_voice.as_deref() == Some(c.id.as_str());
    let locked = c.answers.locked(&c.kind);
    let loud = unread + mentions > 0;
    let colour = if live { t::SUCCESS_11 } else if loud { t::TEXT } else { crate::poster::tint(c).unwrap_or(t::MUTED) };
    let open = c.clone();
    let menu = crate::sidebar_menu::Open { at: Default::default(), item_id: row.item.id.clone(), channel_id: Some(c.id.clone()), folder: false, name: c.name.clone() };
    crate::fade::fill(div().id(gpui::SharedString::from(format!("phone-channel-{}", c.id))).role(gpui::Role::Button).aria_label(c.name.clone()), gpui::transparent_black(), rgb(t::NEUTRAL_4))
        .map(|d| ends(d, first, last))
        .flex()
        .items_center()
        .gap_3()
        .pl(px(14.0))
        .cursor_pointer()
        .when(locked, |d| d.opacity(0.55))
        .child(div().flex().flex_none().items_center().justify_center().size(px(34.0)).rounded(px(11.0)).bg(rgb(t::NEUTRAL_4)).child(if locked { icons::icon(icons::LOCK_SIMPLE_FILL, 17.0, colour) } else { crate::channel_look::glyph(c, 17.0, colour) }))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(52.0))
                .items_center()
                .gap_2()
                .pr(px(14.0))
                .when(line, |d| d.border_b_1().border_color(rgb(t::BORDER)))
                .child(weight(clipped(), loud || live).flex_1().text_size(px(16.0)).text_color(rgb(t::TEXT)).child(crate::chat::channel_name(&c.name, &view.http_base(), false)))
                .children(crate::channel_badges(c))
                .children(gryt_core::unread::indicator(unread, mentions).map(|(n, named)| ui::badge(n, named))),
        )
        .on_release(cx.listener(move |this, _, _, cx| {
            this.pick_channel(&open);
            if open.kind == "voice" && this.shared.lock().expect("ui state").in_voice.as_deref() == Some(open.id.as_str()) {
                this.open_voice_sheet();
            }
            cx.notify();
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.open_row_menu(crate::sidebar_menu::Open { at: e.position, ..menu.clone() });
            cx.notify();
        }))
        .into_any_element()
}

// The servers from the left or the members from the right, over a shade that shuts them.
pub fn drawer(view: &Shared, items: &[RailItem], active: usize, members: impl FnOnce(&mut Context<Client>) -> AnyElement, cx: &mut Context<Client>) -> Option<AnyElement> {
    let on = |d: Drawer| view.tiny() && view.tiny_drawer == Some(d);
    let (left, right) = (pages::slide("tiny-servers", on(Drawer::Servers)), pages::slide("tiny-members", on(Drawer::Members)));
    let p = left.max(right);
    if p <= 0.0 {
        return None;
    }
    if view.tiny_drawer.is_some() {
        crate::confirm_dialog::escape_closes(cx, |c, _, _| c.phone_drawer(None));
    }
    let edge = div().absolute().top_0().bottom_0().w(relative(DRAWER)).flex().occlude().bg(rgb(t::NEUTRAL_2)).border_color(rgb(t::BORDER));
    let panel = if left > 0.0 { edge.left(relative(DRAWER * (left - 1.0))).border_r_1().child(servers(items, active, cx)) } else { edge.right(relative(DRAWER * (right - 1.0))).border_l_1().child(members(cx)) };
    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(div().id("tiny-drawer-shade").absolute().inset_0().occlude().bg(gpui::black().opacity(0.5 * p)).on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.phone_drawer(None);
                cx.notify();
            })))
            .child(panel)
            .into_any_element(),
    )
}

fn servers(items: &[RailItem], active: usize, cx: &mut Context<Client>) -> AnyElement {
    let rows: Vec<AnyElement> = items
        .iter()
        .enumerate()
        .map(|(ix, s)| {
            let on = ix == active;
            let host = s.host.clone();
            crate::fade::fill(div().id(("phone-server", ix as u64)).role(gpui::Role::Button).aria_selected(on), rgb(if on { t::NEUTRAL_4 } else { t::NEUTRAL_2 }), rgb(t::NEUTRAL_4))
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .p_2()
                .rounded(px(t::radius_lg()))
                .cursor_pointer()
                .child(div().flex_none().rounded(px(t::radius_md() + 2.0)).border_2().border_color(if on { rgb(t::TEXT).into() } else { gpui::transparent_black() }).child(server_icon(&s.host, &s.name, 44.0)))
                .child(div().flex().flex_col().flex_1().min_w(px(0.0)).child(weight(clipped(), true).text_size(px(17.0)).text_color(rgb(t::TEXT)).child(s.name.clone())).child(clipped().text_size(px(14.0)).text_color(rgb(t::MUTED)).child(s.host.clone())))
                .children(gryt_core::unread::indicator(s.unread, s.mentions).map(|(n, named)| ui::badge(n, named)))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.phone_server(&host);
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.open_rail_menu(ix, e.position);
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect();
    div()
        .flex()
        .flex_col()
        .size_full()
        .child(div().id("phone-servers").flex().flex_col().flex_1().min_h(px(0.0)).gap_1().px_3().pt_4().overflow_y_scroll().child(weight(div(), true).px_2().pb_3().text_size(px(22.0)).text_color(rgb(t::TEXT)).child(tr("Your servers"))).children(rows))
        .child(
            div().flex_none().px_3().pb_2().child(div().h(px(1.0)).mb_2().bg(rgb(t::BORDER))).child(
                crate::fade::fill(div().id("phone-add-server").role(gpui::Role::Button), rgb(t::NEUTRAL_2), rgb(t::NEUTRAL_4))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py_3()
                    .rounded(px(t::radius_md()))
                    .cursor_pointer()
                    .child(icons::icon(icons::PLUS_REGULAR, 22.0, t::TEXT))
                    .child(weight(div(), false).text_size(px(16.0)).text_color(rgb(t::TEXT)).child(tr("Add a server")))
                    .on_release(cx.listener(|this, _, window, cx| {
                        this.phone_drawer(None);
                        crate::add_server::open(this, window, cx);
                        cx.notify();
                    })),
            ),
        )
        .into_any_element()
}
