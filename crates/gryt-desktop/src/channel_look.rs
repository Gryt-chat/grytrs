use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::sync::atomic::Ordering;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::channel_poster as cp;
use gryt_core::role_order::PRESETS;
use gryt_core::session::Command;
use serde_json::{json, Value};

use crate::sidebar_edit::Menu;
use crate::theme::{self as t, rgb};
use crate::{icons, ui, ChannelRow, Client, Shared};

pub const ICON_SEARCH: Msg = msg("Search icons, like robot or megaphone");
const ICONS_SHOWN: usize = 60;
const ICON_ROW: f32 = 36.0;

// The colour the pattern swatches keep while the picker is dragged, so they aren't re-derived and re-drawn per move.
static SWATCH_COLOUR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

// The icon somebody picked, or the one for the channel's kind.
pub fn glyph(c: &ChannelRow, size: f32, colour: u32) -> AnyElement {
    icons::phosphor(c.icon.unwrap_or_else(|| default_glyph(c)), size, colour)
}

fn default_glyph(c: &ChannelRow) -> &'static str {
    gryt_core::channel_kind::from_fields(Some(&c.kind), c.layout.as_deref(), c.automated).icon()
}

// None is the default icon, offered while nothing is typed.
fn icon_options(query: &str) -> Vec<Option<&'static str>> {
    let found = gryt_core::card_icons::search(query, ICONS_SHOWN).into_iter().map(Some);
    query.trim().is_empty().then_some(None).into_iter().chain(found).collect()
}

fn icon_label(icon: Option<&str>) -> String {
    let Some(name) = icon else { return tr("Default").into() };
    let words = name.replace('-', " ");
    let mut letters = words.chars();
    letters.next().map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

fn pick_icon(this: &mut Client, icon: Option<&'static str>) {
    let mut st = this.shared.lock().expect("ui state");
    st.edit_icon = icon;
    st.edit_menu = None;
}

fn icon_picker(view: &Shared, channel: Option<&ChannelRow>, search: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    let open = view.edit_menu == Some(Menu::Icon);
    let drawn = |icon: Option<&'static str>, default: &'static str| icons::phosphor(icon.unwrap_or(default), 18.0, t::TEXT);
    let default = channel.map_or(gryt_core::channel_kind::Kind::Chat.icon(), default_glyph);
    let field = search.clone();
    let button = div()
        .id("look-icon")
        .role(gpui::Role::Button)
        .aria_label(trf!("Icon: {icon}", icon = icon_label(view.edit_icon)))
        .aria_expanded(open)
        .flex()
        .w_full()
        .items_center()
        .gap_2()
        .min_h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .cursor_pointer()
        .hover(|d| d.border_color(rgb(t::ACCENT_LIGHT)))
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .text_color(rgb(t::TEXT))
        .child(drawn(view.edit_icon, default))
        .child(div().flex_1().min_w(px(0.0)).truncate().child(ui::lift(icon_label(view.edit_icon))))
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
            if !open {
                ui::menu_pressed(e.position);
                field.update(cx, |f, cx| f.clear(window, cx));
                window.focus(&field.read(cx).focus_handle.clone(), cx);
                this.shared.lock().expect("ui state").edit_icon_at = 0;
            }
            this.open_edit_menu(Menu::Icon, !open);
            cx.notify();
        }));
    let mut wrap = div().relative().w_full().child(button);
    if open {
        let options = icon_options(search.read(cx).text());
        let at = view.edit_icon_at.min(options.len().saturating_sub(1));
        let client = cx.entity().downgrade();
        let rows: Vec<AnyElement> = options.iter().enumerate().map(|(i, &icon)| {
            let client = client.clone();
            let picked = icon == view.edit_icon;
            crate::lazy::lazy_row(px(ICON_ROW), move |_, _| {
                div()
                    .id(("look-icon-row", i as u64))
                    .flex()
                    .size_full()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .rounded(px(t::radius_md()))
                    .cursor_pointer()
                    .when(i == at, |d| d.bg(rgb(t::SURFACE_RAISED)))
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .text_size(px(t::TEXT_SM))
                    .text_color(rgb(t::TEXT))
                    .child(drawn(icon, default))
                    .child(div().flex_1().min_w(px(0.0)).truncate().child(icon_label(icon)))
                    .when(picked, |d| d.child(icons::icon(icons::CHECK_BOLD, 14.0, t::ACCENT)))
                    .on_pick(move |_, _, cx| {
                        let _ = client.update(cx, |this, cx| {
                            pick_icon(this, icon);
                            cx.notify();
                        });
                    })
                    .into_any_element()
            })
            .into_any_element()
        }).collect();
        let empty = rows.is_empty();
        let list = div().id("look-icon-list").flex().flex_col().max_h(px(ICON_ROW * 7.5)).overflow_y_scroll().children(rows);
        let search_field = search.clone();
        wrap = wrap.child(gpui::deferred(
            div()
                .id("look-icon-popup")
                .absolute()
                .top_full()
                .left_0()
                .right_0()
                .mt_1()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .rounded(px(t::radius_popup()))
                .map(ui::glass)
                .shadow_lg()
                .occlude()
                .capture_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, _, cx| {
                    let options = icon_options(search_field.read(cx).text());
                    let last = options.len().saturating_sub(1);
                    let at = this.shared.lock().expect("ui state").edit_icon_at.min(last);
                    match e.keystroke.key.as_str() {
                        "down" => this.shared.lock().expect("ui state").edit_icon_at = (at + 1).min(last),
                        "up" => this.shared.lock().expect("ui state").edit_icon_at = at.saturating_sub(1),
                        "enter" => {
                            if let Some(&icon) = options.get(at) {
                                pick_icon(this, icon);
                            }
                        }
                        "escape" => this.open_edit_menu(Menu::Icon, false),
                        _ => {
                            this.shared.lock().expect("ui state").edit_icon_at = 0;
                            return;
                        }
                    }
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.open_edit_menu(Menu::Icon, false);
                    cx.notify();
                }))
                .child(div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(search.clone()))
                .child(ui::with_bar("look-icon-list", list))
                .when(empty, |d| d.child(div().px_3().py_2().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(tr("No icon matches that.")))),
        ));
    }
    wrap.into_any_element()
}

static UPLOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
// A menu pick has no context to open the file dialog with, so the next draw does it.
static CHOOSING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn media_mime(bytes: &[u8]) -> Option<&'static str> {
    crate::avatar_change::mime_of(bytes).or(match bytes {
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', ..] => Some("image/avif"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'q', b't', ..] => Some("video/quicktime"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("video/mp4"),
        [0x1a, 0x45, 0xdf, 0xa3, ..] => Some("video/webm"),
        _ => None,
    })
}

pub fn choose_media(cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, cx| {
            upload_media(this, &path);
            cx.notify();
        });
    })
    .detach();
}

pub fn upload_media(this: &mut Client, path: &std::path::Path) {
    let read = std::fs::read(path).map_err(|_| tr("Couldn't open that file.")).and_then(|b| media_mime(&b).map(|m| (b, m)).ok_or(tr("Pick a picture or a video.")));
    let mut st = this.shared.lock().expect("ui state");
    let (bytes, mime) = match read {
        Ok(r) => r,
        Err(why) => return crate::toasts::push(&mut st, crate::toasts::line("look-media", why, crate::toasts::Tone::Bad, crate::now_ms())),
    };
    let Some(channel_id) = st.edit_item.as_ref().and_then(|i| i.channel_id.clone()) else { return };
    if UPLOADING.swap(true, Ordering::Relaxed) {
        return;
    }
    let (base, token) = (st.http_base(), st.token.clone());
    drop(st);
    let shared = this.shared.clone();
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    std::thread::spawn(move || {
        let palette = crate::images::upright(&bytes).map(|p| p.to_rgba8()).map(|p| gryt_core::palette_mesh::cells(p.width(), p.height(), p.as_raw(), false, gryt_core::palette_mesh::BANNER)).unwrap_or_default();
        let sent = crate::attach_upload::upload_bytes(&base, &token, &name, mime, &bytes);
        UPLOADING.store(false, Ordering::Relaxed);
        let mut st = shared.lock().expect("ui state");
        match sent {
            Ok(file_id) => {
                // Closed or moved on meanwhile: nothing uses the file, and the server's sweep takes it.
                if st.edit_item.as_ref().and_then(|i| i.channel_id.as_deref()) == Some(channel_id.as_str()) {
                    st.edit_poster = Some(cp::with_media(st.edit_poster.as_ref(), &file_id, mime.starts_with("video/"), &palette));
                }
            }
            Err(why) => crate::toasts::push(&mut st, crate::toasts::line("look-media", &why, crate::toasts::Tone::Bad, crate::now_ms())),
        }
        drop(st);
        crate::wake();
    });
}

