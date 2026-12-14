use gpui::{div, prelude::*, px, AnyElement, App, MouseButton, MouseDownEvent, SharedString, Window};
use crate::theme::rgb;

use crate::{theme as t, ui};

pub type Handler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

thread_local!(static CANCEL: std::cell::RefCell<Option<std::rc::Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>>> = Default::default());

pub fn begin_frame() {
    CANCEL.with(|c| *c.borrow_mut() = None);
}

pub fn on_escape(f: impl Fn(&mut Window, &mut App) + 'static) {
    CANCEL.with(|c| *c.borrow_mut() = Some(std::rc::Rc::new(move |_: &MouseDownEvent, w: &mut Window, cx: &mut App| f(w, cx))));
}

pub fn escape_closes(cx: &mut gpui::Context<crate::Client>, close: impl Fn(&mut crate::Client, &mut Window, &mut gpui::Context<crate::Client>) + 'static) {
    let me = cx.entity().downgrade();
    on_escape(move |window, app| {
        let _ = me.update(app, |c, cx| {
            close(c, window, cx);
            cx.notify();
        });
    });
}

pub fn escape(window: &mut Window, cx: &mut App) -> bool {
    if NOTICE.lock().expect("notice").take().is_some() || LINK.lock().expect("link").take().is_some() {
        crate::wake();
        return true;
    }
    let Some(cancel) = CANCEL.with(|c| c.borrow().clone()) else { return false };
    cancel(&MouseDownEvent::default(), window, cx);
    true
}

pub struct Confirm {
    pub id: &'static str,
    pub title: SharedString,
    pub description: Option<AnyElement>,
    pub children: Vec<AnyElement>,
    pub phrase: Option<(AnyElement, bool)>,
    pub confirm_label: SharedString,
    pub tone: ui::Tone,
    pub disabled: bool,
    pub cancel_label: SharedString,
    pub secondary: Option<(SharedString, Handler)>,
    pub width: f32,
    pub on_confirm: Handler,
    pub on_cancel: Handler,
}

impl Confirm {
    pub fn new(id: &'static str, title: impl Into<SharedString>, confirm_label: impl Into<SharedString>, on_confirm: Handler, on_cancel: Handler) -> Self {
        Self {
            id,
            title: title.into(),
            description: None,
            children: Vec::new(),
            phrase: None,
            confirm_label: confirm_label.into(),
            tone: ui::Tone::Danger,
            disabled: false,
            cancel_label: "Cancel".into(),
            secondary: None,
            width: 512.0,
            on_confirm,
            on_cancel,
        }
    }
}

pub(crate) fn backdrop(id: &'static str, popup: gpui::Div) -> AnyElement {
    crate::ui::scrim(id)
        .occlude()
        .child(popup)
        .into_any_element()
}

pub(crate) fn popup(width: f32, title: SharedString) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(width))
        .max_w_full()
        .p(px(20.0))
        .rounded(px(t::radius_surface()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .text_color(rgb(t::TEXT))
        .child(
            div()
                .text_size(px(t::TEXT_LG))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
}

fn description(body: AnyElement) -> gpui::Div {
    div().mt_2().w_full().text_size(px(t::TEXT_SM)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(body)
}

pub fn confirm(c: Confirm) -> AnyElement {
    let Confirm { id, title, description: desc, children, phrase, confirm_label, tone, disabled, cancel_label, secondary, width, on_confirm, on_cancel } = c;
    let on_cancel: std::rc::Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)> = on_cancel.into();
    CANCEL.with(|c| *c.borrow_mut() = Some(on_cancel.clone()));
    let matches = phrase.as_ref().map_or(true, |(_, m)| *m);
    let off = disabled || !matches;
    let mut buttons = div()
        .mt_4()
        .flex()
        .flex_wrap()
        .justify_end()
        .gap_3()
        .child(ui::button((id, 0usize), ui::Tone::Neutral, ui::Size::Small).child(cancel_label).on_mouse_down(MouseButton::Left, move |e, w, cx| on_cancel(e, w, cx)));
    if let Some((label, on_secondary)) = secondary {
        buttons = buttons.child(ui::button((id, 1usize), ui::Tone::Secondary, ui::Size::Small).child(label).on_mouse_down(MouseButton::Left, on_secondary));
    }
    let yes = ui::button((id, 2usize), tone, ui::Size::Small).child(confirm_label);
    buttons = buttons.child(if off { ui::off(yes) } else { yes.on_mouse_down(MouseButton::Left, on_confirm) });
    let body = popup(width, title)
        .children(desc.map(description))
        .when(!children.is_empty(), |d| d.child(div().mt_4().flex().flex_col().gap_3().children(children)))
        .children(phrase.map(|(field, _)| div().mt_4().child(field)))
        .child(buttons);
    backdrop(id, body)
}


static NOTICE: std::sync::Mutex<Option<(SharedString, SharedString)>> = std::sync::Mutex::new(None);

pub fn notice(title: impl Into<SharedString>, message: impl Into<SharedString>) {
    *NOTICE.lock().expect("notice") = Some((title.into(), message.into()));
    crate::wake();
}

pub fn notice_layer(cx: &mut gpui::Context<crate::Client>) -> Option<AnyElement> {
    let (title, message) = NOTICE.lock().expect("notice").clone()?;
    let close = cx.listener(|_, _, _, cx| {
        *NOTICE.lock().expect("notice") = None;
        cx.notify();
    });
    let ok = ui::button(("notice", 0usize), ui::Tone::Neutral, ui::Size::Small).child("OK").on_mouse_down(MouseButton::Left, close);
    let body = popup(512.0, title)
        .when(!message.is_empty(), |d| d.child(description(div().child(message).into_any_element())))
        .child(div().mt_4().flex().justify_end().gap_3().child(ok));
    Some(backdrop("notice", body))
}

static LINK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn open_link(url: &str) {
    if gryt_core::links::safe_href(url) {
        *LINK.lock().expect("link") = Some(url.to_string());
        crate::wake();
    }
}

pub fn link_layer(cx: &mut gpui::Context<crate::Client>) -> Option<AnyElement> {
    let url = LINK.lock().expect("link").clone()?;
    let close = cx.listener(|_, _, _, cx| {
        *LINK.lock().expect("link") = None;
        cx.notify();
    });
    let open = cx.listener(|_, _, _, cx| {
        if let Some(url) = LINK.lock().expect("link").take() {
            cx.open_url(&url);
        }
        cx.notify();
    });
    let cancel = ui::button(("open-link", 0usize), ui::Tone::Neutral, ui::Size::Small).child("Cancel").on_mouse_down(MouseButton::Left, close);
    let go = ui::button(("open-link", 1usize), ui::Tone::Primary, ui::Size::Small).child("Open link").on_mouse_down(MouseButton::Left, open);
    let body = popup(512.0, "This link goes somewhere else".into())
        .child(description(div().child("The text shows one address, but the link opens this one:").into_any_element()))
        .child(div().p_3().rounded(px(t::radius_surface())).bg(rgb(t::SURFACE_RAISED)).text_size(px(t::TEXT_SM)).child(url))
        .child(div().mt_4().flex().justify_end().gap_3().child(cancel).child(go));
    Some(backdrop("open-link", body))
}
