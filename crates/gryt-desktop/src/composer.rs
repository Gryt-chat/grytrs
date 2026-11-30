//! A text field, in Gryt's palette: one line, or the chat composer's box that wraps and grows.
//!
//! GPUI has no text input: a field is a custom `Element` that shapes the line
//! itself, paints its own cursor, and implements `EntityInputHandler` so the
//! platform can deliver keystrokes, IME composition, and the clipboard. Zed's
//! `examples/input.rs` is 920 lines for the general case. This is the subset a
//! chat composer needs, and it is still the largest file in this crate.
//!
//! Submitting sends straight down the command channel rather than raising an
//! event, because the field already knows which channel is open.

use std::ops::Range;
use std::sync::{Arc, Mutex};

use gpui::{
    AnyElement,
    actions, div, fill, point, prelude::*, px, relative, size, App, Bounds,
    ClipboardItem, CursorStyle, ElementId, ElementInputHandler, Entity, EntityInputHandler,
    FocusHandle, Focusable, GlobalElementId, KeyBinding, LayoutId, MouseButton, PaintQuad, Pixels,
    SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine,
};
use crate::theme::{rgb};
use gryt_core::session::Command;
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
        Up,
        Down,
        Newline,
    ]
);

/// Registered once, at startup. Windows and Linux use ctrl for the clipboard;
/// macOS uses cmd, and binding both is simpler than asking which platform.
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
    ]);
}

/// What this field is. The text handling is the same either way; what
/// differs is the chrome around it and what Enter and Escape mean.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// `ChatEditor`: the plus button, the send button, the shortcode list.
    Composer,
    /// `@gryt/ui`'s `TextField`, which is what the emoji picker searches
    /// with. No buttons, no suggestions, and Enter does nothing.
    Field,
}

/// `MESSAGE_MAX_LENGTH`, in UTF-16 units as JS counts it.
const MESSAGE_MAX_LENGTH: usize = 4000;
/// A paste that can't fit in one message becomes an ordinary text attachment.
const LARGE_PASTE_FILE_NAME: &str = "pasted-text.txt";

