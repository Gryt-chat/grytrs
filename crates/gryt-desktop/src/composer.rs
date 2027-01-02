use gryt_core::lang::tr;
use gryt_core::trf;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement,
    actions, div, fill, point, prelude::*, px, relative, size, App, Bounds,
    ClipboardItem, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton, PaintQuad, Pixels,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
};
use crate::ui::Release;
use crate::language::shown;
use crate::theme::{rgb};
use gryt_core::chat_view::MESSAGE_MAX_LENGTH;
use gryt_core::session::Command;
use gryt_core::text_edit::Step;
use unicode_segmentation::UnicodeSegmentation;

use crate::theme as t;


actions!(
    gryt_composer,
    [
        Submit,
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Copy,
        Cut,
        Cancel,
        Complete,
        FocusPrev,
        Up,
        Down,
        Newline,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        DeleteWordLeft,
        DeleteWordRight,
        DeleteToRowStart,
        SelectHome,
        SelectEnd,
        TextStart,
        TextEnd,
        SelectTextStart,
        SelectTextEnd,
        Undo,
        Redo,
        SelectUp,
        SelectDown,
        PageUp,
        PageDown,
        SelectPageUp,
        SelectPageDown,
        Bold,
        Italic,
        Strike,
    ]
);

// Tab stays inside the dialog on top, as Base UI's focus trap does.
pub fn tab(forward: bool, window: &mut Window, cx: &mut App) {
    let top = crate::ui::top_dialog_focus();
    for _ in 0..64 {
        if forward { window.focus_next(cx) } else { window.focus_prev(cx) }
        if top.as_ref().is_none_or(|t| t.contains_focused(window, cx)) {
            return;
        }
    }
    if let Some(top) = top {
        window.focus(&top, cx);
    }
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Submit, None),
        KeyBinding::new("shift-enter", Newline, None),
        KeyBinding::new("tab", Complete, None),
        KeyBinding::new("up", Up, None),
        KeyBinding::new("down", Down, None),
        KeyBinding::new("tab", Complete, None),
        KeyBinding::new("up", Up, None),
        KeyBinding::new("down", Down, None),
        KeyBinding::new("shift-tab", FocusPrev, None),
        KeyBinding::new("escape", Cancel, None),
        KeyBinding::new("backspace", Backspace, None),
        KeyBinding::new("delete", Delete, None),
        KeyBinding::new("left", Left, None),
        KeyBinding::new("right", Right, None),
        KeyBinding::new("shift-left", SelectLeft, None),
        KeyBinding::new("shift-right", SelectRight, None),
        KeyBinding::new("home", Home, None),
        KeyBinding::new("end", End, None),
        // cmd first: the macOS Edit menu shows an action's first binding as its shortcut.
        KeyBinding::new("cmd-a", SelectAll, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-c", Copy, None),
        KeyBinding::new("cmd-x", Cut, None),
        KeyBinding::new("ctrl-a", SelectAll, None),
        KeyBinding::new("ctrl-v", Paste, None),
        KeyBinding::new("ctrl-c", Copy, None),
        KeyBinding::new("ctrl-x", Cut, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("cmd-shift-z", Redo, None),
        KeyBinding::new("ctrl-z", Undo, None),
        KeyBinding::new("ctrl-y", Redo, None),
        KeyBinding::new("ctrl-shift-z", Redo, None),
        KeyBinding::new("ctrl-backspace", DeleteWordLeft, None),
        KeyBinding::new("ctrl-delete", DeleteWordRight, None),
        KeyBinding::new("ctrl-left", WordLeft, None),
        KeyBinding::new("ctrl-right", WordRight, None),
        KeyBinding::new("ctrl-shift-left", SelectWordLeft, None),
        KeyBinding::new("ctrl-shift-right", SelectWordRight, None),
        KeyBinding::new("shift-home", SelectHome, None),
        KeyBinding::new("shift-end", SelectEnd, None),
        KeyBinding::new("ctrl-home", TextStart, None),
        KeyBinding::new("ctrl-end", TextEnd, None),
        KeyBinding::new("ctrl-shift-home", SelectTextStart, None),
        KeyBinding::new("ctrl-shift-end", SelectTextEnd, None),
        KeyBinding::new("shift-up", SelectUp, None),
        KeyBinding::new("shift-down", SelectDown, None),
        KeyBinding::new("pageup", PageUp, Some("GrytComposer")),
        KeyBinding::new("pagedown", PageDown, Some("GrytComposer")),
        KeyBinding::new("shift-pageup", SelectPageUp, Some("GrytComposer")),
        KeyBinding::new("shift-pagedown", SelectPageDown, Some("GrytComposer")),
        // A focused field takes Alt+arrows before the voice grip does.
        KeyBinding::new("alt-left", WordLeft, Some("GrytComposer")),
        KeyBinding::new("alt-right", WordRight, Some("GrytComposer")),
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some("GrytComposer")),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some("GrytComposer")),
        KeyBinding::new("cmd-b", Bold, Some("GrytComposer")),
        KeyBinding::new("ctrl-b", Bold, Some("GrytComposer")),
        KeyBinding::new("cmd-i", Italic, Some("GrytComposer")),
        KeyBinding::new("ctrl-i", Italic, Some("GrytComposer")),
        KeyBinding::new("cmd-shift-x", Strike, Some("GrytComposer")),
        KeyBinding::new("ctrl-shift-x", Strike, Some("GrytComposer")),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("alt-backspace", DeleteWordLeft, None),
        KeyBinding::new("alt-delete", DeleteWordRight, None),
        KeyBinding::new("cmd-backspace", DeleteToRowStart, None),
        KeyBinding::new("cmd-left", Home, None),
        KeyBinding::new("cmd-right", End, None),
        KeyBinding::new("cmd-shift-left", SelectHome, None),
        KeyBinding::new("cmd-shift-right", SelectEnd, None),
        KeyBinding::new("cmd-up", TextStart, None),
        KeyBinding::new("cmd-down", TextEnd, None),
        KeyBinding::new("cmd-shift-up", SelectTextStart, None),
        KeyBinding::new("cmd-shift-down", SelectTextEnd, None),
        KeyBinding::new("ctrl-shift-x", Strike, Some("GrytComposer")),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Composer,
    Field,
}

const LARGE_PASTE_FILE_NAME: &str = "pasted-text.txt";

