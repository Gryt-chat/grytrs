# The server in Rust

Sivert decided on 2026-11-25 to start the services now, server first. The SFU
gets its own plan once the server is done. Until then the Go SFU keeps running
next to this server, the same way it runs next to the TS one.

## What it is

`crates/gryt-server`, a library and a `gryt-server` binary in this workspace.
It's a library so the desktop client can embed it. That's the "embedded server"
row PORT.md has blocked.

`packages/server` is 248 files and about 43,000 lines of TypeScript, so this
happens in slices, and each one gets its own PR.

## What has to stay the same

- **The wire.** Socket.IO v4 over WebSocket only, since every client connects
  with `transports: ["websocket"]`. The event names, the payloads and the REST
  routes all stay as they are. The web client, the phone and this client
  connect to it without changing anything.
- **The database file.** It opens a `gryt.db` the TS server wrote, and the TS
  server can read what it writes back. So switching a server between the two
  is swapping the binary. The schema DDL comes over as it is, and a test
  checks that a fresh Rust database has the same `sqlite_master` as a fresh
  TS one. Where `schema_meta` names a migration it doesn't know, the server
  refuses to start.
- **Tokens.** HS256 JWTs signed with the same `JWT_SECRET`, so a signed-in
  client stays signed in across the switch.
- **Uploads.** The same `DATA_DIR` layout on disk.
- **Config.** The same environment variables.

## How it's checked

There's a harness in `scripts/server-parity` that sends the same requests and
socket events to a TS server and a Rust server and diffs what comes back. On
top of that, each slice gets tried with this client and the web client
pointed at the Rust server.

## Review

Almost everything here is what Gryt marks review-required on the TS side:
the auth, the middleware, the database and the storage. Since nothing runs
this code yet, each slice merges into this repo once the local gate passes.
Before it runs anywhere, embedded in the app or on beta or prod, Sivert reads
all of it. That's GRYT-2288.

## Dependencies

Most of this builds on what's already in the tree: tokio, tokio-tungstenite
(it accepts as well as connects), rustls, p256, hmac and sha2 for the JWTs,
serde_json and base64. Core's Socket.IO codec is the client's half, so the
server has its own small one. Sivert picked these two new ones on 2026-11-25:

- **rusqlite**, with SQLite bundled. It's the same SQLite on Windows, macOS,
  Linux, iOS and Android, with FTS5 and the JSON functions the TS schema uses.
  The OS's own SQLite was the alternative, but Windows doesn't promise FTS5
  and Linux distros ship different versions. It builds with the C compiler
  `ring` already needs.
- **hyper 1**, HTTP/1 only, for the REST routes. TLS and HTTP/2 end at the
  proxy in front, as they do for the TS server. axum was the alternative, but
  it brings tower and a lot more with it. A parser of our own that faces the
  internet was the riskier choice.

## Message requests

`message_requests.rs`. Somebody who takes messages from friends only still gets one from a stranger, as a request.
The server can't read a DM, so it goes by what it sees: who sends, how many, how big and whether files come along.

- One message of at most 1,000 characters (8 kB sealed), no files. Then nothing more until it's accepted, and
  accepting lets that person write and call. Ten new people a day. A request waits 30 days, answered or not, before
  the same person may send another.
- `message_requests` holds one row per direction: `pending`, `deleted`, `accepted`, or `closed` when a friendship or
  a block ended it. `sent_at` stays through all of them, so nothing resets the limits. Writing to somebody accepts them.
- An app says it knows requests by asking for `dm:requests`, which it does when `server:info` has `messageRequests`.
  Any other app is refused as before (`contact_refused`) and hears nothing about a request made to its account.
- A stranger's claim only gets the reusable KeyPackage, and the group may hold 256 kB until it's accepted.
- `request` on a conversation is `first` or `waiting` for the one who asks. The sender is never told it was deleted.
- The apps don't take the server's word for who was accepted, see MOBILE.md.

## The shared browser

The server can run a Chromium that people in a voice channel use together. It's off until
`GRYT_BROWSER=on`, and there's one browser per server at a time. It needs the image
`ghcr.io/gryt-chat/server-browser-rs`, which is the same server with Chromium in it, about 430 MB to
download. `server-rs` is about 22 MB and has no browser. If you turn it on there, the server runs as
usual and its log says which image to use. Both get the same version numbers.

Chromium's own sandbox needs a few system calls Docker blocks, so the container needs the settings in
[`docker/browser/compose.yml`](../crates/gryt-server/docker/browser/compose.yml).
Don't run it with `--no-sandbox` instead.

