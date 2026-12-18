# Why the desktop client redraws the whole window, and a plan to stop

Nothing here has been measured. It comes from reading `main.rs` and the GPUI fork. The debug overlay's frame timing (`frame_timing.rs`) is how to get numbers before and after each step.

## What happens now

The window's root view is `Client`, and no view in the crate uses `.cached()`. So every time the window draws, `Client::render` runs and builds the whole element tree again: rail, channel list, chat column, member list, voice panel. The virtualised chat list keeps its own cost down, but the rest is rebuilt each time.

An idle app doesn't draw. These are what make it draw:

- **The frame loop** (`start_frames`) wakes every 16ms and calls `cx.notify()` when `WAKE` has changed or `in_call()` is true. `wake()` has about 200 call sites. `in_call()` means a whole call is a full rebuild 60 times a second (commit 9395585e brought that down from the display's rate).
- **`animating()`** asks for a frame at the display's rate for toasts, side folds, server rings, drags, the tour, and anything that bumped `ANIMATE_UNTIL`. The motion modules bump it 50ms ahead on every frame they draw, so a spring keeps the window drawing until it settles.
- **`window.refresh()`**, 39 call sites. GPUI sets `refreshing` for that frame, and a cached view is never reused while it is set.

`Client::render` is also the main loop. It polls the voice engine (`tick`), drains debug commands, links and webhooks, syncs the tray and hotkeys, and runs the updater. Skipping a render therefore skips that work, and an event that should wake the loop has to do it by itself.

## Why caching the subtrees isn't a drop-in change

1. **Access tracking.** A cached view is reused until an entity it accessed notifies. The builders (`sidebar`, `chat::pane`, the member list) all take `Context<Client>`, so running one inside a child view means `client.update(..)`, which records `Client` as accessed. The child is then dirty whenever `Client` notifies, which is 60 times a second in a call. Cached views only pay off if they read a snapshot they were handed, not `Client`.
2. **Listeners.** `cx.listener` on `Context<Client>` is how every handler is written, hundreds of them. A snapshot-fed view needs a handle that can reach `Client` at event time (a `WeakEntity<Client>`), not at build time.
3. **A cached view needs a definite size**, and is rebuilt when its bounds, text style or content mask change.
4. **Statics read at build time.** `LIST_ROWS`, the probes, scroll handles and the spring tables (`call_motion::fade`, `channel_motion`) are read while building. A reused subtree doesn't run that code, so anything animating has to dirty its view as well as request a frame.

## Subtrees and what would invalidate each

| Subtree | Inputs | Invalidated by |
| --- | --- | --- |
| Rail | server list and order, per-server unread and mention counts, active server, rail drag | server list, unread, rail-order and drag events |
| Channel list | sidebar items, unread, mentions, open channel, voice occupants, collapsed folders, edit state, scroll position (the pills) | channel and unread events, folder toggles, scroll, `channel_motion` frames |
| Member list | members, presence, face-only mode, right fold | member and presence events, window width, fold frames |
| Chat column | messages (own `ListState`), composer (own entity), topic, new-below pill | message events, scroll, composer height |
| Voice panel | members' levels, call clock, grip, camera tiles | the call: stays live at 60Hz |
| Settings pages | one page at a time, mostly static | their own edits |

The voice panel is the one that must keep redrawing in a call. Everything else is static between events, which is what makes the cache worth having.

## Steps

0. **Measure.** Idle, in a call, scrolling chat, switching channel, with the overlay's frame timing. Put the numbers in each PR.
1. **Topics on `wake()`.** Add `wake_topics(mask)` with `Rail | Channels | Members | Chat | Voice` bits, and keep `wake()` as "all". Nothing changes yet. Call sites move over one subtree at a time, each in its own PR.
2. **Take the voice poll out of `render`.** The frame loop polls the engine and writes levels and the clock into shared state, and only the voice panel is notified for that. After this a call stops rebuilding the rail, list and chat 60 times a second. It touches the voice code and wants a review of its own.
3. **Snapshot-fed cached views, one at a time**: rail first (smallest, fewest inputs), then the channel list, member list and chat column. Each gets a version counter bumped from its wake topic, and the parent hands the view a new snapshot only when that counter moved. Listeners go through a `WeakEntity<Client>`. Each PR says what could go stale and which topic refreshes it.
4. **Replace `window.refresh()` with a notify** where a notify is enough, so reuse isn't disabled for the frame.

Each step stays under 10 files and comes from main, not stacked.
