use gryt_core::lang::msg;
use gpui::{div, img, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb};

use gryt_core::dm::{conversation_title, Conversation, Participant};
use gryt_core::dm_info as info;

use gryt_core::lang::tr;

use crate::side_fold::{edge, hovered, Side};
use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

pub const PANEL_WIDTH: f32 = 336.0;

const CARD_FACE: f32 = 48.0;
const GROUP_FACE: f32 = 72.0;

const FILE_GAP: f32 = 6.0;

pub fn panel(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let open = view.dm_open.as_deref()?;
    let entry = crate::dm_feeds::store()
        .all()
        .into_iter()
        .find(|e| e.conversation.conversation_id == open)?;
    let c = entry.conversation;
    Some(if c.is_group() {
        group_panel(view, &c, cx)
    } else {
        person_panel(view, &c, cx)
    })
}

static DRAWER_CLOSED: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub fn toggle(st: &mut Shared) {
    if !fits(st) {
        // The press that reached this button already shut the drawer as a press outside it.
        if crate::now_ms() - DRAWER_CLOSED.load(std::sync::atomic::Ordering::Relaxed) >= 100 {
            let now = crate::now_ms();
            if st.dm_info_drawer.open() && !st.dm_search { st.dm_info_drawer.shut(now) } else { st.dm_info_drawer.show(now) }
        }
    } else {
        st.dm_info_shut = !st.dm_info_shut && !st.dm_search;
    }
    st.dm_search = false;
    st.dm_full_card = false;
}

pub fn fits(view: &Shared) -> bool {
    let chat = view.window_width() as f32 - view.middle_left() - 16.0;
    gryt_core::narrow_layout::side_panel_fits(chat - PANEL_WIDTH - 16.0)
}

pub fn drawer_amount(view: &Shared) -> f32 {
    let shown = view.panel == crate::Panel::Messages && !view.tiny() && !fits(view);
    if shown { view.dm_info_drawer.drawer(crate::now_ms()) } else { 0.0 }
}

pub fn slot(view: &Shared, cx: &mut Context<Client>) -> (AnyElement, Option<AnyElement>) {
    // Losing room shrinks the panel out of the row rather than dropping it, and getting room back grows it in.
    let open = fits(view) && !view.dm_info_shut;
    let a = crate::chat_motion::follow("dm-info", open, gryt_core::spring::PANEL);
    if !open && a <= 0.0 {
        if !fits(view) {
            let placeholder = div()
                .id("dm-info-edge")
                .relative()
                .flex_none()
                .h_full()
                .ml(px(-16.0))
                .child(crate::probe::probe("dm-info-drawer"))
                .when(!view.tiny(), |d| d.child(edge(Side::Info, tr("Conversation info"), false, cx).absolute().top_0().left_0().on_hover(hovered(Side::Info, cx))))
                .into_any_element();
            return (placeholder, drawer(view, cx));
        }
        // A zero-width clip still lets the card's edge pixel through, so a shut panel draws nothing.
        return (div().flex_none().ml(px(-16.0)).into_any_element(), None);
    }
    let slot = match panel(view, cx) {
        Some(panel) => div()
            .flex()
            .flex_none()
            .h_full()
            .overflow_hidden()
            .w(px(PANEL_WIDTH * a))
            .ml(px(-16.0 * (1.0 - a)))
            .child(div().flex().flex_none().h_full().w(px(PANEL_WIDTH)).when(!open, |d| d.occlude()).child(panel))
            .into_any_element(),
        None => div().into_any_element(),
    };
    (slot, None)
}

fn drawer(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let a = drawer_amount(view);
    if a <= 0.0 {
        return None;
    }
    let at = crate::probe::bounds("dm-info-drawer")?;
    let panel = panel(view, cx)?;
    let x = at.right() - px(PANEL_WIDTH - 16.0 * (1.0 - a));
    let shut = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
        DRAWER_CLOSED.store(crate::now_ms(), std::sync::atomic::Ordering::Relaxed);
        this.shared.lock().expect("ui state").dm_info_drawer.shut(crate::now_ms());
        cx.notify();
    });
    let drawer = crate::side_fold::drawer_box(at.size.height, PANEL_WIDTH, a, panel).id("dm-info-drawer-box").on_hover(hovered(Side::Info, cx)).on_mouse_down_out(shut);
    Some(gpui::anchored().position(gpui::point(x, at.top())).child(drawer).into_any_element())
}

fn aside() -> gpui::Stateful<gpui::Div> {
    crate::phone_pages::column(div(), PANEL_WIDTH).id("dm-info").overflow_y_scroll().bg(rgb(t::NEUTRAL_2))
}