// Everything here edits a draft. Save sends it once, so nobody else sees the steps.
fn change(this: &mut Client, f: impl FnOnce(&mut Option<Value>, &mut Option<String>)) {
    let mut st = this.shared.lock().expect("ui state");
    let st = &mut *st;
    f(&mut st.edit_poster, &mut st.edit_colour);
}

type Look = (Option<Value>, Option<String>, Option<&'static str>);

fn current(c: &ChannelRow) -> Look {
    (c.poster.as_ref().map(cp::to_value), c.colour.clone(), c.icon)
}

fn draft(view: &Shared) -> Look {
    (cp::parse(view.edit_poster.as_ref()).as_ref().map(cp::to_value), view.edit_colour.clone(), view.edit_icon)
}

// A video's colours come from a frame once one has played, here or in the preview.
fn sampled(view: &Shared, m: &cp::Media) -> Vec<gryt_core::links::PalettePoint> {
    let n = gryt_core::palette_mesh::BANNER;
    if m.video {
        let Some(f) = view.file_url(&m.file_id, false).and_then(|u| crate::media_player::still(&u)) else { return Vec::new() };
        let s = f.size(0);
        return f.as_bytes(0).map(|b| gryt_core::palette_mesh::cells(s.width.0 as u32, s.height.0 as u32, b, true, n)).unwrap_or_default();
    }
    crate::banner::picture(&m.file_id, || None).map(|p| gryt_core::palette_mesh::cells(p.width(), p.height(), p.as_raw(), false, n)).unwrap_or_default()
}

pub fn save(this: &mut Client) {
    let mut st = this.shared.lock().expect("ui state");
    if let Some(m) = cp::parse(st.edit_poster.as_ref()).and_then(|p| p.media).filter(|m| m.palette.is_empty()) {
        let palette = sampled(&st, &m);
        if !palette.is_empty() {
            st.edit_poster = Some(cp::patched(st.edit_poster.as_ref(), json!({ "palette": gryt_core::palette_mesh::to_json(&palette) })));
        }
    }
    let Some(channel_id) = st.edit_item.as_ref().and_then(|i| i.channel_id.clone()) else { return };
    let command = Command::SaveChannelLook { channel_id, poster: st.edit_poster.clone(), color: st.edit_colour.clone(), icon: st.edit_icon.map(str::to_string) };
    drop(st);
    let _ = this.commands.send(command);
}

// Under the page rather than on it, so it's in view however far down the change was made.
pub fn footer(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = view.edit_item.as_ref().and_then(|i| i.channel_id.as_ref())?;
    view.channels.iter().find(|c| &c.id == id).filter(|c| draft(view) != current(c))?;
    let button = |id: &'static str, label: &'static str, tone, press: fn(&mut Client), cx: &mut Context<Client>| {
        ui::button(id, tone, ui::Size::Medium).child(label).on_release(cx.listener(move |this, _, _, cx| {
            press(this);
            cx.notify();
        }))
    };
    let cancel = button("look-cancel", tr("Cancel"), ui::Tone::Neutral, cancel, cx);
    Some(div().flex().flex_none().justify_end().gap_2().px_6().py_2().child(cancel).child(button("look-save", tr("Save"), ui::Tone::Primary, save, cx)).into_any_element())
}

pub fn cancel(this: &mut Client) {
    let mut st = this.shared.lock().expect("ui state");
    let id = st.edit_item.as_ref().and_then(|i| i.channel_id.clone());
    let Some(look) = st.channels.iter().find(|c| Some(&c.id) == id.as_ref()).map(current) else { return };
    (st.edit_poster, st.edit_colour, st.edit_icon) = look;
}

fn custom(this: &mut Client, key: &'static str, hex: String, cx: &mut Context<Client>) {
    match key {
        "look-c1" => change(this, |p, _| *p = Some(cp::patched(p.as_ref(), json!({ "c1": hex })))),
        "look-c2" => change(this, |p, _| *p = Some(cp::patched(p.as_ref(), json!({ "c2": hex })))),
        crate::shared_browser::COLOR_KEY => crate::shared_browser::set_color(Some(hex)),
        _ => change(this, |_, colour| *colour = Some(hex)),
    }
    cx.notify();
}

fn edit(this: &mut Client, patch: Value) {
    change(this, |p, _| *p = Some(cp::patched(p.as_ref(), patch)));
}

pub fn pick(this: &mut Client, which: Menu, value: Option<String>) {
    match which {
        Menu::Poster => match value.as_deref() {
            None | Some("none") => change(this, |p, _| *p = None),
            Some(layout) => edit(this, json!({ "layout": layout })),
        },
        Menu::Fill if value.as_deref() == Some("media") => CHOOSING.store(true, Ordering::Relaxed),
        Menu::Fill => change(this, |p, _| {
            if let Some(cur) = p.as_ref() {
                *p = Some(cp::with_fill(cur, value.as_deref() == Some("gradient")));
            }
        }),
        _ => {}
    }
}

pub fn swatches(key: &'static str, value: Option<&str>, none: bool, on_pick: fn(&mut Client, Option<String>), cx: &mut Context<Client>) -> AnyElement {
    let held = value.map(str::to_lowercase);
    let ring = |d: gpui::Stateful<gpui::Div>, on: bool| {
        d.when(on, |d| d.child(div().absolute().top(px(-4.0)).left(px(-4.0)).size(px(30.0)).rounded_full().border_2().border_color(rgb(t::TEXT))))
    };
    let dot = move |i: usize, colour: Option<&str>, on: bool, cx: &mut Context<Client>| {
        let pick = colour.map(str::to_string);
        ring(
            div()
                .id((key, i as u64))
                .relative()
                .flex_none()
                .size(px(22.0))
                .rounded_full()
                .cursor_pointer()
                .map(|d| match colour.and_then(crate::member_card::css_colour) {
                    Some(c) => d.bg(c),
                    None => d.border_1().border_dashed().border_color(rgb(t::NEUTRAL_8)),
                })
                .on_release(cx.listener(move |this, _, _, cx| {
                    on_pick(this, pick.clone());
                    cx.notify();
                })),
            on,
        )
        .into_any_element()
    };
    let mut row: Vec<AnyElement> = Vec::new();
    if none {
        row.push(dot(0, None, held.is_none(), cx));
    }
    for (i, (_, c)) in PRESETS.iter().enumerate() {
        row.push(dot(i + 1, Some(c), held.as_deref() == Some(c), cx));
    }
    let shown = value.unwrap_or("#888888").to_string();
    let live = crate::colour_picker::live(key).unwrap_or_else(|| shown.clone());
    let any = div()
        .flex_none()
        .child(
            div()
                .id((key, 99u64))
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.0))
                .cursor_pointer()
                .tooltip(crate::ui::tip(tr("Any other colour")))
                .child(div().w(px(18.0)).h(px(14.0)).border_1().border_color(gpui::rgb(0x777777)).bg(crate::member_card::css_colour(&live).unwrap_or_else(|| gpui::rgb(0x888888))))
                .on_mouse_down(MouseButton::Left, {
                    let shown = shown.clone();
                    move |_, window, cx| {
                        cx.stop_propagation();
                        crate::colour_picker::toggle(key, &shown, custom);
                        window.refresh();
                    }
                }),
        )
        .children(crate::colour_picker::is_open(key).then(|| crate::colour_picker::popup(&shown, cx)).flatten());
    row.push(any.into_any_element());
    div().flex().flex_wrap().items_center().gap_2().children(row).into_any_element()
}

