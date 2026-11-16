//! `FriendsPanel.tsx`: the Friends tab of the messages list.
//!
//! Requests first, then friends, across every server in one list. Each
//! friendship is still one server's, so a row names it — the same rule the
//! conversation list follows (GRYT-1134).
//!
//! `px-2 pb-2` and a scroll. A section's heading is `px-2.5 pb-1 pt-3` at
//! 12px semibold in `--gryt-muted` with the count on the right in tabular
//! figures, and a section with nothing in it is absent rather than empty.
//!
//! A request row is `gap-1.5 px-2.5 py-2` at `--gryt-radius-lg`: the face and
//! name, a line at `pl-11` in `--gryt-neutral-11`, then the buttons on the
//! same indent. A friend row is `gap-2.5 px-2.5 py-1.5` hovering to
//! `--gryt-neutral-3`, with the message button on the end.
//!
//! The two request kinds read differently on purpose. Incoming is somebody
//! asking. Unconfirmed is the server listing a friendship this device never
//! agreed to, and until you say yes here they cannot call you on this device
//! — `friend_list.rs` in Core has why the book is kept separately at all.
//!
//! One gap. The card opens from a row there, through `MemberIdentityCard` in
//! a popover; here the row opens the card this client already draws, and the
//! right-click menu is `ContextMenu` there and not built yet.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gpui::{div, img, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb};

use gryt_core::friend_list::{self as fl, Book, List, Row};

use crate::{emoji, icons, images, theme as t, ui, Client, Shared};

const FACE: f32 = 34.0;

/// `useAllFriends`: one book and one server list per host, for every
/// connected server at once. The panel is a list across all of them, so this
/// is a store for the process rather than one per connection.
pub struct Books {
    books: Mutex<HashMap<String, Book>>,
    lists: Mutex<HashMap<String, List>>,
    notified: Mutex<std::collections::HashSet<(String, String)>>,
}

pub fn store() -> &'static Books {
    static BOOKS: OnceLock<Books> = OnceLock::new();
    BOOKS.get_or_init(|| Books {
        books: Mutex::new(HashMap::new()),
        lists: Mutex::new(HashMap::new()),
        notified: Mutex::new(std::collections::HashSet::new()),
    })
}

impl Books {
    /// `firstNoticeOf`: true the first time this run hears of a request from them.
    pub fn first_notice(&self, host: &str, server_user_id: &str) -> bool {
        self.notified.lock().expect("friend notices").insert((host.to_string(), server_user_id.to_string()))
    }

    /// `friend:list` arriving: reconciled into the book rather than taken as
    /// it is.
    pub fn reconcile(&self, host: &str, list: List, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        let book = books.entry(host.to_string()).or_default();
        fl::reconcile(book, &list, now);
        self.lists
            .lock()
            .expect("friend lists")
            .insert(host.to_string(), list);
    }

    pub fn note_outbound(&self, host: &str, event: &str, server_user_id: &str, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        let book = books.entry(host.to_string()).or_default();
        fl::note_outbound(book, event, server_user_id, now);
    }

    pub fn confirm(&self, host: &str, person: &fl::Person, now: i64) {
        let mut books = self.books.lock().expect("friend books");
        fl::confirm(books.entry(host.to_string()).or_default(), person, now);
    }

    pub fn forget_host(&self, host: &str) {
        self.lists.lock().expect("friend lists").remove(host);
    }