fn temp_file(name: &str, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = crate::local_store::private_temp().join(format!("gryt-paste-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

pub const PLUS_SIZE: f32 = 44.0;
pub const PLUS_GAP: f32 = 10.0;
const ROUND_BUTTON: f32 = 31.0;

pub fn plus_size() -> f32 {
    if t::cupertino() { ROUND_BUTTON } else { PLUS_SIZE }
}

pub fn plus_gap() -> f32 {
    if t::cupertino() { 8.0 } else { PLUS_GAP }
}
const SMALL_FIELD: f32 = 36.0;

pub struct Composer {
    role: Role,
    thread: bool,
    pub focus_handle: FocusHandle,
    content: SharedString,
    pills: Vec<(Range<usize>, gryt_core::edit_mentions::EditorPill)>,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<Laid>,
    scroll_y: Pixels,
    scroll_x: Pixels,
    wheeled: Option<(usize, usize)>,
    grow: Option<crate::transition::Transition>,
    left_at: Option<std::time::Instant>,
    pressing: bool,
    fold: bool,
    last_bounds: Option<Bounds<Pixels>>,
    target: Arc<Mutex<crate::ActiveTarget>>,
    typing_sent: Option<std::time::Instant>,
    typing_to: Option<(String, Option<String>)>,
    suggestion: (String, usize),
    dismissed: Option<String>,
    icon: Option<&'static str>,
    pub roomy: bool,
    bare: bool,
    // Written straight on a picture of the page it shows on: no fill, a dashed edge, and the page's own size.
    pub on_page: Option<f32>,
    // How large its letters are, where something else draws the same words at rest.
    pub letters: Option<f32>,
    // Written like a chat message, with its suggestions and pasted files, but Enter is a new line.
    pub writes_page: bool,
    masked: bool,
    pub keys: Option<(Keyed, Keyed)>,
    pub on_enter: Option<Keyed>,
    pub keys_pass: bool,
    pub pad_right: Option<f32>,
    pub max_utf16: Option<usize>,
    pub min_rows: usize,
    pub height: Option<f32>,
    disabled: bool,
    pub on_button: Option<Keyed>,
    pub staged: Vec<Staged>,
    editing_files: bool,
    mass_ok: bool,
    pub link_field: Option<gpui::Entity<Composer>>,
    pub back_to: Option<FocusHandle>,
    new_link: Option<usize>,
    selecting: bool,
    pub link_editing: bool,
    history: gryt_core::text_edit::History<Snap>,
    step: Option<Step>,
    // Undo and redo go to whoever holds the field, as when a page is edited together.
    pub shared_history: bool,
    pub others: Vec<Other>,
    // Draws markdown as the page will show it, with the marks hidden off the caret's lines.
    pub live: bool,
}

// Somebody else's caret and selection, in this field's text.
#[derive(Clone, PartialEq)]
pub struct Other {
    pub anchor: usize,
    pub head: usize,
    pub colour: u32,
    pub name: SharedString,
}

#[derive(Clone)]
struct Snap {
    content: SharedString,
    pills: Vec<(Range<usize>, gryt_core::edit_mentions::EditorPill)>,
    selected_range: Range<usize>,
    selection_reversed: bool,
}

#[derive(Clone, PartialEq)]
pub struct Staged {
    pub path: std::path::PathBuf,
    pub name: String,
    pub size: u64,
    pub mime: &'static str,
    pub kept: Option<String>,
    pub url: Option<String>,
    pub voice: Option<gryt_core::voice_note::VoiceNote>,
}

impl Staged {
    pub fn kept(f: &gryt_core::protocol::Attachment, url: Option<String>) -> Self {
        let name = f.name().to_string();
        let mime = gryt_core::attach_files::mime_for(&name);
        Self { path: std::path::PathBuf::new(), name, size: f.size.unwrap_or(0), mime, kept: Some(f.file_id.clone()), url, voice: None }
    }
}

pub type Keyed = std::rc::Rc<dyn Fn(&str)>;

impl Composer {
    // Gryt's TextField size="small": 36px tall, 12px either side.
    pub fn small_field(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>, placeholder: impl Into<SharedString>) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.height = Some(SMALL_FIELD);
        it
    }

    pub fn field(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::new(cx, target);
        it.role = Role::Field;
        it.placeholder = placeholder.into();
        it
    }

    pub fn search(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.icon = Some(crate::icons::MAGNIFYING_GLASS_BOLD);
        it
    }

    pub fn settings_search(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.icon = Some(crate::icons::MAGNIFYING_GLASS_FILL);
        it.roomy = true;
        it
    }

    pub fn masked(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>, placeholder: impl Into<SharedString>) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.masked = true;
        it
    }

    pub fn bare(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.bare = true;
        it
    }

    pub fn sync(field: &gpui::Entity<Self>, value: &str, cx: &mut gpui::App) {
        if field.read(cx).text() != value {
            let value = value.to_string();
            field.update(cx, |f, cx| f.set_text_quietly(value, cx));
        }
    }

    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    pub fn disabled(&self) -> bool {
        self.disabled
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            return;
        }
        self.content = "".into();
        self.history.clear();
        self.new_link = None;
        self.pills.clear();
        crate::wake();
        self.selected_range = 0..0;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn new_link(&self) -> Option<usize> {
        self.new_link
    }

    pub fn set_link_url(&mut self, link: &gryt_core::format_bar::Link, url: &str, cx: &mut Context<Self>) {
        let delta = url.len() as isize - link.url.len() as isize;
        let shift = |n: usize| if n >= link.url.end { (n as isize + delta) as usize } else { n };
        let selection = shift(self.selected_range.start)..shift(self.selected_range.end);
        let keep = self.new_link;
        self.splice(link.url.clone(), url);
        self.new_link = keep;
        self.selected_range = selection;
        cx.notify();
    }

    pub fn drop_new_link(&mut self, cx: &mut Context<Self>) {
        use gryt_core::format_bar as fb;
        let Some(link) = self.new_link.take().and_then(|b| fb::link_from(&self.content, b)) else { return };
        if !fb::is_placeholder(&self.content[link.url.clone()]) {
            return;
        }
        let at = |n: usize| fb::unlinked_at(&link, n);
        let selection = at(self.selected_range.start)..at(self.selected_range.end);
        self.splice(link.url.start - 2..link.url.end + 1, "");
        self.splice(link.bracket..link.bracket + 1, "");
        self.selected_range = selection;
        self.marked_range = None;
        cx.notify();
    }

    pub fn select(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let end = self.content.len();
        self.selected_range = from.min(end)..to.min(end);
        self.selection_reversed = false;
        cx.notify();
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.selected_range.clone()
    }

    pub fn format(
        &mut self,
        format: gryt_core::format_bar::Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() && !self.writes_page {
            return;
        }
        self.checkpoint();
        let old = self.selected_range.clone();
        let (text, selection) = gryt_core::format_bar::apply(&self.content, old.clone(), format);
        let adding = format == gryt_core::format_bar::Format::Link && !gryt_core::format_bar::active(&self.content, old.clone(), format);
        self.new_link = if adding && self.role == Role::Composer { Some(old.start) } else { None };
        let lead = selection.start as isize - old.start as isize;
        let total = text.len() as isize - self.content.len() as isize;
        self.pills.retain_mut(|(r, _)| {
            let by = if r.end <= old.start {
                0
            } else if r.start >= old.start && r.end <= old.end {
                lead
            } else if r.start >= old.end {
                total
            } else {
                return false;
            };
            *r = (r.start as isize + by) as usize..(r.end as isize + by) as usize;
            true
        });
        self.content = text.into();
        crate::wake();
        self.selected_range = selection;
        self.selection_reversed = false;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn thread(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>) -> Self {
        let mut it = Self::new(cx, target);
        it.thread = true;
        it.placeholder = tr(gryt_core::chat_view::THREAD_PLACEHOLDER).into();
        it
    }

    pub fn new(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>) -> Self {
        Self {
            thread: false,
            focus_handle: cx.focus_handle(),
            content: "".into(),
            pills: Vec::new(),
            placeholder: tr("Message").into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            min_rows: 0,
            height: None,
            scroll_y: px(0.0),
            scroll_x: px(0.0),
            wheeled: None,
            grow: None,
            left_at: None,
            pressing: false,
            fold: false,
            last_bounds: None,
            target,
            role: Role::Composer,
            typing_sent: None,
            typing_to: None,
            suggestion: (String::new(), 0),
            icon: None,
            roomy: false,
            masked: false,
            bare: false,
            on_page: None,
            letters: None,
            writes_page: false,
            dismissed: None,
            keys: None,
            on_enter: None,
            keys_pass: false,
            pad_right: None,
            max_utf16: None,
            disabled: false,
            on_button: None,
            staged: Vec::new(),
            editing_files: false,
            mass_ok: false,
            link_field: None,
            back_to: None,
            new_link: None,
            selecting: false,
            link_editing: false,
            history: Default::default(),
            step: None,
            shared_history: false,
            others: Vec::new(),
            live: false,
        }
    }

    pub fn emoji_query(&self) -> Option<gryt_core::emoji_query::Query> {
        if self.role != Role::Composer && !self.writes_page {
            return None;
        }
        let q = gryt_core::emoji_query::query_at(&self.content, self.cursor())?;
        if self.dismissed.as_deref() == Some(q.name.as_str()) {
            return None;
        }
        Some(q)
    }

    pub fn mention_query(&self) -> Option<(char, String, usize)> {
        if self.role != Role::Composer && !self.writes_page {
            return None;
        }
        let q = gryt_core::mention_bar::query_at(&self.content, self.cursor())?;
        if self.pills.iter().any(|(r, _)| r.start <= q.2 && q.2 < r.end) {
            return None;
        }
        if self.dismissed.as_deref() == Some(q.1.as_str()) {
            return None;
        }
        Some(q)
    }

    fn candidates(&self, sigil: char) -> Vec<gryt_core::mention_bar::Candidate> {
        use gryt_core::mention_bar::{Candidate, Kind};
        let target = self.target.lock().expect("active target");
        let st = target.shared.lock().expect("ui state");
        if sigil == '#' {
            return st
                .channels
                .iter()
                .map(|c| Candidate {
                    name: c.name.clone(),
                    id: c.id.clone(),
                    kind: Kind::Channel,
                    hint: None,
                    tag: None,
                    colour: None,
                })
                .collect();
        }
        let mut out: Vec<Candidate> = st
            .members
            .iter()
            .map(|m| Candidate {
                name: m.name.clone(),
                id: m.id.clone(),
                kind: Kind::Member,
                hint: None,
                tag: m.tag.clone(),
                colour: None,
            })
            .collect();
        if st.may_mention_everyone() {
            out.push(Candidate {
                name: "everyone".into(),
                id: "everyone".into(),
                kind: Kind::Everyone,
                hint: Some(tr(gryt_core::mention_bar::EVERYONE_HINT).into()),
                tag: None,
                colour: None,
            });
            out.push(Candidate {
                name: "here".into(),
                id: "here".into(),
                kind: Kind::Here,
                hint: Some(tr(gryt_core::mention_bar::HERE_HINT).into()),
                tag: None,
                colour: None,
            });
        }
        out.extend(st.mention_roles().into_iter().map(|r| Candidate {
            name: r.name.clone(),
            id: r.id.clone(),
            kind: Kind::Role,
            hint: Some(tr("Role").into()),
            tag: None,
            colour: r.color.as_deref().and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok()),
        }));
        out
    }

    pub fn mentions(&self) -> Vec<gryt_core::mention_bar::Candidate> {
        let Some((sigil, query, _)) = self.mention_query() else {
            return Vec::new();
        };
        let all = self.candidates(sigil);
        gryt_core::mention_bar::filter(&all, &query)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn pick_mention(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, start)) = self.mention_query() else {
            return;
        };
        let hits = self.mentions();
        let Some(hit) = hits.get(at) else { return };
        let insert = hit.insert();
        let end = self.cursor();
        let name = hit.name.clone();
        self.checkpoint();
        let segments = gryt_core::edit_mentions::parse_edit_segments(insert.trim_end(), &|_| Some(name.clone()));
        let to = match segments.as_slice() {
            [gryt_core::edit_mentions::Segment::Pill(pill)] => {
                let shown = match &hit.tag {
                    Some(tag) if pill.dataset.contains_key("mentionId") => format!("{} {tag}", pill.text),
                    _ => pill.text.clone(),
                };
                self.splice(start..end, &format!("{shown} "));
                self.pills.push((start..start + shown.len(), pill.clone()));
                self.pills.sort_by_key(|(r, _)| r.start);
                start + shown.len() + 1
            }
            _ => {
                self.splice(start..end, &insert);
                start + insert.len()
            }
        };
        crate::wake();
        self.selected_range = to..to;
        self.marked_range = None;
        self.suggestion = (String::new(), 0);
        self.dismissed = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn custom_suggestions(&self) -> Vec<crate::custom_emoji::Custom> {
        let Some(q) = self.emoji_query() else {
            return Vec::new();
        };
        let all = self.customs();
        crate::custom_emoji::filter(&all, &q.name)
            .into_iter()
            .take(8)
            .cloned()
            .collect()
    }

    pub fn suggestions(&self) -> Vec<&'static crate::emoji::Emoji> {
        match self.emoji_query() {
            Some(q) => {
                match 8usize.saturating_sub(self.custom_suggestions().len()) {
                    0 => Vec::new(),
                    room => crate::emoji::autocomplete(&q.name, room),
                }
            }
            None => Vec::new(),
        }
    }

    fn emoji_open(&self) -> bool {
        !self.custom_suggestions().is_empty() || !self.suggestions().is_empty()
    }

    pub fn highlighted(&self) -> usize {
        match self.open_query() {
            Some(q) if self.suggestion.0 == q => self.suggestion.1,
            _ => 0,
        }
    }

    fn open_query(&self) -> Option<String> {
        if let Some((sigil, query, _)) = self.mention_query() {
            return Some(format!("{sigil}{query}"));
        }
        self.emoji_query().map(|q| q.name)
    }

    fn open_len(&self) -> usize {
        let mentions = self.mentions().len();
        if mentions > 0 {
            return mentions;
        }
        self.custom_suggestions().len() + self.suggestions().len()
    }

    pub fn step_suggestion_by(&mut self, by: i32, cx: &mut Context<Self>) {
        self.step_suggestion(by, cx);
    }

    fn step_suggestion(&mut self, by: i32, cx: &mut Context<Self>) -> bool {
        let n = self.open_len();
        if n == 0 {
            return false;
        }
        let Some(q) = self.open_query() else { return false };
        let at = self.highlighted() as i32;
        self.suggestion = (q, (at + by).rem_euclid(n as i32) as usize);
        cx.notify();
        true
    }

    pub fn pick_suggestion(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = self.emoji_query() else { return };
        let customs = self.custom_suggestions();
        let glyph = match at.checked_sub(customs.len()) {
            Some(ix) => match self.suggestions().get(ix) {
                Some(hit) => Some(hit.emoji),
                None => return,
            },
            None => None,
        };
        let end = self.cursor();
        self.checkpoint();
        let to = match glyph {
            Some(glyph) => {
                self.splice(q.start..end, &format!("{glyph} "));
                q.start + glyph.len() + 1
            }
            None => self.put_emoji(q.start..end, &customs[at], " "),
        };
        crate::wake();
        self.selected_range = to..to;
        self.marked_range = None;
        self.suggestion = (String::new(), 0);
        self.dismissed = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn close_shortcode(&mut self) {
        if self.role != Role::Composer {
            return;
        }
        let Some(q) = gryt_core::emoji_query::closed_at(&self.content, self.cursor()) else { return };
        let end = self.cursor();
        let to = if let Some(glyph) = gryt_core::emoji::by_name(&q.name) {
            self.checkpoint();
            self.splice(q.start..end, glyph);
            q.start + glyph.len()
        } else if let Some(custom) = self.customs().into_iter().find(|c| c.name == q.name) {
            self.checkpoint();
            self.put_emoji(q.start..end, &custom, "")
        } else {
            return;
        };
        self.selected_range = to..to;
    }

    // The gap a message leaves for a custom emoji, so the box and the sent line space it alike.
    const EMOJI_GAP: &str = "\u{a0}\u{a0}\u{a0}\u{a0}\u{a0}";

    fn put_emoji(&mut self, range: Range<usize>, custom: &crate::custom_emoji::Custom, tail: &str) -> usize {
        let start = range.start;
        self.splice(range, &format!("{}{tail}", Self::EMOJI_GAP));
        let mut dataset = std::collections::BTreeMap::from([("emoji".to_string(), custom.name.clone()), ("emojiUrl".to_string(), custom.url.clone())]);
        if !gryt_core::md_image::is_local(&custom.url, &self.base()) {
            dataset.insert("emojiSrc".to_string(), custom.url.clone());
        }
        let pill = gryt_core::edit_mentions::EditorPill { dataset, text: Self::EMOJI_GAP.to_string() };
        self.pills.push((start..start + Self::EMOJI_GAP.len(), pill));
        self.pills.sort_by_key(|(r, _)| r.start);
        start + Self::EMOJI_GAP.len() + tail.len()
    }

    fn base(&self) -> String {
        let target = self.target.lock().expect("active target");
        let st = target.shared.lock().expect("ui state");
        st.http_base()
    }

    fn customs(&self) -> Vec<crate::custom_emoji::Custom> {
        let others = {
            let target = self.target.lock().expect("active target");
            let st = target.shared.lock().expect("ui state");
            st.foreign_emojis()
        };
        let mut all = crate::custom_emoji::cache().get(&self.base());
        for custom in others.into_iter().flat_map(|(_, list)| list) {
            if !all.iter().any(|c| c.name == custom.name) {
                all.push(custom);
            }
        }
        all
    }

    pub fn insert_custom(&mut self, custom: &crate::custom_emoji::Custom, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.cursor();
        self.checkpoint();
        let to = self.put_emoji(at..at, custom, " ");
        self.selected_range = to..to;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn complete(&mut self, _: &Complete, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.highlighted();
        if self.mentions().is_empty() && self.emoji_query().is_none() {
            cx.propagate();
        } else if !self.mentions().is_empty() {
            self.pick_mention(at, window, cx);
        } else {
            self.pick_suggestion(at, window, cx);
        }
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_suggestion(-1, cx) && !self.edit_latest(window, cx) && !self.step_row(-1.0, false, cx) {
            self.move_to(0, cx);
        }
    }

    fn edit_latest(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.role != Role::Composer || self.thread || self.disabled || !self.wire_text().trim().is_empty() || !self.staged.is_empty() {
            return false;
        }
        let (text, names) = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            if st.editing.is_some() {
                return false;
            }
            let rows = match (st.panel, st.dm_open.as_ref(), st.mls.is_some()) {
                (crate::Panel::Messages, Some(c), true) if crate::group_dm::group(&st.host, c).is_some() => st.state.cache.get(c),
                (crate::Panel::Messages, Some(c), true) => st.dm_messages.get(c),
                _ => None,
            };
            let Some(m) = gryt_core::chat_view::last_editable(rows.unwrap_or(&st.messages), &st.me) else { return false };
            let (id, text) = (m.message_id.clone(), m.body().to_string());
            st.editing = Some(id);
            st.replying_to = None;
            st.picking_for = None;
            let names: Vec<(String, String)> = st.channels.iter().map(|c| (c.id.clone(), c.name.clone())).collect();
            (text, names)
        };
        let name = move |id: &str| names.iter().find(|(c, _)| c == id).map(|(_, n)| n.clone());
        self.set_text_with_mentions(&text, &name, window, cx);
        true
    }

    fn format_key(&mut self, format: gryt_core::format_bar::Format, window: &mut Window, cx: &mut Context<Self>) {
        if !self.disabled {
            self.format(format, window, cx);
        }
    }

    fn bold(&mut self, _: &Bold, window: &mut Window, cx: &mut Context<Self>) {
        self.format_key(gryt_core::format_bar::Format::Bold, window, cx);
    }

    fn italic(&mut self, _: &Italic, window: &mut Window, cx: &mut Context<Self>) {
        self.format_key(gryt_core::format_bar::Format::Italic, window, cx);
    }

    fn strike(&mut self, _: &Strike, window: &mut Window, cx: &mut Context<Self>) {
        self.format_key(gryt_core::format_bar::Format::Strike, window, cx);
    }

    fn down(&mut self, _: &Down, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_suggestion(1, cx) && !self.step_row(1.0, false, cx) {
            self.move_to(self.content.len(), cx);
        }
    }

    fn select_up(&mut self, _: &SelectUp, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(-1.0, true, cx) {
            self.select_to(0, cx);
        }
    }

    fn select_down(&mut self, _: &SelectDown, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(1.0, true, cx) {
            self.select_to(self.content.len(), cx);
        }
    }

    fn page_rows(&self) -> f32 {
        if self.min_rows > 0 { self.min_rows as f32 } else { 10.0 }
    }

    fn page_up(&mut self, _: &PageUp, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(-self.page_rows(), false, cx) {
            self.move_to(0, cx);
        }
    }

    fn page_down(&mut self, _: &PageDown, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(self.page_rows(), false, cx) {
            self.move_to(self.content.len(), cx);
        }
    }

    fn select_page_up(&mut self, _: &SelectPageUp, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(-self.page_rows(), true, cx) {
            self.select_to(0, cx);
        }
    }

    fn select_page_down(&mut self, _: &SelectPageDown, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_row(self.page_rows(), true, cx) {
            self.select_to(self.content.len(), cx);
        }
    }

    fn multiline(&self) -> bool {
        self.role == Role::Composer || self.min_rows > 0
    }

    // Folds to one line once focus has been elsewhere for 150 ms after the press, as Gryt's shrinkAfterPress does.
    fn folded(&mut self, window: &Window, cx: &App) -> bool {
        if self.role != Role::Composer {
            return false;
        }
        let writing = self.focus_handle.is_focused(window) || self.link_field.as_ref().is_some_and(|f| f.read(cx).focus_handle.is_focused(window));
        if writing {
            self.left_at = None;
            self.fold = false;
            return false;
        }
        let now = std::time::Instant::now();
        if self.pressing || self.left_at.is_none() {
            self.left_at = Some(now);
        }
        self.fold = self.left_at.is_some_and(|t| now - t >= std::time::Duration::from_millis(150));
        if !self.fold {
            window.request_animation_frame();
        }
        self.fold
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline() {
            cx.propagate();
            return;
        }
        self.replace_text_in_range(None, "\n", window, cx);
    }

    fn step_row(&mut self, rows: f32, select: bool, cx: &mut Context<Self>) -> bool {
        let Some(laid) = self.last_layout.as_ref().filter(|l| l.text == self.content) else { return false };
        let at = laid.point_for(self.cursor());
        let y = at.y + laid.lh_at(self.cursor()) * (rows + 0.5);
        if y < px(0.0) || y > laid.height() {
            return false;
        }
        let to = laid.index_at(point(at.x, y));
        if select { self.select_to(to, cx) } else { self.move_to(to, cx) }
        true
    }

    fn row_edge(&self, end: bool) -> Option<usize> {
        let laid = self.last_layout.as_ref().filter(|l| l.text == self.content && self.multiline())?;
        let at = laid.point_for(self.cursor());
        Some(laid.index_at(point(if end { px(1.0e6) } else { px(0.0) }, at.y + laid.lh_at(self.cursor()) * 0.5)))
    }

    fn typing_target(&self) -> Option<(String, Option<String>)> {
        if self.role != Role::Composer {
            return None;
        }
        let target = self.target.lock().expect("active target");
        let st = target.shared.lock().expect("ui state");
        if self.thread && st.chain.is_none() {
            return st.thread.as_ref().map(|o| (o.thread.conversation_id.clone(), Some(o.thread.thread_id.clone())));
        }
        match (st.panel, st.dm_open.clone(), st.mls.is_some()) {
            (crate::Panel::Messages, Some(dm), true) => Some((dm, None)),
            _ => st.open.clone().map(|c| (c, None)),
        }
    }

    fn announce_typing(&mut self) {
        let Some(to) = self.typing_target() else {
            return;
        };
        let fresh = self.typing_to.as_ref() != Some(&to)
            || self.typing_sent.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(2));
        if !fresh {
            return;
        }
        let (conversation_id, thread_id) = to.clone();
        let _ = self.target.lock().expect("active target").commands.send(Command::Typing { conversation_id, thread_id, typing: true });
        self.typing_sent = Some(std::time::Instant::now());
        self.typing_to = Some(to);
    }

    fn stop_typing(&mut self) {
        self.typing_sent = None;
        if let Some((conversation_id, thread_id)) = self.typing_to.take() {
            let _ = self.target.lock().expect("active target").commands.send(Command::Typing { conversation_id, thread_id, typing: false });
        }
    }

    pub fn send_confirmed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mass_ok = true;
        self.submit(&Submit, window, cx);
        self.mass_ok = false;
    }

    fn asks_before_mass(&self, text: &str) -> bool {
        let target = self.target.lock().expect("active target");
        let mut st = target.shared.lock().expect("ui state");
        if self.mass_ok || !st.may_mention_everyone() {
            return false;
        }
        let others: Vec<&str> = st.members.iter().filter(|m| m.id != st.me).map(|m| m.presence.as_str()).collect();
        let online = others.iter().filter(|p| **p != "offline").count();
        let Some(ask) = gryt_core::mention_bar::MassAsk::of(text, others.len(), online) else {
            return false;
        };
        st.mass_send = Some((ask, self.thread));
        crate::wake();
        true
    }

    pub fn submit_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(&Submit, window, cx);
    }

    pub fn cancel_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel(&Cancel, window, cx);
    }

    // On a line of its own.
    pub fn start_line(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.cursor();
        let lead = if at == 0 || self.content[..at].ends_with('\n') { "" } else { "\n" };
        self.replace_text_in_range(None, &format!("{lead}{text}"), window, cx);
    }

    pub fn insert_at_caret(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    #[track_caller]
    fn toast(&self, text: String) {
        self.tell(text, crate::toasts::Tone::Bad);
    }

    #[track_caller]
    fn tell(&self, text: String, tone: crate::toasts::Tone) {
        let shared = self.target.lock().expect("active target").shared.clone();
        let mut st = shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("attach", text, tone, crate::now_ms()));
        drop(st);
        crate::wake();
    }

    pub fn edit_files(&mut self, files: Vec<Staged>) {
        self.staged = files;
        self.editing_files = true;
    }

    fn dm_standing(&self) -> Option<(gryt_core::message_requests::Standing, String)> {
        if self.role == Role::Field || self.thread {
            return None;
        }
        crate::message_requests::standing(&self.target.lock().expect("active target").shared.lock().expect("ui state"))
    }

    pub fn stage(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if let Some((standing, name)) = self.dm_standing() {
            return self.tell(standing.file_refusal(&name), crate::toasts::Tone::Plain);
        }
        let limit = self.target.lock().expect("active target").shared.lock().expect("ui state").upload_max_bytes.filter(|l| *l > 0.0);
        for path in paths {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if let Some(limit) = limit.filter(|l| meta.len() as f64 > *l) {
                self.toast(trf!("File \"{file}\" is too large. Max file size is {max} MB.", file = name, max = format!("{:.0}", limit / (1024.0 * 1024.0))));
                continue;
            }
            let mime = gryt_core::attach_files::mime_for(&name);
            self.staged.push(Staged { path, name, size: meta.len(), mime, kept: None, url: None, voice: None });
        }
        cx.notify();
    }

    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if let Some(back) = self.back_to.clone() {
            window.focus(&back, cx);
            return;
        }
        let picking = self.writes_page && (!self.mentions().is_empty() || self.emoji_open());
        if self.role == Role::Field && !picking {
            if self.min_rows > 0 {
                self.replace_text_in_range(None, "\n", window, cx);
                return;
            }
            if let Some(enter) = self.on_enter.clone().or_else(|| self.keys.clone().map(|k| k.0)) {
                enter(&self.content);
                cx.notify();
            } else if self.keys_pass {
                cx.propagate();
            }
            return;
        }
        if !self.mentions().is_empty() {
            let at = self.highlighted();
            self.pick_mention(at, window, cx);
            return;
        }
        if self.emoji_open() {
            let at = self.highlighted();
            self.pick_suggestion(at, window, cx);
            return;
        }
        let text = self.wire_text().trim().to_string();
        let text_empty = text.is_empty();
        if (text_empty && self.staged.is_empty()) || gryt_core::chat_view::too_long(&text) {
            return;
        }
        if let Some(why) = self.dm_standing().and_then(|(standing, name)| standing.text_refusal(&name, &text)) {
            return self.tell(why, crate::toasts::Tone::Plain);
        }
        let dm = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            match (st.panel, st.dm_open.clone(), st.mls.clone(), self.thread && st.chain.is_none()) {
                (crate::Panel::Messages, Some(conversation_id), Some(_), false) if crate::group_dm::group(&st.host, &conversation_id).is_some() => {
                    let (reply_to, editing) = st.take_composing(self.thread);
                    drop(st);
                    match editing {
                        Some(message_id) => {
                            let edit_files = std::mem::take(&mut self.editing_files) || !self.staged.is_empty();
                            let files = std::mem::take(&mut self.staged);
                            if !text_empty || !files.is_empty() {
                                let held = crate::group_dm::Held { conversation_id, text: text.clone(), reply_to: None, files, edit: Some(message_id), edit_files, asked_for: None };
                                crate::group_dm::send(&target.shared, target.commands.clone(), held, false);
                            }
                        }
                        None => {
                            let held = crate::group_dm::Held { conversation_id, text: text.clone(), reply_to, files: std::mem::take(&mut self.staged), edit: None, edit_files: false, asked_for: None };
                            crate::group_dm::send(&target.shared, target.commands.clone(), held, false);
                        }
                    }
                    Some(())
                }
                (crate::Panel::Messages, Some(conversation_id), Some(mls), false) => {
                    use crate::mls_desktop::Job;
                    let (reply_to, editing) = st.take_composing(self.thread);
                    match editing {
                        Some(id) if self.editing_files || !self.staged.is_empty() => {
                            let auth = (st.http_base(), st.token.clone());
                            drop(st);
                            self.editing_files = false;
                            let files = std::mem::take(&mut self.staged);
                            if !text_empty || !files.is_empty() {
                                crate::attach_upload::edit_sealed(&target.shared, auth, mls, conversation_id, id, text.clone(), files);
                            }
                        }
                        Some(id) if !text_empty => {
                            let _ = mls.send(Job::Send { conversation_id, content: gryt_core::dm_archive::Content::Edit { id, text: text.clone(), attachments: None }, attachment_ids: Vec::new(), local: Default::default() });
                        }
                        Some(_) => {}
                        None if self.staged.is_empty() => {
                            let _ = mls.send(Job::Send { conversation_id, content: crate::mls_desktop::message(text.clone(), reply_to), attachment_ids: Vec::new(), local: Default::default() });
                        }
                        None => {
                            let auth = (st.http_base(), st.token.clone());
                            drop(st);
                            crate::attach_upload::send_sealed(&target.shared, auth, mls, conversation_id, std::mem::take(&mut self.staged), text.clone(), reply_to);
                        }
                    }
                    Some(())
                }
                _ => None,
            }
        };
        if dm.is_some() {
            self.content = "".into();
            self.history.clear();
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        let waiting = {
            let target = self.target.lock().expect("active target");
            let st = target.shared.lock().expect("ui state");
            st.editing.is_none() && st.rate_limited_until.is_some_and(|until| until > crate::now_ms())
        };
        // As Gryt: the placeholder counts down, and the text stays put until it ends.
        if waiting || self.asks_before_mass(&text) {
            return;
        }
        let command = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            if self.thread && st.chain.is_none() {
                st.thread.as_ref().map(|o| Command::Send {
                    thread_id: Some(o.thread.thread_id.clone()),
                    conversation_id: o.thread.conversation_id.clone(),
                    text,
                    reply_to: None,
                    attachments: Vec::new(),
                })
            } else {
                match st.open.clone() {
                    None => None,
                    Some(conversation_id) => match st.take_composing(self.thread) {
                        (_, Some(message_id)) => {
                            Some(Command::Edit { conversation_id, message_id, text, attachments: None })
                        }
                        (reply_to, None) => {
                            Some(Command::Send {
                                thread_id: None,
                                conversation_id,
                                text,
                                reply_to,
                                attachments: Vec::new(),
                            })
                        }
                    },
                }
            }
        };
        let Some(command) = command else {
            return;
        };
        let with_files = matches!(command, Command::Send { .. }) && !self.staged.is_empty();
        let edit_files = matches!(command, Command::Edit { .. }) && (self.editing_files || !self.staged.is_empty());
        if text_empty && !with_files && !(edit_files && !self.staged.is_empty()) {
            return;
        }
        if !matches!(command, Command::Search { .. }) && !crate::terms::agreed() {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            st.terms_files = self.staged.clone();
            st.terms_queued = Some(command);
            crate::wake();
            cx.notify();
            return;
        }
        let target = self.target.lock().expect("active target");
        if matches!(command, Command::Send { thread_id: None, .. }) {
            crate::leave_window(&mut target.shared.lock().expect("ui state"));
        }
        if with_files {
            crate::attach_upload::send(&target.shared, target.commands.clone(), std::mem::take(&mut self.staged), command);
        } else if edit_files {
            self.editing_files = false;
            crate::attach_upload::edit(&target.shared, target.commands.clone(), std::mem::take(&mut self.staged), command);
        } else {
            crate::send_chat(&target.shared, &target.commands, command);
        }
        drop(target);
        self.content = "".into();
        self.history.clear();
        self.pills.clear();
        crate::wake();
        self.selected_range = 0..0;
        self.marked_range = None;
        self.stop_typing();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(back) = self.back_to.clone() {
            window.focus(&back, cx);
            return;
        }
        if self.role == Role::Field {
            if self.keys_pass {
                cx.propagate();
                return;
            }
            if let Some((_, escape)) = self.keys.clone() {
                escape(&self.content);
                cx.notify();
                return;
            }
            self.content = "".into();
            self.history.clear();
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        if let Some((_, query, _)) = self.mention_query() {
            if !self.mentions().is_empty() {
                self.dismissed = Some(query);
                cx.notify();
                return;
            }
        }
        if let Some(q) = self.emoji_query() {
            if self.emoji_open() {
                self.dismissed = Some(q.name);
                cx.notify();
                return;
            }
        }
        let (was_editing, was_replying) = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            st.picking_for = None;
            if self.thread {
                (false, st.chain.as_mut().is_some_and(|c| c.reply.take().is_some()))
            } else {
                (st.editing.take().is_some(), st.replying_to.take().is_some())
            }
        };
        // What was written as a reply is still a message.
        if was_editing || (!was_replying && !self.content.is_empty()) {
            self.content = "".into();
            self.history.clear();
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
        }
        cx.notify();
    }

    pub fn append(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.cursor();
        let needs_space = at > 0
            && !self.content[..at].ends_with(' ')
            && !self.content[..at].ends_with('\n');
        let insert = if needs_space {
            format!(" {text}")
        } else {
            text.to_string()
        };
        self.checkpoint();
        self.splice(at..at, &insert);
        crate::wake();
        let to = at + insert.len();
        self.selected_range = to..to;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    // Sent by itself, or put into what's already being written.
    pub fn post(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.trim().is_empty() && self.staged.is_empty() && !self.editing_files {
            self.set_text(text.to_string(), window, cx);
            self.submit(&Submit, window, cx);
        } else {
            self.insert_at_caret(&format!(" {text} "), window, cx);
        }
    }

    pub fn set_text_quietly(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.history.clear();
        self.new_link = None;
        self.pills.clear();
        crate::wake();
        let end = self.content.len();
        self.selected_range = end..end;
        self.marked_range = None;
        cx.notify();
    }

    fn splice(&mut self, range: Range<usize>, text: &str) {
        let delta = text.len() as isize - range.len() as isize;
        self.new_link = self.new_link.and_then(|b| if range.end <= b { Some((b as isize + delta) as usize) } else if range.start > b { Some(b) } else { None });
        self.pills.retain_mut(|(r, _)| {
            let cut = if range.is_empty() { r.start < range.start && range.start < r.end } else { r.start < range.end && range.start < r.end };
            if cut {
                return false;
            }
            if r.start >= range.end {
                *r = (r.start as isize + delta) as usize..(r.end as isize + delta) as usize;
            }
            true
        });
        self.content = (self.content[..range.start].to_owned() + text + &self.content[range.end..]).into();
    }

    pub fn dump(&self) -> String {
        let pills: Vec<Range<usize>> = self.pills.iter().map(|(r, _)| r.clone()).collect();
        format!("{:?} wire {:?} pills {pills:?} caret {} query {:?} hits {}", self.content.as_ref(), self.wire_text(), self.cursor(), self.mention_query(), self.mentions().len()) + &format!(" disabled {} terms {} emoji {}", self.disabled, crate::terms::agreed(), self.suggestions().len())
    }

    pub fn press(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            "backspace" => self.backspace(&Backspace, window, cx),
            "delete" => self.delete(&Delete, window, cx),
            "left" => self.left(&Left, window, cx),
            "right" => self.right(&Right, window, cx),
            "up" => self.up(&Up, window, cx),
            "down" => self.down(&Down, window, cx),
            "ctrl-backspace" => self.delete_word_left(&DeleteWordLeft, window, cx),
            "ctrl-delete" => self.delete_word_right(&DeleteWordRight, window, cx),
            "ctrl-left" => self.word_left(&WordLeft, window, cx),
            "ctrl-right" => self.word_right(&WordRight, window, cx),
            "undo" => self.undo(&Undo, window, cx),
            "redo" => self.redo(&Redo, window, cx),
            "enter" => self.submit(&Submit, window, cx),
            "pick" => {
                let at = self.highlighted();
                self.pick_mention(at, window, cx);
            }
            k => {
                if let Some(text) = k.strip_prefix("insert ") {
                    self.replace_text_in_range(None, &text.replace('_', " "), window, cx);
                }
            }
        }
    }

    pub fn wire_text(&self) -> String {
        use gryt_core::edit_mentions::{reserialize_edit_segments, Segment};
        let mut segments = Vec::new();
        let mut at = 0;
        for (r, pill) in &self.pills {
            if r.start > at {
                segments.push(Segment::Text(self.content[at..r.start].to_string()));
            }
            segments.push(Segment::Pill(pill.clone()));
            at = r.end;
        }
        segments.push(Segment::Text(self.content[at..].to_string()));
        reserialize_edit_segments(&segments)
    }

    pub fn anchor_head(&self) -> (usize, usize) {
        let r = &self.selected_range;
        if self.selection_reversed { (r.end, r.start) } else { (r.start, r.end) }
    }

    fn pill_spans(&self) -> Vec<(Range<usize>, usize)> {
        use gryt_core::edit_mentions::{reserialize_edit_segments, Segment};
        self.pills.iter().map(|(r, p)| (r.clone(), reserialize_edit_segments(&[Segment::Pill(p.clone())]).len())).collect()
    }

    // Where a spot in the shown text sits in `wire_text`. Inside a pill counts as after it.
    pub fn to_wire(&self, at: usize) -> usize {
        let mut shift = 0isize;
        for (r, wire) in self.pill_spans() {
            if at >= r.end {
                shift += wire as isize - r.len() as isize;
            } else if at > r.start {
                return (r.start as isize + shift) as usize + wire;
            } else {
                break;
            }
        }
        (at as isize + shift) as usize
    }

    pub fn from_wire(&self, at: usize) -> usize {
        let mut shift = 0isize;
        for (r, wire) in self.pill_spans() {
            let start = (r.start as isize + shift) as usize;
            if at >= start + wire {
                shift += wire as isize - r.len() as isize;
            } else if at > start {
                return r.end;
            } else {
                break;
            }
        }
        ((at as isize - shift).max(0) as usize).min(self.content.len())
    }

    // Takes text somebody else changed, keeping the caret where `anchor` and `head` (wire offsets) say and the scroll as it was.
    pub fn set_shared_text(&mut self, wire: &str, channel_name: &dyn Fn(&str) -> Option<String>, anchor: usize, head: usize, window: &mut Window, cx: &mut Context<Self>) {
        use gryt_core::edit_mentions::{parse_edit_segments, Segment};
        let mut content = String::new();
        let mut pills = Vec::new();
        for segment in parse_edit_segments(wire, channel_name) {
            match segment {
                Segment::Text(t) => content.push_str(&t),
                Segment::Pill(p) => {
                    let start = content.len();
                    content.push_str(&p.text);
                    pills.push((start..content.len(), p));
                }
            }
        }
        self.content = content.into();
        self.pills = pills;
        self.marked_range = None;
        let (a, h) = (self.from_wire(anchor), self.from_wire(head));
        self.selection_reversed = h < a;
        self.selected_range = a.min(h)..a.max(h);
        self.wheeled = Some((self.cursor(), self.content.len()));
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    pub fn set_text_with_mentions(&mut self, text: &str, channel_name: &dyn Fn(&str) -> Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        use gryt_core::edit_mentions::{parse_edit_segments, Segment};
        let mut content = String::new();
        let mut pills = Vec::new();
        for segment in parse_edit_segments(text, channel_name) {
            match segment {
                Segment::Text(t) => content.push_str(&t),
                Segment::Pill(p) => {
                    let start = content.len();
                    content.push_str(&p.text);
                    pills.push((start..content.len(), p));
                }
            }
        }
        self.set_text(content, window, cx);
        self.pills = pills;
    }

    pub fn set_text(
        &mut self,
        text: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.content = text.into();
        self.history.clear();
        self.new_link = None;
        self.pills.clear();
        crate::wake();
        let end = self.content.len();
        self.selected_range = end..end;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.keys_pass && self.content.is_empty() {
            cx.propagate();
            return;
        }
        if self.selected_range.is_empty() {
            self.selected_range = self.previous_boundary(self.cursor())..self.cursor();
            self.step = Some(Step::Erase);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.selected_range.is_empty() {
            self.selected_range = self.cursor()..self.next_boundary(self.cursor());
            self.step = Some(Step::Erase);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_left(&mut self, _: &DeleteWordLeft, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.keys_pass && self.content.is_empty() {
            cx.propagate();
            return;
        }
        if self.selected_range.is_empty() {
            self.selected_range = self.word_before(self.cursor())..self.cursor();
        }
        self.step = Some(Step::Own);
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_word_right(&mut self, _: &DeleteWordRight, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.selected_range.is_empty() {
            self.selected_range = self.cursor()..self.word_after(self.cursor());
        }
        self.step = Some(Step::Own);
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete_to_row_start(&mut self, _: &DeleteToRowStart, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.keys_pass && self.content.is_empty() {
            cx.propagate();
            return;
        }
        if self.selected_range.is_empty() {
            let at = self.cursor();
            let start = self.row_edge(false).unwrap_or(0);
            self.selected_range = if start < at { start..at } else { self.previous_boundary(at)..at };
        }
        self.step = Some(Step::Own);
        self.replace_text_in_range(None, "", window, cx);
    }

    fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.shared_history {
            return cx.propagate();
        }
        match self.history.undo(self.snap()) {
            Some(back) => self.restore(back, window, cx),
            None => cx.propagate(),
        }
    }

    fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.shared_history {
            return cx.propagate();
        }
        match self.history.redo(self.snap()) {
            Some(forward) => self.restore(forward, window, cx),
            None => cx.propagate(),
        }
    }

    fn snap(&self) -> Snap {
        Snap {
            content: self.content.clone(),
            pills: self.pills.clone(),
            selected_range: self.selected_range.clone(),
            selection_reversed: self.selection_reversed,
        }
    }

    fn checkpoint(&mut self) {
        let before = self.snap();
        self.history.record(Step::Own, 0..0, 0, before);
    }

    fn restore(&mut self, snap: Snap, window: &mut Window, cx: &mut Context<Self>) {
        self.content = snap.content;
        self.pills = snap.pills;
        self.selected_range = snap.selected_range;
        self.selection_reversed = snap.selection_reversed;
        self.marked_range = None;
        self.new_link = None;
        crate::wake();
        if self.content.is_empty() {
            self.stop_typing();
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn left(&mut self, _: &Left, _window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() {
            self.previous_boundary(self.cursor())
        } else {
            self.selected_range.start
        };
        self.move_to(to, cx);
    }

    fn right(&mut self, _: &Right, _window: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected_range.is_empty() {
            self.next_boundary(self.cursor())
        } else {
            self.selected_range.end
        };
        self.move_to(to, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor()), cx);
    }

    fn word_left(&mut self, _: &WordLeft, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_before(self.cursor()), cx);
    }

    fn word_right(&mut self, _: &WordRight, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.word_after(self.cursor()), cx);
    }

    fn select_word_left(&mut self, _: &SelectWordLeft, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word_before(self.cursor()), cx);
    }

    fn select_word_right(&mut self, _: &SelectWordRight, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.word_after(self.cursor()), cx);
    }

    pub fn select_whole(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select_all(&SelectAll, window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, _window: &mut Window, cx: &mut Context<Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        cx.notify();
    }

    fn home(&mut self, _: &Home, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_edge(false).unwrap_or(0), cx);
    }

    fn end(&mut self, _: &End, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.row_edge(true).unwrap_or(self.content.len()), cx);
    }

    fn select_home(&mut self, _: &SelectHome, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_edge(false).unwrap_or(0), cx);
    }

    fn select_end(&mut self, _: &SelectEnd, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.row_edge(true).unwrap_or(self.content.len()), cx);
    }

    fn text_start(&mut self, _: &TextStart, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn text_end(&mut self, _: &TextEnd, _window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.content.len(), cx);
    }

    fn select_text_start(&mut self, _: &SelectTextStart, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(0, cx);
    }

    fn select_text_end(&mut self, _: &SelectTextEnd, _window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.content.len(), cx);
    }

    fn copy(&mut self, _: &Copy, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() && !self.masked {
            let text = self.content[self.selected_range.clone()].to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled || self.masked {
            return;
        }
        if !self.selected_range.is_empty() {
            let text = self.content[self.selected_range.clone()].to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            self.step = Some(Step::Own);
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let item = cx.read_from_clipboard();
        if (self.role == Role::Composer || self.writes_page) && let Some(item) = &item {
            if self.paste_files(item, cx) {
                return;
            }
        }
        if let Some(text) = item.and_then(|i| i.text()) {
            if self.role == Role::Composer && text.encode_utf16().count() > MESSAGE_MAX_LENGTH {
                let editing = self.target.lock().expect("active target").shared.lock().expect("ui state").editing.is_some();
                if editing {
                    return self.toast(tr("Edited messages are limited to 4,000 characters.").into());
                }
                match temp_file(LARGE_PASTE_FILE_NAME, text.as_bytes()) {
                    Ok(path) => self.stage(vec![path], cx),
                    Err(e) => self.toast(trf!("Couldn\u{2019}t attach the paste: {why}", why = e)),
                }
                return;
            }
            let text = if self.multiline() { text } else { text.replace('\n', " ") };
            self.step = Some(Step::Own);
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn paste_files(&mut self, item: &gpui::ClipboardItem, cx: &mut Context<Self>) -> bool {
        let mut paths = Vec::new();
        for entry in item.entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(p) => paths.extend(p.paths().iter().cloned()),
                gpui::ClipboardEntry::Image(image) => {
                    let ext = format!("{:?}", image.format).to_lowercase().replace("jpeg", "jpg");
                    match temp_file(&format!("image.{ext}"), &image.bytes) {
                        Ok(path) => paths.push(path),
                        Err(e) => self.toast(trf!("Couldn\u{2019}t attach the picture: {why}", why = e)),
                    }
                }
                gpui::ClipboardEntry::String(_) => {}
            }
        }
        if paths.is_empty() {
            return false;
        }
        self.stage(paths, cx);
        true
    }

    fn cursor(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse(&self, position: gpui::Point<Pixels>) -> Option<usize> {
        let bounds = self.last_bounds?;
        let laid = self.last_layout.as_ref().filter(|l| l.text == self.content)?;
        let local = position - bounds.origin;
        Some(laid.index_at(gpui::point(local.x.max(px(0.0)) + self.scroll_x, local.y.max(px(0.0)) + self.scroll_y)))
    }

    fn mouse_down(&mut self, e: &gpui::MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
        // Buttons and chips sit inside this div too; only a press on the text moves the caret.
        if !self.last_bounds.is_some_and(|b| b.contains(&e.position)) {
            return;
        }
        let Some(ix) = self.index_for_mouse(e.position) else { return };
        if e.click_count >= 2 {
            let mut range = match (self.masked, e.click_count) {
                (true, _) => 0..self.content.len(),
                (false, 2) => gryt_core::text_edit::word_around(&self.content, ix),
                _ => gryt_core::text_edit::line_around(&self.content, ix),
            };
            for (pill, _) in &self.pills {
                if pill.start < range.end && range.start < pill.end {
                    range = range.start.min(pill.start)..range.end.max(pill.end);
                }
            }
            self.selected_range = range;
            self.selection_reversed = false;
            self.selecting = false;
            cx.notify();
            return;
        }
        if e.modifiers.shift { self.select_to(ix, cx) } else { self.move_to(ix, cx) }
        self.selecting = true;
    }

    fn mouse_move(&mut self, e: &gpui::MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting || e.pressed_button != Some(MouseButton::Left) {
            self.selecting = false;
            return;
        }
        if let Some(ix) = self.index_for_mouse(e.position) {
            self.select_to(ix, cx);
        }
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset;
        } else {
            self.selected_range.end = offset;
        }
        if self.selected_range.start > self.selected_range.end {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        cx.notify();
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf16_count = 0;
        let mut utf8_offset = 0;
        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }
        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;
        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }
        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range.start)..self.offset_from_utf16(range.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        if let Some((r, _)) = self.pills.iter().find(|(r, _)| r.start < offset && offset <= r.end) {
            return r.start;
        }
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(ix, _)| (ix < offset).then_some(ix))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        if let Some((r, _)) = self.pills.iter().find(|(r, _)| r.start <= offset && offset < r.end) {
            return r.end;
        }
        self.content
            .grapheme_indices(true)
            .find_map(|(ix, _)| (ix > offset).then_some(ix))
            .unwrap_or(self.content.len())
    }

    // Chrome treats a password as one word, so a word move can't reveal where its spaces are.
    fn word_before(&self, offset: usize) -> usize {
        if self.masked {
            return 0;
        }
        let to = gryt_core::text_edit::prev_word(&self.content, offset);
        self.pills.iter().find(|(r, _)| r.start < to && to < r.end).map_or(to, |(r, _)| r.start)
    }

    fn word_after(&self, offset: usize) -> usize {
        if self.masked {
            return self.content.len();
        }
        let to = if cfg!(target_os = "windows") {
            gryt_core::text_edit::next_word_start(&self.content, offset)
        } else {
            gryt_core::text_edit::next_word_end(&self.content, offset)
        };
        self.pills.iter().find(|(r, _)| r.start < to && to < r.end).map_or(to, |(r, _)| r.end)
    }
}

