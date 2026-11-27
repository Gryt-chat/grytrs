//! `StorageTab.tsx`'s `FilesView`: every file, or one channel's, as a table
//! that sorts by its headers, with a search, a type filter, a menu per row
//! and a bar for the ticked ones. Ticks are kept per server until a restart,
//! as `storageSelection.ts` keeps them until a reload.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, MouseButton};

use gryt_core::discord_import::format_file_size as size;
use gryt_core::session::Command;
use gryt_core::storage::{self as sg, Sort};

use crate::composer::Composer;
use crate::select::Pick;
use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, toasts, ui, Client, Shared};

#[derive(Clone)]
pub struct Files {
    pub conversation: Option<String>,
    pub label: Option<String>,
    pub q: String,
    pub kind: Option<&'static str>,
    pub sort: Sort,
    pub ascending: bool,
    pub page: Option<sg::FilesPage>,
}

#[derive(Clone, Default)]
pub struct State {
    pub files: Option<Files>,
    /// Ticked files and their sizes.
    pub picked: BTreeMap<String, u64>,
    /// The row whose menu is open.
    pub menu: Option<String>,
    /// The delete waiting for a yes: one file, or empty for the ticked ones.
    pub confirm: Option<Vec<sg::File>>,
    /// Answers still to come for a delete, and what they've said so far.
    pub deleting: Option<(usize, sg::Deleted)>,
}

thread_local!(static SEARCH: RefCell<Option<Entity<Composer>>> = const { RefCell::new(None) });


fn payload(f: &Files, offset: u64) -> serde_json::Value {
    sg::files_payload(f.conversation.as_deref(), f.kind, &f.q, f.sort, f.ascending, offset)
}

/// An answer to `storage:files`. A later page is added to what's shown.
pub fn page(st: &mut Shared, next: sg::FilesPage) {
    let Some(f) = st.storage_ui.view.files.as_mut() else { return };
    f.page = Some(match f.page.take() {
        Some(mut prev) if next.offset > 0 => {
            prev.items.extend(next.items);
            sg::FilesPage { items: prev.items, ..next }
        }
        _ => next,
    });
}

/// An answer to `storage:delete`. Once the last one is in: the toast, and the first page again.
pub fn deleted(st: &mut Shared, d: sg::Deleted) -> Option<serde_json::Value> {
    let (left, sum) = st.storage_ui.view.deleting.as_mut()?;
    *left -= 1;
    sum.deleted += d.deleted;
    sum.bytes += d.bytes;
    if *left > 0 {
        return None;
    }
    let sum = *sum;
    st.storage_ui.view.deleting = None;
    toasts::push(st, toasts::line("storage-deleted", sg::deleted_toast(&sum), toasts::Tone::Good, crate::now_ms()));
    st.storage_ui.view.files.as_ref().map(|f| payload(f, 0))
}