fn phone_header(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    view.tiny().then(|| crate::pages::header("dm-info-back", tr("Conversation info"), |c, _, _| crate::phone_pages::close(c), cx))
}

fn person_panel(view: &Shared, c: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let themes = |cx: &mut Context<Client>| {
        let back = |_: &mut Client, _: &mut gpui::Window, _: &mut Context<Client>| crate::dm_theme_sheet::close();
        aside().id("dm-info-themes").gap_3().p_2().child(crate::pages::header("dm-theme-back", tr(crate::dm_theme_sheet::TITLE), back, cx)).child(crate::dm_theme_sheet::sheet(c, cx)).into_any_element()
    };
    let p = crate::pages::slide("dm-themes", crate::dm_theme_sheet::is_open(&c.conversation_id));
    crate::pages::over(p, |cx| person_info(view, c, cx), themes, cx)
}

fn person_info(view: &Shared, c: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let who = c.other.clone().unwrap_or_default();
    let member = view.members.iter().find(|m| m.id == who.server_user_id).cloned();
    let name = member
        .as_ref()
        .map(|m| m.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| who.nickname.clone());
    let conversation_id = c.conversation_id.clone();

    aside()
        .gap_3()
        .p_2()
        .children(phone_header(view, cx))
        .child(match member {
            Some(m) if view.dm_full_card => div()
                .flex_none()
                .children(crate::member_card::draw_inline(view, &m, cx))
                .into_any_element(),
            Some(m) => div().flex_none().child(mini_card(view, &m, cx)).into_any_element(),
            None => no_member_header(view, &who, &name).into_any_element(),
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .px(px(6.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .children(friend_options(view, &who.server_user_id, &name, cx))
                        .child(option(
                            "dm-info-search",
                            icons::MAGNIFYING_GLASS_BOLD,
                            tr(info::SEARCH_LABEL),
                            None,
                            true,
                            cx,
                        ))
                        .child(option(
                            "dm-info-import",
                            icons::ARCHIVE_FILL,
                            tr(info::IMPORT_LABEL),
                            None,
                            true,
                            cx,
                        ))
                        .child(option(
                            "dm-info-codes",
                            icons::SHIELD_CHECK_FILL,
                            tr(info::CODES_LABEL),
                            crate::compare_codes::code(view, &who.server_user_id).and_then(|(_, at)| at).map(|_| tr(info::CODES_COMPARED).to_string()),
                            true,
                            cx,
                        ))
                        .children(view.dm_reencrypt.map(|(done, total)| {
                            option(
                                "dm-info-reencrypt",
                                icons::LOCK_FILL,
                                tr(info::ENCRYPTING_LABEL),
                                Some(info::encrypting_detail(done, total)),
                                false,
                                cx,
                            )
                        }))
                        .children(c.theme.is_some().then(|| crate::dm_theme_sheet::row(c, cx))),
                )
                .children(crate::discord_import::card(view, cx))
                .children(pinned(view, cx))
                .child(shared_files(view, PANEL_WIDTH - 16.0 - 12.0, cx)),
        )
        .child(
            div()
                .id("dm-info-hide")
                .mt_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .mx_2()
                .px_1()
                .py_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::NEUTRAL_11))
                .hover(|d| d.text_color(rgb(t::TEXT)))
                .child(icons::icon(icons::EYE_SLASH_FILL, 16.0, t::NEUTRAL_11))
                .child(tr(info::HIDE_LABEL))
                .on_release(
                    cx.listener(move |this, _, _, cx| {
                        this.hide_dm(&conversation_id);
                        cx.notify();
                    }),
                ),
        )
        .into_any_element()
}

fn no_member_header(view: &Shared, who: &Participant, name: &str) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(px(20.0))
        .bg(rgb(t::mix(t::ACCENT_9, t::NEUTRAL_3, 0.22)))
        .child(disc(view, &who.server_user_id, name, who.avatar_worn.as_deref(), 48.0))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .text_size(px(17.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(emoji::shortcodes(name).to_string()),
        )
}

fn mini_card(view: &Shared, m: &crate::Row, cx: &mut Context<Client>) -> AnyElement {
    let layers = crate::member_card::row_layers(m, "dm-mini-card", true, t::radius_lg() - 1.0);
    crate::member_card::on_card(m, true, || mini_card_on(view, m, layers, cx))
}

