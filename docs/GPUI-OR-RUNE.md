# GPUI or Rune for this client

Asked and answered 2026-11-09. **Stay on GPUI.** The reasons are below, and
the one that would change it is named at the end.

## What Rune is

[Rune](https://github.com/anomalyco/rune) is a native GPU-rendered Rust UI
framework from Anomaly, the team behind OpenCode. MIT, its own renderer, built
on wgpu and winit with Parley for text, Taffy for layout and AccessKit for the
tree. It surfaced publicly about two days before this note. 5.2k stars, 1,704
commits on `dev`, 150 open issues, no tagged release.

It is worth taking seriously for one reason: **every app runs headless**. The
README says an agent can "render to PNG, dump the element tree and drive it
with scripted input". That is a day of this port's work — `src/debug.rs`,
`scripts/shot.ps1` and `scripts/gq.mjs` exist only because GPUI offers none of
it.

## The three things that decided it

### 1. Rune's own plan does not claim Windows works

The README says "macOS, Windows, Linux and the web". The PLAN puts the
platform order at "macOS + Windows + Linux together (one wgpu backend) → web →
iOS → Android", with macOS as the primary development target and Windows and
Linux at milestone **M2**, using TSF for input on Windows.

Those two pages disagree, and the disagreement is not a detail here. Gryt has
to run on all three — that is why Tauri was rejected — and this POC is being
written on Windows. A framework whose own roadmap has not reached Windows is
not a thing to port twenty-eight components onto.

### 2. No per-run text styling

This is the one that would hurt most. `markdown.rs` puts bold, italic,
strikethrough, inline code, spoilers, links and mention pills **inside one
wrapped paragraph**, through GPUI's `StyledText::with_highlights` and
`with_font_family_overrides`. So does `format_bar.rs`, and so does every
message on screen.

Rune names Parley, which can do rich text. But no per-run styling API appears
on its README or PLAN, and the README's own example is a single run:
`text(...).font(...).color(...)`. Until that exists, the entire message
renderer would have to be rebuilt as a row of spans — and `GPUI.md` already
records why that does not work: a row of spans breaks lines at span boundaries
and nowhere else.

### 3. It does not answer the three things GPUI cannot do

That was the only honest reason to switch, and the answer is no:

| | GPUI | Rune |
|---|---|---|
| Video and audio | no | a `NativeSurface` primitive and an `AVPlayerLayer` reference, both Apple. No Player API, no codecs, no audio named. There are `video-player` and `video-tiles` examples whose contents were not read. |
| Web view for embeds | no | no. Rune draws its own interface; nothing describes a web view. |
| AVIF | no | not mentioned anywhere. |

So `MessageAttachment`, `ChatMediaPlayer`, `EmbedRenderers` and the AVIF wall
stay exactly where they are either way.

## What GPUI has that is easy to undervalue

- **Zed ships it to users every day**, on macOS, Windows and Linux.
- **Its traps are known and written down.** `GPUI.md` is nine of them, each
  found by something looking wrong rather than by an error. Rune's list is
  unwritten, and it would be found the same way, at the same cost.
- **Text input works.** The composer is an `EntityInputHandler` with
  selection, IME-aware ranges and clipboard. Rune lists IME as a top risk and
  puts desktop IME at M2.

## What would change the answer

One thing: **a per-run styling API, on a Windows build that exists.** Those
are both M2-or-later on Rune's own plan. When they land, the comparison is
worth running again — and by then its headless mode will have a settled API
rather than a sketched CLI, which is the part genuinely worth having.

Nothing else moves it. Not the star count, and not the headless mode on its
own: driving the window from a socket already works here, and `GPUI.md`
documents the one real trick (`PrintWindow` with `PW_RENDERFULLCONTENT`, or a
GPU window captures black).

## What is uncertain in the above

The repo was read through its README, PLAN and the examples directory listing.
`crates/rune/README.md`, `CHANGELOG.md` and the `video-player` example's own
source were **not** read, and those are where video and image-format support
would actually be settled. The README and the PLAN contradict each other on
both Windows and headless, so the PLAN's milestones were taken as the more
cautious reading.

If this gets revisited, read those three files first.

## Not the same question as the dependency rule

`CLAUDE.md` says keep dependencies few and build what we reasonably can
ourselves. A UI framework is not that kind of dependency: the alternative to
GPUI or Rune is not a small version of our own, it is a renderer, a text
shaper and a layout engine. The rule is about the hundred small packages, and
this is the one place it does not apply.
