use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};

use crate::composer::Composer;
use crate::theme::{rgb};

use gryt_core::templates as tp;

use crate::scope_picker;
use crate::{icons, theme as t, ui, Client, Shared};

pub fn tab(view: &Shared, field: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let is_new = view.tpl_selected.as_deref() == Some(tp::NEW_TEMPLATE);
    let selected = view
        .tpl_selected
        .as_deref()
        .and_then(|id| view.tpl_list.iter().find(|t| t.id == id));

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(t::TEXT_SM))
                                .font_family(t::font_body_medium())
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .line_height(px(20.0))
                                .child(tp::TITLE),
                        )
                        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).child(tp::INTRO)),
                )
                .child(icon_button(
                    "tpl-new".into(),
                    icons::PLUS_BOLD,
                    14.0,
                    t::TEXT,
                    32.0,
                    cx.listener(|this, _, _, cx| {
                        this.new_template();
                        cx.notify();
                    }),
                )),
        );

    if view.tpl_list.is_empty() && !is_new {
        page = page.child(
            div()
                .w_full()
                .text_size(px(t::TEXT_XS))
                .line_height(px(16.0))
                .child(tp::NONE_YET),
        );
    }

    page = page.child(
        div().flex().w_full().flex_col().gap_1().children(
            view.tpl_list
                .iter()
                .map(|template| row(template, view.tpl_selected.as_deref() == Some(&template.id), cx))
                .collect::<Vec<_>>(),
        ),
    );

    if selected.is_some() || is_new {
        page = page.child(editor(view, is_new, selected.map(|t| t.channel_count), field, cx));
    }
    page.into_any_element()
}

fn row(template: &tp::Template, picked: bool, cx: &mut Context<Client>) -> AnyElement {
    let select_id = template.id.clone();
    let delete_id = template.id.clone();
    let name = template.name.clone().unwrap_or_default();

    let mut surface = ui::surface(false)
        .p_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .id(gpui::SharedString::from(format!("tpl-{}", template.id)))
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .items_start()
                .cursor_pointer()
                .child(div().text_size(px(t::TEXT_SM)).child(name.clone()))
                .child(
                    div()
                        .text_size(px(t::TEXT_XS))
                        .child(tp::usage_line(template.channel_count)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.select_template(&select_id.clone());
                        cx.notify();
                    }),
                ),
        );
    if picked {
        surface = surface.border_color(rgb(t::TEXT));
    }
    if !template.is_system {
        surface = surface.child(icon_button(
            format!("tpl-delete-{}", template.id),
            icons::TRASH_SIMPLE_BOLD,
            13.0,
            t::TEXT,
            28.0,
            cx.listener(move |this, _, _, cx| {
                this.delete_template(&delete_id.clone());
                cx.notify();
            }),
        ));
    }
    surface.into_any_element()
}

fn editor(view: &Shared, is_new: bool, channel_count: Option<i64>, field: &Entity<Composer>, cx: &mut Context<Client>) -> AnyElement {
    let saving = view.tpl_saving;
    let state = scope_picker::State {
        rules: view.tpl_rules.clone(),
        permissions: view.tpl_permissions.clone(),
        roles: view.tpl_roles.clone(),
        loading: saving,
        ..scope_picker::State::default()
    };
    Composer::sync(field, &view.tpl_name, cx);
    let focus = field.read(cx).focus_handle.clone();

    let mut save = ui::button("tpl-save", ui::Tone::Primary, ui::Size::Small)
        .child(crate::ui::lift(tp::button_label(saving, is_new)));
    save = if saving {
        ui::off(save)
    } else {
        save.on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.save_template();
                cx.notify();
            }),
        )
    };

    ui::surface(false)
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .w_full()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_medium())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(tp::NAME),
                )
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .h(px(36.0))
                        .px_3()
                        .rounded(px(t::radius_md()))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .bg(rgb(t::SURFACE_RAISED))
                        .cursor(gpui::CursorStyle::IBeam)
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            cx.stop_propagation();
                            let focus = focus.clone();
                            window.defer(cx, move |w, cx| w.focus(&focus, cx));
                        })
                        .child(div().flex_1().min_w(px(0.0)).child(field.clone())),
                ),
        )
        .child(scope_picker::matrix(&state, false, scope_picker::Target::Template, cx))
        .children(
            channel_count
                .and_then(|count| tp::save_warning(is_new, count))
                .map(|warning| {
                    div()
                        .w_full()
                        .text_size(px(t::TEXT_XS))
                        .line_height(px(16.0))
                        .child(warning)
                }),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(save)
                .child(
                    ui::button("tpl-cancel", ui::Tone::Primary, ui::Size::Small)
                        .child(crate::ui::lift(tp::CANCEL))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.cancel_template();
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

fn icon_button(
    id: String,
    glyph: &'static str,
    glyph_size: f32,
    colour: u32,
    side: f32,
    on_click: impl Fn(&gpui::MouseDownEvent, &mut gpui::Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(side))
        .rounded(px(t::radius_control()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
        .child(icons::icon(glyph, glyph_size, colour))
        .on_mouse_down(MouseButton::Left, on_click)
        .into_any_element()
}
