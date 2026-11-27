//! `storage/StorageTab.tsx` and `FreeUpSpaceDialog.tsx`: the space the
//! server's files take, the channels and files taking most of it, and a
//! dialog that deletes everything a filter matches once the server has
//! counted it. At most 720px wide; each section is split by a rule.

use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use gryt_core::discord_import::format_file_size as size;
use gryt_core::session::Command;
use gryt_core::storage as sg;

use crate::select::Pick;
use crate::theme::rgb;
use crate::{theme as t, toasts, ui, Client, Shared};

#[derive(Clone, Default)]
pub struct Ui {
    /// Why the overview didn't come, when it didn't.
    pub failed: Option<String>,
    pub free: Option<Free>,
    pub view: crate::storage_files::State,
}

/// The Free up space dialog's choices, and the server's count for them.
#[derive(Clone)]
pub struct Free {
    pub days: u64,
    pub bytes: u64,
    pub conversation: Option<String>,
    pub count: Option<sg::Purged>,
}

fn label(text: &str) -> gpui::Div {
    div()
        .text_size(px(11.0))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .child(text.to_uppercase())
}

fn muted(text: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(text.into())
}

fn section(first: bool) -> gpui::Div {
    div().flex().flex_col().gap_1().when(!first, |d| d.border_t_1().border_color(rgb(t::NEUTRAL_4)).pt_5())
}

pub fn tab(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    if view.storage_ui.view.files.is_some() {
        return crate::storage_files::view(view, cx);
    }
    let Some(o) = view.storage.as_ref() else {
        return match &view.storage_ui.failed {
            Some(why) => muted(if why == sg::TIMEOUT { sg::TOO_OLD } else { why.as_str() }.to_string()).py_6().into_any_element(),
            None => div().flex().justify_center().py_10().child(ui::spinner("storage-loading", 18.0)).into_any_element(),
        };
    };
    let pct = sg::percent(Some(o.used), o.limit);

    let used = section(true)
        .gap_4()
        .pb_6()
        .child(label(sg::SPACE_USED))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap_2()
                        .child(div().text_size(px(26.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(size(o.used)))
                        .children(o.limit.map(|l| muted(format!("of {}", size(l))))),
                )
                .child(ui::button("storage-free", ui::Tone::Primary, ui::Size::Small).child(sg::FREE_UP).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.open_free_up();
                        cx.notify();
                    }),
                )),
        )
        .children(o.limit.map(|_| crate::server_home::meter(pct)))
        .child(div().flex().flex_col().gap_3().pt_1().children(sg::kinds(o).into_iter().map(|(kind, bytes)| {
            let share = if o.used > 0 { bytes as f32 / o.used as f32 * 100.0 } else { 0.0 };
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(div().w(px(170.0)).flex_none().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sg::kind_label(kind)))
                .child(div().flex_1().min_w(px(0.0)).child(crate::server_home::bar(share.min(100.0), t::ACCENT)))
                .child(div().w(px(72.0)).flex_none().text_right().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(size(bytes)))
        })));

    let channels = section(false)
        .py_5()
        .child(div().pb_2().child(label(sg::BIGGEST_CHANNELS)))
        .when(o.channels.is_empty(), |d| d.child(muted(sg::NO_FILES)))
        .children(o.channels.iter().map(|c| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(40.0))
                .child(div().flex_1().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(sg::channel_label(c)))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{} files", c.files)))
                .child(div().w(px(72.0)).text_right().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).child(size(c.bytes)))
                .child({
                    let (id, label) = (c.conversation_id.clone(), sg::channel_label(c));
                    ui::button(gpui::SharedString::from(format!("storage-review-{id}")), ui::Tone::Neutral, ui::Size::XSmall).child(sg::REVIEW).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.open_files(Some(id.clone()), Some(label.clone()), cx);
                            cx.notify();
                        }),
                    )
                })
        }));

    let files = section(false)
        .child(
            div().flex().items_center().justify_between().pb_2().child(label(sg::BIGGEST_FILES)).child(
                div()
                    .id("storage-see-all")
                    .cursor_pointer()
                    .text_size(px(13.0))
                    .text_color(rgb(t::ACCENT))
                    .underline()
                    .child(sg::SEE_ALL)
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        this.open_files(None, None, cx);
                        cx.notify();
                    })),
            ),
        )
        .children(o.files.iter().map(|f| {
            let who = f.uploader_nickname.clone().unwrap_or_else(|| "Someone".into());
            let picture = f.uploader_avatar_file_id.as_deref().and_then(|id| view.server_file_url(id, true)).and_then(|u| crate::images::cache().get(&u));
            div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(40.0))
                .child(div().flex_1().min_w(px(0.0)).truncate().text_size(px(t::TEXT_SM)).child(f.original_name.clone().unwrap_or_else(|| "File".into())))
                .child(
                    div()
                        .w(px(160.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(ui::avatar(&who, picture, 22.0).flex_none())
                        .child(div().min_w(px(0.0)).truncate().text_size(px(13.0)).child(who)),
                )
                .child(div().w(px(72.0)).text_right().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).child(size(f.size)))
        }));

    div().flex().flex_col().max_w(px(720.0)).child(used).child(channels).child(files).into_any_element()
}