- **Private** keeps its opener's tabs and sign-ins. Nobody else sees it until they show it,
  to one person at a time or to everyone in the call, to watch or to use. Others see that there is one,
  and can ask. It closes when they leave the channel.
- **Public** belongs to the channel, and everyone who joins can use it. Its tabs, bookmarks and history
  stay for next time, unencrypted in `DATA_DIR/browser/channels`. Sign-ins and site data are deleted
  when everyone has left.
- **Incognito** is a choice for both. It starts empty, and everything in it is deleted when it closes.

A browser runs from memory (`/dev/shm`), so the container needs `shm_size: 1gb`. When a private one
closes, it's encrypted and saved as one file in `DATA_DIR/browser/people`. The key comes from the
owner's app each time they open it, and the server never saves it. A backup or a copied disk is no
use without that key. It doesn't protect against whoever runs the server while the browser is open,
since the server has the key and the page then.

Changes are saved when the browser closes. If the server crashes, it goes back to the last time it
closed. A file that doesn't open is renamed to `.old`, and the browser starts empty.

Three permissions decide who gets to: Open a private browser, Open a public browser and Join a browser.
Someone without the last one is told that a browser is open, but gets no picture of it.

Pages can't reach the server itself or its local network.

| Setting | What it does |
|---|---|
| `GRYT_BROWSER_SIZE` | Size of the video of the page. `1920x1080` unless set. The page itself is always 1920 wide, in the shape set here. |
| `GRYT_BROWSER_FPS` | Most frames a second. `120` unless set. |
| `GRYT_BROWSER_COUNT` | How many browsers can be open at once, 1 to 8. `3` unless set. Each one takes memory of its own, so give the container more of it, and a bigger `shm_size`, if you raise this. |
| `GRYT_BROWSER_KBPS` | Most bandwidth for the picture, per viewer. `40000` unless set. |
| `GRYT_BROWSER_GPU` | `auto`, `off`, or a device such as `/dev/dri/renderD128`. |
| `GRYT_BROWSER_LINGER_SECONDS` | How long it stays after the last person leaves. `15` unless set. |
| `GRYT_BROWSER_CONSOLE` | `on` writes errors and warnings from pages in public browsers to the server's log. They show which sites people visit. Private browsers are never logged. Off unless set. |
| `GRYT_BROWSER_ALLOW` | Local addresses pages may open, as `host:port`, separated by commas. |

With no GPU that can encode video, it drops to 30 frames a second at 1080p, or at 720p on fewer
than eight cores.

## Slices

1. The crate, the binary, config, `GET /health` and `/info`, and the
   Socket.IO handshake over WebSocket. Done in #350.
2. The schema, plus the `sqlite_master` test against a fresh TS database.
   Done: `schema.sql` and `seed.sql` come from a fresh TS file through
   `scripts/server-parity/dump-schema.mjs`, so rerun that when the TS schema
   changes. A file that differs in a way the migrations don't cover is refused with a list of what differs. The migrations are ported (`db/migrate.rs`, GRYT-2289): the server
   adds missing columns and runs the data migrations for files, messages, roles and tokens when
   it starts. Going back to an older version afterwards needs a backup from before.
3. Joining: the signed challenge, identity certificates, issuing and
   refreshing JWTs. The checks themselves are in `src/auth`, and
   `scripts/server-parity/identity-corpus.cjs` runs the TS verifier over
   crafted tokens with its clock pinned. The Rust test has to get the same
   verdict on every one. When
   the bundled key misses, the CA's JWKS is fetched and cached as jose does
   (`auth/jwks.rs`, held to TS by `scripts/server-parity/jwks-parity.cjs`). Socket events reach a
   handler now, and `server:join` hands out the challenge.
   `db/members.rs` has the rows a join touches. Done: a node client joined
   the TS server and refreshed on this one against the same `gryt.db`, and
   back again. A link carries the local identity it proves over to the
   account (`identity_carry.rs`), renamed or merged into the account's row as
   `mergeGuest.ts` does.
