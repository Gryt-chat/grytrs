# Client addons in Rust

Sivert decided on 2026-11-27 (GRYT-2449) that the Rust client runs addon
plugins the way the Rust server runs its plugins: a Rust crate built to a
`.wasm` file for `wasm32-unknown-unknown`, run in wasmi, an interpreter, with no WASI. The
TS client's JavaScript plugins don't load here and have to be rewritten.
[PLUGINS.md](PLUGINS.md) is the server side, and this follows it wherever the
two can be the same.

## What stays the same as TS

- **The folder and the manifest.** One folder per addon in the addons folder,
  with a `manifest.json` (or `addon.json`, the older name both clients still
  read) checked the way `addonManager.ts` checks it. The
  Addons page already lists them, and stores the switches and grants under
  Gryt's `addons.enabled.` and `addons.capabilities.` keys. For a plugin,
  `main` names the `.wasm` file. A `main` that isn't wasm passes the manifest
  check and then fails to start, with the addon named in the log.
- **Capabilities.** `status`, `messaging`, `display`, `processes`, `media` and
  `activity`, with the same labels and risks. A call needs the capability in
  the manifest and granted on the Addons page, both, checked on every call, so
  turning a switch off works on the next call without a restart.
- **What a refusal looks like.** In TS a refused call rejects its promise and
  the plugin can catch it. Here it's an `Err` with the same wording, and the
  plugin carries on. That's different from server plugins, where a missing
  capability traps.
- **Panels.** `ui.panel` goes through the same `read_panel` the server-plugin
  panels already use: a title and rows of text, stripped of control and bidi
  characters and cut to the same lengths.
- **Updates.** An addon with a `repository` gets "Check for updates" on the
  Addons page, which looks at its GitHub releases and links to a newer one.
- **Stopping.** Turning an addon off delivers `cleanup`, then drops the
  instance whether or not the handler finished. Its panel and its activity
  card go with it, as `stopPlugin` does. The status line stays unless the
  addon clears it in `cleanup`, which `presence` does.

## The ABI

The same shape as server plugins: JSON both ways, the same four exports, the
same two imports in module `gryt`. A guest crate, `gryt-addon`, wraps it the
way `gryt-plugin` does, so an addon author doesn't write these by hand.

The addon exports `memory`, `gryt_alloc(len) -> ptr`, `gryt_activate() -> u64`
(optional) and `gryt_deliver(ptr, len) -> u64`. Both calls return `0` when
they worked, or `ptr << 32 | len` of a UTF-8 error. A handler's error is
logged with the addon id and the addon keeps running, as a throw inside a TS
handler is. A trap stops the addon, as a crashed worker does.

A delivery names its handler by position, in the order the addon subscribed:

```json
{ "handler": 0, "event": "themeChange", "payload": { "appearance": "dark", "accentColor": "violet" } }
{ "handler": 1, "event": "message:roster", "payload": { "host": "…", "topic": "roster", "data": [] } }
```

The host imports are `call(ptr, len) -> len` and `take(ptr)`. Requests are
`{"op": …}`, and every answer is `{"ok": true, "value": …}` or
`{"ok": false, "error": "…"}`:

| `op` | Needs | Fields | `value` |
| --- | --- | --- | --- |
| `info` | | | `{"id", "version", "theme"}` |
| `log` | | `level`, `message` | |
| `panic` | | `message` | |
| `on` | | `event`: `themeChange` or `cleanup` | |
| `timer` | | `ms` | |
| `setActivity` | `status` | `activity` (empty clears) | |
| `messaging.send` | `messaging` | `topic`, `data`, `host` (null for all) | |
| `messaging.subscribe` | `messaging` | `topic` | |
| `messaging.servers` | `messaging` | | hosts running the other half |
| `ui.panel` | `display` | `panel` | |
| `ui.clear` | `display` | | |
| `processes.running` | `processes` | | names of listed programs running |
| `processes.subscribe` | `processes` | | |
| `media.current` | `media` | | what's playing, or null |
| `media.subscribe` | `media` | | |
| `activity.set` | `activity` | `card` | |
| `activity.clear` | `activity` | | |

