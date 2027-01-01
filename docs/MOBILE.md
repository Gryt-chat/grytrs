# The phone app in Rust

The phone app is the last part of Gryt that isn't in this repository. PORT.md's Services list says
the plan splits it: the UI becomes Swift and Kotlin, and the logic joins `gryt-core`. This page
checks that plan against what the app does today, says what each way of doing it costs, and
ends with an order of work and the questions that need an answer first.

Read from `origin/main` of `mobile`, `core`, `voice` and this repository on 2026-11-30.

## What's there today

`packages/mobile` is React Native 0.88 on Expo 58, with expo-router. It's bigger than PORT.md's
"122 files": 536 TypeScript files without tests, about 61,000 lines, plus 20 Swift and Kotlin
files in nine local Expo modules and three iOS app extensions.

Lines per folder in `src/`, without tests:

| Folder | Lines | Folder | Lines |
|---|---|---|---|
| shell | 10,689 | permissions | 2,168 |
| connection | 7,199 | account | 1,990 |
| chat | 6,217 | card | 1,844 |
| voice | 4,674 | threads | 1,640 |
| servers (with admin) | 4,325 | dev | 1,597 |
| preferences | 3,715 | identity | 1,463 |
| pairing | 2,694 | notify | 1,301 |
| mls | 2,170 | the rest | about 6,900 |

It reads `@gryt/core` 0.35.6, `@gryt/crypto` 0.17.2, `@gryt/voice` 0.12.0 (its native engine), and
`@gryt/ui-native`, which most screens are built from (143 imports).

### Screen by screen

The app is four tabs over a stack: Server, Messages, Search and You. The root is a stack around the
tabs so a screen can cover the bar. On a wide screen or an unfolded Duo, each tab shows two panes
(`twoPane.ts`, `useFold.ts`, the `fold-region` module). The look follows the desktop client, as
decided on 2026-10-31.

**Server tab**
- The server screen: the rail of servers, the channel sidebar with folders, unread and mention
  badges, the server header and its menu. The member list is a drawer, or a column when wide.
  Opens the channel you were last in.
- A text channel: messages with markdown, replies, edits, reactions, polls, attachments and
  sealed attachments, link embeds, webhook cards, typing line, pins, mentions and autocomplete,
  swipe to reply, jump to unread, and the image lightbox.
- A thread, and forum channels with tags.
- Search inside one channel.
- Voice: the voice sheet and voice view, the call controls and header, camera and screen share,
  per-person volume, push to talk, audio route picker (speaker, earpiece, Bluetooth), voice
  quality and stream quality.
- Server settings: overview, roles and the role editor, folders, folder and channel
  permissions, permission templates, invites, emojis, storage, and Gryt Cloud usage.
- Moderation: the ban form, the ban list, reporting a user.
- Adding a server: the add sheet, invite links (`gryt://invite`), servers on the local network,
  join policies, and an empty state when you have none.

**Messages tab**
- Direct messages across every server, and friends. A conversation opens on this tab's own stack.
- DMs and group chats over MLS, the DM info sheet, comparing codes, key change cards, new
  message and group dialogs, hidden conversations, message requests through the contact
  filter, and incoming DM calls as a card in the app.

**Search tab**
- Search across every server.

**You tab**
- Your card and editing it (owl, banner, colours, patterns).
- Preferences: appearance, the theme picker and editor, notifications per server, privacy (who
  can message and call you), the microphone test, devices, sign-in and identity servers.
- Account: your Gryt account (Keycloak sign-in through `gryt://auth/callback`), approving new
  devices, linking a device either way with a QR code and Face ID.
- Identity and its 24 words.
- Bug report and feedback, and the `@gryt/ui-native` catalogue for development.

**Outside the tabs**
- First run, the onboarding tour, terms.
- Push: through the push relay, with one capability per server. The iOS notification extension
  opens the server's sealed preview with CryptoKit; Android does it in a background task.
- Share into Gryt: an iOS share extension and an Android share target.
- Screen share on iOS through a ReplayKit broadcast extension.
- Android keeps the microphone alive in the background with a foreground service
  (`call-service`). iOS uses the `audio` background mode.
- Discord import, the local message archive in SQLite, and the encrypted MLS state store.

Voice runs on WebRTC (`react-native-webrtc`) in production. TestFlight and Play test builds set
`EXPO_PUBLIC_GRYT_NATIVE_AUDIO=1` and use the C engine on sealed UDP. `@gryt/voice` has an
Android module on main now (GRYT-2391). There's no CallKit and no ConnectionService. A DM call
only rings while the app is open.

## What gryt-core covers

Most of the logic the phone needs is already in Rust, because the desktop port needed it too.

Already in `gryt-core`:
- Identity, the seed and its 24 words, the server challenge and the join bound to the server's
  key, server pins.
- The Socket.IO subset, the Gryt protocol and the join handshake as a state machine
  (`session.rs`), with the WebSocket under it.
- MLS DMs over OpenMLS, with the driver and the sealed store, sealed messages and attachments,
  pairing both ways, history for a new device.
- The SFU's signalling, sealed audio and video, `video_link.rs` and the reassembly.
- Unread and mentions, permissions, member groups, role colours, owls, planets, smileys, QR,
  markdown blocks, link providers, LAN discovery, Discord import, reports, terms, polls, forum
  tags, notification preferences and much of the copy.

Everything `mobile` imports from `@gryt/core` has a Rust counterpart, except
`webrtc/senderStreamId`, which goes away with WebRTC.

What it would need:

1. **A client runtime with no UI.** `gryt-core` is mostly pure functions. The part that keeps
   several servers connected, reconnects, applies socket events to state and runs the SFU task
   lives in `gryt-desktop`, in `main.rs`'s `Shared` and the tasks around it, mixed with GPUI.
   126 files in `gryt-desktop` touch `Shared`. The phone needs that loop on its own: commands
   in, state changes out. Moving it out is the biggest single piece, and the desktop should use
   the same loop afterwards so the two don't drift.
2. **The voice engine in the same process.** The desktop spawns `gryt-voice` and talks to it over
   a pipe. iOS doesn't let an app start another process. So the phone links the C engine in and
   calls it directly, with the same line protocol or its C API. `cc` is already in `Cargo.lock`.
   The audio session (route, interruptions, Bluetooth) stays in Swift and Kotlin, as it is in
   `GrytVoiceModule.swift` and `GrytVoiceModule.kt` now.
3. **Storage handed in by the host.** The desktop writes JSON files under the app data folder and
   keeps the seed in the macOS Keychain (`seed_store.rs` is in `gryt-desktop`). The phone passes
   in its container folder, and the seed goes through a host callback to the Keychain or the
   Android Keystore.
4. **Push.** Registering with the relay, the per-server capability, the DM preview keys and the
   rules in `pushRules.ts` aren't in Rust, because the desktop doesn't push. They go into core.
   Opening the preview in the iOS extension can stay in Swift (see below).