    /// Everybody's ids on one server, for the contact guard's friend gate.
    pub fn ids_on(&self, host: &str) -> Vec<String> {
        self.books
            .lock()
            .expect("friend books")
            .get(host)
            .map(|b| b.friends.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// `incoming`, `unconfirmed` and `friends`, each across every server and
    /// sorted by name.
    pub fn groups(&self) -> (Vec<Entry>, Vec<Entry>, Vec<Entry>) {
        let books = self.books.lock().expect("friend books");
        let lists = self.lists.lock().expect("friend lists");
        let (mut incoming, mut unconfirmed, mut friends) =
            (Vec::new(), Vec::new(), Vec::new());
        for (host, list) in lists.iter() {
            let book = books.get(host).cloned().unwrap_or_default();
            for p in &list.incoming {
                incoming.push(Entry { host: host.clone(), person: p.clone() });
            }
            for p in &list.friends {
                let entry = Entry { host: host.clone(), person: p.clone() };
                if book.friends.contains_key(&p.server_user_id) {
                    friends.push(entry);
                } else {
                    unconfirmed.push(entry);
                }
            }
        }
        (incoming, unconfirmed, friends)
    }

    pub fn person(&self, host: &str, server_user_id: &str) -> Option<fl::Person> {
        self.lists
            .lock()
            .expect("friend lists")
            .get(host)?
            .friends
            .iter()
            .find(|p| p.server_user_id == server_user_id)
            .cloned()
    }

    /// Every request and friendship across the servers, for the debug dump
    /// and for the badge the tab will carry.
    #[allow(dead_code)]
    /// `useFriendState`: the book first, then what the server lists.
    pub fn state_of(&self, host: &str, server_user_id: &str) -> fl::State {
        let books = self.books.lock().expect("friend books");
        let lists = self.lists.lock().expect("friend lists");
        let empty = Book::default();
        fl::state(
            books.get(host).unwrap_or(&empty),
            lists.get(host),
            server_user_id,
        )
    }

    /// The name the server last carried for them, whichever list it was on.
    pub fn nickname(&self, host: &str, server_user_id: &str) -> Option<String> {
        let lists = self.lists.lock().expect("friend lists");
        let list = lists.get(host)?;
        list.friends
            .iter()
            .chain(list.incoming.iter())
            .chain(list.outgoing.iter())
            .find(|p| p.server_user_id == server_user_id)
            .and_then(|p| p.nickname.clone())
            .filter(|n| !n.is_empty())
    }

    /// Every request and friendship across the servers, for the debug dump
    /// and for the badge the tab will carry.
    #[allow(dead_code)]
    pub fn count(&self) -> usize {
        self.lists
            .lock()
            .expect("friend lists")
            .values()
            .map(|l| l.friends.len() + l.incoming.len())
            .sum()
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub host: String,
    pub person: fl::Person,
}

/// `rowOf`: the member list on that server is looked at first, so somebody
/// present gets their current nickname and their presence.
fn row_of(view: &Shared, entry: &Entry) -> Row {
    let member = (view.host == entry.host)
        .then(|| view.members.iter().find(|m| m.id == entry.person.server_user_id))
        .flatten();
    Row {
        host: entry.host.clone(),
        server_user_id: entry.person.server_user_id.clone(),
        name: fl::row_name(
            member.map(|m| m.name.as_str()),
            entry.person.nickname.as_deref(),
        ),
        present: member.is_some(),
    }
}

pub fn panel(view: &Shared, cx: &mut Context<Client>) -> AnyElement {
    let query = view.dm_query.clone();
    let (incoming, unconfirmed, friends) = store().groups();

    let rows = |entries: &[Entry]| {
        let mut out: Vec<Row> = entries.iter().map(|e| row_of(view, e)).collect();
        fl::by_name(&mut out);
        out
    };
    let incoming = rows(&incoming);
    let unconfirmed = rows(&unconfirmed);
    let friends = rows(&friends);

    if incoming.is_empty() && unconfirmed.is_empty() && friends.is_empty() {
        return div()
            .px_4()
            .py_2()
            .text_size(px(t::TEXT_XS))
            .text_color(rgb(t::MUTED))
            .child(fl::EMPTY_NOTE)
            .into_any_element();
    }

    let server_name = |host: &str| crate::dm_feeds::store().name(host);
    let keep = |r: &Row| fl::matches(r, &server_name(&r.host), &query);
    let shown_incoming: Vec<Row> = incoming.iter().filter(|r| keep(r)).cloned().collect();
    let shown_unconfirmed: Vec<Row> =
        unconfirmed.iter().filter(|r| keep(r)).cloned().collect();
    let shown_friends: Vec<Row> = friends.iter().filter(|r| keep(r)).cloned().collect();
    // Worked out over the friends only, as there.
    let clashing = fl::clashes(&friends);

    let requests = shown_incoming.len() + shown_unconfirmed.len();
    let mut body = div()
        .id("friends-panel")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(0.0))
        .overflow_y_scroll()
        .px_2()
        .pb_2();

    if requests > 0 {
        body = body
            .child(heading("Requests", requests))
            .children(
                shown_incoming
                    .iter()
                    .map(|r| request(r, fl::WANTS_LINE, true, cx))
                    .collect::<Vec<_>>(),
            )
            .children(
                shown_unconfirmed
                    .iter()
                    .map(|r| request(r, fl::UNCONFIRMED_LINE, false, cx))
                    .collect::<Vec<_>>(),
            );
    }
    if !shown_friends.is_empty() {
        body = body.child(heading("Friends", shown_friends.len())).children(
            shown_friends
                .iter()
                .map(|r| friend(view, r, &server_name(&r.host), clashing.contains(&r.name), cx))
                .collect::<Vec<_>>(),
        );
    }
    if !query.trim().is_empty() && requests + shown_friends.len() == 0 {
        body = body.child(
            div()
                .px(px(10.0))
                .py_2()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .child(fl::no_match_note(&query)),
        );
    }
    body.into_any_element()
}

fn heading(title: &str, count: usize) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .px(px(10.0))
        .pb_1()
        .pt_3()
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_semibold())
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(rgb(t::MUTED))
        .child(title.to_string())
        .child(div().ml_auto().child(count.to_string()))
        .into_any_element()
}

