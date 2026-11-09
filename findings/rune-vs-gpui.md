# Rune, and whether this POC should move to it

Looked at 2026-11-09, because Sivert asked.

## What it is

[Rune](https://github.com/anomalyco/rune) is a native GPU-rendered Rust UI
framework for macOS, Windows, Linux and the web, from Anomaly — the team
behind OpenCode. MIT, with its own renderer, text, layout and springs. It
turned up in search about two days before this note, so it is days old in
public.

It is pre-release. The README has you pin a git revision of the `dev` branch,
which is the same arrangement this POC already has with GPUI. It does not
take pull requests; contributors are asked to have their agent open an issue.
Its roadmap names OpenCode Desktop as the flagship test.

## Why it is worth a note rather than a shrug

**Every Rune app can run headless.** An agent can render to PNG, dump the
element tree and drive the app with scripted input.

That is the thing this port spent a day building by hand:

- `src/debug.rs` — a TCP line protocol on loopback, now about thirty commands,
  so a screenshot can be set up without touching the mouse.
- `scripts/shot.ps1` — `PrintWindow` with `PW_RENDERFULLCONTENT`, because a
  GPU-drawn window captures black without that flag.
- `scripts/gq.mjs` — the client for the first of those.

Every one of those exists because GPUI has no headless mode and no way to read
the tree. Rune ships all three as the point of the framework. The `hover`
command in `debug.rs` exists purely because a hover state cannot be captured
any other way; a tree dump would make it unnecessary.

## Why not to move today

- **Twenty-seven components are ported.** They are ported to GPUI's element
  builder, its `list`/`ListState`, its `StyledText` with highlight ranges, its
  `AssetSource`, its `EntityInputHandler`. The Gryt-side work — `theme.rs`,
  `markdown.rs`, `emoji.rs`, `format_bar.rs`, and everything in `gryt-core` —
  moves across unchanged. The drawing does not.
- **GPUI's traps are now known and written down.** `GPUI.md` is nine of them,
  each found by something looking wrong rather than by an error. Rune's list
  is unwritten, and it would be found the same way, at the same cost.
- **Days old.** GPUI is what Zed ships to users daily. That is not a small
  difference for the one thing this POC is meant to answer, which is whether a
  Rust client is a sensible thing to maintain.

## What would change the answer

The honest trigger is the stuff GPUI cannot do, which is already three rows in
`PORT.md`:

- no video or audio (`MessageAttachment`, `ChatMediaPlayer`)
- no web view (`EmbedRenderers`: YouTube, Vimeo, Twitch, Spotify, and the
  rest)
- no AVIF (`findings/avif-avatars.md`)

If Rune answers any of those, the comparison stops being about ergonomics. It
is worth half an hour to check — and a half-hour spike against a framework
that renders headless to PNG is cheap, which is itself the argument for it.

## Not the same question as the dependency rule

`CLAUDE.md` says keep dependencies few and build what we reasonably can
ourselves. A UI framework is not that kind of dependency: the alternative to
GPUI or Rune is not a small version of our own, it is a renderer, a text
shaper and a layout engine. The rule is about the hundred small packages, and
this is the one place it does not apply.