5. **The phone's own logic.** The outbox and send queue, the archive in SQLite (`rusqlite` is in
   the lock, used by the server crates), staging shared files, and mobile-only rules like the
   tab and fold helpers that aren't UI.
6. **A build for phones.** The Rust targets for iOS, the iOS simulator and Android, an
   XCFramework for Xcode, and a `.so` per Android ABI through the NDK (approved for voice
   already). Nothing in core uses the DOM or AppKit, and its crates (ring, rustls, tokio,
   OpenMLS) build for both phones, but that hasn't been tried here yet.
7. **Video decode and encode on the phone.** `h264_mac.rs` is VideoToolbox and most of it carries
   to iOS. Android needs MediaCodec. TRANSPORT.md has the order: watching first, then camera,
   then screen share.

## The options

### A. SwiftUI and Compose over gryt-core

Two native UIs, one Rust core under both.

What it gets right:
- CallKit, PushKit, ConnectionService, the share extension, the broadcast extension and the
  notification extension are native code already. They stop being bridges.
- Native text input, keyboard, scrolling, sheets, context menus, haptics, VoiceOver and
  TalkBack come with the toolkit.
- About 60 npm packages go, React Native and Expo among them, along with the Hermes and
  `yarn install` traps we've written memories about.

What it costs:
- The UI is written twice, once per platform. That's most of the 61,000 lines, and
  `@gryt/ui-native` with it, since its components have to exist in SwiftUI and in Compose.
  It's the largest option by far.
- Kotlin and Compose are new to Gryt. Swift is already there in the extensions and modules.
- Each feature lands in three UIs (desktop GPUI, SwiftUI, Compose) instead of two today.