/// The dialog, over the settings one.
pub fn free_dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let free = view.storage_ui.free.clone()?;
    let o = view.storage.clone()?;
    let pick = |id: &'static str, options: Vec<(String, bool, Pick)>, cx: &mut Context<Client>| {
        let current = options.iter().find(|(_, on, _)| *on).map(|(l, _, _)| l.clone()).unwrap_or_default();
        div().w(px(160.0)).child(crate::select::select_small(id, current, options, cx))
    };
    let ages = sg::AGES
        .iter()
        .map(|&(l, d)| (l.to_string(), free.days == d, Rc::new(move |c: &mut Client| c.free_up_choose(|f| f.days = d)) as Pick))
        .collect();
    let sizes = sg::SIZES
        .iter()
        .map(|&(l, b)| (l.to_string(), free.bytes == b, Rc::new(move |c: &mut Client| c.free_up_choose(|f| f.bytes = b)) as Pick))
        .collect();
    let mut places: Vec<(String, bool, Pick)> =
        vec![(sg::ALL_CHANNELS.into(), free.conversation.is_none(), Rc::new(|c: &mut Client| c.free_up_choose(|f| f.conversation = None)))];
    for ch in o.channels.iter().filter(|c| c.channel_name.is_some()) {
        let id = ch.conversation_id.clone();
        let on = free.conversation.as_deref() == Some(id.as_str());
        places.push((sg::channel_label(ch), on, Rc::new(move |c: &mut Client| c.free_up_choose(|f| f.conversation = Some(id.clone())))));
    }
    let row = |name: &'static str, control: gpui::Div| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .min_h(px(48.0))
            .border_b_1()
            .border_color(rgb(t::NEUTRAL_4))
            .child(div().text_size(px(t::TEXT_SM)).child(name))
            .child(control)
    };
    let fields = div()
        .flex()
        .flex_col()
        .child(row(sg::OLDER_THAN, pick("storage-age", ages, cx)))
        .child(row(sg::BIGGER_THAN, pick("storage-size", sizes, cx)))
        .child(row(sg::IN, pick("storage-where", places, cx)));
    let count = free.count;
    let summary = div()
        .mt_4()
        .flex()
        .flex_col()
        .gap_2()
        .rounded(px(12.0))
        .bg(rgb(t::NEUTRAL_2))
        .px_4()
        .py(px(14.0))
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .child(
                    div()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(count.map_or_else(|| sg::COUNTING.to_string(), |c| format!("{} files", c.count))),
                )
                .children(count.map(|c| div().font_family(t::font_mono()).text_size(px(13.0)).child(size(c.bytes)))),
        )
        .children(count.map(|c| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(sg::after_line(o.used, c.bytes))))
        .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(sg::GONE_FOR_EVERYONE));

    let yes = cx.listener(|this, _, _, cx| {
        this.free_up_confirm();
        cx.notify();
    });
    let no = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").storage_ui.free = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("storage-free-dialog", sg::FREE_UP, sg::delete_label(count.map(|c| c.count)), Box::new(yes), Box::new(no));
    c.description = Some(div().child(sg::FREE_DESCRIPTION).into_any_element());
    c.children.push(fields.into_any_element());
    c.children.push(summary.into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

/// An answer to `storage:purge`. True when it was a delete, so the overview is asked again.
pub fn purged(st: &mut Shared, p: sg::Purged) -> bool {
    if p.dry_run {
        if let Some(f) = st.storage_ui.free.as_mut() {
            f.count = Some(p);
        }
        return false;
    }
    toasts::push(st, toasts::line("storage-purged", sg::purged_toast(&p), toasts::Tone::Good, crate::now_ms()));
    true
}

/// `storage:error`: the page says it while there's nothing to show, a toast otherwise.
pub fn refused(st: &mut Shared, why: String) {
    if st.storage.is_none() {
        st.storage_ui.failed = Some(why);
    } else {
        toasts::push(st, toasts::line("storage-error", why, toasts::Tone::Bad, crate::now_ms()));
    }
}

impl Client {
    /// `StorageTab` on mount. A server from before `storage:overview` never answers.
    pub fn ask_storage(&self, cx: &mut Context<Client>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            if st.permissions_known && !st.permissions.iter().any(|p| p == "manage_server") {
                return;
            }
            st.storage_ui.failed = None;
        }
        let _ = self.commands.send(Command::StorageOverview);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(15)).await;
            let _ = this.update(cx, |c, cx| {
                let mut st = c.shared.lock().expect("ui state");
                if st.storage.is_none() && st.storage_ui.failed.is_none() {
                    st.storage_ui.failed = Some(sg::TIMEOUT.into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_free_up(&self) {
        self.shared.lock().expect("ui state").storage_ui.free =
            Some(Free { days: sg::DEFAULT_AGE, bytes: sg::DEFAULT_SIZE, conversation: None, count: None });
        self.count_free_up();
    }

    /// A choice changed: the count starts again.
    pub fn free_up_choose(&self, change: impl Fn(&mut Free)) {
        {
            let mut st = self.shared.lock().expect("ui state");
            let Some(f) = st.storage_ui.free.as_mut() else { return };
            change(f);
            f.count = None;
        }
        self.count_free_up();
    }

    fn count_free_up(&self) {
        let free = self.shared.lock().expect("ui state").storage_ui.free.clone();
        if let Some(f) = free {
            let _ = self.commands.send(Command::StoragePurge(sg::purge_payload(f.days, f.bytes, f.conversation.as_deref(), true)));
        }
    }

    /// `settings storage free|age <days>|size <bytes>|where <id|all>|yes|no|full <used> <limit>`.
    pub fn storage_debug(&self, args: &[&str]) {
        match args {
            ["free"] => self.open_free_up(),
            ["age", d] => self.free_up_choose(|f| f.days = d.parse().unwrap_or(0)),
            ["size", b] => self.free_up_choose(|f| f.bytes = b.parse().unwrap_or(0)),
            ["where", "all"] => self.free_up_choose(|f| f.conversation = None),
            ["where", id] => self.free_up_choose(|f| f.conversation = Some(id.to_string())),
            ["yes"] => self.free_up_confirm(),
            ["no"] => self.shared.lock().expect("ui state").storage_ui.free = None,
            ["full", used, limit] => {
                let base = self.shared.lock().expect("ui state").http_base();
                crate::storage_full::record(&base, (used.parse().unwrap_or(0), limit.parse().unwrap_or(0)));
            }
            _ => println!("storage  usage: free|age <days>|size <bytes>|where <id|all>|yes|no|full <used> <limit>|files ..."),
        }
    }

    pub fn free_up_confirm(&self) {
        let mut st = self.shared.lock().expect("ui state");
        let Some(f) = st.storage_ui.free.clone() else { return };
        let refusal = match f.count {
            None => Some(sg::STILL_COUNTING),
            Some(c) if c.count == 0 => Some(sg::NONE_MATCH),
            Some(_) => None,
        };
        if let Some(why) = refusal {
            toasts::push(&mut st, toasts::line("storage-free", why, toasts::Tone::Plain, crate::now_ms()));
            return;
        }
        st.storage_ui.free = None;
        let _ = self.commands.send(Command::StoragePurge(sg::purge_payload(f.days, f.bytes, f.conversation.as_deref(), false)));
    }
}