fn label(text: &str) -> gpui::Div {
    div().text_size(px(11.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(text.to_uppercase())
}

const COLS: [f32; 4] = [36.0, 160.0, 110.0, 84.0];

pub fn view(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let s = &view.storage_ui.view;
    let Some(f) = s.files.clone() else { return div().into_any_element() };
    let field = SEARCH.with(|s| s.borrow().clone());
    let typed = field.as_ref().map(|e| e.read(cx).text().to_string()).unwrap_or_default();
    if typed != f.q {
        let me = cx.entity();
        cx.defer(move |cx| me.update(cx, |c, cx| c.files_search(typed, cx)));
    }
    let items = f.page.as_ref().map(|p| p.items.clone()).unwrap_or_default();

    let header = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(
            ui::icon_button("storage-files-back", ui::Tone::Neutral, ui::Size::XSmall)
                .aria_label("Back to Storage")
                .child(icons::icon(icons::CARET_LEFT_BOLD, 12.0, t::TEXT))
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    this.files_back(cx);
                    cx.notify();
                })),
        )
        .child(div().text_size(px(15.0)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(sg::FILES))
        .children(f.page.as_ref().map(|p| div().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sg::files_line(f.label.as_deref(), p))));

    let kinds: Vec<(String, bool, Pick)> = sg::KINDS
        .iter()
        .map(|&(l, k)| (l.to_string(), f.kind == k, Rc::new(move |c: &mut Client| c.files_change(|f| f.kind = k)) as Pick))
        .collect();
    let kind_label = sg::KINDS.iter().find(|(_, k)| *k == f.kind).map(|(l, _)| l.to_string()).unwrap_or_default();
    let filters = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(div().flex_1().min_w(px(220.0)).overflow_hidden().rounded(px(t::radius_field())).children(field))
        .child(div().w(px(144.0)).child(crate::select::select_small("storage-kind", kind_label, kinds, cx)));

    let head = |sort: Sort, name: &'static str, right: bool, cx: &mut Context<Client>| {
        let on = f.sort == sort;
        let arrow = if !on { "" } else if f.ascending { " \u{25b2}" } else { " \u{25bc}" };
        div()
            .id(gpui::SharedString::from(format!("storage-sort-{}", sort.value())))
            .when(right, |d| d.flex().justify_end())
            .px(px(6.0))
            .py_1()
            .cursor_pointer()
            .text_color(rgb(if on { t::TEXT } else { t::MUTED }))
            .child(label(&format!("{name}{arrow}")))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.files_sort(sort);
                cx.notify();
            }))
    };
    let head_row = div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .py(px(6.0))
        .border_b_1()
        .border_color(rgb(t::NEUTRAL_4))
        .child(div().w(px(COLS[0])).flex_none())
        .child(div().flex_1().min_w(px(0.0)).child(head(Sort::Name, "Name", false, cx)))
        .child(div().w(px(COLS[1])).flex_none().child(head(Sort::Uploader, "Posted by", false, cx)))
        .child(div().w(px(COLS[2])).flex_none().child(head(Sort::Date, "Date", false, cx)))
        .child(div().w(px(COLS[3])).flex_none().child(head(Sort::Size, "Size", true, cx)))
        .child(div().w(px(36.0)).flex_none());

    let mut table = div().flex().flex_col().pb(px(80.0)).child(head_row);
    match &f.page {
        None => table = table.child(div().flex().justify_center().py_8().child(ui::spinner("storage-files-loading", 16.0))),
        Some(_) if items.is_empty() => table = table.child(div().py_8().text_center().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).child(sg::NO_MATCH)),
        _ => {}
    }
    let media: Vec<String> = items.iter().filter(|i| sg::is_media(i)).map(|i| i.file_id.clone()).collect();
    for (i, file) in items.iter().enumerate() {
        table = table.child(row(view, &f, file, i, &media, cx));
    }
    if let Some(p) = &f.page
        && (items.len() as u64) < p.total
    {
        let at = items.len() as u64;
        table = table.child(
            div().flex().justify_center().pt_3().child(
                ui::button("storage-files-more", ui::Tone::Neutral, ui::Size::Small).child(sg::SHOW_MORE).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.files_fetch(at);
                        cx.notify();
                    }),
                ),
            ),
        );
    }

    let bar = (!s.picked.is_empty()).then(|| {
        let n = s.picked.len();
        let bytes: u64 = s.picked.values().sum();
        let shown = items.clone();
        div()
            .absolute()
            .bottom(px(12.0))
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(t::radius_full()))
            .border_1()
            .border_color(rgb(t::NEUTRAL_5))
            .bg(rgb(t::NEUTRAL_4))
            .py_2()
            .pr_2()
            .pl_5()
            .child(div().flex_1().text_size(px(13.0)).child(sg::selected_line(n, bytes)))
            .child(ui::button("storage-deselect", ui::Tone::Ghost, ui::Size::Small).child(sg::DESELECT_ALL).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").storage_ui.view.picked.clear();
                    cx.notify();
                }),
            ))
            .child(ui::button("storage-select-shown", ui::Tone::Ghost, ui::Size::Small).child(sg::SELECT_SHOWN).on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    for f in &shown {
                        st.storage_ui.view.picked.insert(f.file_id.clone(), f.size);
                    }
                    cx.notify();
                }),
            ))
            .child(ui::button("storage-delete-picked", ui::Tone::Danger, ui::Size::Small).child(sg::delete_many(n)).on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.shared.lock().expect("ui state").storage_ui.view.confirm = Some(Vec::new());
                    cx.notify();
                }),
            ))
    });

    div()
        .relative()
        .flex()
        .flex_col()
        .gap_3()
        .min_h_full()
        .child(header)
        .child(filters)
        .child(table)
        .children(bar)
        .into_any_element()
}

