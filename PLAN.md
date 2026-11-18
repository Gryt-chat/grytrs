# Rewriting the Gryt client in Rust

A plan, not a commitment. The measured case for it is the comment on GRYT-2043:
51.5 MB private for a GPUI screen against 526.2 MB across the current client's
seven processes, and 10.1 MB of binary against 421.3 MB installed.

Two facts came out of checking the ground first, and both change the shape of
this.

## Where it stands, 2026-11-18

Ten days in, Stages 1 to 3 are done on Windows and macOS, and Stage 5 has
started. `gryt-core` speaks the existing protocol, and `gryt-desktop` joins voice
and video calls and has most of the client's screens. `PORT.md` tracks parity row
by row against the TypeScript.

Stage 4 hasn't started. There's no Rust MLS, so DMs and everything else that
needs it are blocked, which is the order this plan asks for.

GPUI comes from our own fork now, Gryt-chat/zed-gpui, pinned by revision in
`crates/gryt-desktop/Cargo.toml`. Fixes like the emoji sizing land there.

Linux is still unmeasured.

## Decided, 2026-11-18: all of Gryt moves to Rust

Not only the client. The server and the SFU get rewritten in Rust too, so in the
end all of Gryt is Rust. Sivert's reasons: it's faster and lighter, and being
lower level gives more control over everything.

The order stays the same. The client comes first and gets finished. The server and
the SFU come after it, and each gets its own plan when its turn comes. Until then
they stay as they are, and the sections below that call them untouched still hold
for the client work.

## Mobile is not early any more

| | TypeScript | Source files | Components |
|---|---|---|---|
| `client` | 6.06 MB | 642 | 256 `.tsx` |
| `mobile` | 2.88 MB | 420 | 143 `.tsx` |
| `core` | 0.53 MB | — | — |
| **total** | **9.47 MB** | **~1060** | **399** |

Mobile also carries 65 KB of Swift and 25 KB of Kotlin in native modules.

Raw size is the wrong way to read that, though, because mobile is React Native.
None of its UI survives a Rust move whether it's 143 components or 40, the same
as the client's 256. So "it's young, move it now" and "it's half a client" both
miss what actually changes.

Split the 420 files by what happens to each:

- **143 `.tsx` components** become two native UIs, in Kotlin and in Swift.
- **~277 other TypeScript files**, the hooks and logic, fold into `core-rs` and
  get written once for every platform.

The second half is the win, and it's real: today that logic exists twice, once in
`client` and once in `mobile`, which is the whole reason `@gryt/core` was started.
A Rust core finishes that job properly.

The first half is the problem, and it's permanent. **React Native's one reason to
exist is one UI for both phones. Going Rust means two.** Not two during the
migration — two from then on, for every screen, every fix, every new feature.
`gpui_ios` could cover iOS, but Android has no GPUI path, so there is no
arrangement of this that gets back to one.

That trade is taken, deliberately: two phone UIs, Swift and Kotlin, over shared
Rust. Discord's arrangement, for Discord's reason. The price is worth writing
down once so nobody is surprised by it later: the phone surface doubles for good,
and that cost shows up after the rewrite is finished rather than during it.

## GPUI has no Android

The crates in Zed's tree: `gpui`, `gpui_apple`, `gpui_ios`, `gpui_linux`,
`gpui_macos`, `gpui_macros`, `gpui_platform`, `gpui_shared_string`, `gpui_tokio`,
`gpui_util`, `gpui_web`, `gpui_wgpu`, `gpui_windows`.

There is no `gpui_android`. The only non-Apple mobile reference anywhere is
`ohos`, OpenHarmony, and that appears as a `target_env` guard on the Linux path.

`gpui_ios` is real. Its own header says it connects GPUI to UIKit, CoreText and
Metal, and owns the iOS lifecycle, windowing, native text input, safe-area and
keyboard insets, and touch delivery.

So GPUI covers Windows, macOS, Linux and iOS. Android has no GPUI path at all.

## The architecture that follows from those two

Four pieces, not one rewrite:

1. **`core-rs`** — the shared logic. What `@gryt/core` is today: the MLS driver,
   device pairing, permissions, link previews, Discord import, server addresses.
   No DOM, no UI, no platform.
