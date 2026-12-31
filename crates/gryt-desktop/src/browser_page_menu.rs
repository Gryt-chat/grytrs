use gryt_core::lang::tr;
use gryt_core::trf;
use std::sync::Mutex;

use gpui::{AnyElement, ClipboardItem, Context, CursorStyle, Pixels, Point, div, prelude::*, px};
use gryt_core::page_list::Point as On;
use gryt_core::shared_input::{Action, POINTERS, address};
use serde_json::Value;

use crate::chat::{menu_item, menu_rule};
use crate::shared_browser::{Page, act, paste};
use crate::{Client, icons, theme as t, ui};

// What was under a right click on the shared page. The page itself says so, so nothing in it is trusted.
#[derive(Clone, Default, PartialEq, Debug)]
struct Under {
    link: String,
    image: String,
    text: String,
    field: bool,
}

impl Under {
    fn read(text: &str) -> Under {
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let web = |k: &str| v[k].as_str().filter(|u| address(u).as_deref() == Some(u)).unwrap_or_default().to_string();
        Under { link: web("link"), image: web("image"), text: v["text"].as_str().unwrap_or_default().trim().to_string(), field: v["field"] == true }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Pick {
    OpenLink,
    CopyLink,
    OpenImage,
    CopyImage,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Search,
    Back,
    Forward,
    Reload,
}

// The groups a menu has, most specific first, as other browsers order them.
fn groups(u: &Under) -> Vec<Vec<Pick>> {
    use Pick::*;
    let mut all = vec![];
    if !u.link.is_empty() {
        all.push(vec![OpenLink, CopyLink]);
    }
    if !u.image.is_empty() {
        all.push(vec![OpenImage, CopyImage]);
    }
    match (u.field, u.text.is_empty()) {
        (true, false) => all.push(vec![Cut, Copy, Paste, SelectAll]),
        (true, true) => all.push(vec![Paste, SelectAll]),
        (false, false) => all.push(vec![Copy, Search]),
        (false, true) => {}
    }
    if all.is_empty() {
        all.push(vec![Back, Forward, Reload]);
    }
    all
}

static AT: Mutex<Option<Point<Pixels>>> = Mutex::new(None);
static OPEN: Mutex<Option<(Point<Pixels>, Under)>> = Mutex::new(None);

pub fn pressed(at: Point<Pixels>) {
    *AT.lock().unwrap() = Some(at);
    *OPEN.lock().unwrap() = None;
}

pub fn open(text: &str) {
    *OPEN.lock().unwrap() = AT.lock().unwrap().map(|at| (at, Under::read(text)));
}

fn shut() {
    *OPEN.lock().unwrap() = None;
}

pub fn menu(page: Page, site: (String, String), cx: &mut Context<Client>) -> Option<AnyElement> {
    let (at, under) = OPEN.lock().unwrap().clone()?;
    let mut rows = vec![];
    for group in groups(&under) {
        if !rows.is_empty() {
            rows.push(menu_rule());
        }
        rows.extend(group.into_iter().map(|p| row(p, &under, page, &site, cx)));
    }
    let popup = ui::popover("browser-page-menu").p(px(4.0)).min_w(px(200.0)).occlude().on_mouse_down_out(cx.listener(|_, _, _, cx| {
        shut();
        cx.notify();
    })).children(rows);
    Some(gpui::deferred(ui::edge_padded(at, gpui::Anchor::TopLeft, popup)).with_priority(2).into_any_element())
}

fn row(pick: Pick, u: &Under, page: Page, site: &(String, String), cx: &mut Context<Client>) -> AnyElement {
    let short = |s: &str| if s.chars().count() > 24 { format!("{}\u{2026}", s.chars().take(24).collect::<String>()) } else { s.to_string() };
    let (id, icon, label) = match pick {
        Pick::OpenLink => ("page-open-link", icons::ARROW_SQUARE_OUT_FILL, tr("Open link in new tab").to_string()),
        Pick::CopyLink => ("page-copy-link", icons::LINK_FILL, tr("Copy link address").into()),
        Pick::OpenImage => ("page-open-image", icons::IMAGE_FILL, tr("Open image in new tab").into()),
        Pick::CopyImage => ("page-copy-image", icons::COPY_FILL, tr("Copy image address").into()),
        Pick::Cut => ("page-cut", icons::SCISSORS_FILL, tr("Cut").into()),
        Pick::Copy => ("page-copy", icons::COPY_FILL, tr("Copy").into()),
        Pick::Paste => ("page-paste", icons::CLIPBOARD_TEXT_FILL, tr("Paste").into()),
        Pick::SelectAll => ("page-select-all", icons::SELECTION_ALL_FILL, tr("Select all").into()),
        Pick::Search => ("page-search", icons::MAGNIFYING_GLASS_BOLD, trf!("Search Google for \u{201c}{text}\u{201d}", text = short(&u.text))),
        Pick::Back => ("page-back", icons::CARET_LEFT_BOLD, tr("Back").into()),
        Pick::Forward => ("page-forward", icons::CARET_RIGHT_BOLD, tr("Forward").into()),
        Pick::Reload => ("page-reload", icons::ARROWS_CLOCKWISE_BOLD, tr("Reload").into()),
    };
    let (u, site) = (u.clone(), site.clone());
    menu_item(id, icon, label, t::TEXT, move |_, _, cx| {
        shut();
        let send = |a: Action| act(page.host, page.track, (0, 0), &a);
        match pick {
            Pick::OpenLink => send(Action::Open(u.link.clone())),
            Pick::OpenImage => send(Action::Open(u.image.clone())),
            Pick::CopyLink => cx.write_to_clipboard(ClipboardItem::new_string(u.link.clone())),
            Pick::CopyImage => cx.write_to_clipboard(ClipboardItem::new_string(u.image.clone())),
            Pick::Cut | Pick::Copy => send(Action::Copy { cut: pick == Pick::Cut }),
            Pick::Paste => paste(cx.weak_entity(), page, site.clone(), cx),
            Pick::SelectAll => {
                send(Action::KeyDown { key: "a".into(), text: String::new(), mods: 2 });
                send(Action::KeyUp { key: "a".into(), mods: 2 });
            }
            Pick::Search => send(Action::Open(gryt_core::shared_input::search(&u.text))),
            Pick::Back => send(Action::Back),
            Pick::Forward => send(Action::Forward),
            Pick::Reload => send(Action::Reload),
        }
    }, cx)
}

// The address of the link under the pointer, in the corner where browsers show it.
pub fn link(url: String) -> AnyElement {
    div()
        .absolute()
        .left(px(8.0))
        .bottom(px(8.0))
        .max_w(gpui::relative(0.6))
        .truncate()
        .px(px(10.0))
        .py(px(4.0))
        .rounded(px(t::radius_sm()))
        .bg(t::rgb(t::NEUTRAL_4))
        .text_size(px(13.0))
        .text_color(t::rgb(t::TEXT))
        .child(url)
        .into_any_element()
}

// What the app sees for itself goes first. The server knows the rarer ones, and about a hand or a line it's behind.
pub fn pointer_at(on: Option<On>, told: u8) -> CursorStyle {
    let told = pointer(told);
    match on {
        Some(On::Press) if matches!(told, CursorStyle::Arrow | CursorStyle::IBeam) => CursorStyle::PointingHand,
        Some(On::Write) if matches!(told, CursorStyle::Arrow | CursorStyle::PointingHand) => CursorStyle::IBeam,
        Some(On::Nothing) if matches!(told, CursorStyle::PointingHand | CursorStyle::IBeam) => CursorStyle::Arrow,
        _ => told,
    }
}

pub fn pointer(kind: u8) -> CursorStyle {
    match POINTERS.get(usize::from(kind)).copied().unwrap_or_default() {
        "pointer" | "zoom-in" => CursorStyle::PointingHand,
        "text" => CursorStyle::IBeam,
        "grab" | "move" => CursorStyle::OpenHand,
        "grabbing" => CursorStyle::ClosedHand,
        "crosshair" => CursorStyle::Crosshair,
        "not-allowed" => CursorStyle::OperationNotAllowed,
        "ew-resize" => CursorStyle::ResizeLeftRight,
        "ns-resize" => CursorStyle::ResizeUpDown,
        "nesw-resize" => CursorStyle::ResizeUpRightDownLeft,
        "nwse-resize" => CursorStyle::ResizeUpLeftDownRight,
        "col-resize" => CursorStyle::ResizeColumn,
        "row-resize" => CursorStyle::ResizeRow,
        _ => CursorStyle::Arrow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_holds_what_was_under_the_click() {
        use Pick::*;
        let u = |s: &str| groups(&Under::read(s));
        assert_eq!(u("{}"), [vec![Back, Forward, Reload]]);
        assert_eq!(u(r#"{"link":"https://a.no/","image":"https://a.no/b.png"}"#), [vec![OpenLink, CopyLink], vec![OpenImage, CopyImage]]);
        assert_eq!(u(r#"{"text":"owls"}"#), [vec![Copy, Search]]);
        assert_eq!(u(r#"{"field":true}"#), [vec![Paste, SelectAll]]);
        assert_eq!(u(r#"{"link":"javascript:alert(1)","image":"file:///etc/passwd"}"#), [vec![Back, Forward, Reload]], "only web addresses");
    }
}