4. Reading: server info, channels, members, and `chat:fetch` with
   before, after and around.
   `server:info`, `/info` and `session:restore` are done, and match TS
   byte for byte on a shared database. `server:identify` uses the TS key
   file, so a client's pin holds on either server. Rotating the key is an
   admin command and comes in slice 9. Who may see and do what is read the
   way TS reads it: roles, owner and bot standing, and channel and folder
   scopes, each checked against the TS services over a scripted database.
   TS caches the channel rules for 15 seconds and Rust reads them each time.
   `server:details` matches TS key for key on a shared database, from
   either side seeding the default channels, except for the three Discord
   flags, off until the bridge handles them. Every domain event passes the
   plan-mode gate first, as in TS. `members:list` and `server:clients` go
   out after a join, a restore, a disconnect and a refresh that changes the
   socket's member record, deduped like TS but without
   its 100 and 200 ms debounce, and `members:fetch` matches TS row for row.
   `chat:fetch` matches TS on a shared database for latest, before, after
   and around pages, blocks, polls, attachments, threads and every refusal.
   The latest page is kept for `MESSAGE_CACHE_TTL_MS` (30 seconds) as in TS
   (`message_cache.rs`). Every write to `messages` updates or drops it, and a
   test fails if one doesn't. Unlike TS it rereads when asked for more than it
   holds, and a new message doesn't push the expiry back.
5. Writing: send, edit, delete, reactions, typing and read state.
   `chat:send` takes plain text in a channel, with a reply, and matches TS
   on a shared database: the live copy, the nonce echo for a resend, who
   gets it (readers, not blockers) and the stored row. Mentions are
   rewritten as TS stores them (`mentions.rs`, checked on the shared vectors
   and more), recorded in `mentions` and announced with `mention:new` as TS
   does, without the push. Thread replies bump the thread and send
   `thread:updated`. Files are checked as TS checks them (count, the
   `attach_files` permission, that the sender can read each one, and the
   size limit) and described on the live copy. DMs, groups and sealed DMs
   follow TS's rules: `allow_dms`, `send_direct_messages`, the recipient's
   contact setting, `dm:opened` on the first message. Polls are parsed,
   stored and shown as TS does. `chat:react`, `chat:edit`, `chat:delete`,
   `poll:vote`, `chat:pin`, `chat:pins`, the four `thread:` events and the
   two `forum:` ones match TS too, and a delete removes the files only it
   carried. Typing (with its 8 s stop),
   `read:list`, `read:set`, `mentions:list` and `mentions:seen` match TS,
   and so does `chat:search` (messages and files, FTS snippets included).
   The `dm:` events (open, list, the four group ones, `dm:history:ask` with
   its ack) match TS; leaving a group last purges it as TS does. Friends,
   blocks and contact settings match TS too. `dm:key:publish`, `mls:person:publish` and the
   three `device:approve:` events match TS; the binding checks are
   gryt-core's (`dm_binding`, `person_key`), the ones the client makes.
   `presence:activity` (with the rich card and its link checks),
   `profile:update` and `avatar:updated` match TS, and so does
   `session:revoke_others`.
   Reports match TS: `chat:report` (MLS copies too), `user:report`, the
   queue and both resolve events, with the kick and ban they can end in
   (`moderation::evict`, `moderation::ban`). GRYT-2300 to 2302 are TS bugs
   copied as they are. `call:ring`, `call:decline` and `call:cancel` match
   TS, with the 30 s timeout and the ring ending with the caller's last
   socket, being answered by joining the room, and a block withdrawing it.
   Automatic roles are in (`auto_roles.rs`): checked after a send and at join,
   audited with no actor. Plugins run as wasm (PLUGINS.md). The spam filter
   (`spam.rs`) scores sends as TS does and times a sender out the same way,
   strikes and audit row included. The profanity filter is a port of
   `obscenity` (`profanity/`, MIT notice beside it) and censors, flags or
   blocks exactly as TS does. TS's fallback that shows an unsaved message when the
   write fails isn't ported.
6. Uploads and file tokens on disk, plus the image-worker calls, and the
   `storage:` events that list and delete stored files. Reading a stored file is in
   (`uploads.rs`, `storage.rs`): signed URLs and the old file token, the read
   check, the quarantine wait, thumbnails, byte ranges and the download headers,
   streamed from disk. The four `storage:` events and the media sweep are in
   too (`storage_admin.rs`, `media.rs`): the overview, the filtered and sorted
   list, delete and purge with the resent `chat:attachments`, and the sweep of
   files nothing points at. `DELETE /api/uploads/avatar` and `/banner` are in,
   and so is `POST /api/uploads` (`upload_post.rs`, `multipart.rs`): busboy's form
   parser and multer's refusals, sniffing, the stored type and key, sealed files,
   the size limit, the plan and storage refusals, the image worker's capabilities
   and quarantine with its settle. The avatar, banner, group picture and webhook
   avatar POSTs are in too (`upload_media.rs`) through the worker, applied once it
   has written them out. SVGs go through `svg_sanitize.rs`: DOMPurify's lists, the
   same refusals, and the 500 with saxes' position where TS's second parse throws
   (GRYT-2364). With no worker the server checks pictures itself (`image_check.rs`)
   and cuts avatars, banners, group, webhook and server icons (`picture.rs`) with the
   worker's resize and encoders, so the bytes differ from sharp's. YCbCr TIFFs,
   which the `tiff` crate refuses, are read from their strips in our own code
   (`gryt-image-worker/src/tiff_ycbcr.rs`), with sharp's misreadings noted in
   GRYT-2539. A video's size comes from its MP4 or WebM headers (`video_dims.rs`).
   `scripts/server-parity/run-uploads.sh` holds all of it to the TS server. Rust
   still refuses SVGs that DOMPurify's HTML parser would repair (GRYT-2535).