fn row(view: &Shared, f: &Files, file: &sg::File, i: usize, media: &[String], cx: &mut Context<Client>) -> AnyElement {
    let s = &view.storage_ui.view;
    let id = file.file_id.clone();
    let on = s.picked.contains_key(&id);
    let name = file.original_name.clone().unwrap_or_else(|| "File".into());
    let who = file.uploader_nickname.clone().unwrap_or_else(|| "Someone".into());
    let picture = file.uploader_avatar_file_id.as_deref().and_then(|a| view.server_file_url(a, true)).and_then(|u| crate::images::cache().get(&u));
    let at = media.iter().position(|m| *m == id);
    let gallery = media.to_vec();
    let under = match (&file.thread_title, &file.channel_name) {
        (Some(t), _) => Some(format!("Thread: {t}")),
        (None, Some(c)) if f.conversation.is_none() => Some(format!("#{c}")),
        _ => None,
    };
    let (tick_id, tick_size) = (id.clone(), file.size);
    let name_el = div()
        .id(gpui::SharedString::from(format!("storage-name-{i}")))
        .truncate()
        .text_size(px(t::TEXT_SM))
        .child(name)
        .when_some(at, |d, at| {
            let gallery = gallery.clone();
            d.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.open_lightbox(gallery.clone(), at);
                cx.notify();
            }))
        });
    let menu_open = s.menu.as_deref() == Some(id.as_str());
    let menu_id = id.clone();
    let trigger = ui::icon_button(gpui::SharedString::from(format!("storage-more-{i}")), ui::Tone::Ghost, ui::Size::XSmall)
        .child(icons::icon(icons::DOTS_THREE_BOLD, 14.0, t::TEXT))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            let m = &mut st.storage_ui.view.menu;
            *m = if m.as_deref() == Some(menu_id.as_str()) { None } else { Some(menu_id.clone()) };
            cx.notify();
        }));
    let menu = menu_open.then(|| menu(file, at.map(|a| (gallery.clone(), a)), cx));

    div()
        .flex()
        .items_center()
        .gap_2()
        .px_2()
        .min_h(px(48.0))
        .rounded(px(12.0))
        .when(on, |d| d.bg(rgb(t::ACCENT_2)))
        .child(
            div()
                .id(gpui::SharedString::from(format!("storage-tick-{i}")))
                .w(px(COLS[0]))
                .flex_none()
                .cursor_pointer()
                .child(crate::bug_report::checkbox(on))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                    let mut st = this.shared.lock().expect("ui state");
                    let picked = &mut st.storage_ui.view.picked;
                    if picked.remove(&tick_id).is_none() {
                        picked.insert(tick_id.clone(), tick_size);
                    }
                    cx.notify();
                })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .child(name_el)
                .children(under.map(|u| div().truncate().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(u))),
        )
        .child(
            div()
                .w(px(COLS[1]))
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .child(ui::avatar(&who, picture, 22.0).flex_none())
                .child(div().min_w(px(0.0)).truncate().text_size(px(13.0)).child(who)),
        )
        .child(div().w(px(COLS[2])).flex_none().text_size(px(13.0)).text_color(rgb(t::MUTED)).child(sg::date(&file.created_at)))
        .child(div().w(px(COLS[3])).flex_none().flex().justify_end().font_family(t::font_mono()).text_size(px(t::TEXT_XS)).child(size(file.size)))
        .child(div().relative().w(px(36.0)).flex_none().child(trigger).children(menu.map(|m| gpui::deferred(m).with_priority(1))))
        .into_any_element()
}

