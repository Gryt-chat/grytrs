# Handover from the Electron app

How the Electron app moves someone onto GrytRS on the same computer, without linking a device and without the 24 words. The types are in `crates/gryt-core/src/handover.rs`.

## Commands

`GrytRS --handover-status` prints one line and exits. It never opens a window or makes a seed.

```json
{"version":"1.0.12","handoverProtocol":1,"hasIdentity":true,"personKeyFingerprint":"<thumbprint>","otherAccounts":["<thumbprint>"]}
```

- `hasIdentity` is true when the account in use has a seed and has joined a server or signed in. A seed that was made on first launch and never used doesn't count. On a Mac, a seed in iCloud Keychain always counts, because it's the phone's, and so does an iCloud Keychain item that can't be read. So a different one there is the `Another identity` case. The import never writes to iCloud Keychain, since an item that hasn't synced yet looks the same as no item. The imported seed stays on this Mac, and GrytRS keeps using it even if the phone's seed syncs in later. After an import the Mac keeps its seed out of iCloud Keychain for good, so it never refreshes an iCloud backup of it.
- `personKeyFingerprint` is the RFC 7638 thumbprint of the P-256 key the seed derives for the scope `gryt:account-cert`. It's public, since the key book lists it. It's null with no seed.
- `otherAccounts` has the same thumbprint for the other accounts on this computer that have a seed.

Electron computes the same thumbprint from its own seed, so the two can tell the cases below apart without a secret crossing.

`GrytRS --import-from-electron` starts GrytRS and runs the handover over its stdin and stdout.

`GrytRS --after-electron <pid>` waits for that process to exit, then cleans up after Electron (see [After the handover](#after-the-handover)) and starts GrytRS.

## Cases

| GrytRS has | Electron does |
|---|---|
| No identity | Full import |
| The same fingerprint, in any account | Imports nothing. Retires its own MLS device on every server, then runs `--after-electron` and quits |
| Another identity | Asks whether to add its identity to GrytRS as a second account. Yes: full import with `newAccount`. No: same as the row above |

## Framing

One JSON object per line, UTF-8, ending in `\n`, both ways. A line is at most 4 MiB. Every message has a `t`. A message with a `t` the reader doesn't know is ignored. While importing, GrytRS's log goes to stderr, so stdout carries only these lines.

## Electron to GrytRS

| `t` | Fields | When |
|---|---|---|
| `hello` | `protocol` (1), `app` (Electron's version), `pid`, `newAccount` | First |
| `envelope` | `envelope`, `global`, `user` | After `hello` |
| `history` | `records` | After every `device`, any number of times, at most 1000 records each |
| `historyEnd` | | After the last `history` |
| `retired` | `host` | Electron removed its own MLS device there |
| `done` | | Electron retired its devices and is about to quit |

- `envelope` is the pairing envelope exactly as `@gryt/crypto` encodes it for linking (`v`, `seed`, `keys`, `account`, `servers`, `pins`, `from`), without `history`. `keys` holds only what the seed can't derive.
- `global` is `gryt-global.json`: localStorage's keys, values as strings. Electron leaves out `accessToken_*`, `refreshToken_*`, `fileToken_*` and `gryt_electron_tokens`.
- `user` is `users/<id>.json` for the user in use.
- `records` are history records in the linking history format (`scope`, `conversationId`, `messageId`, `sentAt`, `message`), read from Electron's archive.

GrytRS takes from `global` the `theme.*` keys, notification and contact settings, pinned DMs, server scheme overrides, guest history and claims, the welcome flag and the words-unsaved flag, all into `local-storage.json`. The identity service always follows Electron: the envelope's `account` when it has one, otherwise `gryt_custom_auth` and `gryt_custom_identity` from `global`, and the default when those are missing. It reads the `serverIdentity*` keys as its server pins. From `user` it takes the audio, sound, hotkey and per-person volume settings into `user-store.json`. The microphone and speaker start at the default, because Chromium's device ids don't match the system's. Everything else is left behind.

## GrytRS to Electron

| `t` | Fields | Meaning |
|---|---|---|
| `hello` | `protocol`, `version` | Sent at start, before reading anything |
| `saved` | `case` (`fresh`, `same` or `added`) | What was written. `same` wrote nothing |
| `signIn` | `userCode`, `binding` | Approve this device code with your account session through `gryt-pairing/approve`, as the approving side of linking does |
| `device` | `host`, `deviceId` | GrytRS's new MLS device on that server is ready. Add it to every DM there |
| `full` | `host` | That server already has five of this person's devices. Retire yours there and send `retired` |
| `confirmed` | `servers` (`host`, `signedIn`), `history` (records stored) | GrytRS saved everything and signed in |
| `failed` | `reason` | Nothing more happens. Electron keeps its device and stays installed |

`reason` is one of `newer_protocol`, `bad_envelope`, `other_identity`, `storage`, `sign_in_failed`, `timeout` or `closed`.

## Order

1. Electron waits until it isn't in a call, its send queue is empty and no MLS commit is pending.
2. Electron installs GrytRS if it's missing or too old, checks its update signature and runs `--handover-status`.
3. Electron starts `--import-from-electron` with piped stdio and sends `hello` and `envelope`.
4. GrytRS checks all of it before writing anything. Server pins go first so the scopes come out right. Then the seed, the keys, servers, peer pins and settings. It fills in only what it doesn't have yet, so running it again after a failure changes nothing it already took. It answers `saved`.
5. With an account, GrytRS starts its own device sign-in and sends `signIn`. Electron approves it. GrytRS never gets Electron's tokens.
6. GrytRS joins each server with the imported identity and sends `device` for each, or `full`.
7. Electron adds each device to every DM on that server while it's still a member, then sends its history.
8. GrytRS stores the history and sends `confirmed`.
9. Electron uninstalls only when every server says `signedIn`. It retires its own MLS device on every server, sends `retired` for each, then `done`, and quits.
10. GrytRS waits for Electron's `pid` to exit and does what's below.

When GrytRS already has this identity (`same`), it skips steps 4 to 8 and sends `confirmed` right after `saved`. A server it hasn't joined says `signedIn: false`, so Electron stays until GrytRS has joined it too.

If stdin closes or a step takes too long before `confirmed`, GrytRS sends `failed` and Electron carries on as before. A run that stopped before step 4 left nothing behind in GrytRS.

## After the handover

GrytRS does this only after `done`. If stdin closes without it, Electron stays installed.

- Runs Electron's uninstaller quietly. On Windows that's the `QuietUninstallString` under the `Gryt Chat` uninstall key, which keeps Electron's data folder. On macOS it moves `Gryt Chat.app` to the Trash, or asks the person to when it can't.
- Registers `gryt://` for GrytRS again.
- Deletes Electron's data folder 7 days later, but only if Electron isn't installed again by then.
