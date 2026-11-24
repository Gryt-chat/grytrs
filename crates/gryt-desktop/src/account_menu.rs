//! The settings-and-account menu behind your avatar at the foot of the rail,
//! from `sidebar.tsx`. Base UI's default placement: centred over the avatar,
//! 8px off, and kept 8px inside the window.
//!
//! Signed out, as the Account page is: the port has no Keycloak sign-in, so
//! Sign in says so in a toast (GRYT-2163).

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use crate::sidebar_menu::{item_in, rule};
use crate::{icons, theme as t, Client, Shared};

pub const TRIGGER: &str = "account-menu-trigger";

pub fn menu(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.account_menu {
        return None;
    }
    let anchor = crate::probe::bounds(TRIGGER)?;
    let close: fn(&Client) = Client::close_account_menu;
    let bug = |kind| move |this: &mut Client, window: &mut gpui::Window, cx: &mut Context<Client>| this.open_bug_report(kind, "", window, cx);
    let items = vec![
        item_in("account-menu-settings", Some((icons::GEAR_FILL, 14.0, 4.0)), "Settings".into(), t::TEXT, true, close, |this, _, _| this.open_user_settings("profile"), cx),
        rule(),
        item_in("account-menu-feedback", Some((icons::CHAT_TEARDROP_DOTS_FILL, 14.0, 4.0)), "Give feedback".into(), t::TEXT, true, close, bug(gryt_core::bug_report::Kind::Feedback), cx),
        item_in("account-menu-bug", Some((icons::BUG_FILL, 14.0, 4.0)), "Report a bug".into(), t::TEXT, true, close, bug(gryt_core::bug_report::Kind::Bug), cx),
        rule(),
    ];
    let mut items = items;
    match crate::account::profile() {
        Some(profile) => {
            if let Some(email) = profile.email {
                items.push(div().px_3().py_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("Signed in as {email}")).into_any_element());
            }
            items.push(item_in("account-menu-another", None, "Use another account".into(), t::TEXT, true, close, |this, _, cx| crate::account::sign_in(this.shared.clone(), true, cx), cx));
            items.push(item_in("account-menu-sign-out", None, "Sign out".into(), t::DANGER, true, close, |this, _, _| crate::account::sign_out(this.shared.clone()), cx));
        }
        None => items.push(item_in("account-menu-sign-in", Some((icons::SIGN_IN_FILL, 14.0, 4.0)), "Sign in".into(), t::TEXT, true, close, |this, _, cx| crate::account::sign_in(this.shared.clone(), false, cx), cx)),
    }

    let dismiss = |this: &mut Client, _: &gpui::MouseDownEvent, _: &mut gpui::Window, cx: &mut Context<Client>| {
        this.close_account_menu();
        cx.notify();
    };
    let centre = anchor.origin.x + anchor.size.width / 2.0;
    Some(
        div()
            .id("account-menu-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
            .on_mouse_down(MouseButton::Right, cx.listener(dismiss))
            .child(
                gpui::anchored()
                    // Half the 176px minimum: the window edge takes over long before width matters.
                    .position(gpui::point(centre - px(88.0), anchor.origin.y - px(8.0)))
                    .anchor(gpui::Anchor::BottomLeft)
                    .snap_to_window_with_margin(px(8.0))
                    .child(
                        div()
                            .id("account-menu")
                            .flex()
                            .flex_col()
                            .min_w(px(176.0))
                            .p_2()
                            .rounded(px(t::radius_popup()))
                            .bg(rgb(t::SURFACE))
                            .border_1()
                            .border_color(rgb(t::BORDER))
                            .text_color(rgb(t::TEXT))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .children(items),
                    ),
            )
            .into_any_element(),
    )
}