fn mini_card_on(view: &Shared, m: &crate::Row, layers: Vec<AnyElement>, cx: &mut Context<Client>) -> AnyElement {
    let label = t::presence_label(&m.presence).to_string();
    let where_line = info::where_line(Some(&label), m.activity.as_deref());
    div()
        .flex()
        .flex_col()
        .w_full()
        .overflow_hidden()
        .rounded(px(t::radius_lg()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .pt(px(10.0))
                .pr(px(14.0))
                .pb(px(10.0))
                .pl(px(10.0))
                .relative()
                .children(layers)
                .child(face_with_dot(view, m))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.0))
                                .text_size(px(17.0))
                                .font_family(t::font_body_semibold())
                                .font_weight(gpui::FontWeight::EXTRA_BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(emoji::shortcodes(&m.name).to_string()),
                                )
                                .children(m.tag.clone().map(|tag| {
                                    div()
                                        .flex_none()
                                        .text_size(px(t::TEXT_XS))
                                        .font_weight(gpui::FontWeight::NORMAL)
                                        .text_color(rgb(t::MUTED))
                                        .child(tag)
                                })),
                        )
                        .child(
                            div()
                                .overflow_hidden()
                                .text_ellipsis()
                                .text_size(px(12.5))
                                .text_color(rgb(t::ink(t::presence_colour(&m.presence))))
                                .child(if where_line.is_empty() { label } else { where_line }),
                        ),
                )
                .child(
                    div()
                        .id("dm-info-full-card")
                        .flex_none()
                        .cursor_pointer()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::TEXT))
                        .underline()
                        .child(tr(info::FULL_CARD_LABEL))
                        .on_release(
                            cx.listener(|this, _, _, cx| {
                                this.shared.lock().expect("ui state").dm_full_card = true;
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

fn face_with_dot(view: &Shared, m: &crate::Row) -> AnyElement {
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc(view, &m.id, &m.name, m.worn.as_deref(), CARD_FACE))
        .child(
            div()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .p(px(2.0))
                .rounded_full()
                .bg(rgb(t::SURFACE))
                .child(
                    div()
                        .size(px(13.0))
                        .rounded(px(6.5))
                        .bg(rgb(t::presence_colour(&m.presence))),
                ),
        )
        .into_any_element()
}

fn disc(view: &Shared, id: &str, name: &str, worn: Option<&str>, size: f32) -> AnyElement {
    let still = crate::owls::designed_for(name, worn).or_else(|| view.avatar_url(id).and_then(|url| images::cache().get(&url)));
    if let Some(face) = view.members.iter().find(|m| m.id == id).and_then(|row| crate::member_card::moving_face(view, row, still.clone())) {
        return div().flex_none().size(px(size)).child(face).into_any_element();
    }
    match still {
        Some(image) => img(image)
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(size))
            .rounded(px(size / 2.0))
            .bg(rgb(t::tile_colour(id)))
            .text_size(px(size * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(name))
            .into_any_element(),
    }
}

fn heading(title: &str, detail: Option<String>) -> AnyElement {
    div()
        .flex()
        .items_baseline()
        .px(px(2.0))
        .child(
            div()
                .text_size(px(13.0))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(t::NEUTRAL_11))
                .child(title.to_string()),
        )
        .children(detail.map(|d| {
            div()
                .ml_auto()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(d)
        }))
        .into_any_element()
}

fn friend_options(view: &Shared, id: &str, name: &str, cx: &mut Context<Client>) -> Vec<AnyElement> {
    if view.host.is_empty() || id.is_empty() {
        return Vec::new();
    }
    gryt_core::friend_button::steps(crate::friend_button::state_of(&view.host, id), name)
        .into_iter()
        .map(|step| {
            let (host, id) = (view.host.clone(), id.to_string());
            option_row(match step.action { "decline" => "dm-info-friend-no", _ => "dm-info-friend" }, crate::friend_button::glyph(step.icon), step.label, None, true)
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.friend_step(&host, &id, &step);
                    cx.notify();
                }))
                .into_any_element()
        })
        .collect()
}

fn option(
    id: &'static str,
    icon: &'static str,
    label: &str,
    detail: Option<String>,
    enabled: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let what = label.to_string();
    option_row(id, icon, label, detail, enabled)
        .when(enabled, |d| {
            d.on_release(
                cx.listener(move |this, _, _, cx| {
                    if what == tr(info::IMPORT_LABEL) {
                        this.open_discord_dialog();
                    } else if what == tr(info::CODES_LABEL) {
                        let (peer, name) = {
                            let st = this.shared.lock().expect("ui state");
                            (crate::chat::dm_peer(&st), crate::chat::open_dm_title(&st))
                        };
                        if let (Some(peer), Some(name)) = (peer, name) {
                            crate::compare_codes::open(this, &peer, &name);
                        }
                    } else {
                        crate::search_panel::toggle_dm(this);
                    }
                    cx.notify();
                }),
            )
        })
        .into_any_element()
}