Binding the core: UniFFI generates Swift and Kotlin from Rust, but it's a new dependency tree
(its own crates, templates and a build step). The smaller way is a C ABI written by hand: a
handful of `extern "C"` functions that take and return JSON (`serde_json` is in core already), and
one callback for events. Swift calls C directly through a module map. Kotlin needs a small JNI
shim, written in C or in Rust by hand (the `jni` crate isn't in the lock).

### B. GPUI on the phone

One UI in Rust, shared with the desktop. The desktop port already has the phone layout
(`MobileServerView`, `narrow_layout.rs`, `mobile_sheet.rs`), because the web client has one.

What's there: the pinned Zed revision ships `gpui_ios`, about 3,700 lines. It wires UIKit, Metal,
text input, safe area and keyboard insets, and touches. A pan arrives as a scroll event.

What isn't:
- No Android backend at all. `wgpu` is in the tree and would draw, but the window, input,
  IME, lifecycle and JNI glue would be ours to write. That's a GPUI platform port, likely
  needing `ndk` and `android-activity` or our own versions of them.
- No accessibility in `gpui_ios`. Nothing reaches VoiceOver.
- Everything a phone user expects from the system: momentum scrolling, text selection handles,
  autocorrect, dictation, long-press menus, native sheets, share sheet, haptics. GPUI.md
  already lists traps found on the desktop. On a phone there would be more, and Zed doesn't
  use iOS for anything, so nobody else is finding them.
- Extensions (share, broadcast, notification) still have to be Swift and Kotlin.

It's the cheapest if it works, and the riskiest. The Android half is a research project.

### C. Keep React Native, move logic and transport into Rust

The Rust core becomes one Expo module (Swift and Kotlin over the same C ABI as option A), and the
TypeScript logic moves onto it slice by slice: connections first, then MLS and pairing, then
voice and video.

What it gets right:
- Ships at every step. The Maestro phone flows keep checking the app the whole way.
- Smallest change. The UI and its screens stay as they are.
- The C ABI and its Swift and Kotlin bindings are the same pieces option A needs, so none of it
  is wasted if A comes later.

What it costs:
- React Native and Expo stay, with every dependency they bring.
- Every event crosses the JS bridge as JSON. Fine for chat; the voice and video paths stay
  native and never cross it.
- The phone UI stays TypeScript while the desktop UI is Rust, so a feature is still written
  twice, as today.

## Phone-specific work

**Background audio.** iOS keeps the app alive while an audio session is active, so a call
survives being backgrounded under the `audio` mode it has today. Android needs the foreground
service with the microphone type, which `call-service` already does. Both carry over to any
option.

**Push.** The relay and its API stay the same (`gryt-push` matches the TS relay). The phone side
moves into core. The iOS notification extension has a memory limit of about 24 MB and opens
one sealed preview with CryptoKit in 111 lines. Linking all of core into it would cost far more
than it saves, so it stays Swift.

**CallKit and ConnectionService.** A DM call that rings when the app is closed needs a VoIP push
(PushKit) on iOS. Apple requires every VoIP push to report a call to CallKit right away, or iOS
kills the app and stops delivering them. CallKit can't be used in apps sold in China, so the
storefront there has to fall back to a normal notification. On Android it's a self-managed
`ConnectionService` (`MANAGE_OWN_CALLS`) and a high-priority FCM message, and a full-screen
ring needs `USE_FULL_SCREEN_INTENT`, which Play only allows for calling and alarm apps after a
declaration. CallKit also fixes the audio session handover with phone calls, which the app
handles by hand now. Possible in all three options, but option C does it through two more Expo
modules.

**Battery.** The engine sends 2.5 ms frames, 400 packets a second each way. TRANSPORT.md already
calls it a battery question. Measure it on a real phone on cellular before the native engine
becomes the default, and try 10 ms frames as the lever. Independent of the UI choice.

**Store review.**
- Apple checks that the `audio` background mode is used for audio. A voice app passes.
- The Play Console asks for a declaration and a video for each foreground service type, and for
  full-screen intents.
- `ITSAppUsesNonExemptEncryption` is false today. The crypto doesn't change with the port, so
  the answer doesn't either.
- A native app (A or B) replacing the React Native one keeps the same store records
  (`chat.gryt.app` and `chat.gryt.mobile`), so testers get it as an update. It has to read the
  old app's data: the seed in the Keychain under expo-secure-store's names, AsyncStorage, and
  the SQLite archive and MLS store. Without that, everybody restores from their 24 words and
  each phone joins MLS as a new device.

## New dependencies per option

| | Rust | iOS | Android |
|---|---|---|---|
| A, hand-written C ABI | none (`cc` is in the lock) | none: SwiftUI, CallKit, PushKit, AVFoundation, VideoToolbox are the OS | Kotlin, Jetpack Compose and AndroidX (activity, lifecycle, `window` for folds), Firebase Messaging (already there under expo-notifications), a QR reader (ML Kit or ZXing, or our own), Media3 or our own MediaCodec player |
| A, with UniFFI | `uniffi` and its tree | same | same |
| B | GPUI's iOS crates (already in the fork), plus `ndk`, `android-activity`, `jni` or our own | none beyond the extensions | the Android glue above, written or taken |
| C | none | none new | none new; every current npm package stays |

Rust targets for all of them: `aarch64-apple-ios`, `aarch64-apple-ios-sim`, `aarch64-linux-android`,
`armv7-linux-androideabi` for 32-bit phones, `x86_64-linux-android` for the emulator.

Option A removes about 60 npm packages, among them react-native, expo and 25 `expo-*` packages,
reanimated, gesture-handler, bottom-sheet, flash-list, live-markdown, react-native-webrtc,
socket.io-client, the `@noble` and `@scure` packages and dicebear. Core already has owls,
planets, smileys, QR and markdown, so those don't come back as Swift or Kotlin libraries.

## Recommendation

Option A, reached through C's first steps. The Rust core, the C ABI and the Swift and Kotlin
bindings come first, and the React Native app uses them while it keeps shipping. Then the native
UIs are built tab by tab, and the native app replaces the React Native one at parity.

Why not B: no Android backend and no accessibility. It would be a GPUI port before it's a Gryt
port.

Why not C alone: it keeps the dependency count and the bridge, and a native UI is still needed
for calls and extensions to feel right.

Bind by hand with JSON messages rather than UniFFI. It's a few functions, it needs nothing new,
and the desktop can use the same commands and events.

## Order of work

Each step is one PR-sized piece.

**Core for phones**
1. Build `gryt-core` for the four phone targets and run its tests on the iOS simulator. Fix what
   doesn't build. No new code if it builds.
2. Move the connection loop out of `gryt-desktop` into a headless runtime crate, one area at a
   time: servers and the join, then channels and messages, then members and presence, then
   DMs. The desktop switches to it as each area moves. Several PRs.
3. Storage and the seed through host callbacks, with the desktop's files and Keychain as the
   first host.
4. The voice engine in the same process: link the C engine through `cc`, drive it with the
   same commands the helper takes.
5. Push registration and its rules in core, matched against `pushRules.ts` with fixtures.
   Done in `push_rules`, `push_client` and `dm_preview`. `gryt-ffi` has `push_register` and `push_open` over them.
6. The C ABI: start, command (JSON), event callback (JSON), stop. A C test that runs a join
   against a test server.

**Bindings**

7. The Swift package over the ABI, as an XCFramework, with an XCTest join.
8. The Kotlin library over the ABI with its JNI shim, with an instrumented join test.

**React Native on Rust (shippable each time)**

9. An Expo module over 7 and 8. The connection provider moves onto it behind a switch, beta
   first. The Maestro flows run on both settings.
10. MLS and pairing onto core, then `@gryt/crypto` and `@gryt/core` leave the app. Pairing runs on core without message history (GRYT-2541).
11. Voice through core's engine path, on by default in beta (GRYT-2392, GRYT-2542).

**Native apps (iOS and Android in the same push for each step)**

12. The app shell: tabs, the server rail, sign-in and first run, reading the old app's
    storage. Internal builds only.
13. Text channels and threads.
14. Messages: DMs, groups, friends.
15. Voice and the call UI, with CallKit and ConnectionService, and VoIP push for DM calls.
16. You: card, preferences, identity, devices and linking.
17. Server settings and moderation.
18. Extensions: share, broadcast and the notification extension move into the native projects.
19. Video receive, camera, screen share, in TRANSPORT.md's order.
20. Cut-over: the native builds go to the same store records as an update. The React Native
    app stops getting features from step 12 on, and is removed after this one.

## Building for phones

Checked on 2026-11-30 for `gryt-core` and `gryt-session`, with `scripts/phone-targets.sh`. It builds both
crates for the three targets below and runs every test binary on an iOS simulator and an Android
emulator when it's given one of each.

| Target | Builds | Tests |
|---|---|---|
| `aarch64-apple-ios` | yes, nothing to change | needs a device |
| `aarch64-apple-ios-sim` | yes, nothing to change | all 70 binaries pass |
| `aarch64-linux-android` | yes, with the NDK's clang | all pass |

- Android needs `CC`, `AR` and the linker pointed at the NDK's `aarch64-linux-android26-clang`. ring
  builds C through `cc`, which looks for an unversioned `aarch64-linux-android-clang` the NDK doesn't
  ship, so a bare `cargo build` fails in ring's build script. The script sets all three from
  `ANDROID_NDK_HOME`. API 26 is Android 8.0.
- `video_link::tests::the_websocket_is_paced_too` failed on Android until the `/video-ws` socket set
  `TCP_NODELAY`: Nagle held the paced pieces back and let them go in one burst (GRYT-2487).
- `x86_64-linux-android`, for an Intel emulator, builds with the same settings (`android/build-native.sh`). Its tests
  haven't run, because the emulator here is arm64.
- `gryt-ffi` is the C ABI, with its header in `include/gryt.h`. It builds `libgryt_ffi.a` and
  `libgryt_ffi.so` for all three. With `ABI_PORT` set to a local gryt-server, `tests/abi.c` joins it,
  opens a text channel and reads its own message back, on macOS, the simulator and the emulator.
  It needs `-lm` on Android.
- A session with storage (so a seed) also runs gryt-core's MLS driver (`gryt-session`'s `mls_dm`): `dm_open`, `dm_send` and
  `dm_history` in, `mls_ready` (with the device id), `dm_sent`, `dm_failed`, `dm_message`, `dm_history` and `mls_removed` out.
  `dm_send` takes `text` (and `reply_to`) or a `content` object in the DM wire format: a message, an edit, a delete or a
  reaction. Edits, deletes and reactions arrive as `dm_change`, and both events carry the `content`, its `device_id` and `at`, and
  `live` when it came as a push rather than in a catch-up.
  `dm_sent` carries the `content` and `at` too, so a message the outbox sends after the app started over can be kept.
  `dm_mode` (a `conversation_id` and the `peer`) answers whether that DM goes over `mls`, `sealed_v1` or is `refused`, and why.
  `dm_codes` (a `peer`) answers with the comparison `code` and when it was compared. With the shown code as `match` and a
  `name` it marks that key as compared, unless the key has changed since.
  When the server refuses this seed's DM key as `other_identity` (the account's key is another seed's), the session
  tries once more as the account. If that's refused too it says `mls_other_identity` with `registered`: a device that
  never registered here stays out of MLS until it's linked (sends fail as `other_identity`), one that did carries on.
  `dm_send` also takes `history`, `import` and `import_bundle`. `dm_devices` lists your own devices (`dm_devices` back),
  `dm_device_remove` takes one off (`dm_device_removed`, with an `error` code and a `message` if it couldn't), and `dm_diagnose` answers what
  this device knows about one DM. `dm_preview_sign` signs a push DM preview key (base64url) with this device's key, so the
  app can register it (`dm_preview_signed`, with an `error` and no `sig` before the session is running). `dm_undecryptable`, `dm_lost` and `dm_joined` say what a DM can't read, and
  `dm_devices_changed` comes when the server says your own device list changed.
  `connect` takes a `scope` for an app that derives its keys under a scope of its own: the React Native app uses the
  address, where a session with storage would move to `srv:<lineage>` once the server is pinned and join as somebody else.
  It keeps what the desktop keeps per identity scope, under `Storage` keys `mls/<scope>.state`, `.archive`, `.seen` and
  `.removed`, plus `peer-pins`. Given a server, `tests/abi.sh` also runs `tests/dm.c`, where two sessions in one process DM
  each other, are freed, come back on the same stores with the same MLS device, read the earlier messages and keep going.
  When `seed_restore` or a link's keep stores a different seed, those four keys go for every server the phone knows (the
  `hosts` the app passes to `seed_restore` or `link_start`, plus the pinned ones), so the next connect registers a fresh
  MLS device. `mls/reset-pending` is written before the seed and removed once every delete worked; a connect finishes a
  reset that was cut short. The same seed again only clears `.removed`.