fn field(label: &str, control: AnyElement) -> AnyElement {
    div().flex().flex_col().gap_2().child(crate::create_channel::field_label(label, false)).child(control).into_any_element()
}

fn pattern_swatch(i: usize, c1: &str, pattern: Option<&'static str>, picked: bool, w: f32, cx: &mut Context<Client>) -> AnyElement {
    let border = if picked { 2.0 } else { 1.0 };
    let (c1, client) = (c1.to_string(), cx.entity().downgrade());
    crate::lazy::lazy(gpui::size(px(w), px(44.0)), move |_, _| {
        crate::poster::swatch(&c1, pattern, w, 44.0)
            .id(("look-pattern", i as u64))
            .cursor_pointer()
            .text_size(px(t::TEXT_XS))
            .when(pattern.is_none(), |d| d.child(div().relative().child(tr("None"))))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(t::radius_md()))
                    .border(px(border))
                    .border_color(rgb(if picked { t::ACCENT_9 } else { t::NEUTRAL_6 })),
            )
            .on_release(move |_, _, cx| {
                let _ = client.update(cx, |this, cx| {
                    edit(this, json!({ "pattern": pattern }));
                    cx.notify();
                });
            })
            .into_any_element()
    })
    .into_any_element()
}

// `ChannelLookField`: the poster on top, its controls in a 14rem column, the patterns beside them.
pub fn page(view: &Shared, icon_search: &gpui::Entity<crate::composer::Composer>, cx: &mut Context<Client>) -> AnyElement {
    let id = view.edit_item.as_ref().and_then(|i| i.channel_id.clone()).unwrap_or_default();
    let channel = view.channels.iter().find(|c| c.id == id);
    // A poster sits at the top of message history, and readme and forum channels have none.
    let shows_poster = channel.is_none_or(|c| !matches!(c.layout.as_deref(), Some("readme" | "forum")));
    let poster = view.edit_poster.clone().filter(|_| shows_poster);
    let parsed = cp::parse(poster.as_ref());
    let layout = poster.as_ref().and_then(|p| p.get("layout")).and_then(Value::as_str).unwrap_or("none").to_string();
    let gradient = poster.as_ref().and_then(|p| p.get("fill")).and_then(Value::as_str) == Some("gradient");
    let quiet = layout == "quiet";
    let media = !quiet && parsed.as_ref().is_some_and(|p| p.media.is_some());
    if CHOOSING.swap(false, Ordering::Relaxed) {
        let me = cx.entity();
        cx.defer(move |cx| me.update(cx, |_, cx| choose_media(cx)));
    }
    let c1 = poster.as_ref().and_then(|p| p.get("c1")).and_then(Value::as_str).unwrap_or(cp::default_c1()).to_string();
    let c2 = poster.as_ref().and_then(|p| p.get("c2")).and_then(Value::as_str).map(str::to_string);
    let pattern = poster.as_ref().and_then(|p| p.get("pattern")).and_then(Value::as_str).map(str::to_string);

    let ww = view.window_width() as f32;
    let wide = ww >= 640.0;
    let inner = 960f32.min(ww - 48.0) - 26.0 - if wide { 292.0 } else { 16.0 };
    let two = inner >= 576.0;
    let right = if two { inner - 248.0 } else { inner } - 4.0;
    let cols = if wide { 5.0 } else { 3.0 };
    let sw = ((right - (cols - 1.0) * 8.0) / cols).floor();
    let swatch_colour = {
        let mut held = SWATCH_COLOUR.lock().expect("swatch colour");
        if crate::colour_picker::dragging() { held.get_or_insert_with(|| c1.clone()).clone() } else { *held = None; c1.clone() }
    };

    let mut out = div().flex().flex_col().gap_4();
    let takes_icon = channel.is_some_and(|c| c.takes_icon);
    let (words, shade) = parsed.as_ref().map_or((true, 100), |p| (p.words, p.shade));
    let angle = parsed.as_ref().map_or(0, |p| p.style.angle);
    if let Some(p) = parsed {
        if let Some(mut row) = channel.cloned() {
            row.poster = Some(p);
            out = out.children(crate::poster::preview(view, &row, cx));
        }
    }

    let chosen = |list: &[(Msg, &str)], v: &str| list.iter().find(|(_, w)| *w == v).map_or(String::new(), |(l, _)| tr(*l).to_string());
    let options = |list: &[(Msg, &str)]| list.iter().map(|(l, v)| (tr(*l).to_string(), Some((*v).to_string()))).collect::<Vec<_>>();
    let column: gpui::Length = if two { px(224.0).into() } else { gpui::relative(1.0).into() };
    let mut controls = div().flex().flex_col().gap_4().w(column).flex_none();
    controls = controls.children(shows_poster.then(|| field(
        "Poster",
        crate::create_channel::menu_large(
            "look-poster",
            chosen(&cp::LAYOUTS, &layout),
            options(&cp::LAYOUTS),
            view.edit_menu == Some(Menu::Poster),
            std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Poster, open)),
            std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Poster, value)),
            cx,
        ),
    )));
    if poster.is_some() {
        if !quiet {
            controls = controls.child(field(
                "Fill",
                crate::create_channel::menu_large(
                    "look-fill",
                    chosen(&cp::FILLS, if media { "media" } else if gradient { "gradient" } else { "solid" }),
                    options(&cp::FILLS[..if takes_icon { 3 } else { 2 }]),
                    view.edit_menu == Some(Menu::Fill),
                    std::rc::Rc::new(|this, open| this.open_edit_menu(Menu::Fill, open)),
                    std::rc::Rc::new(|this, value| this.pick_edit_option(Menu::Fill, value)),
                    cx,
                ),
            ));
        }
    }
    if takes_icon && shows_poster {
        let uploading = UPLOADING.load(Ordering::Relaxed);
        let label = if uploading { tr("Uploading\u{2026}") } else if media { tr("Choose another file") } else { tr("Upload picture or video") };
        controls = controls.child(ui::button("look-media", ui::Tone::Neutral, ui::Size::Medium).w_full().child(ui::lift(label)).on_release(cx.listener(|_, _, _, cx| {
            if !UPLOADING.load(Ordering::Relaxed) {
                choose_media(cx);
            }
        })));
    }
    if poster.is_some() && !media {
        controls = controls.child(field(
            if gradient { tr("First colour") } else { tr("Colour") },
            swatches("look-c1", Some(&c1), false, |this, c| if let Some(c) = c { edit(this, json!({ "c1": c })) }, cx),
        ));
        if gradient && !quiet {
            controls = controls.child(field(
                tr("Second colour"),
                swatches("look-c2", c2.as_deref(), false, |this, c| if let Some(c) = c { edit(this, json!({ "c2": c })) }, cx),
            ));
            controls = controls.child(field(&trf!("Angle {angle}\u{b0}", angle), crate::display::slider("look-angle", angle as u32, 0, 360, 15, |this, v| edit(this, json!({ "angle": v })), cx).into_any_element()));
        }
    }
    if poster.is_some() && !quiet && takes_icon {
        controls = controls.child(
            div().flex().items_center().justify_between().child(crate::create_channel::field_label(tr("Text on the banner"), false)).child(
                ui::switch("look-words", words).on_release(cx.listener(move |this, _, _, cx| {
                    edit(this, json!({ "words": if words { json!(false) } else { Value::Null } }));
                    cx.notify();
                })),
            ),
        );
        if media && words {
            controls = controls.child(field(&trf!("Shade {percent}%", percent = shade), crate::display::slider("look-shade", shade.into(), 0, 100, 5, |this, v| edit(this, json!({ "shade": v })), cx).into_any_element()));
        }
    }
    controls = controls.children(takes_icon.then(|| field("Icon", icon_picker(view, channel, icon_search, cx)))).child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(crate::create_channel::field_label(tr("Channel colour"), false))
            .child(swatches("look-colour", view.edit_colour.as_deref(), true, |this, c| change(this, |_, colour| *colour = c), cx))
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(cp::COLOUR_NOTE))),
    );

    let patterns = (poster.is_some() && !quiet && !media).then(|| {
        let grid = |cells: Vec<AnyElement>| div().flex().flex_wrap().gap_2().children(cells);
        let mut n = 0;
        let mut list = div()
            .id("look-patterns")
            .flex()
            .flex_col()
            .gap_3()
            .max_h(px(416.0))
            .overflow_y_scroll()
            .pr_1()
            .child(grid(vec![pattern_swatch(n, &swatch_colour, None, pattern.is_none(), sw, cx)]));
        for (group, ids) in cp::swatch_patterns() {
            let cells = ids
                .into_iter()
                .map(|id| {
                    n += 1;
                    pattern_swatch(n, &swatch_colour, Some(id), pattern.as_deref() == Some(id), sw, cx)
                })
                .collect();
            list = list.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::NEUTRAL_11)).child(group))
                    .child(grid(cells)),
            );
        }
        field("Pattern", crate::ui::with_bar("look-patterns", list).into_any_element())
    });

    out.child(
        div()
            .flex()
            .map(|d| if two { d.flex_row().gap_6() } else { d.flex_col().gap_6() })
            .child(controls)
            .children(patterns.map(|p| div().flex_1().min_w(px(0.0)).child(p))),
    )
    .into_any_element()
}