/// A pasted file under its own name, in a folder of its own so two pastes don't collide.
fn temp_file(name: &str, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("gryt-paste-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// The round attach button left of the box, and the gap after it.
pub const PLUS_SIZE: f32 = 44.0;
pub const PLUS_GAP: f32 = 10.0;

pub struct Composer {
    role: Role,
    /// The thread panel's own box: it posts to the open thread, and the channel's never does.
    thread: bool,
    pub focus_handle: FocusHandle,
    content: SharedString,
    /// `MentionNode`s: a mention or channel drawn as `@Name` and sent as its link. Gryt's node
    /// is a Lexical token, so the caret steps over one and a delete takes it whole.
    pills: Vec<(Range<usize>, gryt_core::edit_mentions::EditorPill)>,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<Laid>,
    /// How far a box taller than 66vh is scrolled, to keep the caret in it.
    scroll_y: Pixels,
    /// `.chat-editor-textarea`'s `transition: height`, as a spring, and when it last stepped.
    grow: Option<(gryt_core::spring::Spring, std::time::Instant)>,
    last_bounds: Option<Bounds<Pixels>>,
    /// Read through on every use rather than captured, so switching servers
    /// re-points the composer without rebuilding it and losing a half-typed
    /// line.
    target: Arc<Mutex<crate::ActiveTarget>>,
    /// The server rate-limits chat:typing, so this is announced at most once
    /// every two seconds rather than per keystroke.
    typing_sent: Option<std::time::Instant>,
    /// Which suggestion is highlighted, and the query it belongs to. Keeping
    /// the query means a new one starts at the top without hooking every
    /// keystroke.
    suggestion: (String, usize),
    /// A query Escape has closed. Typing more reopens it, because the query
    /// is then a different one.
    dismissed: Option<String>,
    /// A `Role::Field`'s leading glyph. The picker's search box has the
    /// magnifier; a poll's question field has none.
    icon: Option<&'static str>,
    /// The settings dialog's search: `TextField` at its medium size with the icon inside, not the picker's
    /// 40px box. 44px tall, a 15px glyph 14px in, the text at 40px and 14px.
    roomy: bool,
    /// Its own chrome, or none at all. A field inside a row that already
    /// draws a border draws no second one.
    bare: bool,
    /// `type="password"`: drawn as `*`, one per byte so every index still lines up, and no copy or cut.
    masked: bool,
    /// What Enter and Escape do in a `Role::Field` that wants them. The rename
    /// box in `EmojiList` binds both; the picker's search box binds neither,
    /// and a field with none falls back to doing nothing and to clearing.
    pub keys: Option<(Keyed, Keyed)>,
    /// Enter, Escape and an empty field's Backspace go to the owner, as the search box's drive its panel.
    pub keys_pass: bool,
    /// `maxLength`, in UTF-16 units as the browser counts it. Typing or
    /// pasting past it is cut off.
    pub max_utf16: Option<usize>,
    /// `TextField multiline minRows`: a textarea that many 20px rows tall, wrapping and scrolling.
    /// Its `leading-6` loses to `text-sm` in `cn`, so the rows are 20px, not 24.
    pub min_rows: usize,
    /// A one-line field's own height where its chrome is somebody else's, as the search box's input.
    pub height: Option<f32>,
    /// `ChatEditor`'s `disabled`: not editable, and the shell at half opacity taking no pointer.
    disabled: bool,
    /// The composer's own buttons, by name ("emoji", "plus"), for the owner to act on. Same rules as `Keyed`.
    pub on_button: Option<Keyed>,
    /// `pendingFiles`: picked, shown above the text, uploaded when the message goes.
    pub staged: Vec<Staged>,
}

pub struct Staged {
    pub path: std::path::PathBuf,
    pub name: String,
    pub size: u64,
    pub mime: &'static str,
}

/// A key a field's owner handles, given what is in the field.
///
/// It gets the text rather than the field, because the field is leased out
/// while this runs and reading it back through its entity panics. For the
/// same reason it must not update another entity synchronously — the owner
/// is usually in the middle of its own update. Post a request and let the
/// next frame act on it.
pub type Keyed = std::rc::Rc<dyn Fn(&str)>;

impl Composer {
    /// A plain field. `target` is still wanted, because the text handling
    /// shares one struct and the composer's half reads it.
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

    /// The picker's search box: the same field with the magnifier in front.
    pub fn search(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.icon = Some(crate::icons::MAGNIFYING_GLASS_BOLD);
        it
    }

    /// The settings dialog's search box: `.gryt-settings-search`'s filled magnifier and roomier field.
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

    /// A field that hides what is typed, as `TextField type="password"` does.
    pub fn masked(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>, placeholder: impl Into<SharedString>) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.masked = true;
        it
    }

    /// A field with no chrome of its own, for a row that already has a
    /// border: `.poll-dialog-input` inside `.poll-dialog-option`.
    pub fn bare(
        cx: &mut Context<Self>,
        target: Arc<Mutex<crate::ActiveTarget>>,
        placeholder: impl Into<SharedString>,
    ) -> Self {
        let mut it = Self::field(cx, target, placeholder);
        it.bare = true;
        it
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

    /// Empties it, which is what opening and closing the picker does to its
    /// search box.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.content.is_empty() {
            return;
        }
        self.content = "".into();
        self.pills.clear();
        crate::wake();
        self.selected_range = 0..0;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    /// Puts a selection in, for the debug socket: a format bar over a
    /// selection cannot be shown without one.
    pub fn select(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let end = self.content.len();
        self.selected_range = from.min(end)..to.min(end);
        self.selection_reversed = false;
        cx.notify();
    }

    /// What is selected, as byte offsets into `text()`. Empty when it is
    /// just a caret, which is what decides whether the format bar shows.
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.selected_range.clone()
    }

    /// `ComposerFormatBar`'s own effect: the markers go in and the selection
    /// stays on the same words, so styles stack.
    pub fn format(
        &mut self,
        format: crate::format_bar::Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selected_range.is_empty() {
            return;
        }
        let old = self.selected_range.clone();
        let (text, selection) = crate::format_bar::apply(&self.content, old.clone(), format);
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

    /// What is in the field, for whoever owns it.
    pub fn text(&self) -> &str {
        &self.content
    }

    /// `renderThreadComposer`: the reply box under a thread.
    pub fn thread(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>) -> Self {
        let mut it = Self::new(cx, target);
        it.thread = true;
        it.placeholder = gryt_core::chat_view::THREAD_PLACEHOLDER.into();
        it
    }

    pub fn new(cx: &mut Context<Self>, target: Arc<Mutex<crate::ActiveTarget>>) -> Self {
        Self {
            thread: false,
            focus_handle: cx.focus_handle(),
            content: "".into(),
            pills: Vec::new(),
            placeholder: "Message".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            min_rows: 0,
            height: None,
            scroll_y: px(0.0),
            grow: None,
            last_bounds: None,
            target,
            role: Role::Composer,
            typing_sent: None,
            suggestion: (String::new(), 0),
            icon: None,
            roomy: false,
            masked: false,
            bare: false,
            dismissed: None,
            keys: None,
            keys_pass: false,
            max_utf16: None,
            disabled: false,
            on_button: None,
            staged: Vec::new(),
        }
    }

    /// `emojiQueryAt` over the field, unless Escape has closed this one.
    pub fn emoji_query(&self) -> Option<gryt_core::emoji_query::Query> {
        if self.role != Role::Composer {
            return None;
        }
        let q = gryt_core::emoji_query::query_at(&self.content, self.cursor())?;
        if self.dismissed.as_deref() == Some(q.name.as_str()) {
            return None;
        }
        Some(q)
    }

    /// `QUERY["@"]` and `QUERY["#"]` over the field, unless Escape has closed
    /// this one. A `#` beats an `@`, which is the order `updateQueries` asks
    /// in.
    pub fn mention_query(&self) -> Option<(char, String, usize)> {
        if self.role != Role::Composer {
            return None;
        }
        let q = crate::mention_bar::query_at(&self.content, self.cursor())?;
        // The query allows spaces, so a fresh `@Name ` pill would reopen the list.
        if self.pills.iter().any(|(r, _)| r.start <= q.2 && q.2 < r.end) {
            return None;
        }
        if self.dismissed.as_deref() == Some(q.1.as_str()) {
            return None;
        }
        Some(q)
    }

    /// Who and what the `@` and `#` lists offer: the members of this server
    /// with their name tags, then @everyone and @here, then the channels.
    ///
    /// Read off the window state rather than passed in, because a GPUI entity
    /// outlives any one frame's view of it.
    fn candidates(&self, sigil: char) -> Vec<crate::mention_bar::Candidate> {
        use crate::mention_bar::{Candidate, Kind};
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
            })
            .collect();
        out.push(Candidate {
            name: "everyone".into(),
            id: "everyone".into(),
            kind: Kind::Everyone,
            hint: Some("Everyone here".into()),
            tag: None,
        });
        out.push(Candidate {
            name: "here".into(),
            id: "here".into(),
            kind: Kind::Here,
            hint: Some("Everyone online".into()),
            tag: None,
        });
        out
    }

    /// `filterMembers` over whichever list the sigil asked for.
    pub fn mentions(&self) -> Vec<crate::mention_bar::Candidate> {
        let Some((sigil, query, _)) = self.mention_query() else {
            return Vec::new();
        };
        let all = self.candidates(sigil);
        crate::mention_bar::filter(&all, &query)
            .into_iter()
            .cloned()
            .collect()
    }

    /// `handleMentionSelect`: the query and its sigil go, what the pick writes
    /// takes their place, and the caret lands after it.
    pub fn pick_mention(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, _, start)) = self.mention_query() else {
            return;
        };
        let hits = self.mentions();
        let Some(hit) = hits.get(at) else { return };
        let insert = hit.insert();
        let end = self.cursor();
        let name = hit.name.clone();
        let segments = gryt_core::edit_mentions::parse_edit_segments(insert.trim_end(), &|_| Some(name.clone()));
        let to = match segments.as_slice() {
            // `pillFor`: shown with the name tag, sent with the plain name.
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

    /// This server's own emoji, which come before the standard ones: that is
    /// what `isCustom` sorts on in `searchEmojis`.
    pub fn custom_suggestions(&self) -> Vec<crate::custom_emoji::Custom> {
        let Some(q) = self.emoji_query() else {
            return Vec::new();
        };
        let base = {
            let target = self.target.lock().expect("active target");
            let st = target.shared.lock().expect("ui state");
            st.http_base()
        };
        let all = crate::custom_emoji::cache().get(&base);
        crate::custom_emoji::filter(&all, &q.name)
            .into_iter()
            .take(8)
            .cloned()
            .collect()
    }

    /// `EmojiAutocomplete`'s list. Eight in all, the server's own first.
    pub fn suggestions(&self) -> Vec<&'static crate::emoji::Emoji> {
        match self.emoji_query() {
            Some(q) => {
                let room = 8usize.saturating_sub(self.custom_suggestions().len());
                crate::emoji::autocomplete(&q.name, room)
            }
            None => Vec::new(),
        }
    }

    /// Which row is highlighted. Zero whenever the query has changed.
    pub fn highlighted(&self) -> usize {
        match self.open_query() {
            Some(q) if self.suggestion.0 == q => self.suggestion.1,
            _ => 0,
        }
    }

    /// The query whichever list is open belongs to, so the highlighted row
    /// resets when it changes. A mention beats a shortcode: a name can carry
    /// a colon, and `updateQueries` asks in that order too.
    fn open_query(&self) -> Option<String> {
        if let Some((sigil, query, _)) = self.mention_query() {
            return Some(format!("{sigil}{query}"));
        }
        self.emoji_query().map(|q| q.name)
    }

    /// How many rows the open list has, whichever it is.
    fn open_len(&self) -> usize {
        let mentions = self.mentions().len();
        if mentions > 0 {
            return mentions;
        }
        self.custom_suggestions().len() + self.suggestions().len()
    }

    /// The debug socket's way in, so the list can be driven without the
    /// keyboard.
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

    /// Replaces `:name` with the glyph, the way `$replaceQuery` does. A space
    /// after it, because the next thing typed is a new word.
    pub fn pick_suggestion(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = self.emoji_query() else { return };
        let customs = self.custom_suggestions();
        // A custom emoji goes in as its shortcode: that is what it is on the
        // wire, and what the renderer turns back into a picture.
        let insert: String = if at < customs.len() {
            format!(":{}:", customs[at].name)
        } else {
            let hits = crate::emoji::autocomplete(&q.name, 8 - customs.len());
            match hits.get(at - customs.len()) {
                Some(hit) => hit.emoji.to_string(),
                None => return,
            }
        };
        let end = self.cursor();
        self.splice(q.start..end, &insert);
        let to = q.start + insert.len();
        crate::wake();
        self.selected_range = to..to;
        self.marked_range = None;
        self.suggestion = (String::new(), 0);
        self.dismissed = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn complete(&mut self, _: &Complete, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.highlighted();
        if !self.mentions().is_empty() {
            self.pick_mention(at, window, cx);
        } else {
            self.pick_suggestion(at, window, cx);
        }
    }

    fn up(&mut self, _: &Up, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_suggestion(-1, cx) {
            self.step_row(-1.0, cx);
        }
    }

    fn down(&mut self, _: &Down, _window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_suggestion(1, cx) {
            self.step_row(1.0, cx);
        }
    }

    /// Whether text wraps and Shift+Enter starts a line: `.chat-editor-textarea`.
    fn multiline(&self) -> bool {
        self.role == Role::Composer || self.min_rows > 0
    }

    fn newline(&mut self, _: &Newline, window: &mut Window, cx: &mut Context<Self>) {
        if !self.multiline() {
            cx.propagate();
            return;
        }
        self.replace_text_in_range(None, "\n", window, cx);
    }

    /// The caret a row up or down, as a textarea moves it. False at the first or last row.
    fn step_row(&mut self, rows: f32, cx: &mut Context<Self>) -> bool {
        let Some(laid) = self.last_layout.as_ref().filter(|l| l.text == self.content) else { return false };
        let at = laid.point_for(self.cursor());
        let y = at.y + laid.line_height * (rows + 0.5);
        if y < px(0.0) || y > laid.height() {
            return false;
        }
        let to = laid.index_at(point(at.x, y));
        self.move_to(to, cx);
        true
    }

    /// The start or end of the caret's row, as Home and End take it in a textarea.
    fn row_edge(&self, end: bool) -> Option<usize> {
        let laid = self.last_layout.as_ref().filter(|l| l.text == self.content && self.multiline())?;
        let at = laid.point_for(self.cursor());
        Some(laid.index_at(point(if end { px(1.0e6) } else { px(0.0) }, at.y + laid.line_height * 0.5)))
    }

    fn announce_typing(&mut self) {
        let fresh = self
            .typing_sent
            .is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(2));
        if !fresh {
            return;
        }
        let Some(conversation_id) = self.target.lock().expect("active target").shared.lock().expect("ui state").open.clone() else {
            return;
        };
        let _ = self.target.lock().expect("active target").commands.send(Command::Typing { conversation_id, typing: true });
        self.typing_sent = Some(std::time::Instant::now());
    }

    fn stop_typing(&mut self) {
        self.typing_sent = None;
        // An `if let` would hold the target's lock through its block, and the send locks it again.
        let open = self.target.lock().expect("active target").shared.lock().expect("ui state").open.clone();
        if let Some(conversation_id) = open {
            let _ = self.target.lock().expect("active target").commands.send(Command::Typing { conversation_id, typing: false });
        }
    }

    /// Enter and Escape as the keymap would deliver them, so the debug socket
    /// can exercise a field's own handlers rather than only its buttons.
    pub fn submit_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(&Submit, window, cx);
    }

    pub fn cancel_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel(&Cancel, window, cx);
    }

    pub fn insert_at_caret(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    fn toast(&self, text: String) {
        let shared = self.target.lock().expect("active target").shared.clone();
        let mut st = shared.lock().expect("ui state");
        crate::toasts::push(&mut st, crate::toasts::line("attach", text, crate::toasts::Tone::Bad, crate::now_ms()));
        drop(st);
        crate::wake();
    }

    /// `addFiles`, for the picker, a paste and a drop alike, so the size check is the same for all.
    pub fn stage(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let limit = self.target.lock().expect("active target").shared.lock().expect("ui state").upload_max_bytes.filter(|l| *l > 0.0);
        for path in paths {
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            if !meta.is_file() {
                continue;
            }
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            if let Some(limit) = limit.filter(|l| meta.len() as f64 > *l) {
                self.toast(format!("File \"{name}\" is too large. Max file size is {:.0} MB.", limit / (1024.0 * 1024.0)));
                continue;
            }
            let mime = gryt_core::attach_files::mime_for(&name);
            self.staged.push(Staged { path, name, size: meta.len(), mime });
        }
        cx.notify();
    }

    /// Enter means four different things depending on what is open: a search
    /// while the search panel is up, an edit while a message is being
    /// rewritten, a reply while one is quoted, and otherwise a new message.
    fn submit(&mut self, _: &Submit, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        // A plain field submits nothing: whoever owns it reads the text,
        // unless it has asked for Enter.
        if self.role == Role::Field {
            if self.min_rows > 0 {
                self.replace_text_in_range(None, "\n", window, cx);
                return;
            }
            if let Some((enter, _)) = self.keys.clone() {
                enter(&self.content);
                // The handler posted a request, and a frame is what drains it.
                cx.notify();
            } else if self.keys_pass {
                cx.propagate();
            }
            return;
        }
        // Whichever list is up takes Enter, which is what both of them do
        // there by stopping the event before the editor sees it.
        if !self.mentions().is_empty() {
            let at = self.highlighted();
            self.pick_mention(at, window, cx);
            return;
        }
        if !self.suggestions().is_empty() {
            let at = self.highlighted();
            self.pick_suggestion(at, window, cx);
            return;
        }
        let text = self.wire_text().trim().to_string();
        let text_empty = text.is_empty();
        if text_empty && self.staged.is_empty() {
            return;
        }
        // An open DM goes to its server's MLS task, its files sealed and uploaded first.
        let dm = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            match (st.panel, st.dm_open.clone(), st.mls.clone(), self.thread) {
                (crate::Panel::Messages, Some(conversation_id), Some(mls), false) => {
                    use crate::mls_desktop::Job;
                    let reply_to = st.replying_to.take().map(|m| m.message_id);
                    match st.editing.take() {
                        Some(id) if !text_empty => {
                            let _ = mls.send(Job::Send { conversation_id, content: gryt_core::dm_archive::Content::Edit { id, text: text.clone() }, attachment_ids: Vec::new() });
                        }
                        Some(_) => {}
                        None if self.staged.is_empty() => {
                            let _ = mls.send(Job::Send { conversation_id, content: crate::mls_desktop::message(text.clone(), reply_to), attachment_ids: Vec::new() });
                        }
                        None => crate::attach_upload::send_sealed(&target.shared, (st.http_base(), st.token.clone()), mls, conversation_id, std::mem::take(&mut self.staged), text.clone(), reply_to),
                    }
                    Some(())
                }
                _ => None,
            }
        };
        if dm.is_some() {
            self.content = "".into();
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        let command = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            if self.thread {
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
                    Some(conversation_id) => match st.editing.take() {
                        Some(message_id) => {
                            Some(Command::Edit { conversation_id, message_id, text })
                        }
                        None => {
                            let reply_to = st.replying_to.take().map(|m| m.message_id);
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
        // Files only go with a new message; an edit still needs its text.
        let with_files = matches!(command, Command::Send { .. }) && !self.staged.is_empty();
        if text_empty && !with_files {
            return;
        }
        // `termsGate.postAfterAgreeing`: the draft stays in the box while it asks.
        if !matches!(command, Command::Search { .. }) && !crate::terms::agreed() {
            self.target.lock().expect("active target").shared.lock().expect("ui state").terms_queued = Some(command);
            crate::wake();
            cx.notify();
            return;
        }
        let target = self.target.lock().expect("active target");
        if matches!(command, Command::Send { thread_id: None, .. }) {
            // Sending from an old window returns to the present, where the message will appear.
            crate::leave_window(&mut target.shared.lock().expect("ui state"));
        }
        if with_files {
            crate::attach_upload::send(&target.shared, target.commands.clone(), std::mem::take(&mut self.staged), command);
        } else {
            let _ = target.commands.send(command);
        }
        drop(target);
        self.content = "".into();
        self.pills.clear();
        crate::wake();
        self.selected_range = 0..0;
        self.marked_range = None;
        self.stop_typing();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    /// Escape drops whatever is being composed. With nothing being composed it
    /// clears the field, which is the next most likely thing somebody wants.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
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
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        // Same order as there: the open list closes first and nothing else
        // sees the key.
        if let Some((_, query, _)) = self.mention_query() {
            if !self.mentions().is_empty() {
                self.dismissed = Some(query);
                cx.notify();
                return;
            }
        }
        if let Some(q) = self.emoji_query() {
            if !self.suggestions().is_empty() {
                self.dismissed = Some(q.name);
                cx.notify();
                return;
            }
        }
        let was_composing = {
            let target = self.target.lock().expect("active target");
            let mut st = target.shared.lock().expect("ui state");
            let was = st.editing.is_some() || st.replying_to.is_some();
            st.editing = None;
            st.replying_to = None;
            st.picking_for = None;
            was
        };
        if was_composing || !self.content.is_empty() {
            self.content = "".into();
            self.pills.clear();
            crate::wake();
            self.selected_range = 0..0;
            self.marked_range = None;
            window.notify_text_input_changed(&self.focus_handle);
        }
        cx.notify();
    }

    /// Adds text at the cursor, with a space in front when there is already a
    /// word there. What a mention from the member card does.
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
        self.splice(at..at, &insert);
        crate::wake();
        let to = at + insert.len();
        self.selected_range = to..to;
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    /// Loads text into the field and puts the cursor at the end, which is what
    /// starting an edit does.
    /// The same without a window, for a field whose text the owner is
    /// keeping in step with a list rather than typing into.
    pub fn set_text_quietly(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.content = text.into();
        self.pills.clear();
        crate::wake();
        let end = self.content.len();
        self.selected_range = end..end;
        self.marked_range = None;
        cx.notify();
    }

    /// Replaces `range`. A pill the edit touches turns back into plain text; one after it moves.
    fn splice(&mut self, range: Range<usize>, text: &str) {
        let delta = text.len() as isize - range.len() as isize;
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

    /// For the debug socket: the field, what it would send, and where its pills are.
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

    /// `reserializeEditSegments`: what goes to the server, each pill as its link.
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

    /// `parseEditSegments`: an edit loads its mentions as pills. `channel_name` names a channel pill.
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
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if self.selected_range.is_empty() {
            self.selected_range = self.cursor()..self.next_boundary(self.cursor());
        }
        self.replace_text_in_range(None, "", window, cx);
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
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let item = cx.read_from_clipboard();
        if self.role == Role::Composer && let Some(item) = &item {
            if self.paste_files(item, cx) {
                return;
            }
        }
        if let Some(text) = item.and_then(|i| i.text()) {
            // `handlePaste`: text too long for one message goes in as a file of exactly what was copied.
            if self.role == Role::Composer && text.encode_utf16().count() > MESSAGE_MAX_LENGTH {
                let editing = self.target.lock().expect("active target").shared.lock().expect("ui state").editing.is_some();
                if editing {
                    return self.toast("Edited messages are limited to 4,000 characters.".into());
                }
                match temp_file(LARGE_PASTE_FILE_NAME, text.as_bytes()) {
                    Ok(path) => self.stage(vec![path], cx),
                    Err(e) => self.toast(format!("Couldn\u{2019}t attach the paste: {e}")),
                }
                return;
            }
            // A one-line field flattens a pasted newline; the composer keeps it, as a textarea does.
            let text = if self.multiline() { text } else { text.replace('\n', " ") };
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    /// Copied files and pictures are staged, as `handlePaste` takes the clipboard's files first.
    fn paste_files(&mut self, item: &gpui::ClipboardItem, cx: &mut Context<Self>) -> bool {
        let mut paths = Vec::new();
        for entry in item.entries() {
            match entry {
                gpui::ClipboardEntry::ExternalPaths(p) => paths.extend(p.paths().iter().cloned()),
                gpui::ClipboardEntry::Image(image) => {
                    let ext = format!("{:?}", image.format).to_lowercase().replace("jpeg", "jpg");
                    match temp_file(&format!("image.{ext}"), &image.bytes) {
                        Ok(path) => paths.push(path),
                        Err(e) => self.toast(format!("Couldn\u{2019}t attach the picture: {e}")),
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

    /// Grapheme boundaries, not chars. One arrow press should step over a
    /// combining mark or a flag emoji, not land inside it.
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
        if self.disabled {
            return;
        }
        let range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());
        // Windows hands an unhandled Enter or Backspace back as text, a one-line field takes no
        // newline, and the composer takes Windows' "\r" or "\r\n" as one "\n".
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

        self.splice(range.clone(), new_text);
        crate::wake();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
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
            point(bounds.left() + a.x, top + a.y),
            point(bounds.left() + b.x, top + b.y + laid.line_height),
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
        Some(self.offset_to_utf16(laid.index_at(gpui::point(local.x, local.y + self.scroll_y))))
    }
}

impl Focusable for Composer {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// What the last paint laid out: each line's first byte, its wrapped rows and its top.
struct Laid {
    text: SharedString,
    rows: Vec<(usize, WrappedLine, Pixels)>,
    line_height: Pixels,
}

impl Laid {
    fn row_of(&self, ix: usize) -> Option<&(usize, WrappedLine, Pixels)> {
        self.rows.iter().rev().find(|(start, _, _)| *start <= ix).or(self.rows.first())
    }

    /// Where byte `ix` sits, from the top left of the text, unscrolled.
    fn point_for(&self, ix: usize) -> gpui::Point<Pixels> {
        let Some((start, line, y)) = self.row_of(ix) else { return point(px(0.0), px(0.0)) };
        let at = line.position_for_index(ix.saturating_sub(*start).min(line.len()), self.line_height).unwrap_or_default();
        point(at.x, at.y + *y)
    }

    /// The byte nearest `at`, from the top left of the text, unscrolled.
    fn index_at(&self, at: gpui::Point<Pixels>) -> usize {
        let Some((start, line, y)) = self.rows.iter().rev().find(|(_, _, y)| *y <= at.y).or(self.rows.first()) else { return 0 };
        let local = point(at.x, (at.y - *y).max(px(0.0)).min(line.size(self.line_height).height - px(1.0)));
        let ix = match line.closest_index_for_position(local, self.line_height) {
            Ok(ix) | Err(ix) => ix,
        };
        (start + ix.min(line.len())).min(self.text.len())
    }

    fn height(&self) -> Pixels {
        self.rows.last().map_or(self.line_height, |(_, line, y)| *y + line.size(self.line_height).height)
    }
}

fn shape(text: SharedString, runs: &[TextRun], font_size: Pixels, wrap: Option<Pixels>, line_height: Pixels, window: &Window) -> Laid {
    let lines = window.text_system().shape_text(text.clone(), font_size, runs, wrap, None).unwrap_or_default();
    let (mut start, mut y) = (0, px(0.0));
    let rows = lines
        .into_iter()
        .map(|line| {
            let (at, top) = (start, y);
            start += line.len() + 1;
            y += line.size(line_height).height;
            (at, line, top)
        })
        .collect();
    Laid { text, rows, line_height }
}

/// The box's height this frame, springing towards `natural` (0.36s `cubic-bezier(0.4, 0, 0.2, 1)` in Gryt).
fn grow(state: &mut Option<(gryt_core::spring::Spring, std::time::Instant)>, natural: f32) -> f32 {
    let now = std::time::Instant::now();
    let (spring, at) = state.get_or_insert_with(|| (gryt_core::spring::Spring::new(natural as f64, gryt_core::spring::PANEL), now));
    spring.set_target(natural as f64);
    spring.step(now.duration_since(*at).as_secs_f64());
    *at = now;
    spring.value as f32
}

/// The text. A `div` cannot paint a cursor, so this shapes the text and draws
/// the caret and selection by hand. The composer's wraps to its width and grows to 66vh.
struct Line {
    composer: Entity<Composer>,
}

struct Prepaint {
    laid: Laid,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    pills: Vec<Range<usize>>,
    scroll: Pixels,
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
        // Measured later, outside this element's text style, so it takes the style along.
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        // `max-height: 66vh` on the box, less its 10px padding top and bottom; a textarea keeps its rows.
        let rows = self.composer.read(cx).min_rows;
        let (least, most) = if rows > 0 {
            (line_height * rows as f32, line_height * rows as f32)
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
            let text = if c.content.is_empty() { c.placeholder.clone() } else { c.content.clone() };
            let run = TextRun { len: text.len(), font: text_style.font(), color: text_style.color, ..Default::default() };
            let laid = shape(text, &[run], font_size, width, line_height, window);
            let natural = laid.height().min(most).max(least);
            if rows > 0 {
                return size(width.unwrap_or_default(), natural);
            }
            size(width.unwrap_or_default(), px(composer.update(cx, |c, _| grow(&mut c.grow, f32::from(natural)))))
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
        // Not from the measure, which runs outside any view.
        if composer.grow.is_some_and(|(s, _)| !s.is_settled()) {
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
            (composer.placeholder.clone(), rgb(t::MUTED).into())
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
        // Composition underlining tells somebody mid-IME the text isn't committed yet.
        // `.chat-editor-mention`: accent-11 on accent-a3 at 600. GPUI can't round or pad a run.
        let pills = if composer.content.is_empty() { Vec::new() } else { composer.pills.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>() };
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

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let mut laid = shape(display, &runs, font_size, wrap, line_height, window);
        if composer.masked && !real.is_empty() {
            laid.text = real;
        }

        // Scrolled just enough to keep the caret's row in the box.
        let caret = laid.point_for(cursor);
        let room = bounds.size.height;
        let mut scroll = composer.scroll_y;
        if caret.y < scroll {
            scroll = caret.y;
        } else if caret.y + line_height > scroll + room {
            scroll = caret.y + line_height - room;
        }
        let scroll = scroll.min((laid.height() - room).max(px(0.0))).max(px(0.0));
        let at = |p: gpui::Point<Pixels>| point(bounds.left() + p.x, bounds.top() + p.y - scroll);

        // Gryt styles no `::selection`, so this is Chromium's own highlight, measured on Windows.
        let highlight = rgb(0x05379b);
        let (selection, cursor) = if selected.is_empty() {
            (Vec::new(), Some(fill(Bounds::new(at(caret), size(px(2.0), line_height)), rgb(t::ACCENT))))
        } else {
            let (a, b) = (laid.point_for(selected.start), laid.point_for(selected.end));
            let mut quads = Vec::new();
            let mut y = a.y;
            while y <= b.y {
                let x0 = if y == a.y { a.x } else { px(0.0) };
                // A row the selection runs past ends at its text and a space's width, as Chromium draws it.
                let x1 = if y == b.y { b.x } else { laid.point_for(laid.index_at(point(px(1.0e6), y + line_height * 0.5))).x + px(4.0) };
                quads.push(fill(Bounds::from_corners(at(point(x0, y)), at(point(x1, y + line_height))), highlight));
                y += line_height;
            }
            (quads, None)
        };

        Prepaint { laid, cursor, selection, pills, scroll }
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
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, self.composer.clone()),
            cx,
        );
        let line_height = window.line_height();
        let scroll = prepaint.scroll;
        // `ui::lift`'s correction, done here because this element paints its own line.
        let lift = window.text_style().font_size.to_pixels(window.rem_size()) * t::TEXT_LIFT_EM;
        let multiline = self.composer.read(cx).multiline();
        let laid = std::mem::replace(&mut prepaint.laid, Laid { text: SharedString::default(), rows: Vec::new(), line_height });
        let selection = std::mem::take(&mut prepaint.selection);
        let cursor = prepaint.cursor.take();
        let pills = std::mem::take(&mut prepaint.pills);
        let draw = |window: &mut Window, cx: &mut App| {
            // `.chat-editor-mention`: accent-a3 under the selection, the line's full height since it's
            // inline-flex, `--gryt-radius-sm` and 2px of padding a run's own background can't have.
            for p in &pills {
                let (a, b) = (laid.point_for(p.start), laid.point_for(p.end));
                if a.y != b.y {
                    continue;
                }
                let pill = Bounds::new(point(bounds.origin.x + a.x - px(2.0), bounds.origin.y + a.y - scroll - lift), gpui::size(b.x - a.x + px(4.0), line_height));
                window.paint_quad(gpui::fill(pill, crate::theme::rgba(0x968aff24)).corner_radii(px(t::radius_sm())));
            }
            for quad in selection {
                window.paint_quad(quad);
            }
            for (_, line, y) in &laid.rows {
                line.paint(point(bounds.origin.x, bounds.origin.y + *y - scroll - lift), line_height, gpui::TextAlign::Left, None, window, cx)
                    .expect("painting a shaped line");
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
            draw(window, cx);
        }

        self.composer.update(cx, |composer, _| {
            composer.last_layout = Some(laid);
            composer.scroll_y = scroll;
            composer.last_bounds = Some(bounds);
        });
    }
}

impl Render for Composer {
    /// `ChatEditor.tsx` and its CSS: a 44px round plus button, then a
    /// `--gryt-neutral-2` field at 22px radius with a 1px `--gryt-neutral-6`
    /// border that turns `--gryt-accent-8` on focus, and a 34px round send
    /// button inside it at the end.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.focus_handle.clone();
        let has_focus = self.focus_handle.is_focused(window);
        let empty = self.content.trim().is_empty() && self.staged.is_empty();
        if self.role == Role::Field {
            let focused = focused.clone();
            let plain = self.icon.is_none() && !self.bare;
            // `TextField` at `h-10 pl-9 pr-3 text-[15px]` on
            // `--gryt-surface-raised` at `--gryt-radius-field`, with the
            // magnifier where the left padding leaves room for it.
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
                .on_action(cx.listener(Self::copy))
                .on_action(cx.listener(Self::cut))
                .on_action(cx.listener(Self::paste))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_, _, window, cx| window.focus(&focused, cx)),
                )
                .flex()
                .gap(px(if self.roomy { 11.0 } else { 8.0 }))
                // A plain one is `TextField` at its medium size, `min-h-11 px-4 py-2.5 text-sm`; a
                // multiline one is its textarea, `py-2.5` round its rows.
                .when(self.min_rows == 0, |d| d.items_center().h(px(self.height.unwrap_or(if plain || self.roomy { 44.0 } else { 40.0 }))))
                .when(self.min_rows > 0, |d| d.items_start().py(px(10.0)))
                .w_full()
                .when(!self.bare, |d| {
                    d.pl(px(if plain { 16.0 } else if self.roomy { 14.0 } else { 10.0 }))
                        .pr(px(if plain { 16.0 } else { 12.0 }))
                        .rounded(px(t::radius_field()))
                        .bg(rgb(t::SURFACE_RAISED))
                        .border_1()
                        .border_color(rgb(if has_focus { t::ACCENT_8 } else { t::BORDER }))
                })
                .children(self.icon.map(|glyph| crate::icons::icon(glyph, if self.roomy { 15.0 } else { 17.0 }, t::MUTED)))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(if plain || self.roomy { t::TEXT_SM } else { 15.0 }))
                        .when(self.min_rows > 0, |d| d.line_height(px(20.0)))
                        .child(Line { composer: cx.entity() }),
                )
                .into_any_element();
        }
        let live = !self.disabled;
        // `.gryt-composer-add[data-popup-open]`.
        let plus_open = !self.thread && self.target.lock().expect("active target").shared.lock().expect("ui state").plus_menu;
        div()
            .flex()
            .items_end()
            .gap(px(PLUS_GAP))
            .w_full()
            .when(!live, |d| d.opacity(0.5))
            .child(
                div()
                    .id("composer-plus")
                    .role(gpui::Role::Button)
                    .aria_label("Add")
                    .relative()
                    .child(crate::probe::probe(crate::plus_menu::TRIGGER))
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
                    .size(px(PLUS_SIZE))
                    .rounded(px(t::radius_full()))
                    .border_1()
                    .border_color(rgb(if plus_open { t::ACCENT_6 } else { t::NEUTRAL_6 }))
                    .bg(rgb(if plus_open { t::ACCENT_4 } else { t::NEUTRAL_3 }))
                    .when(live && !plus_open, |d| d.cursor_pointer().hover(|d| d.bg(rgb(t::NEUTRAL_4))))
                    .child(crate::icons::icon(
                        crate::icons::PLUS_REGULAR,
                        18.0,
                        if plus_open { t::ACCENT_11 } else { t::NEUTRAL_11 },
                    )),
            )
            .child(
                div()
                    .key_context("GrytComposer")
                    .track_focus(&self.focus_handle)
                    .cursor(CursorStyle::IBeam)
                    .on_action(cx.listener(Self::submit))
                    .on_action(cx.listener(Self::complete))
                    .on_action(cx.listener(Self::up))
                    .on_action(cx.listener(Self::down))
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
                    .on_action(cx.listener(Self::copy))
                    .on_action(cx.listener(Self::cut))
                    .on_action(cx.listener(Self::paste))
                    .when(live, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |_, _, window, cx| window.focus(&focused, cx)),
                        )
                    })
                    .when(!live, |d| d.cursor(CursorStyle::Arrow))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.0))
                    .rounded(px(22.0))
                    .bg(rgb(t::NEUTRAL_2))
                    .border_1()
                    .border_color(rgb(if has_focus { t::ACCENT_8 } else { t::NEUTRAL_6 }))
                    .children(self.staged_bar(has_focus, cx))
                    .child(div().flex().items_end().w_full().child(
                        div()
                            .id("composer-field")
                            .role(gpui::Role::MultilineTextInput)
                            .aria_placeholder(self.placeholder.clone())
                            .aria_value(self.text().to_string())
                            .flex_1()
                            .min_w(px(0.0))
                            .pl(px(18.0))
                            .pr(px(6.0))
                            .py(px(10.0))
                            .child(Line { composer: cx.entity() }),
                    )
                    .child(
                        div()
                            .id("composer-emoji")
                            .role(gpui::Role::Button)
                            .aria_label("Insert emoji")
                            .relative()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.0))
                            .my(px(4.0))
                            // Last in the row when there's no send button: 4px in from the border.
                            .when(empty, |d| d.mr(px(4.0)))
                            .rounded(px(t::radius_full()))
                            .when(live, |d| d.cursor_pointer().hover(|d| d.bg(rgb(t::NEUTRAL_4))))
                            .child(crate::probe::probe(crate::chat::COMPOSER_EMOJI))
                            .when(live, |d| d.on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                                if let Some(press) = this.on_button.clone() {
                                    press("emoji");
                                    cx.notify();
                                }
                            })))
                            .child(crate::icons::icon(
                                crate::icons::SMILEY_WINK_FILL,
                                18.0,
                                t::NEUTRAL_9,
                            )),
                    )
                    // `canSend`: only once there's something to send. Enter still sends.
                    .children((!empty).then(|| {
                        div()
                            .id("composer-send")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(34.0))
                            .my(px(4.0))
                            .mr(px(4.0))
                            .ml(px(2.0))
                            .rounded(px(t::radius_full()))
                            .bg(rgb(t::ACCENT_9))
                            .when(live, |d| d.cursor_pointer())
                            .child(crate::icons::icon(
                                crate::icons::ARROW_UP_BOLD,
                                16.0,
                                t::ON_ACCENT,
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.submit(&Submit, window, cx);
                                }),
                            )
                    }))),
            )
            .into_any_element()
    }
}