- `dms` lists the server's conversations, each with its `other` person or its group `members` (`id` and `nickname`),
  and a group's own `name` when it has one.
  `friends` asks for the friend list, and the `friends` event answers with `confirmed`, `unconfirmed` (the server
  lists them, this device never agreed) and `incoming`. `friend` takes an `action` (request, accept, decline, cancel
  or remove) and a `server_user_id`; `friend_confirm` keeps an unconfirmed one. `reachable` (`ids`) answers with who
  takes a DM from you, or a request. `message_requests` lists the ones waiting (`id`, `person`, `text`),
  `message_request` (`conversation_id`, `accept`) answers one and `block` blocks its sender. A chat whose other side
  hasn't let you write freely has a `request` in `dms`: the `hint` for the message box once you've written, what to say
  about `files`, and the `max` length of the first message.
  Who comes in is decided on the device (`gryt_session::let_in`), not by the server: with "Friends", a friend confirmed
  here, a request accepted here, or somebody you wrote to from any of your devices. Each is kept with the identity key
  they had then, sealed in `mls/<scope>.let-in`, so somebody else behind the same id starts over. A chat, a message or
  a call from anybody else is a request, and a call doesn't ring. An install from before this takes its first list of
  chats as let in. Linking a device carries the list in the envelope's pins (`letIn`). `group_create` (`member_ids`), `group_update` (`name`, `icon_file_id`), `group_add` and
  `group_leave` are the server's group calls. A refusal comes back as `refused` with `fatal` false. `tests/dm.c` has
  Ada ask Bo to be friends and Bo accept.
- A group DM isn't on MLS (the server only does one-to-one there), so it goes through `group_send` (`conversation_id`,
  `text`, `reply_to`, an optional `id`). It's sealed v1 for every member when each has a pinned key, as the web client
  does, and answers `group_sent` with `sealed`. When somebody can't be sealed to it sends nothing and answers
  `group_plaintext` with `blocked` (`member_id` and `reason`: `no-key`, `changed` or `unusable`). Ask with Gryt's words,
  "Send this without encryption?", "This conversation cannot be encrypted right now, so whoever runs this server will
  be able to read what you send, in the clear." and per person "<name> has not published a key", "<name> changed their
  key" or "<name>'s key did not check out", with Send unencrypted; then send again with `plaintext_ok`, which holds for
  that conversation until the blockers change. A `message` or `history` row that was sealed carries `sealed` (`open`,
  `locked`, `broken` or `opening`) and, unless it opened, `sealed_note`, the line to draw in place of the text. Files in
  a group aren't sealed through the library yet (GRYT-2584).
- A DM sent while the connection is down comes back as `dm_waiting` and is kept in the archive's outbox. It's sent on the
  next `mls_ready`, or comes back as `dm_failed` with `gave_up` five minutes after it was written. After the app starts
  over, the outbox is sent once the conversation list arrives. `dm_history` lists what's still waiting under `pending`.
  `dm_history` answers with the newest 60. `from` keeps what is shown, `older` goes one page further back, `through` reaches one message, and `pictures` asks for the files alone.
  With `GRYT_STOP_SERVER` and `GRYT_START_SERVER` set, `tests/dm.c` checks that both cases arrive once.