7. Voice signalling to the Go SFU. The control connection is in (`sfu.rs`):
   it registers rooms and re-registers them after a reconnect, sends the
   keep-alive and the two-second sync, follows the SFU to its control port,
   and mints v2 join tokens that match the SFU's pinned vectors. The
   `voice:` handlers are in too (`voice.rs`): the room request and grant with
   capabilities, joined and left with peer events and DM call members, stream,
   mute state, camera, screen shares, framing, the doctor room, the device
   switch, and answering a ring by joining. 7c adds the rest: a dropped
   socket's call is held and shown in the member list, the SFU's peer and
   sync events settle it (recovery, the held call dropped, a stale member
   taken out after the grace), capabilities are pushed when a peer arrives,
   and `voice:disconnect:user`, kicks, bans, signing out elsewhere and a
   block ending a one-to-one call all take people out of voice, and a role or
   permission edit pushes capabilities again.
8. Editing roles and permissions, moderation, invites and the join policy,
   plus the HTTP and socket rate limits. Moderation is in (`admin.rs`): kick,
   ban with the content purge and the invite revoke, unban, the ban list,
   mute (a server mute takes `speak` away at the SFU until it lifts, as TS
   does since server#428), deafen, the audit log, and which invite a member came in on. A
   banned member's files go at once. Invites are in
   too (`invites.rs`): listing, creating with a bound role, revoking, who came
   in on which, and spending one at join with its role on the first join. So
   are join requests (`join_requests.rs`) and LAN-open join, which reads the
   client's address as TS does (`address.rs`, `GRYT_TRUSTED_PROXY_HOPS`). Roles are in
   (`roles_admin.rs`): who holds which, the role editor, deleting with
   reassignment, and the joining defaults, each followed by the UI broadcast. The
   bot registry's admin side is in (`bots.rs`): list, decide, register with a
   claim token, update, revoke and the bot join policy. A bot joining is in
   slice 9. Server settings are in (`settings.rs`), read
   and written as `serverSettings.ts` does, with the worker's media flags. The
   management API is in (`management.rs`): its own listener when `GRYT_ADMIN_TOKEN`
   is set, settings with the host-only plan fields and dates, usage and health.
   Metrics are in (`metrics.rs`): the `gryt_` series labelled with Express's route
   patterns, on their own `METRICS_PORT`, without prom-client's Node.js defaults.
   mDNS is in (`mdns.rs`): the `_gryt._tcp` announcement and answers over a socket of
   our own, the avahi service file tried first, withdrawn when `discoverable` goes off.
   The version check, diagnostics and
   `voice:latency:report` are in (`version.rs`, `diagnostics.rs`), with a small
   HTTP GET of our own (`fetch.rs`) over the rustls already in the tree. Channel
   admin has begun (`channels_admin.rs`): channels and the sidebar (list,
   upsert, delete, reorder), with a channel leaving a folder keeping its scope
   and whoever can no longer see a voice channel taken out of it, and so are
   permission templates and the channel and folder scope editors. The rate
   limiter is in (`rate.rs`) and guards every socket event TS limits, join's
   per-address, per-invite and join-request limits included, and the
   wrong-invite cooldown is in (`cooldown.rs`). The HTTP side has its bearer
   check, permission check and per-address limits (`api.rs`), in front of the
   routes that are ported so far, and Express's HTML 404 for the rest.
   `GET /api/members` and `GET /api/messages/:id` are in (`rest.rs`).
   `GET /icon`, `POST` and `DELETE /api/server/icon` are in (`server_icon.rs`).
   Webhook management is in (`webhooks.rs`), on body-parser's JSON reader
   (`json_body.rs`). So is posting through a webhook, with zod's verdicts on the
   message schema (`webhook_schema.rs`, held to a corpus from the TS schema),
   cards, the fallback text and the per-webhook limit. Its pictures come through
   the guarded fetch (`safe_fetch.rs`: public addresses only, pinned, every
   redirect checked, gzip and deflate only) and `webhook_media.rs`. With no
   image worker they're refused as unreadable for now.
   `GET /api/media/metadata` is in (`media_metadata.rs`): a picture's type and
   size off its header, through the same fetch, cached an hour.
   Link previews are in (`link_preview.rs`, `page_metadata.rs`): TS's regex
   parser held to a corpus, the MakerWorld resolver, the cache that charges the
   outbound limit only when it fetches, and the picture and icon served from
   here behind signed links. Pages in charsets other than UTF-8 and
   Windows-1252 read as UTF-8 for now. `GET /api/theme-art/<sha256>` is Rust only
   (`theme_art.rs`): a chat theme's picture from the signed index in `gryt_core::packs`,
   fetched once from Gryt's themes repository, kept in `DATA_DIR/theme-art` up to 64 MB,
   and handed to members with a signed link. `DISABLE_THEME_ART=true` turns it off, and
   apps then ask GitHub. `GET /api/oembed` is in (`oembed.rs`): the known
   endpoints, discovery from the page's head, and both endpoints checked. Link
   history for a device being linked is in (`link_history.rs`), with
   body-parser's raw reader beside the JSON one. Custom emoji can be listed, read,
   renamed and deleted (`emojis.rs`), and uploaded one at a time, in batches or
   as a zip (`zip.rs`, fflate's reader), processed through the image worker, or
   with no worker checked and cut to 128px high (`picture.rs`), WebP for a GIF,
   WebP or AVIF claim and AVIF otherwise. Staging is in too, with its
   queue worker, `GET /api/emojis/queue` and `server:emojiQueue:get`
   (`emoji_queue.rs`). BetterTTV and emoji.gg browsing and the BetterTTV import are in
   (`emoji_imports.rs`). The Discord export import is in (`discord_import/`): a
   DiscordChatExporter folder under `DATA_DIR/imports` becomes channels, threads and
   messages, one import at a time, resumed at boot. File names sort as ICU does for
   Latin text only. The Discord bridge has begun (`discord/`): a client of our own for
   Discord's API and gateway, the guild cache, the login, the app claim, keeping one
   guild, and `GET`, `PUT` and `DELETE /api/discord/bridge` with `/settings`. Slash
   commands are in: `/link` with `POST /api/discord/link` and the copied roles, and
   `/forget-me`. The people, channels, preview and sync routes are in, with
   `/api/discord/people` and the member list over the gateway. New Discord messages
   come across live (`live.rs`, with files from Discord's CDN), and so does the channel
   layout. GRYT-2321 and GRYT-2322 are TS bugs copied as they are. Edits, pins,
   deletes, reactions and profile changes follow too. Gryt's messages, edits, deletes,
   pins and reactions go to Discord (`outbound.rs`), with GRYT-2329 and GRYT-2330 copied;
   the avatar route its webhook pictures point at is GRYT-2331. The copy is in (`copy.rs`,
   `roles.rs`), with `/copy`, `/copy/pause` and resuming when the bot settles; taking the server's
   name and icon waits for the worker's AVIF encode (GRYT-2355), and GRYT-2356 is copied. One
   difference stays: hyper answers 400 to a raw `"`, `<` or `{` in the path,
   which Node lets through to the 404. `server:leave`, `server:user:replace`, `diagnostics:ping`,
   `presence:heartbeat` and the system channel's joined and left lines
   (`system_messages.rs`) are in. Push is in (`push.rs`): registering a phone, the
   quiet window, previews sealed to the phone's key, and the pushes chat,
   DMs, MLS sends, friend requests and device approvals send.
9. Everything else, area by area. A bot joins as `join.ts` admits it (`bots.rs`): approved, knocking, claiming a token, or asking for more, with no invite and no roles row. MLS has begun: socket.io binary packets,
   `mls_wire.rs` reading MLS as TS's `mlsWire` does, and the KeyPackage
   directory (`mls:keypackages:publish`, `mls:devices`, `mls:device:remove`,
   `mls:keypackages:claim`), and the rest of `mls.ts`: groups (create,
   replace), commits with their Welcomes, sends with the placeholder line older
   apps show, the log, sync, add requests and GroupInfo. MLS sends push, with
   the line a sender sealed to each phone, whose key `mls:devices` hands out. The retention sweep is in (`mls_retention.rs`): at boot and
   hourly, as `jobs/mlsRetention.ts`. Then the rest of DMs, link history, push, Discord
   import, bots and webhooks, and the admin commands.