impl EntityInputHandler for Composer {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = self.step.take().unwrap_or(Step::Typing);
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // Windows hands back an unhandled Enter or Backspace as text, and its "\r" or "\r\n" counts as one "\n".
        let flat: String;
        let new_text = if new_text.chars().any(char::is_control) {
            let keep = self.multiline();
            flat = new_text.replace("\r\n", "\n").replace('\r', "\n").chars().filter(|c| !c.is_control() || (keep && *c == '\n')).collect();
            flat.as_str()
        } else {
            new_text
        };
        let new_text = match self.max_utf16 {
            Some(max) => {
                let kept = self.content[..range.start].encode_utf16().count()
                    + self.content[range.end..].encode_utf16().count();
                let mut room = max.saturating_sub(kept);
                let end = new_text
                    .char_indices()
                    .find(|(_, ch)| {
                        let n = ch.len_utf16();
                        if n > room {
                            true
                        } else {
                            room -= n;
                            false
                        }
                    })
                    .map_or(new_text.len(), |(i, _)| i);
                &new_text[..end]
            }
            None => new_text,
        };

        if self.marked_range.is_none() && !(range.is_empty() && new_text.is_empty()) {
            let step = if step == Step::Typing && !range.is_empty() { Step::Own } else { step };
            let before = self.snap();
            self.history.record(step, range.clone(), range.start + new_text.len(), before);
        }
        self.splice(range.clone(), new_text);
        crate::wake();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        if new_text == ":" {
            self.close_shortcode();
        }
        if self.content.is_empty() {
            self.stop_typing();
        } else if !new_text.is_empty() {
            self.announce_typing();
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        if self.marked_range.is_none() {
            self.checkpoint();
        }
        self.splice(range.clone(), new_text);
        crate::wake();
        self.marked_range = (!new_text.is_empty())
            .then(|| range.start..range.start + new_text.len());

        let start_utf16 = self.offset_to_utf16(range.start);
        let len_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|s| {
                self.range_from_utf16(
                    &(start_utf16 + s.start.min(len_utf16)..start_utf16 + s.end.min(len_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let laid = self.last_layout.as_ref().filter(|l| l.text == self.content)?;
        let range = self.range_from_utf16(&range_utf16);
        let (a, b) = (laid.point_for(range.start), laid.point_for(range.end));
        let top = bounds.top() - self.scroll_y;
        Some(Bounds::from_corners(
            point(bounds.left() + a.x - self.scroll_x, top + a.y),
            point(bounds.left() + b.x - self.scroll_x, top + b.y + laid.lh_at(range.end)),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: gpui::Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let local = self.last_bounds?.localize(&point)?;
        let laid = self.last_layout.as_ref().filter(|l| l.text == self.content)?;
        Some(self.offset_to_utf16(laid.index_at(gpui::point(local.x + self.scroll_x, local.y + self.scroll_y))))
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Deco {
    None,
    Bullet,
    Quote,
    Code,
    Rule,
}

struct Row {
    start: usize,
    len: usize,
    y: Pixels,
    x: Pixels,
    lh: Pixels,
    lift: Pixels,
    // (offset in the text, offset in the line drawn, length) of each piece shown; None shows the text as it is.
    shown: Option<Vec<(usize, usize, usize)>>,
    deco: Deco,
    line: WrappedLine,
}

impl Row {
    fn shown_at(&self, local: usize) -> usize {
        let Some(shown) = &self.shown else { return local.min(self.line.len()) };
        let mut end = 0;
        for &(c, s, n) in shown {
            if local < c {
                return s;
            }
            if local <= c + n {
                return s + local - c;
            }
            end = s + n;
        }
        end
    }

    fn text_at(&self, at: usize) -> usize {
        let Some(shown) = &self.shown else { return at.min(self.len) };
        shown.iter().find(|&&(_, s, n)| at < s + n).map_or(self.len, |&(c, s, _)| c + at.saturating_sub(s))
    }

    fn height(&self) -> Pixels {
        self.line.size(self.lh).height
    }
}

struct Laid {
    text: SharedString,
    rows: Vec<Row>,
    line_height: Pixels,
}

impl Laid {
    fn row_of(&self, ix: usize) -> Option<&Row> {
        self.rows.iter().rev().find(|r| r.start <= ix).or(self.rows.first())
    }

    fn lh_at(&self, ix: usize) -> Pixels {
        self.row_of(ix).map_or(self.line_height, |r| r.lh)
    }

    fn point_for(&self, ix: usize) -> gpui::Point<Pixels> {
        let Some(r) = self.row_of(ix) else { return point(px(0.0), px(0.0)) };
        let at = r.line.position_for_index(r.shown_at(ix.saturating_sub(r.start)), r.lh).unwrap_or_default();
        point(r.x + at.x, r.y + at.y)
    }

    fn index_at(&self, at: gpui::Point<Pixels>) -> usize {
        let Some(r) = self.rows.iter().rev().find(|r| r.y <= at.y).or(self.rows.first()) else { return 0 };
        let local = point(at.x - r.x, (at.y - r.y).max(px(0.0)).min(r.height() - px(1.0)));
        let ix = match r.line.closest_index_for_position(local, r.lh) {
            Ok(ix) | Err(ix) => ix,
        };
        (r.start + r.text_at(ix.min(r.line.len()))).min(self.text.len())
    }

    fn height(&self) -> Pixels {
        self.rows.last().map_or(self.line_height, |r| r.y + r.height())
    }

    // Top, height and left edge of each line on screen, wrapped ones included.
    fn visual(&self) -> impl Iterator<Item = (Pixels, Pixels, Pixels)> + '_ {
        self.rows.iter().flat_map(|r| (0..r.line.wrap_boundaries.len() + 1).map(move |k| (r.y + r.lh * k as f32, r.lh, r.x)))
    }
}

// Puts the middle of the capitals on the middle of the line box, from the font's own metrics.
fn optical_lift(line: &WrappedLine, window: &Window) -> Pixels {
    let l = &line.unwrapped_layout;
    let font = window.text_system().resolve_font(&window.text_style().font());
    (l.ascent - l.descent - window.text_system().cap_height(font, l.font_size)) / 2.0
}

fn shape(text: SharedString, runs: &[TextRun], font_size: Pixels, wrap: Option<Pixels>, line_height: Pixels, window: &Window) -> Laid {
    let lines = window.text_system().shape_text(text.clone(), font_size, runs, wrap, None).unwrap_or_default();
    let (mut start, mut y) = (0, px(0.0));
    let rows = lines
        .into_iter()
        .map(|line| {
            let row = Row { start, len: line.len(), y, x: px(0.0), lh: line_height, lift: optical_lift(&line, window), shown: None, deco: Deco::None, line };
            start += row.len + 1;
            y += row.height();
            row
        })
        .collect();
    Laid { text, rows, line_height }
}

struct Look {
    font: gpui::Font,
    colour: gpui::Hsla,
    size: Pixels,
    line_height: Pixels,
    // A chat message rather than a page: the chat's heading sizes and block spacing.
    chat: bool,
}

// The page as it reads, one row per source line. Lines the selection touches keep their marks, faded.
fn shape_live(text: &SharedString, active: Range<usize>, pills: &[Range<usize>], marked: Option<&Range<usize>>, look: &Look, wrap: Option<Pixels>, window: &Window) -> Laid {
    use gryt_core::md_live::Block;
    let mut rows = Vec::new();
    let mut y = px(0.0);
    let mut prev: Option<crate::markdown::Kind> = None;
    for l in gryt_core::md_live::lines(text) {
        let on = l.range.start <= active.end && active.start <= l.range.end;
        let heading = match l.block {
            Block::Heading(n) => Some(n),
            _ => None,
        };
        let (scale, deco, indent) = match l.block {
            Block::Heading(1) => (if look.chat { 1.4 } else { 1.68 }, Deco::None, 0.0),
            Block::Heading(2) => (if look.chat { 1.2 } else { 1.44 }, Deco::None, 0.0),
            Block::Heading(_) => (if look.chat { 1.1 } else { 1.32 }, Deco::None, 0.0),
            Block::Bullet => (1.0, Deco::Bullet, 22.0),
            Block::Quote => (1.0, Deco::Quote, 14.0),
            Block::Code | Block::Fence => (0.9, Deco::Code, 12.0),
            Block::Rule if !on => (1.0, Deco::Rule, 0.0),
            Block::Rule | Block::Body => (1.0, Deco::None, 0.0),
        };
        let size = look.size * scale;
        let lh = if heading.is_some() { size * if look.chat { 1.3 } else { 1.4 } } else { look.line_height };
        let mut cuts = vec![l.range.start, l.range.end];
        for r in l.marks.iter().chain(l.spans.iter().map(|(r, _)| r)).chain(pills).chain(marked) {
            cuts.extend([r.start, r.end]);
        }
        cuts.retain(|c| (l.range.start..=l.range.end).contains(c));
        cuts.sort_unstable();
        cuts.dedup();
        let (mut drawn, mut runs, mut shown, mut lead) = (String::new(), Vec::new(), Vec::<(usize, usize, usize)>::new(), None);
        for w in cuts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let owner = l.marks.iter().position(|m| m.start <= a && b <= m.end).map(|i| &l.owners[i]);
            let mark = owner.is_some();
            if owner.is_some_and(|o| !(o.start <= active.end && active.start <= o.end)) {
                continue;
            }
            let st = l.spans.iter().rev().find(|(r, _)| r.start <= a && b <= r.end).map(|(_, s)| *s).unwrap_or_default();
            let mono = st.code || matches!(l.block, Block::Code | Block::Fence);
            let bold = st.bold || heading.is_some_and(|n| n < 3);
            let family = if mono {
                t::font_mono()
            } else if heading == Some(3) && !bold && !st.italic {
                t::font_body_semibold()
            } else {
                t::face(bold, st.italic)
            };
            let weight = if bold { gpui::FontWeight::BOLD } else if heading.is_some() { gpui::FontWeight::SEMIBOLD } else { look.font.weight };
            let style = if st.italic { gpui::FontStyle::Italic } else { gpui::FontStyle::Normal };
            let mut run = TextRun { len: b - a, font: gpui::Font { family: family.into(), weight, style, ..look.font.clone() }, color: look.colour, ..Default::default() };
            if mark || l.block == Block::Fence {
                run.color = rgb(t::NEUTRAL_10).into();
            } else if pills.iter().any(|p| p.start <= a && b <= p.end) {
                run.font = gpui::Font { family: t::font_body_semibold().into(), weight: gpui::FontWeight::SEMIBOLD, ..look.font.clone() };
                run.color = rgb(t::ACCENT_11).into();
            } else {
                if l.block == Block::Quote {
                    run.color = rgb(t::NEUTRAL_11).into();
                }
                if st.link {
                    run.color = rgb(t::ACCENT_11).into();
                    run.underline = Some(UnderlineStyle { color: None, thickness: px(1.0), wavy: false });
                }
                if st.code || st.spoiler {
                    run.background_color = Some(rgb(if st.code { t::NEUTRAL_6 } else { t::NEUTRAL_7 }).into());
                }
                if st.strike {
                    run.strikethrough = Some(gpui::StrikethroughStyle { thickness: px(1.0), color: None });
                }
            }
            if marked.is_some_and(|m| m.start <= a && b <= m.end) {
                run.underline = Some(UnderlineStyle { color: Some(run.color), thickness: px(1.0), wavy: false });
            }
            if mark && a == l.range.start && matches!(l.block, Block::Bullet | Block::Quote) {
                lead = Some(b - a);
            }
            let (c, at) = (a - l.range.start, drawn.len());
            match shown.last_mut() {
                Some((pc, ps, n)) if *pc + *n == c && *ps + *n == at => *n += b - a,
                _ => shown.push((c, at, b - a)),
            }
            drawn.push_str(&text[a..b]);
            runs.push(run);
        }
        let wrap = wrap.map(|w| (w - px(indent)).max(px(40.0)));
        let Some(line) = window.text_system().shape_text(drawn.into(), size, &runs, wrap, None).ok().and_then(|v| v.into_iter().next()) else { continue };
        // A shown "- " or "> " hangs left of the text, so the words stay where they were.
        let (x, deco) = match lead {
            Some(n) => ((px(indent) - line.position_for_index(n, lh).unwrap_or_default().x).max(px(0.0)), Deco::None),
            None => (px(indent), deco),
        };
        if look.chat {
            use crate::markdown::Kind;
            let kind = match l.block {
                Block::Body => Kind::Body,
                Block::Heading(n) => Kind::Heading(n),
                Block::Quote => Kind::Quote,
                Block::Bullet => Kind::Bullet,
                Block::Fence | Block::Code => Kind::Code,
                Block::Rule => Kind::Rule,
            };
            // A blank line already takes a row of its own, so it stands in for the gap.
            if l.range.is_empty() {
                prev = None;
            } else {
                if let Some(p) = prev {
                    y += look.size * crate::markdown::gap(p, kind, false);
                }
                prev = Some(kind);
            }
        } else if heading.is_some() && !rows.is_empty() {
            y += size * 0.4;
        }
        let row = Row { start: l.range.start, len: l.range.len(), y, x, lh, lift: optical_lift(&line, window), shown: Some(shown), deco, line };
        y += row.height();
        rows.push(row);
    }
    Laid { text: text.clone(), rows, line_height: look.line_height }
}

// Dark text on the light cursor colours, white on the rest.
fn ink(colour: u32) -> u32 {
    let lin = |c: u32| {
        let c = (c & 0xff) as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let l = 0.2126 * lin(colour >> 16) + 0.7152 * lin(colour >> 8) + 0.0722 * lin(colour);
    if l > 0.4 { 0x21201c } else { 0xffffff }
}

fn grow(state: &mut Option<crate::transition::Transition>, natural: f32) -> f32 {
    state.get_or_insert_with(|| crate::transition::Transition::at(natural)).follow(natural, 360.0, crate::transition::STANDARD)
}

struct Line {
    composer: Entity<Composer>,
}

struct Prepaint {
    laid: Laid,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    pills: Vec<Range<usize>>,
    scroll: Pixels,
    scroll_x: Pixels,
    fade: bool,
    emoji: Vec<(Range<usize>, String)>,
    others: Vec<OtherPaint>,
}

struct OtherPaint {
    bands: Vec<PaintQuad>,
    caret: Bounds<Pixels>,
    colour: u32,
    name: SharedString,
}

fn bands(laid: &Laid, range: Range<usize>, at: &dyn Fn(gpui::Point<Pixels>) -> gpui::Point<Pixels>, colour: gpui::Hsla) -> Vec<PaintQuad> {
    let (a, b) = (laid.point_for(range.start), laid.point_for(range.end));
    let near = |p: Pixels, q: Pixels| (p - q).abs() < px(0.5);
    laid.visual()
        .filter(|&(top, _, _)| top > a.y - px(0.5) && top < b.y + px(0.5))
        .map(|(top, lh, x)| {
            let x0 = if near(top, a.y) { a.x } else { x };
            let x1 = if near(top, b.y) { b.x } else { laid.point_for(laid.index_at(point(px(1.0e6), top + lh * 0.5))).x + px(4.0) };
            fill(Bounds::from_corners(at(point(x0, top)), at(point(x1, top + lh))), colour)
        })
        .collect()
}

impl IntoElement for Line {
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let line_height = window.line_height();
        if !self.composer.read(cx).multiline() {
            style.size.height = line_height.into();
            return (window.request_layout(style, [], cx), ());
        }
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let rows = self.composer.read(cx).min_rows;
        let live = self.composer.read(cx).live;
        let folded = self.composer.update(cx, |c, cx| c.folded(window, cx));
        let (least, most) = if rows > 0 && live {
            (line_height * rows as f32, px(1.0e6))
        } else if rows > 0 {
            (line_height * rows as f32, line_height * rows as f32)
        } else if folded {
            (line_height, line_height)
        } else {
            (line_height, window.viewport_size().height * 0.66 - px(20.0))
        };
        let composer = self.composer.clone();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                gpui::AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let c = composer.read(cx);
            let text = if c.content.is_empty() { shown(c.placeholder.clone()) } else { c.content.clone() };
            let laid = if live && !c.content.is_empty() && !c.masked {
                let look = Look { font: text_style.font(), colour: text_style.color, size: font_size, line_height, chat: !c.writes_page };
                shape_live(&c.content, c.selected_range.clone(), &[], None, &look, width, window)
            } else {
                let run = TextRun { len: text.len(), font: text_style.font(), color: text_style.color, ..Default::default() };
                shape(text, &[run], font_size, width, line_height, window)
            };
            let natural = laid.height().min(most).max(least);
            if rows > 0 {
                return size(width.unwrap_or_default(), natural);
            }
            // Taffy also probes at width 0 and unbounded; only a real width may move the tween.
            let real = width.is_some_and(|w| w > px(0.0));
            size(width.unwrap_or_default(), px(composer.update(cx, |c, _| if real { grow(&mut c.grow, f32::from(natural)) } else { c.grow.map_or(f32::from(natural), |g| g.now()) })))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let composer = self.composer.read(cx);
        if composer.grow.is_some_and(|g| g.moving()) {
            window.request_animation_frame();
        }
        let content = composer.content.clone();
        let selected = composer.selected_range.clone();
        let cursor = composer.cursor();
        let marked = composer.marked_range.clone();
        let wrap = composer.multiline().then_some(bounds.size.width);
        let style = window.text_style();

        let real = content.clone();
        let (display, colour) = if content.is_empty() {
            (shown(composer.placeholder.clone()), rgb(t::MUTED).into())
        } else if composer.masked {
            (content.chars().flat_map(|c| std::iter::repeat_n('*', c.len_utf8())).collect::<String>().into(), style.color)
        } else {
            (content, style.color)
        };

        let run = TextRun {
            len: display.len(),
            font: style.font(),
            color: colour,
            ..Default::default()
        };
        let shown = if composer.content.is_empty() { &[][..] } else { &composer.pills[..] };
        let pills: Vec<Range<usize>> = shown.iter().filter(|(_, p)| !p.dataset.contains_key("emoji")).map(|(r, _)| r.clone()).collect();
        let emoji: Vec<(Range<usize>, String)> = shown.iter().filter_map(|(r, p)| Some((r.clone(), p.dataset.get("emojiUrl")?.clone()))).collect();
        let mut cuts: Vec<usize> = vec![0, display.len()];
        for r in pills.iter().chain(marked.iter()) {
            cuts.push(r.start);
            cuts.push(r.end);
        }
        cuts.retain(|c| *c <= display.len());
        cuts.sort_unstable();
        cuts.dedup();
        let pill_font = gpui::Font { family: t::font_body_semibold().into(), weight: gpui::FontWeight::SEMIBOLD, ..run.font.clone() };
        let runs: Vec<TextRun> = cuts
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let mut r = TextRun { len: b - a, ..run.clone() };
                if pills.iter().any(|p| p.start <= a && b <= p.end) {
                    r.font = pill_font.clone();
                    r.color = rgb(t::ACCENT_11).into();
                }
                if marked.as_ref().is_some_and(|m| m.start <= a && b <= m.end) {
                    r.underline = Some(UnderlineStyle { color: Some(r.color), thickness: px(1.0), wavy: false });
                }
                r
            })
            .filter(|r| r.len > 0)
            .collect();

        if composer.masked && composer.focus_handle.is_focused(window) {
            crate::tour::note_password_focused();
        }
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let live = composer.live && composer.multiline() && !composer.content.is_empty() && !composer.masked;
        let mut laid = if live {
            let look = Look { font: style.font(), colour: style.color, size: font_size, line_height, chat: !composer.writes_page };
            shape_live(&display, selected.clone(), &pills, marked.as_ref(), &look, wrap, window)
        } else {
            shape(display, &runs, font_size, wrap, line_height, window)
        };
        if composer.masked && !real.is_empty() {
            laid.text = real;
        }

        let caret = laid.point_for(cursor);
        let caret_lh = laid.lh_at(cursor);
        // Rounding can leave the box a hair under one line, and the scroll would then flip every frame.
        let room = bounds.size.height.max(line_height);
        let mut scroll = composer.scroll_y;
        let follow = composer.wheeled != Some((cursor, composer.content.len()));
        if follow && caret.y < scroll {
            scroll = caret.y;
        } else if follow && caret.y + caret_lh > scroll + room {
            scroll = caret.y + caret_lh - room;
        }
        let fade = composer.fold && laid.height() > line_height + px(0.5);
        let scroll = if composer.fold { px(0.0) } else { scroll.min((laid.height() - room).max(px(0.0))).max(px(0.0)) };
        let scroll_x = if wrap.is_some() || composer.fold {
            px(0.0)
        } else {
            let (room_x, end) = (bounds.size.width - px(2.0), laid.point_for(composer.content.len()).x);
            let x = composer.scroll_x.max(caret.x - room_x).min(caret.x);
            x.min((end - room_x).max(px(0.0))).max(px(0.0))
        };
        let at = |p: gpui::Point<Pixels>| point(bounds.left() + p.x - scroll_x, bounds.top() + p.y - scroll);

        let highlight = t::selection();
        let (selection, cursor) = if selected.is_empty() {
            (Vec::new(), Some(fill(Bounds::new(at(caret), size(px(2.0), caret_lh)), rgb(t::ACCENT_11))))
        } else {
            (bands(&laid, selected.clone(), &at, highlight.into()), None)
        };
        let end = laid.text.len();
        let others = composer
            .others
            .iter()
            .map(|o| {
                let (a, h) = (o.anchor.min(end), o.head.min(end));
                let tint = gpui::Hsla::from(rgb(o.colour)).opacity(0.25);
                OtherPaint {
                    bands: if a == h { Vec::new() } else { bands(&laid, a.min(h)..a.max(h), &at, tint) },
                    caret: Bounds::new(at(laid.point_for(h)), size(px(2.0), laid.lh_at(h))),
                    colour: o.colour,
                    name: o.name.clone(),
                }
            })
            .collect();

        Prepaint { laid, cursor, selection, pills, scroll, scroll_x, fade, emoji, others }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.composer.read(cx).focus_handle.clone();
        if focus.is_focused(window) {
            crate::hotkeys::note_typing();
        }
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.composer.clone()),
            cx,
        );
        let line_height = window.line_height();
        let scroll = prepaint.scroll;
        let scroll_x = prepaint.scroll_x;
        let multiline = self.composer.read(cx).multiline();
        let laid = std::mem::replace(&mut prepaint.laid, Laid { text: SharedString::default(), rows: Vec::new(), line_height });
        let selection = std::mem::take(&mut prepaint.selection);
        let cursor = prepaint.cursor.take();
        let pills = std::mem::take(&mut prepaint.pills);
        let emoji = std::mem::take(&mut prepaint.emoji);
        let others = std::mem::take(&mut prepaint.others);
        let font = f32::from(window.text_style().font_size.to_pixels(window.rem_size()));
        let draw = |window: &mut Window, cx: &mut App| {
            let left = bounds.origin.x - scroll_x;
            for r in &laid.rows {
                let top = bounds.origin.y + r.y - scroll;
                match r.deco {
                    Deco::Code => window.paint_quad(fill(Bounds::new(point(left, top), size(bounds.size.width, r.height())), rgb(t::NEUTRAL_1))),
                    Deco::Quote => window.paint_quad(fill(Bounds::new(point(left, top), size(px(3.0), r.height())), rgb(t::ACCENT_9))),
                    Deco::Rule => window.paint_quad(fill(Bounds::new(point(left, top + r.lh / 2.0), size(bounds.size.width, px(1.0))), rgb(t::NEUTRAL_6))),
                    Deco::Bullet => {
                        let run = TextRun { len: '\u{2022}'.len_utf8(), font: window.text_style().font(), color: rgb(t::NEUTRAL_12).into(), ..Default::default() };
                        let dot = window.text_system().shape_line("\u{2022}".into(), px(font), &[run], None);
                        let _ = dot.paint(point(left + px(8.0), top - r.lift), r.lh, gpui::TextAlign::Left, None, window, cx);
                    }
                    Deco::None => {}
                }
                let _ = r.line.paint_background(point(left + r.x, top - r.lift), r.lh, gpui::TextAlign::Left, None, window, cx);
            }
            for p in &pills {
                let (a, b) = (laid.point_for(p.start), laid.point_for(p.end));
                if a.y != b.y {
                    continue;
                }
                let lift = laid.row_of(p.start).map_or(px(0.0), |r| r.lift);
                let pill = Bounds::new(point(bounds.origin.x + a.x - scroll_x - px(2.0), bounds.origin.y + a.y - scroll - lift), gpui::size(b.x - a.x + px(4.0), laid.lh_at(p.start)));
                window.paint_quad(gpui::fill(pill, crate::theme::rgba(0x968aff24)).corner_radii(px(t::radius_sm())));
            }
            for quad in selection {
                window.paint_quad(quad);
            }
            for q in others.iter().flat_map(|o| o.bands.iter()) {
                window.paint_quad(q.clone());
            }
            for r in &laid.rows {
                r.line.paint(point(left + r.x, bounds.origin.y + r.y - scroll - r.lift), r.lh, gpui::TextAlign::Left, None, window, cx)
                    .expect("painting a shaped line");
            }
            for (range, url) in &emoji {
                let (a, b) = (laid.point_for(range.start), laid.point_for(range.end));
                if a.y != b.y {
                    continue;
                }
                let side = font * 1.4;
                let Some(picture) = crate::chat::emoji_picture(url, cx) else {
                    let x = f32::from(bounds.origin.x - scroll_x + (a.x + b.x) / 2.0) - side / 2.0;
                    let at = Bounds::new(point(px(x), bounds.origin.y + a.y - scroll + (laid.lh_at(range.start) - px(side)) / 2.0), size(px(side), px(side)));
                    window.paint_quad(gpui::fill(at, rgb(t::NEUTRAL_4)).corner_radii(px(side / 2.0)));
                    continue;
                };
                let dims = picture.size(0);
                let wide = side * dims.width.0 as f32 / (dims.height.0 as f32).max(1.0);
                let x = f32::from(bounds.origin.x - scroll_x + (a.x + b.x) / 2.0) - wide / 2.0;
                let top = bounds.origin.y + a.y - scroll + (laid.lh_at(range.start) - px(side)) / 2.0;
                let at = Bounds::new(point(px(x), top), size(px(wide), px(side)));
                let _ = window.paint_image(at, at, gpui::Corners::default(), picture.clone(), crate::emoji_motion::frame(&picture, window), false);
            }
            for o in &others {
                window.paint_quad(fill(o.caret, rgb(o.colour)));
                let run = TextRun { len: o.name.len(), font: gpui::Font { family: t::font_body_semibold().into(), weight: gpui::FontWeight::SEMIBOLD, ..window.text_style().font() }, color: rgb(ink(o.colour)).into(), ..Default::default() };
                let label = window.text_system().shape_line(o.name.clone(), px(11.0), &[run], None);
                let tall = px(17.0);
                // Above the caret, unless that's off the top of the box.
                let above = o.caret.top() - tall >= bounds.top();
                let y = if above { o.caret.top() - tall } else { o.caret.bottom() };
                let tag = Bounds::new(point(o.caret.left(), y), size(label.width() + px(10.0), tall));
                let (r, flat) = (px(4.0), px(0.0));
                let corners = if above { gpui::Corners { top_left: r, top_right: r, bottom_right: r, bottom_left: flat } } else { gpui::Corners { top_left: flat, top_right: r, bottom_right: r, bottom_left: r } };
                window.paint_quad(fill(tag, rgb(o.colour)).corner_radii(corners));
                let _ = label.paint(point(tag.left() + px(5.0), y), tall, gpui::TextAlign::Left, None, window, cx);
            }
            if focus.is_focused(window) && !self.composer.read(cx).disabled {
                if let Some(cursor) = cursor {
                    window.paint_quad(cursor);
                }
            }
        };
        if multiline {
            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| draw(window, cx));
        } else {
            // Clipped sideways only, so tall glyphs and emoji still spill over the line.
            let sides = Bounds::from_corners(point(bounds.left(), bounds.top() - line_height), point(bounds.right() + px(2.0), bounds.bottom() + line_height));
            window.with_content_mask(Some(gpui::ContentMask { bounds: sides }), |window| draw(window, cx));
        }
        if prepaint.fade {
            // Gryt's mask: opaque to 60% of the padded box, clear at its bottom edge.
            let h = f32::from(bounds.size.height);
            let (from, to) = (0.6 * (h + 20.0) - 10.0, h + 10.0);
            let bg = gpui::Hsla::from(rgb(t::NEUTRAL_2));
            let end = bg.opacity((h - from) / (to - from));
            let band = Bounds::from_corners(point(bounds.left(), bounds.top() + px(from)), bounds.bottom_right());
            window.paint_quad(fill(band, gpui::linear_gradient(180.0, gpui::linear_color_stop(bg.opacity(0.0), 0.0), gpui::linear_color_stop(end, 1.0))));
        }
        if self.composer.read(cx).role == Role::Composer {
            let (down, up) = (self.composer.clone(), self.composer.clone());
            window.on_mouse_event(move |_: &gpui::MouseDownEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture {
                    down.update(cx, |c, _| c.pressing = true);
                }
            });
            window.on_mouse_event(move |_: &gpui::MouseUpEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture && up.read(cx).pressing {
                    up.update(cx, |c, cx| {
                        c.pressing = false;
                        cx.notify();
                    });
                }
            });
        }