2. **Desktop in GPUI** — Windows, macOS, Linux from one UI codebase.
3. **iOS** — native Swift over `core-rs`.
4. **Android** — native Kotlin over `core-rs`.

Decided: the phones get their own UI codebases rather than sharing GPUI. Android
has no GPUI path, so `gpui_ios` would only ever cover one of the two and would
leave iOS looking like the desktop while Android looked like Android. Two native
UIs over one Rust core is the same arrangement Discord is shipping.

There's precedent for the bridging already in the tree. `mobile` has Swift and
Kotlin native modules, and `@gryt/voice` has a C engine in `native/core` with a
Swift bridge on iOS. Hanging two phone UIs off a Rust core is the same move with
a different language in the middle.

## What does not come along

- **React.** GPUI has no JavaScript engine, so there's nothing to run a bundle.
- **`@gryt/ui`.** Published to npm, documented at ui.gryt.chat, and used by the
  site and the docs. It doesn't get deleted, it gets maintained for the web only,
  which means the component library and the desktop UI drift apart permanently.
- **The browser client.** `gpui_web` compiles GPUI to wasm, but that's a canvas
  painted by a wasm blob, not a web page. Anyone who uses Gryt in a browser today
  loses that.
- **`@gryt/core` as TypeScript**, and every test written against any of the above.

## What does come along unchanged

This stays as it is while the client is ported. The server and the SFU are next
after the client (decided 2026-11-18, above):

- `sfu` is Go. Untouched.
- `server`, `auth`, `push`, `reports`, `image-worker` are all server side.
  Untouched.
- `@gryt/voice`'s `native/core` is already C. A Rust client links it directly or
  spawns `gryt-voice` and reads its line protocol, which is what the probe does.
- Every wire protocol: the Socket.IO signalling, the SFU's `room_joined` offer,
  the voice helper's report lines.

## Invariants: no repo is replaced, prod is never touched

Both of these hold for the whole project, and neither is a happy accident. They
are true because this is a *client* rewrite.

**No existing repo is replaced or deleted.** `client-rs` is additive. `client`,
`mobile`, `core`, `ui` and `crypto` all keep existing and keep shipping, for
years, while this is built. The browser client "going" is a product decision that
lands at Stage 6 at the earliest, and even then `@gryt/ui` survives for the site
and the docs. Nothing gets removed to make room for this.

The Rust crypto goes in its own crate. **`packages/crypto` is not edited**, which
matters because it is published to npm and a published version cannot be taken
back. The conformance corpus is captured *from* it, read-only.

**Nothing server-side changes while the client is ported.** `sfu` is Go, `server`, `auth`, `push`, `reports`
and `image-worker` are all server side, and this touches none of them. No
container, no compose file, no systemd unit, nothing on `the production box`. Releasing the
Rust client eventually means a GitHub release and an installer, which is not a
box change either.

**Development runs against local servers.** `./ops/start_dev.sh` gives an SFU and
two servers on `:5001` and `:5002`. Beta is the next step up. Prod is never in
the loop.

### The one thing that would break this

If the Rust client turns out to need a protocol change — a new signalling event, a
field the server does not send, a different offer shape — then that *is* a server
change, and it reaches prod the usual way.

So: **Stages 1 to 3 speak the existing protocol exactly as it is.** If something
seems to need a protocol change, that is a separate server PR, reviewed and
deployed on its own schedule, and the Rust client waits for it. It does not ride
along, and it is not a reason to touch the box early.

## The one that can lose data

`@gryt/crypto` is TypeScript, built on `ts-mls`. CLAUDE.md already says why it's
the most dangerous thing in the repository: it's the only place where getting the
bytes wrong makes messages already sent unreadable rather than making the next
one fail. It's also published to npm, so a wrong version can't be taken back.

A Rust reimplementation has to be byte-identical to what's already encrypted
people's history with. OpenMLS exists and is good, but "both implement RFC 9420"
is not the same as "these produce the same bytes for the same inputs".

**Before any Rust crypto is written**, there needs to be a conformance corpus:
inputs and expected outputs captured from the TypeScript implementation, that the
Rust one is tested against. Captured read-only; `packages/crypto` is not edited.

**The POC should not include it at all.** The POC's question is whether a native
client is fast and pleasant enough to be worth the work, and nothing about MLS
answers that. Encryption is the most dangerous and most expensive single item
here, so it belongs after the POC has justified paying for it, not before.