/// The face at 34px with a presence dot cut out of the corner by the panel's
/// own colour, absent rather than grey where the member list has nothing.
fn face(view: &Shared, r: &Row) -> AnyElement {
    let presence = (view.host == r.host)
        .then(|| {
            view.members
                .iter()
                .find(|m| m.id == r.server_user_id)
                .map(|m| m.presence.clone())
        })
        .flatten();
    let worn = (view.host == r.host).then(|| view.worn_of(&r.server_user_id)).flatten();
    let disc = match crate::owls::designed_for(&r.name, worn)
        .or_else(|| view.avatar_url(&r.server_user_id).and_then(|url| images::cache().get(&url)))
    {
        Some(image) => img(image)
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .into_any_element(),
        None => div()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .size(px(FACE))
            .rounded(px(FACE / 2.0))
            .bg(rgb(t::tile_colour(&r.server_user_id)))
            .text_size(px(FACE * 0.4))
            .text_color(rgb(t::ON_ACCENT))
            .child(crate::ui::owl_fill(&r.name))
            .into_any_element(),
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .child(disc)
        .children(presence.map(|p| {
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
                        .bg(rgb(t::presence_colour(&p))),
                )
        }))
        .into_any_element()
}

/// The name over the server it came through, which is what a row is before
/// anything is said about them.
fn who(view: &Shared, r: &Row, server_name: &str) -> AnyElement {
    div()
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(10.0))
        .child(face(view, r))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(
                            // `ServerMark`, a 14px tile at radius 5.
                            div()
                                .flex_none()
                                .size(px(14.0))
                                .rounded(px(5.0))
                                .bg(rgb(t::tile_colour(server_name))),
                        )
                        .child(server_name.to_string()),
                ),
        )
        .into_any_element()
}

