# What GPUI does that cost time to find

Every one of these was found by something looking wrong on screen rather than
by an error. None of them reports a failure anywhere, which is the reason they
are written down.

## An SVG with no colour of its own draws nothing

`Svg::paint` reads `style.text.color` off **the element's own** refinement, not
off the cascade:

```rust
if let Some(color) = style.text.color { window.paint_svg(..) }
```

So an icon under a coloured parent is invisible. `icons::icon` takes the colour
as an argument for that reason — it is not a convenience.

## resvg drops a path whose fill it cannot resolve

`fill="currentColor"` parses, renders nothing, and reports no error.
`scripts/icons.mjs` writes `fill="#000"` instead; GPUI renders an SVG into an
alpha mask and tints it, so the colour in the file never shows.

## A font weight cannot pick a face that is its own family

The Atkinson TTFs in `packages/mobile/assets/fonts` export one family per
weight: `AtkinsonHyperlegibleNext-Bold` is a **different family** from
`AtkinsonHyperlegibleNext-Regula`, not weight 700 of it. So `font_weight` alone
resolves to nothing and bold renders at the same weight as the text around it.

Every weight in this client is paired with `t::FONT_BODY_*`, and
`markdown.rs` carries a face per span through
`StyledText::with_font_family_overrides`.

The family names are truncated because the files are: the name table's family
entry caps at 31 characters, which is why `Regular` lost its `r`.

## The font is not installed

Atkinson Hyperlegible is not on a normal machine, so without
`icons::load_fonts` the whole client renders in a system fallback and looks
close enough to miss.

## `uniform_list` wants one height for every row

A message row's height depends on how long it is, whether it quotes another
and how many reactions it has. `gpui::list` with a `ListState` is the one that
measures. It also means **a row cannot draw outside its own box**: Gryt hangs
reaction chips off a row's bottom edge with `translateY`, and here they have to
sit in the flow or they overlap the next row.

The same applies to `CollapsibleText`: the real one measures rendered height,
and this port counts lines, because the list asks for a height before layout.

## `cx.entity().read(cx)` panics inside `render`

"cannot read while it is already being updated". Pass the state in as an
argument instead.

## A popup inside a column is painted over by the rows below it

A later sibling paints over an earlier one, and `position: absolute` does
not change that: there is no z-index. A `Select`'s open list is a child of
its own block, so every block under it in the dialog drew on top.

`gpui::deferred(element)` paints it after everything else in the frame,
which is what Zed uses for its own popups. The other way out is to make the
popup the last child of the whole card, which means knowing where to put it.

## A callback a child hands its parent cannot update the parent

The same panic from one step further away. `EmojiList`'s rename box binds
Enter, so the field holds a closure the owner gave it. Calling
`owner.update(...)` from that closure panics with "cannot update
gryt_desktop::Client while it is already being updated" whenever the owner is
mid-update, which it is on every frame.

What works: the closure posts on the channel the debug socket already uses,
and the next frame acts on it. It also cannot read the field back through its
own entity, because that one is leased while the handler runs — so the text
goes in as an argument.

## `compute_runs` wants sorted, non-overlapping highlights

`StyledText::with_highlights` walks the ranges forward. The Markdown parser
emits one span per leaf so they never overlap, which is why nesting works.

## The default `HttpClient` refuses everything

`gpui::img()` can load a URI, but only through the `HttpClient` the app
installs, and the default is `NullHttpClient`. `images.rs` fetches with
`gryt_core::http` instead and hands GPUI the bytes.

## `json!` has a 128-step recursion limit

`serde_json::json!` expands recursively, so one big object literal runs out
before it is obviously big. `debug.rs` builds the whole shared state as a
single literal and hit it at around thirty keys, with an error naming a nested
`map` five keys earlier rather than the literal itself.
`#![recursion_limit = "256"]` on the crate is the fix.

## A Rust rebuild relinks the exe

There is no hot reload wired here, so the running window has to go first or the
link fails with "Access is denied". `scripts/restart.sh` does that.

# How to check the work without the mouse

- `scripts/restart.sh` — rebuild and relaunch, with the debug socket on 7777.
- `node scripts/gq.mjs help` — read and drive the window from a terminal.
- `node scripts/gq.mjs hover <message id>` — hold a hover open, because a
  hover state cannot be captured otherwise.
- `powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/x.png` —
  capture that one window through `PrintWindow` with `PW_RENDERFULLCONTENT`,
  touching nothing else on the desktop. Without that flag a GPU-drawn window
  captures black.

# Where the generated code comes from

- `scripts/icons.mjs` — Phosphor SVGs, out of `@phosphor-icons/react`'s defs.
- `scripts/emoji.mjs` — the emoji catalogue and the shortcode map, out of
  `gemoji`, the same dataset `@gryt/ui` imports.

Both write into the crate. Re-run them when a component needs something new
rather than adding an entry by hand, or the generated file and the real one
drift at the next update.

## A drag's source is never told it ended

`on_drag` fires once, when the gesture starts. There is no matching hook for
the release, and `on_drop` only fires on the element the pointer was over —
nothing at all if it was over nothing.

So a source that dims itself while being dragged has no way to undim. The fix
is `App::has_active_drag()`, read in `render`: the drag is over when the app
stops holding one.

A drag constructor is handed `&mut App`, not the view's `Context`, so it
cannot reach the entity that spawned it. Capturing a `Weak<Mutex<_>>` of the
shared state works. Strong would be a cycle, since that state is what holds
the handle.

## A resize handle is `on_drag` plus `on_drag_move`, not a pointer capture

There is no `setPointerCapture`. `on_drag_move::<T>` fires during the capture
phase for whatever is under the pointer while a drag of that type is live, and
its own docs name resizing as the case it is for.

So the handle calls `on_drag` and the *root* calls `on_drag_move`: the pointer
leaves a 22px handle on the first move, and a listener on the handle would
never fire again. The drag still needs a view to draw under the pointer, so a
handle with no ghost renders an empty `div()`.

## Motion runs at the refresh rate only if `render` asks for the next frame

A timer that calls `cx.notify()` caps every animation at the timer's rate. A
16ms one held the port at 60 frames a second on a 240 Hz monitor.
`window.request_animation_frame()` from inside `render` gets the next frame
from the display instead. Call it only while something moves, and the window
draws nothing at all when it's still. `animate <ms>` on the debug socket and
the snapshot's `frames` counter measure it: about 240 a second here, and 0 idle.

## Lengths snap to device pixels before layout, and halves round down

GPUI rounds every length you write to whole device pixels before Taffy runs,
with a midpoint going toward zero. At 125% a 2px gap is 2.5 device pixels and
comes out as 2, so 1.6 logical. Chromium lays out in fractions and only snaps
what it paints. So any length of 2, 6, 10 or 14px drifts by 0.4 at 125%.

Two places this shows against Gryt. The composer's 10px padding gives a box
0.8px shorter than Gryt's. A message row loses 0.4px to the box's -2px margin
underneath it. Gryt's row is 58.8px, which is 73.5 device pixels, so no whole
number of device pixels matches it, and the difference added up going up the
list. `chat::box_bottom` now gives each row's bottom margin what the rows
below it left over, so tops stay within half a device pixel of Gryt's.
Borders are the exception: Chromium snaps a 1px border to one device pixel
too, so those agree.