fn option_row(id: &'static str, icon: &'static str, label: &str, detail: Option<String>, enabled: bool) -> gpui::Stateful<gpui::Div> {
    div()
        .flex()
        .w_full()
        .items_center()
        .gap(px(10.0))
        .h(px(38.0))
        .px(px(10.0))
        .rounded(px(t::radius_full()))
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::NEUTRAL_11))
        .when(!enabled, |d| d.opacity(0.5))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|h| h.bg(rgb(t::NEUTRAL_3)).text_color(rgb(t::TEXT)))
        })
        .child(icons::icon(icon, 16.0, t::MUTED))
        .child(div().flex_1().min_w(px(0.0)).child(label.to_string()))
        .children(detail.map(|d| {
            div()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(d)
        }))
        .id(id)
}

fn pinned(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let list = &view.dm_message_pins;
    if list.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading(msg("Pinned").english(), Some(list.len().to_string())))
            .children(
                list.iter()
                    .take(info::PINNED_SHOWN)
                    .map(|m| {
                        let id = m.message_id.clone();
                        div()
                            .id(gpui::SharedString::from(format!("dm-pin-{id}")))
                            .overflow_hidden()
                            .text_ellipsis()
                            .rounded(px(t::radius_md()))
                            .bg(rgb(t::NEUTRAL_3))
                            .px(px(10.0))
                            .py_2()
                            .cursor_pointer()
                            .text_size(px(13.0))
                            .text_color(rgb(t::TEXT))
                            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                            .child(
                                emoji::shortcodes(info::pinned_text(m.text.as_deref()))
                                    .to_string(),
                            )
                            .on_release(
                                cx.listener(move |this, _, _, cx| {
                                    this.jump_to_message(&id);
                                    cx.notify();
                                }),
                            )
                    })
                    .collect::<Vec<_>>(),
            )
            .into_any_element(),
    )
}

fn shared_files(view: &Shared, room: f32, cx: &mut Context<Client>) -> AnyElement {
    let shared: Vec<(String, gryt_core::protocol::Attachment)> =
        crate::open_dm_rows(view).iter().rev().flat_map(|m| m.files().iter().map(|f| (m.message_id.clone(), f.clone()))).collect();
    let files: Vec<gryt_core::protocol::Attachment> = shared.iter().map(|(_, f)| f.clone()).collect();
    let is_media = |f: &gryt_core::protocol::Attachment| f.is_image() || f.mime.as_deref().is_some_and(|m| m.starts_with("video/"));
    let media: Vec<String> = shared.iter().rev().filter(|(_, f)| is_media(f)).map(|(_, f)| f.file_id.clone()).collect();
    let cell = ((room - FILE_GAP * 2.0) / 3.0).floor();
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(heading(
            msg("Shared files").english(),
            Some(info::shared_files_detail(files.len())),
        ))
        .child(if files.is_empty() {
            div()
                .px(px(2.0))
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(tr(info::NO_FILES))
                .into_any_element()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(FILE_GAP))
                .children(shared.iter().take(info::THUMBS).map(|(message_id, f)| {
                    let picture = f.is_image().then(|| view.file_url(&f.file_id, false)).flatten().and_then(|url| crate::images::cache().get(&url));
                    let (file_id, message_id) = (f.file_id.clone(), message_id.clone());
                    let video = f.mime.as_deref().is_some_and(|m| m.starts_with("video/"));
                    let shown = media.iter().position(|id| *id == file_id).map(|at| (media.clone(), at));
                    let jump = message_id.clone();
                    let cell_div = div()
                        .id(gpui::SharedString::from(format!("dm-shared-{file_id}")))
                        .cursor_pointer()
                        .on_release(cx.listener(move |this, _, _, cx| {
                            match &shown {
                                Some((list, at)) => this.open_lightbox(list.clone(), *at),
                                None => this.jump_to_message(&jump),
                            }
                            cx.notify();
                        }))
                        .on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.open_go_to_menu(e.position, &message_id, file_id.clone());
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(cell))
                        .overflow_hidden()
                        .rounded(px(t::radius_md()))
                        .bg(rgb(t::NEUTRAL_4));
                    match picture {
                        Some(image) => cell_div.child(gpui::img(image).size_full().rounded(px(t::radius_md())).object_fit(gpui::ObjectFit::Cover)),
                        None => cell_div.child(icons::icon(if video { icons::PLAY_FILL } else { icons::FILE_FILL }, 20.0, t::ACCENT_11)),
                    }
                }))
                .into_any_element()
        })
        .into_any_element()
}