        self.composer.update(cx, |composer, _| {
            composer.last_layout = Some(laid);
            composer.scroll_y = scroll;
            composer.scroll_x = scroll_x;
            composer.last_bounds = Some(bounds);
        });
    }
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Many places end an edit by clearing `editing`, so the edit's files leave here.
        if self.editing_files && self.target.lock().expect("active target").shared.lock().expect("ui state").editing.is_none() {
            self.editing_files = false;
            self.staged.clear();
        }
        let has_focus = self.focus_handle.is_focused(window);
        let empty = self.content.trim().is_empty() && self.staged.is_empty();
        let _ = self.focus_handle.clone().tab_stop(true);
        if self.role == Role::Field {
            crate::ui::field_drawn(&self.focus_handle);
            let plain = self.icon.is_none() && !self.bare;
            let small = self.height == Some(SMALL_FIELD);
            let apple = t::cupertino();
            let tall = self.height.unwrap_or(if plain || self.roomy { 44.0 } else { 40.0 });
            let tall = if apple { tall.min(if self.icon.is_some() { 28.0 } else { 24.0 }) } else { tall };
            return div()
                .key_context("GrytComposer")
                .track_focus(&self.focus_handle)
                .cursor(CursorStyle::IBeam)
                .on_action(cx.listener(Self::submit))
                .on_action(cx.listener(Self::cancel))
                .on_action(cx.listener(Self::newline))
                .on_action(cx.listener(Self::backspace))
                .on_action(cx.listener(Self::delete))
                .on_action(cx.listener(Self::left))
                .on_action(cx.listener(Self::right))
                .on_action(cx.listener(Self::select_left))
                .on_action(cx.listener(Self::select_right))
                .on_action(cx.listener(Self::select_all))
                .on_action(cx.listener(Self::home))
                .on_action(cx.listener(Self::end))
                .on_action(cx.listener(Self::select_home))
                .on_action(cx.listener(Self::select_end))
                .on_action(cx.listener(Self::text_start))
                .on_action(cx.listener(Self::text_end))
                .on_action(cx.listener(Self::select_text_start))
                .on_action(cx.listener(Self::select_text_end))
                .on_action(cx.listener(Self::word_left))
                .on_action(cx.listener(Self::word_right))
                .on_action(cx.listener(Self::select_word_left))
                .on_action(cx.listener(Self::select_word_right))
                .on_action(cx.listener(Self::delete_word_left))
                .on_action(cx.listener(Self::delete_word_right))
                .on_action(cx.listener(Self::delete_to_row_start))
                .on_action(cx.listener(Self::select_up))
                .on_action(cx.listener(Self::select_down))
                .when(self.min_rows > 0 || self.writes_page, |d| {
                    d.on_action(cx.listener(Self::up))
                        .on_action(cx.listener(Self::down))
                        .on_action(cx.listener(Self::page_up))
                        .on_action(cx.listener(Self::page_down))
                        .on_action(cx.listener(Self::select_page_up))
                        .on_action(cx.listener(Self::select_page_down))
                })
                .when(self.writes_page, |d| {
                    d.on_action(cx.listener(Self::complete))
                        .on_action(cx.listener(Self::bold))
                        .on_action(cx.listener(Self::italic))
                        .on_action(cx.listener(Self::strike))
                })
                .on_action(cx.listener(Self::undo))
                .on_action(cx.listener(Self::redo))
                .on_action(cx.listener(Self::copy))
                .on_action(cx.listener(Self::cut))
                .on_action(cx.listener(Self::paste))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                .on_mouse_move(cx.listener(Self::mouse_move))
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
                .flex()
                .gap(px(if apple { 6.0 } else if self.roomy { 11.0 } else { 8.0 }))
                .when(self.min_rows == 0, |d| d.items_center().h(px(tall)))
                .when(self.min_rows > 0, |d| d.items_start().py(px(if apple { 4.0 } else { 10.0 })).when_some(self.height, |d, h| d.min_h(px(h))))
                .w_full()
                .when(apple && !self.bare, |d| {
                    let ring = if has_focus { vec![gpui::BoxShadow { color: gpui::Hsla::from(rgb(t::ACCENT)).opacity(0.5), offset: gpui::point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(3.0), inset: false }] } else { vec![] };
                    d.px(px(if self.icon.is_some() { 9.0 } else { 7.0 }))
                        .rounded(px(if self.icon.is_some() { tall / 2.0 } else { 6.0 }))
                        .bg(rgb(t::SURFACE))
                        .border_1()
                        .border_color(rgb(t::BORDER))
                        .shadow(ring)
                })
                .when(self.on_page.is_some(), |d| {
                    let edge = if has_focus { rgb(t::ACCENT_11).into() } else { gpui::Hsla::from(rgb(t::TEXT)).opacity(0.28) };
                    d.px(px(10.0)).rounded(px(t::radius_sm())).border_1().when(!has_focus, |d| d.border_dashed()).border_color(edge).hover(|s| s.bg(t::rgba(t::NEUTRAL_A3)))
                })
                .when(!apple && !self.bare, |d| {
                    d.pl(px(if small { 12.0 } else if plain { 16.0 } else if self.roomy { 14.0 } else { 10.0 }))
                        .pr(px(self.pad_right.unwrap_or(if plain && !small { 16.0 } else { 12.0 })))
                        .rounded(px(t::radius_field()))
                        .bg(rgb(t::NEUTRAL_1))
                        .border_1()
                        // Stands out 3 to 1 from the page, as WCAG asks of a field.
                        .border_color(rgb(if has_focus { t::ACCENT_9 } else { t::NEUTRAL_9 }))
                })
                .children(self.icon.map(|glyph| crate::icons::icon(glyph, if apple { 13.0 } else if self.roomy { 15.0 } else { 17.0 }, t::MUTED)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(self.letters.unwrap_or(if apple { 13.0 } else if plain || self.roomy { t::TEXT_SM } else { 15.0 })))
                        .when(self.min_rows > 0, |d| d.line_height(px(if apple { 16.0 } else { 20.0 })))
                        .when_some(self.on_page, |d, size| d.text_size(px(size)))
                        .when(self.on_page.is_some_and(|s| s > 20.0), |d| d.line_height(px(36.0)).font_family(t::font_body_extrabold()).font_weight(gpui::FontWeight::EXTRA_BOLD))
                        .child(Line { composer: cx.entity() }),
                )
                .into_any_element();
        }
        let live = !self.disabled;
        let wait = {
            let target = self.target.lock().expect("active target");
            let st = target.shared.lock().expect("ui state");
            st.rate_limited_until.filter(|_| st.editing.is_none()).map_or(0, |until| ((until - crate::now_ms()).max(0) as f64 / 1000.0).ceil() as u32)
        };
        let (voice, recorded) = {
            let target = self.target.lock().expect("active target");
            let st = target.shared.lock().expect("ui state");
            let press = self.on_button.clone().filter(|_| !self.thread);
            (press.is_some() && empty && live && crate::voice_recorder::offered(&st), press.and_then(|p| crate::voice_recorder::bar(&st, p)))
        };
        let plus_open = !self.thread && self.target.lock().expect("active target").shared.lock().expect("ui state").plus_menu;
        let apple = t::cupertino();
        let s = crate::chat::imessage::scale();
        let mut emoji = Some(
            div()
                .id("composer-emoji")
                .role(gpui::Role::Button)
                .aria_label(tr("Insert emoji"))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(t::radius_full()))
                .when(!apple, |d| d.size(px(34.0)).mt(px(4.0)).mb(px(5.0)).mr(px(4.0)).when(live, |d| d.cursor_pointer().hover(|d| d.bg(rgb(t::NEUTRAL_4)))))
                .when(apple, |d| d.size(px(ROUND_BUTTON)).mb(px(0.5)).bg(crate::ui::system_fill(false)).when(live, |d| d.cursor_pointer().hover(|d| d.bg(crate::ui::system_fill(true)))))
                .child(crate::probe::probe(if self.thread { crate::chat::THREAD_EMOJI } else { crate::chat::COMPOSER_EMOJI }))
                .when(live, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                    if let Some(press) = this.on_button.clone() {
                        press("emoji");
                        cx.notify();
                    }
                })))
                .child(crate::icons::icon(
                    crate::icons::SMILEY_WINK_FILL,
                    if apple { 17.0 } else { 18.0 },
                    if apple { t::MUTED } else { t::NEUTRAL_9 },
                )),
        );
        div()
            .flex()
            .items_end()
            .gap(px(plus_gap()))
            .w_full()
            .when(!live, |d| d.opacity(0.5))
            .child(
                div()
                    .id("composer-plus")
                    .role(gpui::Role::Button)
                    .aria_label(tr("Add"))
                    .relative()
                    .child(crate::probe::probe(if self.thread { "thread-plus" } else { crate::plus_menu::TRIGGER }))
                    .when(live, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                        if let Some(press) = this.on_button.clone() {
                            press("plus");
                            cx.notify();
                        }
                    })))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(plus_size()))
                    .rounded(px(t::radius_full()))
                    .when(!apple, |d| {
                        d.border_1()
                            .border_color(rgb(if plus_open { t::ACCENT_6 } else { t::NEUTRAL_6 }))
                            .bg(rgb(if plus_open { t::ACCENT_4 } else { t::NEUTRAL_3 }))
                            .when(live && !plus_open, |d| d.cursor_pointer().hover(|d| d.bg(rgb(t::NEUTRAL_4))))
                    })
                    .when(apple, |d| {
                        d.mb(px(0.5))
                            .bg(crate::ui::system_fill(plus_open))
                            .when(live && !plus_open, |d| d.cursor_pointer().hover(|d| d.bg(crate::ui::system_fill(true))))
                    })
                    .child(crate::icons::icon(
                        crate::icons::PLUS_REGULAR,
                        if apple { 16.0 } else { 18.0 },
                        if plus_open { t::ACCENT_11 } else { t::NEUTRAL_11 },
                    )),
            )
            .child(if let Some(bar) = recorded {
                emoji = None;
                bar
            } else {
                div()
                    .key_context("GrytComposer")
                    .track_focus(&self.focus_handle)
                    .cursor(CursorStyle::IBeam)
                    .on_action(cx.listener(Self::submit))
                    .on_action(cx.listener(Self::complete))
                    .on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
                    .on_action(cx.listener(Self::bold))
                    .on_action(cx.listener(Self::italic))
                    .on_action(cx.listener(Self::strike))
                    .on_action(cx.listener(Self::cancel))
                    .on_action(cx.listener(Self::newline))
                    .on_action(cx.listener(Self::backspace))
                    .on_action(cx.listener(Self::delete))
                    .on_action(cx.listener(Self::left))
                    .on_action(cx.listener(Self::right))
                    .on_action(cx.listener(Self::select_left))
                    .on_action(cx.listener(Self::select_right))
                    .on_action(cx.listener(Self::select_all))
                    .on_action(cx.listener(Self::home))
                    .on_action(cx.listener(Self::end))
                    .on_action(cx.listener(Self::select_home))
                    .on_action(cx.listener(Self::select_end))
                    .on_action(cx.listener(Self::text_start))
                    .on_action(cx.listener(Self::text_end))
                    .on_action(cx.listener(Self::select_text_start))
                    .on_action(cx.listener(Self::select_text_end))
                    .on_action(cx.listener(Self::word_left))
                    .on_action(cx.listener(Self::word_right))
                    .on_action(cx.listener(Self::select_word_left))
                    .on_action(cx.listener(Self::select_word_right))
                    .on_action(cx.listener(Self::delete_word_left))
                    .on_action(cx.listener(Self::delete_word_right))
                    .on_action(cx.listener(Self::delete_to_row_start))
                    .on_action(cx.listener(Self::select_up))
                    .on_action(cx.listener(Self::select_down))
                    .on_action(cx.listener(Self::undo))
                    .on_action(cx.listener(Self::redo))
                    .on_action(cx.listener(Self::copy))
                    .on_action(cx.listener(Self::cut))
                    .on_action(cx.listener(Self::paste))
                    .when(live, |d| {
                        d.on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                            .on_mouse_move(cx.listener(Self::mouse_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.selecting = false))
                    })
                    .when(!live, |d| d.cursor(CursorStyle::Arrow))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .when(!apple, |d| d.rounded(px(22.0)).bg(rgb(t::NEUTRAL_2)).border_1().border_color(rgb(if has_focus { t::ACCENT_8 } else { t::NEUTRAL_6 })))
                    .when(apple, |d| {
                        let light = t::is_light();
                        d.rounded(px(16.0 * s))
                            .bg(if light { gpui::white() } else { gpui::white().opacity(0.06) })
                            .border_1()
                            .border_color(if light { gpui::black().opacity(0.1) } else { gpui::white().opacity(0.12) })
                            .text_size(px(crate::chat::imessage::body()))
                            .line_height(px(16.0 * s))
                    })
                    .children(self.staged_bar(has_focus, cx))
                    .child(div().relative().flex().items_end().w_full().child(
                        div()
                            .id("composer-field")
                            .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, window, cx| {
                                let (Some(laid), Some(bounds)) = (&this.last_layout, this.last_bounds) else { return };
                                let reach = laid.height() - bounds.size.height;
                                if reach <= px(0.0) {
                                    return;
                                }
                                let by = e.delta.pixel_delta(window.line_height()).y;
                                this.scroll_y = (this.scroll_y - by).max(px(0.0)).min(reach);
                                this.wheeled = Some((this.cursor(), this.content.len()));
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .role(gpui::Role::MultilineTextInput)
                            .aria_placeholder(shown(self.placeholder.clone()))
                            .aria_value(self.text().to_string())
                            .flex_1()
                            .min_w(px(0.0))
                            .when(!apple, |d| d.pl(px(18.0)).pr(px(6.0)).py(px(10.0)))
                            .when(apple, |d| d.px(px(12.0 * s)).py(px(7.0 * s)))
                            .child(Line { composer: cx.entity() }),
                    )
                    .children(gryt_core::chat_view::counter(&self.wire_text()).map(|(left, over)| {
                        div()
                            .absolute()
                            .right(px(4.0))
                            .bottom(px(44.0))
                            .w(px(72.0))
                            .flex()
                            .justify_center()
                            .text_size(px(11.0))
                            .font_features(gpui::FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
                            .text_color(rgb(if over { t::DANGER_11 } else { t::NEUTRAL_11 }))
                            .when(over, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
                            .child(left)
                    }))
                    .children(if apple { None } else { emoji.take() })
                    .children((!empty && !apple).then(|| {
                        div()
                            .id("composer-send")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.0))
                            .mt(px(4.0))
                            .mb(px(5.0))
                            .mr(px(4.0))
                            .ml(px(2.0))
                            .rounded(px(t::radius_full()))
                            .bg(rgb(if wait > 0 { t::NEUTRAL_5 } else { t::ACCENT_9 }))
                            .when(live && wait == 0, |d| d.cursor_pointer())
                            .when(wait > 0, |d| {
                                d.text_size(px(13.0))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .font_features(gpui::FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
                                    .text_color(rgb(t::NEUTRAL_11))
                                    .child(wait.to_string())
                            })
                            .when(wait == 0, |d| d.child(crate::icons::icon(
                                crate::icons::ARROW_UP_BOLD,
                                16.0,
                                t::ON_ACCENT,
                            )))
                            .on_release(
                                cx.listener(|this, _, window, cx| {
                                    this.submit(&Submit, window, cx);
                                }),
                            )
                    }))
                    .children(voice.then(|| {
                        div()
                            .id("composer-voice")
                            .role(gpui::Role::Button)
                            .aria_label(gryt_core::lang::tr("Record a voice message"))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.0))
                            .mt(px(4.0))
                            .mb(px(5.0))
                            .mr(px(4.0))
                            .rounded(px(t::radius_full()))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgb(t::NEUTRAL_4)))
                            .child(crate::icons::icon(crate::icons::MICROPHONE_FILL, 18.0, t::NEUTRAL_9))
                            .on_release(cx.listener(|this, _, _, cx| {
                                if let Some(press) = this.on_button.clone() {
                                    press("voice:start");
                                    cx.notify();
                                }
                            }))
                    }))).into_any_element()
            })
            .children(emoji.take())
            .into_any_element()
    }
}