fn request(r: &Row, line: &str, asking: bool, cx: &mut Context<Client>) -> AnyElement {
    let server_name = crate::dm_feeds::store().name(&r.host);
    // `pl-11`: the buttons and the line sit under the name rather than under
    // the face, so the row reads as one block.
    let indent = px(44.0);
    let (yes, no) = if asking { ("Accept", "Decline") } else { ("Add", "Remove") };
    let yes_args = (r.host.clone(), r.server_user_id.clone(), asking);
    let no_args = (r.host.clone(), r.server_user_id.clone(), asking);

    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(6.0))
        .rounded(px(t::radius_lg()))
        .px(px(10.0))
        .py_2()
        .child(who_for_request(r, &server_name, cx))
        .child(
            div()
                .pl(indent)
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::NEUTRAL_11))
                .child(line.to_string()),
        )
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .pl(indent)
                .child(
                    ui::button(
                        gpui::SharedString::from(format!("friend-yes-{}", r.server_user_id)),
                        ui::Tone::Primary,
                        ui::Size::XSmall,
                    )
                    .flex_none()
                    .child(crate::ui::lift(yes))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let (host, id, asking) = yes_args.clone();
                            if asking {
                                this.friend_action(&host, "accept", &id);
                            } else {
                                this.confirm_server_friend(&host, &id);
                            }
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    ui::button(
                        gpui::SharedString::from(format!("friend-no-{}", r.server_user_id)),
                        ui::Tone::Neutral,
                        ui::Size::XSmall,
                    )
                    .flex_none()
                    .child(crate::ui::lift(no))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            let (host, id, asking) = no_args.clone();
                            this.friend_action(
                                &host,
                                if asking { "decline" } else { "remove" },
                                &id,
                            );
                            cx.notify();
                        }),
                    ),
                ),
        )
        .into_any_element()
}

/// The request row's own `who`, which is a button opening their card there.
fn who_for_request(r: &Row, server_name: &str, cx: &mut Context<Client>) -> AnyElement {
    let id = r.server_user_id.clone();
    div()
        .id(gpui::SharedString::from(format!("friend-who-{}", r.server_user_id)))
        .flex()
        .min_w(px(0.0))
        .items_center()
        .gap(px(10.0))
        .rounded(px(t::radius_md()))
        .cursor_pointer()
        .hover(|d| d.bg(rgb(t::NEUTRAL_3)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_none()
                .size(px(FACE))
                .rounded(px(FACE / 2.0))
                .bg(rgb(t::tile_colour(&r.server_user_id)))
                .text_size(px(FACE * 0.4))
                .text_color(rgb(t::ON_ACCENT))
                .child(crate::ui::owl_fill(&r.name)),
        )
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(
                            div()
                                .flex_none()
                                .size(px(14.0))
                                .rounded(px(5.0))
                                .bg(rgb(t::tile_colour(server_name))),
                        )
                        .child(server_name.to_string()),
                ),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                this.toggle_card(&id);
                cx.notify();
            }),
        )
        .into_any_element()
}

fn friend(
    view: &Shared,
    r: &Row,
    server_name: &str,
    clashing: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    let member = (view.host == r.host)
        .then(|| view.members.iter().find(|m| m.id == r.server_user_id))
        .flatten();
    let label = member.map(|m| t::presence_label(&m.presence).to_string());
    let line = fl::status_line(
        member.map(|m| m.presence.as_str()),
        label.as_deref(),
        member.and_then(|m| m.activity.as_deref()),
        server_name,
        clashing,
    );
    let open = (r.host.clone(), r.server_user_id.clone());

    div()
        .id(gpui::SharedString::from(format!("friend-{}", r.server_user_id)))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .rounded(px(t::radius_lg()))
        .px(px(10.0))
        .py(px(6.0))
        .hover(|d| d.bg(rgb(t::NEUTRAL_3)))
        .child(face(view, r))
        .child(
            div()
                .flex()
                .min_w(px(0.0))
                .flex_1()
                .flex_col()
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_SM))
                        .font_family(t::font_body_semibold())
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(emoji::shortcodes(&r.name).to_string()),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_size(px(t::TEXT_XS))
                        .text_color(rgb(t::MUTED))
                        .child(line),
                ),
        )
        .child(
            ui::button(
                gpui::SharedString::from(format!("friend-msg-{}", r.server_user_id)),
                ui::Tone::Neutral,
                ui::Size::Small,
            )
            .flex_none()
            .child(icons::icon(icons::CHAT_TEARDROP_TEXT_FILL, 14.0, t::TEXT))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    let (host, id) = open.clone();
                    this.message_person(&host, &id);
                    cx.notify();
                }),
            ),
        )
        .into_any_element()
}

/// `who` is the full version with a presence dot, used by the friend rows.
/// Kept because `MobileFriendsPanel` will want it.
#[allow(dead_code)]
pub fn who_row(view: &Shared, r: &Row, server_name: &str) -> AnyElement {
    who(view, r, server_name)
}