- `push_register` takes the OS push token, gets a capability from the relay and sends `push:register`, with a DM preview
  key signed by this MLS device unless `dm_text` is false. The push state, preview keys included, is the `push` key in
  `Storage`. `push_open` takes a push's `tag` and `blob` and needs no connection, so a notification extension can call it
  on a session made with the same store. It answers `push_preview` with the server's `host`, the opened `preview` and
  `open`, where a tap goes (core's `tap_target`: `friends`, `you`, or a `channel` or `conversation` `id`).
  `push_presence` (`background`) tells the server whether the app is in the background, which is when it pushes. Sent DMs seal their line to the other person's phones. With a relay port,
  `tests/dm.c` checks a line Ada seals opens on Bo's store.
- `gryt_accounts` keeps the list of accounts on the phone, with the desktop's rules (`accounts` in core); the apps give each
  one its own storage, settings and key. Everything held in memory per account is a `turn::PerAccount`, so when another
  account comes into use the sessions made after it start with nothing, and a thread left over from an old session can't
  tell them anything. `account_sign_in` with `accounts` (the list's folder) refuses one that's already there. `push_leave`
  makes the relay stop delivering for the session's account and answers `push_left`.
- `voice_join` (a `channel_id`) asks the server for a seat. Once it's granted, the session joins the SFU and starts the C
  voice engine linked into the library (`gryt-voice-engine`, built from `GRYT_VOICE_SRC`; without it `voice_join` answers
  with an error). `voice_started`, `voice_failed`, `voice_dropped` and `voice_left` say where the call is, and
  `voice_report` comes 20 times a second with the mic's level and each person's level, buffer, round trip and concealed frames by user id.
  `voice_mute` takes `muted`, `deafened` and `talking` (push to talk), `user_volumes` keeps how loud one
  person is for you (`server_user_id`, `percent` from 0 to 200, null for 100) and answers with everybody's, and
  `voice_leave` hangs up. A call the server didn't end or refuse comes back on its own, as `@gryt/voice` does. When the
  connection to the server is up again, a live SFU link is only announced again (`voice_resumed`); otherwise the seat is asked
  for again. When the SFU drops it, up to five tries 1.5 s doubling to 10 s apart, none while the server is unreachable,
  counted again from zero after each SFU join. `voice_reconnecting` comes before each try, `voice_failed` once it stops.
  When the SFU answers, the session sends `voice:stream:set` as `gryt-voice:<session>`, so other
  apps draw a tile for it. On Android, `wss://` for the `/audio-ws` fallback goes through `TlsPipe.kt` in `android/core`. With
  `GRYT_VOICE_SRC` set and a server with an SFU, `tests/abi.sh` also runs `tests/voice.c`: two members on the test tone
  device, each hearing the other.
- A DM or group call is a voice room named by the conversation id, so it's joined with `voice_join` too, and the join
  answers the ring. `call_ring`, `call_decline` and `call_cancel` take a `conversation_id`. `call_incoming` (somebody is
  ringing you) and `call_ringing` (you, or your other device, are ringing) carry the `conversation_id`, `from` (`id`,
  `nickname`) and `expires_at` in ms; `call_withdrawn` ends one with a `reason` (`answered`, `declined`, `cancelled` or
  `timeout`), `ended_by` and, for a decline or no answer, the `message` to show (none on the decliner's own devices). `call_error` is a refused ring, with the
  server's `error` and `message`, or `not_joined` when one is sent before the session has joined. `call_members` lists
  who's in a conversation's call by `ids`, and `people` with each one's `muted` and `deafened` from the server's client
  list; it comes again when that list changes during your own call. `voice_join` takes `session` `system` when CallKit
  owns the iOS audio session, so the engine doesn't activate it itself. A `refused` with `voice`
  true is a refused seat, which ends the call. `tests/dm.c` has Ada ring
  Bo twice, once declined and once cancelled.
- Pairing runs in the session too, with or without storage or a connection. `link_start` (the identity service's
  `relay`, the device's `name`, `app` and `platform`, and `qr_relay` when the QR should name a relay of its own) links
  this phone as a new device; `link` events carry each `phase` of gryt-core's `pairing_new_device` (`showing` with the
  `qr` and `code`, `comparing` with the `emoji`, `joining` with the `servers`, then `linked`, `done` or `ended` with a
  `reason`). Nothing from the other device is kept until the app sends `link_match`, once its user says the pictures match. Once everything is checked, `link_commit` hands the app the `envelope` (base64url, the same wire format
  `@gryt/crypto` reads) and the account `tokens`, and waits up to a minute for `link_committed` with `ok`. At `joining`,
  `link_ready` sends the MLS `devices` per host. `approve_start` (the `relay` and a scanned `qr` or a typed `code`)
  approves one; `approve` events carry pairing_approver's phases, and `approve` takes the app's `envelope` and an
  `access_token` when it has an account. The approver adds the new device to the DMs of every session in the process
  with MLS on that host; each `adding` event names the host and the new `device_id`, and a driver that can't add it
  ends the link as `approve:<code>`. `link_stop` and `approve_stop` end either, with `reason` `mismatch` or `cancelled`. Message
  history goes both ways, from and into the core's own archive (GRYT-2547). The approver sends what its sessions have
  archived plus what arrives while the link runs, through the first signed-in server that takes link history, with
  `approve_history` progress events. The new device fetches it with `link_history_progress` events; each batch comes to
  the app as `link_history` with its `records` (the history record format), and the core waits up to a minute for
  `link_history_kept` with `ok`. An `ended` phase carries core's `text` for its reason. `tests/pairing.c` links two sessions through `scripts/pairing-harness/relay.ts`
  when `abi.sh` gets `GRYT_PAIRING_RELAY`. On a session with storage, the new device sends `link_committing`, then keeps
  the envelope's seed and adds the peer pins it doesn't have yet, before `link_commit`, which also lists the `servers`; the app stops its own connections and
  answers `link_committed`. The approver can send `approve` with `servers` (`host`, `name`, `secure`) and a `name`
  instead of an `envelope`, and the session builds it from the store's seed, server pins and peer pins.
- `owl` (a `nickname`, maybe `worn`) and `planet` (a server's `name`) answer with an `art` event holding the SVG the
  desktop draws, and a base64 PNG when `px` is set, since neither SwiftUI nor Compose draws SVG. `profile` answers with
  the phone's nickname, picked from core's name list the first time and kept under `profile` in `Storage`;
  `set_nickname` changes it, tells the server when the session is connected, and `connect` uses it when it isn't given
  one. `qr` (a `text`, maybe `px`) answers an `art` event with the code core draws, without the desktop's logo.
- `seed_words` answers `seed_words` with the 24 words for the stored seed. `seed_restore` takes typed `words` and the
  `hosts` the app has, stores the seed they make and clears those servers' MLS "removed" marks, as the desktop's restore
  does; it answers `seed_restored` with `ok` and, when not, core's `message`. It refuses on a connected session, so the
  app stops its connections first and starts them again afterwards.
- `lookup` takes what was typed or pasted (an address or an invite link, read by core's `parse_server_input`) and
  answers with a `lookup` event: the `host`, the invite `code`, whether it's `https` (`secure`), and the server's `/info`
  (`status` `info`, `private` or `error`), fetched by the same `fetch_info` the desktop's dialog uses. `connect` without
  `secure` picks it the way the desktop does (remembered per host under `serverSchemeOverrides`, else probed), and
  `ready` says which. `connect` also takes the `invite` code and a `note` for servers that ask. `reconnect` tries
  again now instead of waiting out the backoff.
- `lan_scan` with `action` `start` or `stop` browses `_gryt._tcp` through `gryt-session`'s `lan_scan.rs`, the code the
  desktop's discovery pane runs. It answers `lan_scan` with `state`, then sends `lan_server` (`name`, `host`, `port`,
  `addr`, `version`, `server_id`) and `lan_server_gone` as the network changes; `start` again asks once more. Android
  holds a `WifiManager.MulticastLock` while the add sheet looks. iOS needs the `com.apple.developer.networking.multicast`
  entitlement on a device, which isn't requested yet and so isn't in the app's entitlements: the simulator works
  without it. If port 5353 can't be bound, `start` answers an `error` that starts with `lan_scan`, and iOS shows
  "Gryt cannot see your network" with a link to Settings and Android "Gryt couldn't look on this network" with the
  reason; both say so after 8 seconds with nothing found. A server already added stays tappable and says it is in the list. The React Native app uses `NWBrowser` and `NsdManager` for the same job, which need no entitlement.
- A `sidebar` event follows every change to the channel list: the rows in drawn order with their `depth`, each
  channel's `unread`, `mentions` and who's in it in `voice` (core's `voice_seats`, which the desktop's sidebar uses), and
  each folder's rollup, `up` and `down` where somebody who manages channels can move it (`sidebar_move` with its `id` and `up`), plus the server's `unread`, `mentions`, `online` and `in_voice` for the rail and the header. A
  shut folder is the app's to hide. `join` marks the channel read the way the desktop does
  (`ServerState::mark_opened_read`).
- Server settings and moderation (step 17). After `ready`, and whenever the server's info changes, `rights` carries your
  `role`, whether you're the `owner`, your `permissions` (null on a server that doesn't list them) and the settings `tabs`
  with their `pages` that core's `server_settings::visible` lets you open, in the desktop's order. `server_settings` asks
  for the overview (`server_settings` back, with `message_count`, `join` and the code-less invite `link`). `invites` lists them (`invites` back: core's
  `intro`, each invite's `line`, `note`, `revoked` and `link`, and the `roles` an invite can hand out); `invite_create`
  takes the desktop's draft fields (`infinite`, `max_uses`, `expires_in_hours`, `custom_code`, `note`, `grants_role`)
  and `invite_revoke` a `code`. `member_actions` (a `server_user_id`) answers with core's `server_confirm` items for
  that person (disconnect, server mute and deafen, kick, ban, by rank and permission) and whether you can `report`
  them. `kick` takes a `reason`; `ban` a `reason`, a `duration` from core's list (`1h`, `1d`, `7d`, `30d`,
  `permanent`), `delete_content`, and the `phrase` typed to confirm the person's `name`, as the desktop asks.
  `server_mute`, `server_deafen` and `voice_disconnect` act at once; `moderation_done` carries the server's answer.
  `report_user` takes a `reason` of up to 1000 characters and answers through `report_user`. `bans` lists them (with
  `created_ms` and `expires_ms`) and `unban` takes a `gryt_user_id`, after which the list comes again. `member_roles`
  lists every member's roles with the server's role list (`member_roles` back, `held` per member), and `member_role` gives (`add`) or takes
  a `role`.
- `apple/` is the Swift package over it (step 7). `apple/build-xcframework.sh` builds gryt-ffi for iOS,
  the simulator and macOS and packs `GrytFFI.xcframework`. `GrytSession` sends `Command`s and hands
  back `Event`s as an `AsyncStream`. Its XCTest does the same join as `abi.c` when `GRYT_TEST_HOST`
  is set, against a gryt-server started with `GRYT_IDENTITY_TIERS=local`. It passes on macOS and an
  iOS 27 simulator: `TEST_RUNNER_GRYT_TEST_HOST=127.0.0.1:<port> xcodebuild test -scheme Gryt
  -destination <platform=macOS, or platform=iOS Simulator,id=<udid>>` in `apple/`. On the simulator the
  Keychain needs an app, so the storage test skips there; `-project App/Gryt.xcodeproj -scheme GrytApp`
  runs the same tests inside the app.
- `android/` is the Kotlin library (step 8): `GrytSession` with `send`, `events` as a Flow and `close`, over a JNI
  shim in C. Gradle runs `build-native.sh`, which links the shim and `libgryt_ffi.a` into one `libgryt.so` per ABI.
  `./gradlew :core:connectedDebugAndroidTest -Pandroid.testInstrumentationRunnerArguments.grytHost=10.0.2.2:<port>`
  runs the same join as `abi.c` on the emulator, against a gryt-server started with
  `GRYT_IDENTITY_TIERS=local`. `DeviceStorage` keeps the values as files in the app's files folder and the seed in
  `no_backup`, sealed with an AES-GCM key from the Android Keystore. Block Store holds a second copy, the one the React
  Native app keeps (`chat.gryt.identity.seed` as hex), for a new or restored phone; without Play Services there's no
  copy. An unreadable copy is an error, never a new seed. DM state, the sign-in and the push ids are in `no_backup`
  too. The rest is backed up only when Google's backup is end-to-end encrypted, or straight to another phone.
- `apple/App` is the iOS app (step 12): a SwiftUI target over the Swift package with the four tabs, the server
  switcher and first run. After `apple/build-xcframework.sh`, `xcodebuild -project apple/App/Gryt.xcodeproj -scheme GrytApp
  -destination 'platform=iOS Simulator,id=<udid>' build`. The first connect makes the seed and keeps it in the Keychain;
  `GRYT_DEV_SEED` overrides it for tests. `GrytAppUITests` drives it with real taps (add a server, members, the rail),
  given `TEST_RUNNER_GRYT_TEST_HOST=127.0.0.1:<port>` for a gryt-server with `GRYT_IDENTITY_TIERS=local` and `lan_open` set,
  and saves screenshots to `TEST_RUNNER_GRYT_SHOT_DIR` when that's set.
  Text channels (step 13) open from the channel list, or beside it on a wide screen: history, new messages, sending, and pinning from the hold menu.
  Messages (step 14) lists every server's DMs and opens one over the tab: its history, new messages, and sending with
  the line it's waiting or wasn't sent. New message picks somebody from any server. `MessagesUITests` needs
  `TEST_RUNNER_GRYT_TEST_PEER`, the nickname of a member who answers a DM with "<name> got: <text>"
  and accepts friend requests.
  Search on top finds chats, people and direct message text on the phone; holding a chat reads, pins, mutes or hides it.
  Notifications keeps the last 100 on the phone, sealed. Requests has the ones to accept, ones the server lists that this phone hasn't agreed to, and friends with
  a Message button. Holding somebody in the member list offers Message and the friend step.
  New group takes an optional name and two or more people on one server; a group's settings rename it, add
  people or leave. Group messages go out through `group_send`, sealed for every member as on the desktop, and ask
  "Send this without encryption?" before one goes out plain. A row that won't open shows its `sealed_note`.
  `GroupsUITests` needs `TEST_RUNNER_GRYT_TEST_PEERS`, two such members, who answer in a group too.
  Voice (step 15): tapping a voice channel joins it and opens the call over the tabs, with the server, a clock from
  the moment it connected, a tile per person with a green ring while they're heard, and Mute, Deafen, the system's
  output picker and Leave. Shrinking it leaves a button above the tab bar that opens it again, and holding that
  button offers mute, deafen and leave. Who's in each voice channel is listed under it. Moving to another channel
  keeps mute and deafen; leaving resets them. A server mute or deafen (`server_mute`) locks its button, and tapping it
  says why. Joining asks for the microphone first and says "Gryt needs the microphone for voice." when refused. The
  app has the `audio` background mode and a microphone prompt. For the simulator, build the XCFramework with `GRYT_VOICE_SRC` (a voice
  checkout) and `GRYT_FFI_FEATURES=tone`, which swaps the mic and speaker for test tones, and launch with
  `GRYT_DEV_MIC=tone:440`. `VoiceUITests` needs `TEST_RUNNER_GRYT_TEST_VOICE_PEER`, a member talking in the voice
  channel (`tests/voice.c <host> 120 tone:660` is "Voice 1"), and `TEST_RUNNER_GRYT_TEST_MIC`.
  DM calls: a conversation's header has Start a call (ring and join) and, while it rings, Cancel the call, which also
  leaves. A ring while the app is open is a card at the top with Answer and Decline, and it plays the classic
  ringtone (`GRYT_DEV_SILENT` turns sounds off for tests); "Call declined" and "No answer" come as toasts. A ring
  while the app is in the background goes to CallKit until it expires, and so does every DM call the phone starts,
  so answering, hanging up and muting from the system's call screen work, and muting in the app shows there too.
  Under CallKit the app joins only once CallKit has activated the audio session (`provider(_:didActivate:)`), with
  `voice_join` `session` `system` so the engine leaves the session alone; this needs a check on a device. A DM call
  that fails cancels its ring and ends the CallKit call. Voice channels stay out of CallKit for now. VoIP push isn't
  in the app yet (GRYT-2592).
  `CallUITests` needs `TEST_RUNNER_GRYT_TEST_CALL_PEER` (a member who answers a call with a tone) or
  `TEST_RUNNER_GRYT_TEST_RINGING_PEER` (one who keeps ringing you and joins once answered).
  You (step 16): your owl from `owl`, also in the tab bar, and the nickname, which saves when the field is left and
  reaches every server through `set_nickname`. Privacy picks who can message and call you; the phone keeps it and
  sends it to every server with `contact_prefs`, and a call choice looser than nobody-can-message says why in a toast.
  The About links follow. `YouUITests` renames you and finds the new name in the member list, and picks privacy choices.
  Not here yet: editing the card (colours, patterns, banner, bio), a picture avatar, per-server privacy and
  notification settings.
  Your identity shows the 24 words as dots until Show my words, hides them again when the app leaves the screen or the
  foreground, and copies them only to this phone's clipboard for a minute. Restore from words stops every connection,
  hands the words to `seed_restore` and connects again; a wrong phrase shows core's reason. `DeviceStorage` now replaces
  a seed already in the Keychain instead of failing. Your devices lists `dm_devices` per server and removes one after
  asking. Link a device takes the code a new device shows, shows its four emoji, and sends `approve` with the app's
  servers so the session builds the envelope. On a phone that already has a seed, `link_start` first answers with a
  `warn` phase and core's text, and Link anyway sends it again with `anyway`. Link this device (also on the empty server
  screen) shows the code and its QR from `qr`, keeps the linked servers and connects them, and sends `link_ready` once
  each has its MLS device, or after 30 seconds. `GRYT_DEV_RELAY` points both at a test relay. `IdentityUITests`
  reveals, hides, copies and restores the
  words without reading them, and lists your devices. `LinkUITests` links a fresh install from a test approver and
  approves a test device, given `TEST_RUNNER_GRYT_TEST_RELAY` (`scripts/pairing-harness/relay.ts`) and
  `TEST_RUNNER_GRYT_TEST_LINK_CODE_FILE` or `TEST_RUNNER_GRYT_TEST_APPROVE_CODE_FILE`, a file the test and a C peer
  (`link_start` or `approve_start`, as in `tests/pairing.c`) pass the code through.
  Restore and Link a device can scan a QR with AVFoundation (`Scanner.swift`). The camera is asked for at scan time; a
  refusal shows why with a Settings button and the field stays. The scanned text goes to core's `scan`, which judges it
  without echoing it: words only fill the entry, a link code goes as-is to `approve_start {qr}`, anything else starts
  nothing. They match asks for Face ID or the passcode first, and a refusal stays on the match step. Leaving the screen
  cancels the link until it's committed. The entry is covered when the app isn't active. `ScanUITests` feeds codes
  through `GRYT_TEST_SCAN` and refuses the camera; `LinkUITests` approves by typed and scanned code, and refuses the
  passcode with `TEST_RUNNER_GRYT_TEST_OWNER_REFUSE=1` (the simulator takes any passcode).
  Server settings (step 17) open from the server menu for a member whose roles reach at least one page `rights` lists.
  The overview has the icon, name and host, Invite a friend (copies the link on an open server, otherwise opens
  Invites), the member, message and online counts, and a row per page. Invites has the desktop's form and list, with
  Copy and Revoke. `AdminUITests` creates, copies and revokes an invite as an owner.
  Holding a member asks `member_actions` and opens the menu once they arrive, so it lists core's moderation items for
  your roles: disconnect, server mute and deafen, kick, ban and report. Disconnect, kick, ban and report open a sheet
  with the desktop's copy; ban takes a reason, a duration, whether to delete their messages, and their name typed to
  confirm. Moderation in Server settings lists the bans with Unban. `AdminUITests` bans and unbans
  `TEST_RUNNER_GRYT_TEST_MOD_PEER`, a member the test user outranks.
  Notifications (step 18): once a server is ready the app asks "Notifications from <server>?" with Turn on and
  Not now, as the React Native app does, and keeps the answer per server. Turn on asks iOS for permission and sends
  `push_register` with the APNs token; `push_presence` follows the app into and out of the background. `GrytNotify`,
  a notification service extension, opens each push's preview with `push_open` on the app's store, which now lives in
  the `group.chat.gryt.app` container (an older store moves there on first launch). A tap opens the push's server and
  whatever `open` names. On the simulator, `GRYT_DEV_PUSH_TOKEN` stands in for the APNs token and
  `GRYT_DEV_PUSH_RELAY` for the relay, and the dev token also asks for provisional permission so `xcrun simctl push`
  can deliver a payload with the relay's `c` and `p`. `simctl push` skips service extensions, so only a device shows
  the decrypted banner.
  Share (step 18): `GrytShare` copies what was shared into `share/<batch>/` in the app group, writes `pending.json`
  with the text and files, and opens `gryt://share`, like the React Native extension. The app reads it when it comes
  to the front and asks which text channel it goes to; the text lands in that channel's composer. Files show in the
  sheet but can't be sent until the app can attach them. `ShareUITests` shares a photo from Photos, so add one with
  `xcrun simctl addmedia` first.
  Screen share hand-off (step 18): `GrytBroadcast`, a ReplayKit upload extension, sends each video frame to the
  `rtc_SSFD` socket in the app group as a JPEG of at most 960px with `Content-Length`, `Buffer-Width`,
  `Buffer-Height` and `Buffer-Orientation` headers, the React Native extension's format. `GrytScreen` holds both
  ends: `SampleUploader` for the extension and `ScreenShareInbox` for the app. Nothing in the app listens on the
  socket yet; sending the frames is step 19, so for now the extension ends with "Start the screen share from inside
  Gryt". `swift test --filter GrytScreenTests` sends a frame through the socket on the Mac.
- `android/app` is the Android app (step 12): Compose over the Kotlin library, with the same screens and names as
  `apple/App`. `./gradlew :app:assembleDebug` in `android/`, then start it with `adb shell am start -n
  chat.gryt.mobile.native/chat.gryt.app.MainActivity`. The first connect makes the seed; `--es GRYT_DEV_SEED
  <base64url>` overrides it for that launch. The debug build's id has a
  `.native` suffix so it can't replace the React Native app on a phone. From 640dp wide the Server tab is the server rail,
  the channel column and the channel, with the members as a column from 1100dp; narrower, they're a drawer. The rail is a
  column held either way, since Android's status bar takes touches in the band the RN app puts it in upright.
  A text channel (step 13) opens over the tabs, or beside the list when wide. It shows the history page `join` fetches
  and live messages, and sends once the terms prompt has been agreed to. Holding a message offers Copy text and Pin or Unpin,
  and the header's pins button lists the channel's pins.
  Messages (step 14) lists every server's DMs and opens one over the tabs, with the same history, sending and
  waiting or not-sent lines as `apple/App`, and New message offers anybody on any server who takes a DM from you.
  The Friends tab, holding a member in the drawer, starting, renaming, adding to and leaving a group, and sealing a
  group's messages match `apple/App` too.
  Voice (step 15) matches `apple/App`: the call over the tabs, its controls, the button back into it (holding it fans
  out mute, deafen and leave, and it sits on the left beside a channel when wide), and who's in each voice channel.
  The output button lists the call's communication devices (`AudioManager`, `setCommunicationDevice` from API 31,
  the speakerphone and SCO switches before that). A call asks for the microphone first, puts the audio in
  communication mode and runs `CallService`, a foreground service of the microphone type (once the microphone is
  allowed), until it ends. Moving channels keeps mute and deafen, a server mute locks its button, and the `Shell` and
  its sessions outlive the activity, so turning the phone keeps the one call. Build with
  `GRYT_VOICE_SRC` and `GRYT_FFI_FEATURES=tone` and launch with `--es GRYT_DEV_MIC tone:440` to use test tones. The
  emulator reaches the SFU only when the server's `SFU_PUBLIC_HOST` and the SFU's `ICE_ADVERTISE_IP` are an address
  it can see, not `127.0.0.1`.
  DM calls match `apple/App`: Start a call and Cancel the call (which also leaves) in a conversation's header, the
  ring card with Answer, Decline and the ringtone, and the toasts. `GrytConnectionService` is a self-managed
  `ConnectionService` under a `Gryt` phone account: calls the phone starts are placed through it, and a ring while the
  app is in the background is added as an incoming call until it expires. Its `CallStyle` notification rings with the
  same ringtone; its full-screen intent opens the ring over the lock screen without answering, and only the Answer
  button answers, with a per-ring token so another app's intent can't. Declining, hanging up and muting from the
  system go back to the app, and a route change doesn't touch mute. A DM call runs `CallService` as a phone-call
  foreground service too, so answering from the background can keep the mic. The app is frozen in the background
  unless a call keeps `CallService` running, so a ring reaches it only then until FCM pushes rings (GRYT-2592). New
  permissions: `MANAGE_OWN_CALLS`, `FOREGROUND_SERVICE_PHONE_CALL` and `USE_FULL_SCREEN_INTENT`, which Play only
  allows calling apps after a declaration; the notification permission is asked for after the microphone.
  You (step 16) matches `apple/App`: the owl in the card and the tab bar, the nickname that saves when the field is left
  (Done, Enter or another tab) and reaches every server, Privacy with the same toast, and the About links. Android has
  no UI test target, so it was checked on the emulator by hand through `adb` (rename, then the member list; privacy).
  Your identity, Your devices, Link a device and Link this device match `apple/App` too. The identity screen is
  `FLAG_SECURE` while it's on the You tab, so the words and what you type stay out of screenshots and the recents screen,
  and the words hide when you leave the tab. The copy is marked sensitive and cleared after a minute from the shell's
  scope, unless the clipboard has changed. `DeviceStorage` replaces a saved seed instead of refusing. Scanning uses
  CameraX and ML Kit's bundled barcode model, QR codes only, and asks for the camera when you tap Scan; refused, it
  points to Settings and typing still works. Approving asks for the screen lock first (`BiometricPrompt` with the
  device credential). Launch with `--es GRYT_DEV_RELAY <origin>` for a test relay. `ScanTest` (connected test) decodes
  a bundled link QR with the same reader and checks the refused-camera path. Checked through `adb` against the test
  relay and a C peer: linking a phone that already had a seed, approving a peer with and without a PIN, removing a
  device, and the wrong-words message. Restoring valid words wasn't driven on Android.
  Server settings (step 17) match `apple/App`: Server settings in the server menu, the overview and Invites, with the role
  to give picked from an action sheet. Checked through `adb` as an owner: create with a custom code, copy, revoke, Back
  and the system back.
  Moderation matches `apple/App`: the member sheet gains core's items once `member_actions` answers, the same
  disconnect, kick, ban and report sheets (the ban duration is an action sheet), and the Bans page. Checked through
  `adb` as an admin: banning a member for a day, the Bans page, Unban, and reporting the owner.
  Share (step 18): `MainActivity` takes `SEND` and `SEND_MULTIPLE` for text, images, video, audio and PDFs, as the
  React Native app's share target does, with the subject standing in when there's no text. The same "Share to" sheet
  lists each server's text channels and puts the text in the chosen channel's composer; files are listed but not sent
  yet. Checked with `adb shell am start -a android.intent.action.SEND`.
  Notifications (step 18): the same "Notifications from <server>?" ask as `apple/App`, kept per server. Turn on asks
  for `POST_NOTIFICATIONS` on Android 13 and later, gets the FCM token from `firebase-messaging` and sends
  `push_register`; a new token registers again, and `push_presence` follows `ON_START` and `ON_STOP`. The Firebase
  project and app id are the React Native app's, as string resources in place of the Google services plugin.
  `GrytMessaging` opens each data message's preview with `push_open` and posts it on the `messages` channel, as the
  React Native app does, and a tap opens the push's server and whatever `open` names. Debug builds take `--es
  GRYT_DEV_PUSH_RELAY <origin>` for a test relay and `--es GRYT_DEV_PUSH_TOKEN <token>` in place of FCM.
- Events reach both through `gryt_session_set_event_callback`, called on the session's thread. Swift yields them into the
  `AsyncStream`; the JNI shim attaches that thread to the JVM and calls back into `GrytSession`. Polling still works.
- Storage goes through `GrytStorage`: get, put and delete by key, plus get and put for the seed. The
  phone backs them with its own store, and the seed can go to the Keychain or the Keystore on its own.
  `gryt-session` keeps the seed, the server pins and the MLS state there. `tests/abi.c` runs the join on a store in C
  memory, checks the pin was saved and joins again with it, and checks a connect without a secret
  makes the seed once. Swift's `DeviceStorage` keeps the values as files under Application Support and the seed in
  the Keychain twice: a device-only copy it reads first, and one that iCloud Keychain carries to a new or restored
  iPhone (`chat.gryt.identity`/`seed` as hex, the item the React Native app uses). An unreadable copy is an error, never
  a new seed. iCloud backup gets the server pins and settings. DM state, the sign-in and the push ids stay on the phone.
  When the backed-up seed can’t be read, `get_seed` returns `GRYT_SEED_UNREACHABLE`, the session sends `backup_unreachable` and
  both apps show a screen for it. `seed_restore` and `seed_new` are the only ways past it.

## Questions for Sivert

1. **UI toolkit.** (a) SwiftUI and Compose, (b) GPUI, writing the Android backend, (c) keep React
   Native. Recommended: (a).
2. **Binding.** (a) A C ABI by hand with JSON commands and events, (b) UniFFI, (c) a typed C ABI
   by hand, one function per call. Recommended: (a).
3. **Where the runtime lives.** (a) A new headless crate that the desktop and the phones both use,
   (b) inside `gryt-core`, (c) a separate one for phones. Recommended: (a).
4. **React Native while the native app is built.** (a) Keeps shipping, moving onto the Rust core
   (steps 9 to 11), features stop at step 12, (b) frozen now, (c) keeps getting features until
   the cut-over. Recommended: (a).
5. **Platform order.** (a) iOS and Android in the same push per step, (b) iOS first all the way,
   (c) Android first. Recommended: (a).
6. **Calls when the app is closed.** (a) CallKit, ConnectionService and VoIP push in the native
   app, (b) in React Native now through two more modules, (c) keep ringing in the app only.
   Recommended: (a).
7. **Cut-over.** (a) Same store records, the native app reads the old app's data, (b) same
   records, everybody restores from their 24 words, (c) new store records. Recommended: (a).
8. **New Android dependencies.** (a) Compose and AndroidX, with a QR reader and video player
   written ourselves, (b) Compose and AndroidX plus ML Kit and Media3, (c) Views with no
   Compose. Recommended: (a).