impl Composer {
    fn staged_bar(&self, has_focus: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.staged.is_empty() {
            return None;
        }
        let tall = 36.0 + 34.0 * crate::transition::css("staged-tall", if has_focus { 1.0 } else { 0.0 }, 360.0, crate::transition::STANDARD);
        let n = self.staged.len();
        let tiles: Vec<AnyElement> = self.staged.iter().enumerate().map(|(ix, f)| {
            let picture = match &f.url {
                Some(url) => crate::images::cache().get(url).map(gpui::ImageSource::from),
                None => Some(gpui::ImageSource::from(f.path.clone())),
            };
            let top = if let Some(picture) = picture.filter(|_| f.mime.starts_with("image/")) {
                // GPUI doesn't clip to the tile's corners, so the picture rounds its own.
                div()
                    .id(("staged-open", ix))
                    .w_full()
                    .overflow_hidden()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, _cx| {
                        let pictures: Vec<&Staged> = this.staged.iter().filter(|s| s.mime.starts_with("image/")).collect();
                        let at = pictures.iter().position(|s| std::ptr::eq(*s, &this.staged[ix])).unwrap_or(0);
                        let paths: Vec<String> = pictures.iter().map(|s| s.kept.clone().unwrap_or_else(|| s.path.to_string_lossy().into_owned())).collect();
                        pictures.iter().filter(|s| s.kept.is_none()).for_each(|s| crate::images::allow_local(&s.path.to_string_lossy()));
                        let shared = this.target.lock().expect("active target").shared.clone();
                        let mut st = shared.lock().expect("ui state");
                        st.lightbox = paths;
                        st.lightbox_at = at;
                        drop(st);
                        crate::wake();
                    }))
                    .child(gpui::img(picture).w_full().h(px(tall)).rounded_t(px(t::radius_md() - 1.0)).object_fit(gpui::ObjectFit::Cover))
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(tall))
                    .child(crate::icons::icon(crate::chat::file_glyph(f.mime), 14.0, t::NEUTRAL_9))
                    .into_any_element()
            };
            let group = gpui::SharedString::from(format!("staged-{ix}"));
            let key = f.kept.clone().unwrap_or_else(|| f.path.to_string_lossy().into_owned());
            let tile = div()
                .id(("staged", ix))
                .group(group.clone())
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .w(px(100.0))
                .rounded(px(t::radius_md()))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(t::NEUTRAL_5))
                .bg(rgb(t::NEUTRAL_3))
                .child(top)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .w_full()
                        .px(px(4.0))
                        .py(px(2.0))
                        .overflow_hidden()
                        .child(
                            div()
                                .w_full()
                                .text_center()
                                .text_size(px(10.0))
                                .line_height(px(15.0))
                                .text_color(rgb(t::NEUTRAL_11))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(f.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(9.0))
                                .line_height(px(13.5))
                                .text_color(rgb(t::NEUTRAL_9))
                                .child(gryt_core::discord_import::format_file_size(f.size)),
                        ),
                )
                .child(
                    div()
                        .id(("staged-remove", ix))
                        .absolute()
                        .top(px(2.0))
                        .right(px(2.0))
                        .size(px(18.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(gpui::rgba(0x0000_0080))
                        .cursor_pointer()
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .hover(|d| d.bg(rgb(t::DANGER_9)))
                        .child(crate::icons::icon(crate::icons::X_REGULAR, 11.0, 0xffffff))
                        .stop_press().on_release(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if ix < this.staged.len() {
                                this.staged.remove(ix);
                            }
                            cx.notify();
                        })),
                );
            crate::drag_list::row("staged", crate::drag_list::Axis::X, ix, n, &key, n > 1, tile.into_any_element(), |d| d.shadow_md(), cx)
        }).collect();
        Some(
            crate::drag_list::list("staged", div().id("staged-files"), |this: &mut Self, from, to, cx| {
                if from < this.staged.len() && to < this.staged.len() {
                    let moved = this.staged.remove(from);
                    this.staged.insert(to, moved);
                }
                cx.notify();
            }, cx)
                .flex()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(8.0))
                .border_b_1()
                .border_color(rgb(t::NEUTRAL_5))
                .overflow_x_scroll()
                .children(tiles)
                .into_any_element(),
        )
    }
}

pub fn mass_confirm(view: &crate::Shared, cx: &mut Context<crate::Client>) -> Option<gpui::AnyElement> {
    use crate::confirm_dialog::{confirm, on_escape, Confirm};
    let (ask, thread) = view.mass_send?;
    let cancel = |weak: gpui::WeakEntity<crate::Client>| {
        move |_: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| {
                this.shared.lock().expect("ui state").mass_send = None;
                cx.notify();
            });
        }
    };
    on_escape(cancel(cx.entity().downgrade()));
    let (send, close) = (cx.entity().downgrade(), cancel(cx.entity().downgrade()));
    let mut c = Confirm::new(
        "mass-mention",
        ask.title(),
        tr("Send and notify"),
        Box::new(move |_, window, cx| {
            let _ = send.update(cx, |this, cx| this.send_mass(thread, window, cx));
        }),
        Box::new(move |_, window, cx| close(window, cx)),
    );
    c.description = Some(crate::ui::lift(ask.description()).into_any_element());
    c.tone = crate::ui::Tone::Primary;
    Some(confirm(c))
}