fn menu(file: &sg::File, preview: Option<(Vec<String>, usize)>, cx: &mut Context<Client>) -> AnyElement {
    let item = |id: &'static str, text: &'static str, colour: u32| {
        div()
            .id(id)
            .px_3()
            .py(px(6.0))
            .rounded(px(t::radius_md()))
            .cursor_pointer()
            .text_size(px(t::TEXT_SM))
            .text_color(rgb(colour))
            .hover(|d| d.bg(rgba(t::NEUTRAL_A3)))
            .child(text)
    };
    let (conversation, message) = (file.conversation_id.clone(), file.message_id.clone());
    let one = file.clone();
    div()
        .absolute()
        .top(px(32.0))
        .right_0()
        .flex()
        .flex_col()
        .min_w(px(176.0))
        .p_2()
        .rounded(px(t::radius_popup()))
        .bg(rgb(t::SURFACE))
        .border_1()
        .border_color(rgb(t::BORDER))
        .occlude()
        .children(preview.map(|(gallery, at)| {
            item("storage-menu-preview", sg::PREVIEW, t::TEXT).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                this.shared.lock().expect("ui state").storage_ui.view.menu = None;
                this.open_lightbox(gallery.clone(), at);
                cx.notify();
            }))
        }))
        .child(item("storage-menu-go", sg::GO_TO, t::TEXT).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            this.files_go_to(&conversation, &message);
            cx.notify();
        })))
        .child(div().my_1().h(px(1.0)).bg(rgb(t::BORDER)))
        .child(item("storage-menu-delete", sg::DELETE, t::TEXT).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            let mut st = this.shared.lock().expect("ui state");
            st.storage_ui.view.menu = None;
            st.storage_ui.view.confirm = Some(vec![one.clone()]);
            cx.notify();
        })))
        .into_any_element()
}

/// The delete's confirmation, over the settings dialog.
pub fn confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let list = view.storage_ui.view.confirm.clone()?;
    let picked = &view.storage_ui.view.picked;
    let (title, description) = match list.first() {
        Some(f) if list.len() == 1 => (sg::confirm_one_title(f), sg::confirm_one(f)),
        _ => (sg::confirm_many_title(picked.len()), sg::confirm_many(picked.values().sum())),
    };
    let yes = cx.listener(move |this, _, _, cx| {
        this.files_delete(list.iter().map(|f| f.file_id.clone()).collect());
        cx.notify();
    });
    let no = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").storage_ui.view.confirm = None;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("storage-files-confirm", title, sg::DELETE, Box::new(yes), Box::new(no));
    c.description = Some(div().child(description).into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}

impl Client {
    pub fn open_files(&self, conversation: Option<String>, label: Option<String>, cx: &mut Context<Client>) {
        let files = Files { conversation, label, q: String::new(), kind: None, sort: Sort::Size, ascending: false, page: None };
        self.commands.send(Command::StorageFiles(payload(&files, 0))).ok();
        let mut st = self.shared.lock().expect("ui state");
        st.storage_ui.view.files = Some(files);
        st.storage_ui.view.menu = None;
        drop(st);
        let target = self.target.clone();
        let field = cx.new(move |cx| Composer::field(cx, target, sg::SEARCH));
        SEARCH.with(|s| *s.borrow_mut() = Some(field));
    }

    fn files_back(&self, cx: &mut Context<Client>) {
        self.shared.lock().expect("ui state").storage_ui.view.files = None;
        self.ask_storage(cx);
    }

    /// A filter or the sort changed: the first page again.
    pub fn files_change(&self, change: impl Fn(&mut Files)) {
        let ask = {
            let mut st = self.shared.lock().expect("ui state");
            let Some(f) = st.storage_ui.view.files.as_mut() else { return };
            change(f);
            payload(f, 0)
        };
        let _ = self.commands.send(Command::StorageFiles(ask));
    }

    pub fn files_fetch(&self, offset: u64) {
        let ask = self.shared.lock().expect("ui state").storage_ui.view.files.as_ref().map(|f| payload(f, offset));
        if let Some(ask) = ask {
            let _ = self.commands.send(Command::StorageFiles(ask));
        }
    }

    fn files_sort(&self, sort: Sort) {
        self.files_change(|f| {
            if f.sort == sort {
                f.ascending = !f.ascending;
            } else {
                f.sort = sort;
                f.ascending = sort.starts_ascending();
            }
        });
    }

