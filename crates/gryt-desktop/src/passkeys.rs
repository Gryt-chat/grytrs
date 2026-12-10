use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};
use gryt_core::passkeys::{self as pk, Passkey};

use crate::composer::Composer;
use crate::theme::{rgb, rgba};
use crate::toasts::Tone;
use crate::{icons, theme as t, ui, Client, Shared};

struct State {
    list: Option<Result<Vec<Passkey>, String>>,
    loading: bool,
    editing: Option<String>,
    removing: Option<String>,
}

static STATE: Mutex<State> = Mutex::new(State { list: None, loading: false, editing: None, removing: None });
thread_local!(static FIELD: RefCell<Option<Entity<Composer>>> = const { RefCell::new(None) });

fn say(shared: &Arc<Mutex<Shared>>, text: String, tone: Tone) {
    let mut st = shared.lock().expect("ui state");
    crate::toasts::push(&mut st, crate::toasts::line("passkeys", text, tone, crate::now_ms()));
    drop(st);
    crate::wake();
}

fn call(method: &'static str, path: &str, label: Option<&str>) -> Result<Vec<u8>, String> {
    let url = pk::url(&crate::account::issuer(), path);
    let body = label.map(|l| gryt_core::http::Body { content_type: "text/plain", bytes: l.as_bytes() });
    let r = crate::account::block_on(async {
        let Some(token) = crate::account::fresh_access_token().await else { return Err(pk::NOT_SIGNED_IN.to_string()) };
        gryt_core::http::send_with_headers(method, &url, 256 * 1024, Some(&token), body.as_ref(), &[("Accept", "application/json")]).await.map_err(|e| e.0)
    })?;
    if !(200..300).contains(&r.status) {
        return Err(pk::failed(method, path, r.status));
    }
    Ok(r.body)
}

pub fn load() {
    {
        let mut s = STATE.lock().unwrap();
        if s.loading {
            return;
        }
        s.loading = true;
    }
    std::thread::spawn(|| {
        let got = call("GET", pk::CREDENTIALS, None).and_then(|b| pk::parse(&serde_json::from_slice(&b).unwrap_or_default()));
        let mut s = STATE.lock().unwrap();
        s.list = Some(got);
        s.loading = false;
        drop(s);
        crate::wake();
    });
}

pub fn added(shared: &Arc<Mutex<Shared>>) {
    say(shared, pk::ADDED.into(), Tone::Good);
    load();
}

fn edit_list(change: impl FnOnce(&mut Vec<Passkey>)) {
    if let Some(Ok(list)) = STATE.lock().unwrap().list.as_mut() {
        change(list);
    }
    crate::wake();
}

fn remove(shared: Arc<Mutex<Shared>>, id: String) {
    std::thread::spawn(move || match call("DELETE", &pk::credential_path(&id), None) {
        Ok(_) => {
            edit_list(|l| l.retain(|k| k.id != id));
            say(&shared, pk::REMOVED.into(), Tone::Good);
        }
        Err(e) => say(&shared, e, Tone::Bad),
    });
}

fn rename(shared: Arc<Mutex<Shared>>, key: Passkey, typed: &str) {
    STATE.lock().unwrap().editing = None;
    crate::wake();
    let Some(label) = pk::new_label(&key.label, typed) else { return };
    std::thread::spawn(move || match call("PUT", &pk::label_path(&key.id), Some(&label)) {
        Ok(_) => {
            edit_list(|l| l.iter_mut().filter(|k| k.id == key.id).for_each(|k| k.label = label.clone()));
            say(&shared, pk::RENAMED.into(), Tone::Good);
        }
        Err(e) => say(&shared, e, Tone::Bad),
    });
}

fn start_editing(c: &Client, key: &Passkey, window: &mut gpui::Window, cx: &mut Context<Client>) {
    STATE.lock().unwrap().editing = Some(key.id.clone());
    let field = FIELD.with(|f| f.borrow().clone()).unwrap_or_else(|| {
        let target = c.target.clone();
        let made = cx.new(move |cx| Composer::field(cx, target, ""));
        FIELD.with(|f| *f.borrow_mut() = Some(made.clone()));
        made
    });
    let label = key.label.clone();
    let (shared, key) = (c.shared.clone(), key.clone());
    let save: crate::composer::Keyed = std::rc::Rc::new(move |typed: &str| rename(shared.clone(), key.clone(), typed));
    let cancel: crate::composer::Keyed = std::rc::Rc::new(|_: &str| {
        STATE.lock().unwrap().editing = None;
        crate::wake();
    });
    field.update(cx, |f, cx| {
        f.keys = Some((save, cancel));
        f.set_text(label, window, cx);
    });
    let handle = field.read(cx).focus_handle.clone();
    window.focus(&handle, cx);
}

