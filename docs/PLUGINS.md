# Server plugins in Rust

Sivert decided on 2026-11-27 (GRYT-2319) that plugins for the Rust server are
Rust only. A plugin is a Rust crate built to a `.wasm` file for
`wasm32-unknown-unknown`. It goes in a folder under `GRYT_PLUGINS_DIR` next to
its `manifest.json`, and the server runs it in wasmtime. There's no JS runtime,
so the TS server's JavaScript plugins don't load here and have to be rewritten.

## What stays the same as TS

Everything except the language the plugin is written in:

- **The folder and the manifest.** Same fields, same checks and the same
  refusal reasons in the log. `main` names the `.wasm` file. A folder whose
  `main` isn't wasm passes the manifest check and then fails to start, with
  the folder named, the way a broken JS file does in TS.
- **Capabilities.** `messages:read`, `members:read`, `moderation` and
  `messaging`, with the same errors when a plugin reaches for one it didn't
  declare.
- **Events.** `message:created`, `member:joined` and `member:left`, fired from
  the same places with the same payloads.
- **Actions.** `kick`, `ban` and `deleteMessage` with the same reach rule, rate
  limit, audit rows and refusals. `plugin:message` both ways, with the same
  topic and payload checks.
- **The guard.** Ten failures and the plugin is off, with its subscriptions
  dropped. A trap, running out of fuel and hitting the memory cap all count as
  failures, like a throw does in TS.
- **What clients see.** `plugins` in `server_info` lists what loaded, in the
  same shape.

## Building one

Stable Rust builds plugins once it has the target:

```sh
rustup target add wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown
```

If the target is on another toolchain instead, name it: `cargo +1.98.1 build …`.
The `presence` example in `crates/gryt-plugin/examples` is the TS example
ported, and `cargo build -p gryt-plugin --example presence --release --target
wasm32-unknown-unknown` builds it.

## Checking it against TS

`scripts/plugins-parity` runs a TS server with JS plugins and a Rust server
with the same logic as wasm, and diffs what clients, the database and the log
see. `build.sh <out>` builds the wasm side, then `run.sh <TS server checkout>
<gryt-server binary> <out>` runs every script. The two corpus generators
(`manifest-corpus.ts`, `messaging-corpus.ts`) remake the JSON the unit tests
read, with `TS_DIR` pointing at the TS checkout.

## The ABI

JSON both ways, over four exports and two imports. The `gryt-plugin` crate
wraps all of it, so a plugin author never writes these by hand.

The plugin exports:

| Export | Signature | What the host does with it |
| --- | --- | --- |
| `memory` | | Reads and writes JSON in it |
| `gryt_alloc` | `(len: u32) -> u32` | Asks for `len` bytes to write a delivery into |
| `gryt_activate` | `() -> u64` | Calls it once after loading. Optional |
| `gryt_deliver` | `(ptr: u32, len: u32) -> u64` | Hands it one event or message |

Both calls return `0` when they worked. Anything else is a failure, packed as
`ptr << 32 | len` of a UTF-8 error message in the plugin's memory. That's the
`err.message` the guard logs.

A delivery names the handler by its position in the order the plugin
subscribed, events and topics counted together, so each handler is called and
counted on its own, as in TS:

```json
{ "handler": 0, "event": "member:left", "payload": { "userId": "…", "nickname": null, "reason": "left", "at": "…" } }
{ "handler": 1, "topic": "playing", "payload": { "topic": "playing", "data": {}, "userId": "…", "nickname": "mira" } }
```

The host exports, in module `gryt`:

| Import | Signature | What it does |
| --- | --- | --- |
| `call` | `(ptr: u32, len: u32) -> u32` | Runs one request and returns the length of the JSON answer |
| `take` | `(ptr: u32)` | Copies that answer into the plugin's memory |

Requests are `{"op": …}` objects:

| `op` | Fields | Answer |
| --- | --- | --- |
| `info` | | `{"id", "capabilities"}` |
| `panic` | `message` | `{}`. The guest crate sends it from its panic hook, and the host logs it when the call traps |
| `log` | `level` (`info`, `warn`, `error`), `message` | `{}` |
| `on` | `event` | `{}` |
| `messaging.on` | `topic` | `{}` |
| `messaging.send` | `topic`, `data`, `to` (null for everyone, or member ids) | `{"ok": bool}` |
| `moderation.kick` | `userId`, `reason` | `{"ok": true}` or `{"ok": false, "reason"}` |
| `moderation.ban` | `userId`, `reason`, `durationMs` | the same |
| `moderation.deleteMessage` | `channelId`, `messageId` | the same |

Where TS throws (a capability the manifest didn't declare, an event this
server doesn't have, an invalid topic), the host traps the plugin with the
same message. A plugin can't catch that, so a bad `on` in `gryt_activate`
fails the start, like an uncaught throw in `activate` does in TS. A refusal
from an action is an ordinary answer, as in TS.

## The sandbox

These are the numbers to review:

- **No WASI.** The only imports are `gryt.call` and `gryt.take`. A module
  importing anything else fails to start. So a plugin has no files, no
  network, no clock and no randomness, unless one of the ops above gives it.
- **Fuel.** Each call into the plugin gets 100,000,000 units of fuel, about a
  tenth of a second of work. Each `gryt.call` costs 10,000 units plus one per
  request byte, and bulk memory ops are charged by size. Running out traps
  that call and counts as a failure.
- **Time.** A call that runs past 2 seconds traps the same way.
- **Handlers.** At most 256. Subscribing past that traps.
- **Memory.** 64 MiB per plugin, one memory, one table of at most 10,000
  entries. Growing past it fails the grow, and a Rust plugin aborts on that.
- **Size.** A `.wasm` file over 32 MiB is refused before it's compiled.
- **One thread.** Every plugin runs on one thread the server starts for them.
  Emitting an event puts it on a queue and returns, so a plugin can't slow a
  send, a join or a kick down. A plugin using all its fuel holds up the other
  plugins for that long, but not the server.
- **Requests.** A request bigger than 1 MiB traps.

Compiling a module happens on that thread at startup and has no limit apart
from the file size.

## What's different from TS

- Deliveries are queued, so a plugin hears an event a moment after the emit
  site returns rather than during it. The order of events is the same. One
  thing clients can see from this: a member who leaves doesn't get the
  message a plugin sends in answer to their own `member:left`, because
  they're gone by the time it's sent. In TS they still get it.
- A `plugin:message` with a lone surrogate in it is dropped by the socket
  layer, which can't parse it, rather than refused with `plugin:error`.
- A plugin has no timers and no clock. The `at` on each event is the time.
- JSON parse errors in a broken `manifest.json` are worded by serde, not by
  V8, so that one log line differs.

## The pieces, in PRs

1. This file.
2. Host and manifest: discovery, the manifest check, loading with the limits
   above, `activate`, `log`, `info`, and the announced list. The `gryt-plugin`
   guest crate.
3. Events: the bus and the four emit sites.
4. Actions: moderation, messaging and the `plugin:message` socket event. The
   `presence` example, ported from TS.
5. The guard.

Each one is checked against the TS server with the same plugin logic on both
sides.
