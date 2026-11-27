//! `ConfirmDialog.tsx`, on `@gryt/ui`'s AlertDialog:
//! a 32rem popup with `p-5 gap-4`, over `bg-black/60`. It doesn't close on a
//! click outside.

use gpui::{div, prelude::*, px, AnyElement, App, MouseButton, MouseDownEvent, SharedString, Window};
use crate::theme::{rgb, rgba};

use crate::{theme as t, ui};

pub type Handler = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App) + 'static>;

thread_local!(static CANCEL: std::cell::RefCell<Option<std::rc::Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>>> = Default::default());

/// Called at the top of each render, so Escape only reaches a dialog drawn this frame.
pub fn begin_frame() {
    CANCEL.with(|c| *c.borrow_mut() = None);
}

/// For a dialog that isn't built by `confirm`: what Escape does while it is drawn.
pub fn on_escape(f: impl Fn(&mut Window, &mut App) + 'static) {
    CANCEL.with(|c| *c.borrow_mut() = Some(std::rc::Rc::new(move |_: &MouseDownEvent, w: &mut Window, cx: &mut App| f(w, cx))));
}

/// Escape on the topmost dialog drawn: the notice, else the last confirm, which is its Cancel.
/// Whether one took the key.
pub fn escape(window: &mut Window, cx: &mut App) -> bool {
    if NOTICE.lock().expect("notice").take().is_some() {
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
    /// Extra fields: a reason, a duration, a checkbox.
    pub children: Vec<AnyElement>,
    /// The `confirmPhrase` field, and whether what's typed matches.
    pub phrase: Option<(AnyElement, bool)>,
    pub confirm_label: SharedString,
    pub tone: ui::Tone,
    pub disabled: bool,
    pub cancel_label: SharedString,
    /// A second answer that isn't cancelling, between Cancel and confirm.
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
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgba(0x00000099))
        .backdrop_blur(px(t::BACKDROP_BLUR))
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
    buttons = buttons.child(if off { yes.opacity(0.5).cursor_default() } else { yes.on_mouse_down(MouseButton::Left, on_confirm) });
    let body = popup(width, title)
        .children(desc.map(description))
        .when(!children.is_empty(), |d| d.child(div().mt_4().flex().flex_col().gap_3().children(children)))
        .children(phrase.map(|(field, _)| div().mt_4().child(field)))
        .child(buttons);
    backdrop(id, body)
}


/// `NoticeDialog`: something happened and there's nothing to decide, so one button and no Cancel.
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