impl Composer {
    /// `.chat-editor-file-preview-bar`: a 100px tile per staged file, the picture or an icon
    /// over its name and size, folding to 36px on `PANEL` while the field is elsewhere.
    fn staged_bar(&self, has_focus: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.staged.is_empty() {
            return None;
        }
        let tall = 36.0 + 34.0 * crate::chat_motion::follow("staged-tall", has_focus, gryt_core::spring::PANEL);
        let n = self.staged.len();
        let tiles: Vec<AnyElement> = self.staged.iter().enumerate().map(|(ix, f)| {
            let top = if f.mime.starts_with("image/") {
                // GPUI doesn't clip to the tile's corners, so the picture rounds its own.
                // `chat-editor-file-preview-open`: the staged pictures in the lightbox, at this one.
                div()
                    .id(("staged-open", ix))
                    .w_full()
                    .cursor_pointer()
                    // A click, not a press, so the press that starts a drag doesn't open it.
                    .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                        let pictures: Vec<&Staged> = this.staged.iter().filter(|s| s.mime.starts_with("image/")).collect();
                        let at = pictures.iter().position(|s| std::ptr::eq(*s, &this.staged[ix])).unwrap_or(0);
                        let paths = pictures.iter().map(|s| s.path.to_string_lossy().into_owned()).collect();
                        let shared = this.target.lock().expect("active target").shared.clone();
                        let mut st = shared.lock().expect("ui state");
                        st.lightbox = paths;
                        st.lightbox_at = at;
                        drop(st);
                        crate::wake();
                    }))
                    .child(gpui::img(f.path.clone()).w_full().h(px(tall)).rounded_t(px(t::radius_md() - 1.0)).object_fit(gpui::ObjectFit::Cover))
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
            let key = f.path.to_string_lossy().into_owned();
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
                        // `--color-overlay` in the dark theme.
                        .bg(gpui::rgba(0x0000_0080))
                        .cursor_pointer()
                        .invisible()
                        .group_hover(group, |s| s.visible())
                        .hover(|d| d.bg(rgb(t::DANGER_9)))
                        .child(crate::icons::icon(crate::icons::X_REGULAR, 11.0, t::NEUTRAL_1))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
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
            // `moveFile`: staged files are dragged into the order they'll be sent in, when there are two or more.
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