`on`, the three `subscribe` ops and `timer` each add one handler. The
names are `METHOD_CAPABILITY`'s, so a refusal reads the same as in TS. TS
has no `timer`. A TS plugin has `setTimeout` and a wasm one has no clock, so the host calls the handler once after `ms`. An op the host doesn't
have is refused with the same "which Gryt does not have" line TS gives.

## Building one

As for server plugins, with the `wasm32-unknown-unknown` target:

```sh
cargo build -p gryt-addon --example presence --release --target wasm32-unknown-unknown
```

Copy `presence.wasm` next to `examples/presence/manifest.json` in a folder in
the addons folder, turn it on, and allow what it asks for.

## The sandbox

These are the review points, and the numbers match PLUGINS.md:

- **No WASI.** The only imports are `gryt.call` and `gryt.take`, so an addon
  has no files, no network, no clock and no randomness beyond the ops above.
  A module importing anything else fails to start.
- **Fuel.** 400,000,000 units per call in (`activate`, each delivery). Each
  `gryt.call` costs 40,000 units plus one per request byte. Running out traps,
  and the addon stops.
- **Time.** A call in gets 2 seconds, and all of an addon's handlers for one
  event share 2 seconds. An addon that uses more than that, or more than 2
  seconds in any 10, is turned off with a notice. On Stop, the `cleanup`
  handlers share one 2-second budget, and then the instance is dropped.
- **Memory.** 64 MiB, one memory, one table of at most 10,000 entries.
- **Size.** A `.wasm` over 32 MiB is refused before it's compiled.
- **Requests.** Over 1 MiB traps. One call in can queue at most 32 things
  for the window (a status, a panel, a message), and the rest are refused. An
  error text is read up to 1 MiB.
- **Handlers.** At most 256, timers included. A timer's slot is freed when
  it fires.
- **Status and messages.** A status is cut to 96 characters, as the server
  does. A message over 8 KiB is refused, and an addon sends at most 30 in 10
  seconds. A status goes out at most once every 5 seconds per addon, and the
  latest one wins. A card keeps only its known fields, each cut to 256
  characters, and only the latest card waits.
- **One thread.** Every addon runs on one thread of its own, off the UI
  thread. The window never waits on an addon: the host sends what an addon
  asked for (a panel, a status) back as a message the window picks up. An
  addon using all its fuel holds up the other addons for that long.
- **Timers.** At least 1 second, and at most 16 waiting per addon, so one
  can't spin the thread by rescheduling itself at zero.
- **The addon id** comes from which instance made the call, never from the
  request, as `pluginHost.ts` takes it from which worker a message came on.

## What a TS addon could do that a wasm one can't yet

- **The network.** A TS plugin has `fetch` and `WebSocket`. Here there's no
  network at all, so the shipped `presence` reads its game from
  `processes.running()` instead of an HTTP endpoint on your machine.
- **Promises and timers.** Calls here answer straight away instead of
  resolving later. `timer` covers the polling the TS examples do with
  `setTimeout`.
- **`requiresReloadOnDisable`.** There's nothing to reload, since the instance
  is dropped. It's read and ignored.
- **Media.** `media.current` answers null until the Rust client reads the
  system's media controls, which it doesn't yet.
- **Themes.** The Rust client has no stylesheet, so a theme addon's CSS only
  counts for its `--gryt-*` custom properties. Those recolour the window, and
  everything else in the file is ignored.

## The pieces, in PRs

1. This file.
2. The guest crate, `gryt-addon`, with `presence` ported from the TS example.
3. The host: loading with the limits above, the ops, the capability check,
   the addon thread, and tests over hand-written modules and `presence`.
4. The window side: starting and stopping addons from the Addons page,
   panels, the status line, processes and the theme.
5. `messaging`: `plugin:message` both ways over the session.
