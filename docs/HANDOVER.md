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
| The same fingerprint, in any account | The same steps as a full import. GrytRS writes nothing if an earlier import into that account finished, and takes the import up again if it didn't |
| Another identity | Asks whether to add its identity to GrytRS as a second account. Yes: full import with `newAccount`. No: Electron stops there with `needs_second_account` and starts nothing |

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

GrytRS takes from `global` the `theme.*` keys, notification and contact settings, pinned DMs, server scheme overrides, guest history and claims, the welcome flag and the words-unsaved flag, all into `local-storage.json`. The identity service follows Electron: the envelope's `account` when it has one, otherwise `gryt_custom_auth` and `gryt_custom_identity` from `global`, and the default when those are missing. An account that already has a saved sign-in keeps its own, because that sign-in refreshes against it. It reads the `serverIdentity*` keys as its server pins. From `user` it takes the audio, sound, hotkey and per-person volume settings into `user-store.json`. The microphone and speaker start at the default, because Chromium's device ids don't match the system's. Everything else is left behind.

## GrytRS to Electron

| `t` | Fields | Meaning |
|---|---|---|
| `hello` | `protocol`, `version` | Sent at start, before reading anything |
| `saved` | `case` (`fresh`, `same` or `added`) | What was written. `same` wrote nothing |
| `signIn` | `userCode`, `binding` | Approve this device code with your account session through `gryt-pairing/approve`, as the approving side of linking does |
| `device` | `host`, `deviceId` | GrytRS's new MLS device on that server is ready. Add it to every DM there |
| `full` | `host` | That server already has as many of this person's devices as it allows. It shows as `signedIn: false` in `confirmed`, so Electron keeps its device and stays installed. The person frees a device there and runs the move again |
| `confirmed` | `servers` (`host`, `signedIn`), `history` (records stored) | GrytRS saved everything and signed in. `signedIn` is true only where its device started and all the history for that server was stored |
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
9. Electron uninstalls only when every server says `signedIn` and it added GrytRS's device to every DM on each of them. Otherwise it stays installed and says which servers are missing. If both hold, it retires its own MLS device on every server, sends `retired` for each, then `done`, and quits.
10. GrytRS waits for Electron's `pid` to exit and does what's below.

GrytRS answers `same` only when every server in the envelope was part of an earlier import into the account with this identity that finished (Electron sent `done`), and that account still has it. A server both apps joined since then makes it a full run again, so its older history comes over. Then it skips steps 4 and 5, starts with that account and does steps 6 to 8 as usual, so Electron gets a `device` or `full` line for every server. Otherwise it answers `fresh` or `added` and runs the whole import into that account. Every write only fills in what's missing. Keys the account imported before stay, and win over Electron's for the same scope. A message GrytRS already has keeps GrytRS's copy.

A GrytRS that's already running is asked to quit first in every case. The import stops with `timeout` if it's still running after about five seconds, or up to about 25 on Windows.

If stdin closes or a step takes too long before `confirmed`, GrytRS sends `failed` and Electron carries on as before. A run that stopped before step 4 left nothing behind in GrytRS. One that stopped after it is taken up again by the next run, since it never finished.

## After the handover

GrytRS does this only after `done`. If stdin closes without it, Electron stays installed.

- Runs Electron's uninstaller quietly. On Windows that's the `QuietUninstallString` under the `Gryt Chat` uninstall key, which keeps Electron's data folder. On macOS it moves `Gryt Chat.app` to the Trash, or asks the person to when it can't.
- Registers `gryt://` for GrytRS again.
- Deletes Electron's data folder 7 days later, but only if Electron isn't installed again by then.