fn group_panel(view: &Shared, c: &Conversation, cx: &mut Context<Client>) -> AnyElement {
    let named = conversation_title(c);
    aside()
        .gap_5()
        .px_4()
        .pb_2()
        .pt_5()
        .children(phone_header(view, cx))
        .child(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .items_center()
                .gap_2()
                .child(crate::group_face::face(view, c, GROUP_FACE))
                .child(
                    div()
                        .text_size(px(20.0))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&named).to_string()),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(rgb(t::MUTED))
                        .child(tr(info::GROUP_NOTE)),
                )
                .child(
                    ui::button("dm-info-edit-group", ui::Tone::Neutral, ui::Size::Small)
                        .flex_none()
                        .child(crate::ui::lift(tr(info::EDIT_GROUP_LABEL)))
                        .on_release(
                            cx.listener({
                                let id = c.conversation_id.clone();
                                move |this, _, _, cx| {
                                    this.open_group_dialog(&id);
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading(
                    msg("Members").english(),
                    Some(info::members_detail(c.members.len())),
                ))
                .children(
                    c.members
                        .iter()
                        .map(|p| member_row(view, p))
                        .collect::<Vec<_>>(),
                )
                .child(
                    div()
                        .id("dm-info-add")
                        .flex()
                        .items_center()
                        .gap_2()
                        .px(px(2.0))
                        .py(px(6.0))
                        .cursor_pointer()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::ink(t::ACCENT_LIGHT)))
                        .hover(|d| d.text_color(rgb(t::TEXT)))
                        .child(icons::icon(icons::PLUS_REGULAR, 16.0, t::ACCENT_LIGHT))
                        .child(tr(info::ADD_LABEL))
                        .on_release(
                            cx.listener({
                                let id = c.conversation_id.clone();
                                move |this, _, _, cx| {
                                    this.open_group_dialog(&id);
                                    cx.notify();
                                }
                            }),
                        ),
                ),
        )
        .child(shared_files(view, PANEL_WIDTH - 32.0, cx))
        .child(
            div()
                .id("dm-info-leave")
                .mt_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_1()
                .py_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::DANGER_11))
                .hover(|d| d.opacity(0.8))
                .child(icons::icon(icons::DOOR_OPEN_BOLD, 16.0, t::DANGER))
                .child(tr(info::LEAVE_LABEL))
                .on_release(
                    cx.listener({
                        let id = c.conversation_id.clone();
                        move |this, _, _, cx| {
                            this.ask_leave_group(&id);
                            cx.notify();
                        }
                    }),
                ),
        )
        .into_any_element()
}

fn member_row(view: &Shared, p: &Participant) -> AnyElement {
    let m = view.members.iter().find(|r| r.id == p.server_user_id);
    let presence = m.map(|r| r.presence.clone());
    let name = m
        .map(|r| r.name.clone())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| p.nickname.clone());
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(2.0))
        .py(px(6.0))
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .child(disc(view, &p.server_user_id, &name, p.avatar_worn.as_deref(), 32.0))
                .children(presence.clone().map(|s| {
                    div()
                        .absolute()
                        .right(px(-1.0))
                        .bottom(px(-1.0))
                        .p(px(2.0))
                        .rounded_full()
                        .bg(rgb(t::NEUTRAL_2))
                        .child(
                            div()
                                .size(px(9.0))
                                .rounded(px(4.5))
                                .bg(rgb(t::presence_colour(&s))),
                        )
                })),
        )
        .child(
            div()
                .overflow_hidden()
                .text_ellipsis()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child(emoji::shortcodes(&name).to_string()),
        )
        .children(presence.map(|s| {
            div()
                .ml_auto()
                .flex_none()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::ink(t::presence_colour(&s))))
                .child(t::presence_label(&s).to_string())
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_button_shuts_the_panel_and_brings_it_back_and_search_gives_way_to_it() {
        let mut st = crate::Shared::default();
        super::toggle(&mut st);
        assert!(st.dm_info_shut);
        super::toggle(&mut st);
        assert!(!st.dm_info_shut);
        st.dm_search = true;
        super::toggle(&mut st);
        assert!((!st.dm_info_shut, st.dm_search) == (true, false), "with search open it shows the panel and closes the search");
    }
}