fn row(c: &Client, key: &Passkey, editing: bool, ix: usize, cx: &mut Context<Client>) -> AnyElement {
    let badge = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(36.0))
        .rounded(px(t::radius_sm()))
        .bg(rgba(t::ACCENT_A3))
        .child(icons::icon(icons::FINGERPRINT_FILL, 18.0, t::ACCENT_11));
    let name = if editing {
        let field = FIELD.with(|f| f.borrow().clone());
        let (shared, saved, typed) = (c.shared.clone(), key.clone(), field.clone());
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().flex_1().min_w(px(0.0)).children(field))
            .child(
                ui::icon_button(("passkey-save", ix), ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label("Save")
                    .child(icons::icon(icons::CHECK_BOLD, 14.0, t::MUTED))
                    .on_mouse_down(MouseButton::Left, move |_, _, app| {
                        let text = typed.as_ref().map(|f| f.read(app).text().to_string()).unwrap_or_default();
                        rename(shared.clone(), saved.clone(), &text);
                    }),
            )
            .child(
                ui::icon_button(("passkey-cancel", ix), ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label("Cancel")
                    .child(icons::icon(icons::X_BOLD, 14.0, t::MUTED))
                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                        STATE.lock().unwrap().editing = None;
                        crate::wake();
                    }),
            )
    } else {
        let edit = key.clone();
        div()
            .flex()
            .items_center()
            .gap_2()
            .min_w(px(0.0))
            .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(key.name().to_string()))
            .child(
                ui::icon_button(("passkey-rename", ix), ui::Tone::Ghost, ui::Size::XSmall)
                    .aria_label(pk::RENAME)
                    .child(icons::icon(icons::PENCIL_SIMPLE_FILL, 12.0, t::MUTED))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                        start_editing(this, &edit, window, cx);
                        cx.notify();
                    })),
            )
    };
    let id = key.id.clone();
    div()
        .flex()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(px(t::radius_sm()))
        .bg(rgba(t::NEUTRAL_A3))
        .child(badge)
        .child(div().flex().flex_col().gap_1().flex_1().min_w(px(0.0)).child(name).child(div().text_size(px(t::TEXT_XS)).child(key.added())))
        .child(
            ui::icon_button(("passkey-remove", ix), ui::Tone::Ghost, ui::Size::XSmall)
                .aria_label(pk::REMOVE_TIP)
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::MUTED))
                .on_mouse_down(MouseButton::Left, move |_, _, _| {
                    STATE.lock().unwrap().removing = Some(id.clone());
                    crate::wake();
                }),
        )
        .into_any_element()
}

pub fn section(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    crate::account::stored()?;
    let (list, editing) = {
        let s = STATE.lock().unwrap();
        (s.list.clone(), s.editing.clone())
    };
    if list.is_none() {
        load();
    }
    let count = list.as_ref().and_then(|l| l.as_ref().ok()).map_or(0, Vec::len);
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(pk::TITLE))
                .child(div().text_size(px(t::TEXT_XS)).child(pk::TEXT)),
        )
        .child(div().flex_none().px_3().py_1().rounded(px(t::radius_control())).border_1().border_color(rgb(t::BORDER)).bg(rgb(t::SURFACE_RAISED)).text_size(px(t::TEXT_XS)).font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(count.to_string()));
    let body: AnyElement = match list {
        None => div().flex().justify_center().py_8().child(ui::spinner("passkeys-loading", 24.0)).into_any_element(),
        Some(Err(e)) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_4()
            .child(div().text_size(px(t::TEXT_SM)).child(e))
            .child(ui::button("passkeys-retry", ui::Tone::Neutral, ui::Size::XSmall).child(pk::RETRY).on_mouse_down(MouseButton::Left, |_, _, _| load()))
            .into_any_element(),
        Some(Ok(keys)) if keys.is_empty() => div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_8()
            .rounded(px(t::radius_sm()))
            .border_1()
            .border_dashed()
            .border_color(rgb(t::NEUTRAL_8))
            .child(icons::icon(icons::FINGERPRINT_FILL, 32.0, t::NEUTRAL_8))
            .child(div().text_size(px(t::TEXT_SM)).child(pk::EMPTY))
            .into_any_element(),
        Some(Ok(keys)) => div()
            .flex()
            .flex_col()
            .gap_3()
            .children(keys.iter().enumerate().map(|(ix, k)| row(c, k, editing.as_deref() == Some(&k.id), ix, cx)))
            .into_any_element(),
    };
    let add = ui::button("passkey-add", ui::Tone::Primary, ui::Size::Small)
        .self_start()
        .gap(px(6.0))
        .child(icons::icon(icons::PLUS_BOLD, 16.0, t::ON_ACCENT))
        .child(if crate::account::busy() { pk::ADDING } else { pk::ADD })
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            crate::account::start(this.shared.clone(), crate::account::Flow::Action(pk::ADD_ACTION), cx);
            cx.notify();
        }));
    Some(div().flex().flex_col().gap_3().child(header).child(body).child(add).into_any_element())
}

pub fn confirm(c: &Client, cx: &mut Context<Client>) -> Option<AnyElement> {
    let id = STATE.lock().unwrap().removing.clone()?;
    let shared = c.shared.clone();
    let on_confirm = cx.listener(move |_, _, _, cx| {
        STATE.lock().unwrap().removing = None;
        remove(shared.clone(), id.clone());
        cx.notify();
    });
    let on_cancel = cx.listener(|_, _, _, cx| {
        STATE.lock().unwrap().removing = None;
        cx.notify();
    });
    let mut d = crate::confirm_dialog::Confirm::new("passkey-remove-confirm", pk::REMOVE_TITLE, pk::REMOVE, Box::new(on_confirm), Box::new(on_cancel));
    d.description = Some(div().child(pk::REMOVE_TEXT).into_any_element());
    Some(crate::confirm_dialog::confirm(d))
}