Concretely that means the POC covers voice, presence, the member list, channel
text and the chrome around them — the parts that exercise the renderer and the
protocol — and leaves DMs and anything MLS-backed to the real project. If the POC
needs to prove something about encrypted messages, it reads them through the
existing TypeScript implementation rather than reimplementing it in a hurry.

## Sequence

The wrong order leaves two half-clients and no way back.

**Stage 0 — decide.** This repo. No code.

### The POC

**Stage 1 — `core-rs`, protocol only.** Signalling, rooms, presence, channel
text. No crypto, no UI, nothing ships. Validated against a local
`./ops/start_dev.sh` server.

**Stage 2 — a desktop client that joins a voice channel.** Voice, presence and
the member list, against a local server. The probe at `Desktop/gryt-gpui` is the
start of this: it already draws the member list and reads the voice helper's
report format.

**Stage 3 — enough chrome to live in for a day.** Server list, channel list,
channel text, settings. Not parity, and not DMs. The point is to find out whether
a native Gryt is pleasant, which cannot be answered by a demo that only animates.

**That is the POC.** It answers: does it feel better, what does it actually cost
in memory and CPU with real use, and how fast does GPUI work go once the novelty
has worn off. Nothing after this point starts until that answer is in.

### If the POC goes well

**Stage 4 — crypto, with the conformance corpus first.** The riskiest item, paid
for only once the POC has justified it.

**Stage 5 — parity on desktop.** The long middle, where the remaining components
get rebuilt. Most of the calendar lives here.

**Stage 6 — Android over `core-rs`.** Kotlin UI, Rust core.

**Stage 7 — iOS.** Swift over the same core, with Stage 6's experience of the FFI
boundary already in hand.

**Stage 8 — retire Electron.** When the Rust client is better for a real user,
not when it's finished.

## Decided, 2026-11-08

- **The browser client goes.** Gryt becomes install-only. `@gryt/ui` stays alive
  for the site and the docs, and stops being a client component library.
- **Crypto gets rewritten in Rust.** See the gate below; it is not optional.
- **`@gryt/core` keeps shipping features** in TypeScript while this is built.
- **This is a proof of concept.** Replacing the client today is considered only
  if the POC goes well, not assumed by starting it.

Still to design rather than decide: **the FFI boundary.** `core-rs` ends up with
three callers, GPUI and Swift and Kotlin, so the shape of that surface decides
how much gets written once instead of three times. Settle it early, while there
is only one caller to break.

### What being a POC changes

It takes the pressure off the two decisions that would otherwise fight each
other. `@gryt/core` can keep shipping features, because the Rust side is not
trying to reach parity with it yet — a POC that lags the TypeScript core by three
months still answers the question it exists to answer.

It also moves the riskiest item out of the near-term path entirely. See the
crypto section: **a POC does not need the crypto rewrite**, and that is the one
piece that can destroy data.

## The cost, plainly

The POC is Stages 1 to 3. That is a Rust protocol client, a GPUI desktop shell,
and enough screens to use for a day. Weeks, not months, and the probe already
covers part of Stage 2.

The full thing is a different order of magnitude. 399 components across three
UIs; at a day each that is eighteen months of component work alone, before
crypto, before platform bugs, before an Android UI that shares nothing with the
desktop one. Discord is doing it with a large team for 200 million users, and
Gryt is one person.

Which is the argument for the POC being a POC. The number that matters most out
of it is not memory, since that is already measured. It is **how long a screen
takes to build in GPUI once the novelty has gone.** Multiply that by 399 and the
rest of the decision makes itself.

## Also still true

GPUI isn't on crates.io. The backends are unpublished and the workspace is
`publish = false`, so this tracks our fork, Gryt-chat/zed-gpui, at a pinned
revision that somebody bumps by hand. See GRYT-2043 for the detail.

Linux is unmeasured. zed#65780 says a Wayland build with screen capture doesn't
currently compile, and that's unresolved.

## Housekeeping if this becomes real

Per CLAUDE.md, a new repo in the org needs three shared workflows copied in:
`vikunja-task-done.yml`, `bump-gitlink.yml` and `discord-ci-notify.yml`. None
arrive on their own, and `core` went without them from the day it was created
until 2026-09-04.
