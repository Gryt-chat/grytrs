use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::sidebar_menu::{item_in, item_with_chips, rule};
use crate::{icons, theme as t, Client, Shared};

pub const TRIGGER: &str = "account-menu-trigger";

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.account_menu {
        return None;
    }
    let anchor = crate::probe::bounds(TRIGGER)?;
    let close: fn(&Client) = Client::close_account_menu;
    let anchored = |item: AnyElement, name: &'static str| div().relative().child(item).child(crate::tour::anchor(name)).into_any_element();
    let bug = |kind| move |this: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>| this.open_bug_report(kind, "", window, cx);
    let items = vec![
        div()
            .relative()
            .child(item_in("account-menu-settings", Some((icons::GEAR_FILL, 14.0, 4.0)), "Settings".into(), t::TEXT, true, close, |this, _, _| this.open_user_settings("profile"), cx))
            .child(crate::tour::anchor("menu-settings"))
            .into_any_element(),
        item_with_chips(
            "account-menu-whats-new",
            Some((icons::SPARKLE_FILL, 14.0, 4.0)),
            "What\u{2019}s new".into(),
            crate::whats_new::unread().then(|| crate::whats_new::unread_dot().ml_1().into_any_element()).into_iter().collect(),
            t::TEXT,
            true,
            close,
            |this, _, _| crate::whats_new::open_from_menu(this),
            cx,
        ),
        rule(),
        anchored(item_in("account-menu-feedback", Some((icons::CHAT_TEARDROP_DOTS_FILL, 14.0, 4.0)), "Give feedback".into(), t::TEXT, true, close, bug(gryt_core::bug_report::Kind::Feedback), cx), "menu-feedback"),
        anchored(item_in("account-menu-bug", Some((icons::BUG_FILL, 14.0, 4.0)), "Report a bug".into(), t::TEXT, true, close, bug(gryt_core::bug_report::Kind::Bug), cx), "menu-bug"),
        rule(),
    ];
    let mut items = items;
    match crate::account::profile() {
        Some(profile) => {
            if let Some(email) = profile.email {
                items.push(div().px_3().py_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("Signed in as {email}")).into_any_element());
            }
            items.push(item_in("account-menu-another", None, "Use another account".into(), t::TEXT, true, close, |this, _, cx| crate::account::sign_in(this.shared.clone(), true, cx), cx));
            items.push(item_in("account-menu-sign-out", None, "Sign out".into(), t::DANGER_11, true, close, |this, _, _| crate::account::sign_out(this.shared.clone()), cx));
        }
        None => items.push(anchored(item_in("account-menu-sign-in", Some((icons::SIGN_IN_FILL, 14.0, 4.0)), "Sign in".into(), t::TEXT, true, close, |this, _, cx| crate::account::sign_in(this.shared.clone(), false, cx), cx), "menu-sign-in")),
    }

    crate::confirm_dialog::escape_closes(cx, |c, _, _| c.close_account_menu());
    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_account_menu();
        cx.notify();
    };
    let centre = anchor.origin.x + anchor.size.width / 2.0;
    Some(
        crate::ui::backdrop("account-menu-backdrop")
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                crate::ui::edge_padded(
                    gpui::point(centre - px(88.0), anchor.origin.y - px(4.0)),
                    gpui::Anchor::BottomLeft,
                    div()
                        .id("account-menu")
                        .child(crate::ui::popup_mark())
                        .flex()
                        .flex_col()
                        .min_w(px(176.0))
                        .p_2()
                        .rounded(px(t::radius_popup()))
                        .map(crate::ui::glass)
                        .text_color(rgb(t::TEXT))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .relative()
                        .children(items)
                        .child(crate::tour::anchor("profile-menu")),
                ),
            )
            .into_any_element(),
    )
}