    /// Typing asks again 250ms after the last key.
    fn files_search(&self, typed: String, cx: &mut Context<Client>) {
        {
            let mut st = self.shared.lock().expect("ui state");
            let Some(f) = st.storage_ui.view.files.as_mut() else { return };
            if f.q == typed {
                return;
            }
            f.q = typed.clone();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
            let _ = this.update(cx, |c, _| {
                let still = c.shared.lock().expect("ui state").storage_ui.view.files.as_ref().is_some_and(|f| f.q == typed);
                if still {
                    c.files_fetch(0);
                }
            });
        })
        .detach();
    }

    fn files_go_to(&mut self, conversation: &str, message: &str) {
        self.shared.lock().expect("ui state").storage_ui.view.menu = None;
        self.close_server_settings();
        self.open_channel(conversation);
        self.jump_to_message(message);
    }

    pub fn files_delete(&self, ids: Vec<String>) {
        let ids = {
            let mut st = self.shared.lock().expect("ui state");
            let v = &mut st.storage_ui.view;
            v.confirm = None;
            let ids = if ids.is_empty() { v.picked.keys().cloned().collect() } else { ids };
            for id in &ids {
                v.picked.remove(id);
            }
            let chunks = ids.len().div_ceil(sg::DELETE_CHUNK);
            if chunks == 0 {
                return;
            }
            v.deleting = Some((chunks, sg::Deleted::default()));
            ids
        };
        for chunk in ids.chunks(sg::DELETE_CHUNK) {
            let _ = self.commands.send(Command::StorageDelete(chunk.to_vec()));
        }
    }

    /// `settings storage files [conversation]|search <text>|kind <k|all>|sort <s>|more|tick <n>|menu <n>|delete <n>|picked|yes|no`.
    pub fn files_debug(&mut self, args: &[&str], cx: &mut Context<Client>) {
        let nth = |c: &Client, n: &str| -> Option<sg::File> {
            let st = c.shared.lock().expect("ui state");
            st.storage_ui.view.files.as_ref()?.page.as_ref()?.items.get(n.parse::<usize>().ok()?).cloned()
        };
        match args {
            [] => self.open_files(None, None, cx),
            ["search", words @ ..] => {
                let text = words.join(" ");
                if let Some(f) = SEARCH.with(|s| s.borrow().clone()) {
                    f.update(cx, |f, cx| f.set_text_quietly(text, cx));
                }
            }
            ["kind", k] => {
                let kind = sg::KINDS.iter().find(|(_, v)| v.is_some_and(|v| v == *k)).and_then(|(_, v)| *v);
                self.files_change(|f| f.kind = kind);
            }
            ["sort", s] => self.files_sort(match *s {
                "name" => Sort::Name,
                "date" => Sort::Date,
                "uploader" => Sort::Uploader,
                _ => Sort::Size,
            }),
            ["more"] => {
                let at = self.shared.lock().expect("ui state").storage_ui.view.files.as_ref().and_then(|f| f.page.as_ref()).map_or(0, |p| p.items.len() as u64);
                self.files_fetch(at);
            }
            ["tick", n] => {
                if let Some(f) = nth(self, n) {
                    self.shared.lock().expect("ui state").storage_ui.view.picked.insert(f.file_id, f.size);
                }
            }
            ["menu", n] => self.shared.lock().expect("ui state").storage_ui.view.menu = nth(self, n).map(|f| f.file_id),
            ["delete", n] => self.shared.lock().expect("ui state").storage_ui.view.confirm = nth(self, n).map(|f| vec![f]),
            ["picked"] => self.shared.lock().expect("ui state").storage_ui.view.confirm = Some(Vec::new()),
            ["yes"] => {
                let list = self.shared.lock().expect("ui state").storage_ui.view.confirm.clone();
                if let Some(list) = list {
                    self.files_delete(list.into_iter().map(|f| f.file_id).collect());
                }
            }
            ["no"] => self.shared.lock().expect("ui state").storage_ui.view.confirm = None,
            [conversation] => self.open_files(Some(conversation.to_string()), Some(format!("#{conversation}")), cx),
            _ => println!("storage  files usage: [conversation]|search <text>|kind <k>|sort <s>|more|tick <n>|menu <n>|delete <n>|picked|yes|no"),
        }
    }
}
