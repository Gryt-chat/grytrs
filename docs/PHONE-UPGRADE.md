# Phone upgrade: React Native app to the native apps

What the React Native app (Gryt-chat/mobile) keeps on the phone, what the native apps in
`android/` and `apple/` take from it on the first run after the store update, and what's still missing.
Read from mobile `9fac5b1` and grytrs `041afe88b`.

## What the React Native app keeps

### Secure store (expo-secure-store)
Android: SharedPreferences file `SecureStore`, entries `key_v1-<key>`, each a JSON `{ct, iv, tlen, scheme}` sealed with
AES-GCM under the Keystore alias `AES/GCM/NoPadding:key_v1:keystoreUnauthenticated`.
iOS: generic-password items, service `app:no-auth` (or `app` before expo-secure-store 12), account = the key as UTF-8.

| Key | What | Source | Refetchable |
|---|---|---|---|
| `gryt.identity.seed` | the seed, hex, this device only | `src/identity/seed.ts:15,68-97` | only from the synced copy or the 24 words |
| `gryt.identity.importedKeys` | guest keys the seed can't derive, `{scope: {d,x,y}}` | `src/identity/importedKeys.ts:10,61` | no |
| `gryt.archive.key` | key for the SQLite archive (after first unlock) | `src/archive/localArchive.ts:14-24` | no; without it the archive and MLS state are unreadable |
| `gryt.token.{access,refresh,file}.<hex host>` | per-server join tokens | `src/connection/tokens.ts:10-12` | yes, by joining again with the seed |
| `gryt.account.{access,refresh,id}`, `gryt.account.pending-signin` | account (Keycloak) session | `src/account/tokens.ts:10-13` | by signing in again |

### Synced seed (`modules/synced-seed`)
- iOS: iCloud Keychain item, service `chat.gryt.identity`, account `seed`, synchronizable, hex.
- Android: Block Store key `chat.gryt.identity.seed`, hex.
The native apps use the same names (`apple/Sources/Gryt/DeviceStorage.swift:6,101-103`, `android/core/.../DeviceStorage.kt:237`).

### AsyncStorage (2.2.0)
Android: SQLite `databases/RKStorage`, table `catalystLocalStorage(key, value)`.
iOS: `Application Support/<bundle id>/RCTAsyncLocalStorage_V1/manifest.json`, values over 1024 chars in a file named by the key's MD5.

Can't be fetched again, or changes who you are:
| Key | What | Source |
|---|---|---|
| `servers`, `activeServer` | server list | `src/servers/store.tsx:48,117` |
| `serverPins` | server key pins, with `originKeyId` | `src/connection/pins.ts:9` |
| `peerDmKeyPins` | DM key pins | `src/connection/peerPins.ts` |
| `identity.linkedScopes` | scope each guest key derives under after linking from a desktop (`srv:<lineage>`), else the address | `src/identity/linkedScopes.ts:7,26` |
| `guestHistory` | scopes this phone has been a guest under | `src/identity/guestHistory.ts:8` |
| `identityClaims` | per-server yes/no on an account taking over the guest membership | `src/identity/identityClaims.ts:8` |
| `account.servers`, `account.servers.owner` | servers joined as the account, not as a guest | `src/account/accountServers.ts:8-9` |
| `gryt.account.certificate` | account certificate for the device key | `src/account/store.ts:24` |
| `auth-server` | custom issuer and identity service | `src/account/config.ts:18` |
| own member ids (`OWN_MEMBER_IDS_KEY`) | which member id a DM key belongs to | `src/identity/dmKeys.ts:23` |
| `gryt.pairing.knownDevices:*`, `gryt.pairing.linkedHere:*`, `gryt.pairing.deviceNotices` | linking state | `src/pairing/deviceNotices.ts` |
| `gryt.mls.removed:*`, `mlsSeenOnMls:*` | MLS bookkeeping | `src/mls/removedHere.ts`, `src/mls/seenOnMls.ts` |
| `profile`, `gryt:friends`, `gryt:notificationPrefs`, `gryt:push`, `gryt:installId` | profile, friends, push | various |

Settings only (losing them is an annoyance): `appearance`, `gryt:pushToTalk`, `gryt:userVolumes`, `gryt:voiceBitrateKbps`,
`gryt:pinnedConversations`, `gryt:hiddenConversations*`, `gryt:contactPrefs`, `gryt:contactKnowledge`, `gryt:contactFiltered`,
`gryt:dmTextInNotifications`, `gryt:suppressEveryone:*`, `gryt:trustedPictureHosts`, `gryt:recentReactions*`, `gryt.draft:*`,
`lastChannels`, `gryt.welcome`, `gryt.onboardingTour`, `gryt.ownerTour`, `share.recents`, `gryt:pushChoice`, `gryt:rustCore`.
Caches: `channelPage:*`, `derived:*`, details cache.

### SQLite archive (expo-sqlite)
`gryt-archive.db` (Android `files/SQLite/`, iOS `Documents/SQLite/`), WAL. Tables `meta`, `messages`, `mls`
(`src/archive/archiveDb.ts:47-61`). Rows are AES-256-GCM with the tag after the ciphertext, key `gryt.archive.key`,
AAD `mls:[scope,kind,id]` for MLS rows (`src/archive/mlsStateStore.ts`, `archiveKey.ts:67-86`).
MLS state is ts-mls records (device, key packages, groups) as JSON with `$bytes` base64url. This is the only copy of
decrypted DM history on the phone.

### Files
`Documents/profile/avatar-*.jpg` (`src/profile/deviceProfile.tsx:56`). Everything else is cache.

## What the native apps take today

On the first account only, once (`gryt.oldAppTaken`):
- Seed: `DeviceStorage.seed()` reads the old secure-store item when its own is missing, before the synced copy
  (`DeviceStorage.kt:98-105`, `DeviceStorage.swift:150-160`).
- `OldApp.carryOver` (`android/core/.../OldApp.kt`, `apple/Sources/Gryt/OldApp.swift`) reads 13 AsyncStorage keys and
  `gryt.identity.importedKeys`, and sends `old_app` to `gryt-session` (`crates/gryt-session/src/old_app.rs`), which fills
  in only what's missing: imported keys, server pins (re-keyed by server key), peer pins, profile, notification prefs,
  friends, push, install id. It returns servers, active server, welcome/tour, last channels, push to talk for the shell
  (`android/app/.../Servers.kt:1680`, `apple/App/Gryt/Servers.swift:1265`).
- Old data stays. It's only deleted by `OldApp.forget` / `DeviceStorage.erase()` when the person removes the account
  (`Accounts.kt:92`, `Accounts.swift:70`).

## Gaps found so far

Gaps 1 to 3 were fixed in #1078, and the history half of gap 4 in #1081. The upgrade test found 7 and 8.

1. **Guest key scope.** The React Native app derives each server's guest key under
   `linkedScopes[host] ?? host` (`src/identity/localIdentity.ts:14`). `gryt-session` derives under `srv:<originKeyId>`
   whenever pins name an origin for the host, else the host (`gryt-core/src/seed.rs:117`, `session.rs:734`). The import
   copies `serverPins` with `originKeyId`. If those differ, the native app signs in to each server as a new guest. Needs a
   test: same seed, same pins, compare the key the RN app joins with to `identity_scope()` after import. If it differs,
   the import has to record the old scope per host (an override in gryt-session, like linkedScopes) instead of changing
   the derivation for everyone.
2. `identity.linkedScopes` isn't carried. Same consequence for phones linked from a desktop.
3. `account.servers`, `identityClaims`, `gryt.account.certificate`, `auth-server` aren't carried. Account-tier servers and
   custom identity services need checking: at best it's a sign-in again, at worst a guest join where the account was.
4. Archive and MLS: not carried. ts-mls state can't be loaded by OpenMLS, so the native app joins MLS as a new device on
   each server (as after the Electron handover). It then needs adding to each DM by another of the person's devices, and
   the phone's old history is lost unless the import decrypts `messages` with `gryt.archive.key` and stores them as
   history records. The old device should also be retired so it doesn't count against the five-device limit.
5. Settings not carried: appearance, volumes, pinned/hidden DMs, contact prefs, drafts, avatar file.
6. **Build numbers.** Android native `versionCode = 1`, `versionName = "0.1"` (`android/app/build.gradle.kts:13-14`); the
   RN app's next is 131 (last store build 130). iOS native `CURRENT_PROJECT_VERSION = 1`, `MARKETING_VERSION = 0.1.0`
   (`apple/App/Gryt.xcodeproj/project.pbxproj:521,534`); the RN app is at 0.1.1, next build 150 (last 149). Both stores
   refuse these. Also the Android debug build has `applicationIdSuffix = ".native"`, so it can't install over the RN app.
   The native release has to be signed with the same upload key as the RN app (Play App Signing then re-signs it).
7. **DM key binding signer.** Found by the upgrade test. The React Native app signs its DM key binding with
   `deriveLocalKeyPair(seed, dmScope)` (`src/identity/dmKeys.ts`, `dmKeyBindingFor`), and signs in with the guest key it
   keeps for the server, which is a different key. The native app takes that guest key over (#1078) and signs both with
   it (`storage::identity_for` in `crates/gryt-session/src/storage.rs`, used by `open` in `mls_dm.rs`). The DM key inside
   is the same, so the seed came over. But the server sees a binding from another identity and answers `other_identity`
   (`src/socket/handlers/dmKeys.ts` in Gryt-chat/server). The native app then tries the account proof, which a guest
   doesn't have, so the server keeps the old binding. When the app has no MLS state for that server yet, `mls_dm.rs` stops
   there and every DM it sends fails with `other_identity`. In the test, the old conversation shows "Can't send yet. This
   phone isn't set up for end-to-end encryption here." on the first start, and the server gets no new DM on any start.
8. **Notification answers.** The React Native app keeps each server's "Turn on" or "Not now" in `gryt:pushChoice`
   (`src/notify/pushChoice.ts`). `OldApp.carryOver` doesn't read that key, so the native app asks again for every server.

## Upgrade test

"Upgrade test passed" in the release workflows stands for this test. On Android it runs in CI. On iOS it's done by hand
on the Mac for now, as below.

### Android: `.github/workflows/phone-upgrade.yml`

It runs on pull requests that touch `android/`, `gryt-session`, `gryt-ffi` or `gryt-core`, and by hand from the
Actions tab.

**What it builds.** The React Native app from Gryt-chat/mobile at `MOBILE_REF`, as a release APK for x86_64. And this
repo's app with `assembleRelease`, so it's `chat.gryt.mobile` with no `.native` suffix, with a versionCode of 1,000,000
plus minutes like `android.yml`, and only the x86_64 library (`GRYT_ANDROID_TARGETS`). The job makes a throwaway key
with `keytool` and signs both with it, then checks they carry the same certificate, are both `chat.gryt.mobile`, and
that the native versionCode is higher.

**What the old app does first.** Two Gryt servers start from Gryt-chat/server at `SERVER_REF`, and an API 35
`google_apis` emulator boots with `sdkmanager`, `avdmanager` and `emulator`, with no third-party actions. Everything the
old app leaves behind is written by the real React Native build, driven by Maestro:

1. A first identity joins server A and is then wiped, so the phone has somebody to write to. The job lets that
   member take DMs from anyone, in the server's database.
2. The phone's own identity joins server A, sends that member a DM, and joins server B. It answers "Not now" to
   notifications on both.
3. The app is stopped, and the job reads its server list and files, and each server's members, roles and DM key
   bindings.

**The update.** `adb install -r`, never uninstalling first. Then one of four first starts, each its own job:

- `plain`: it starts.
- `killed`: it's killed two seconds into its first start, then started again.
- `offline`: airplane mode and no route to the servers for the first 30 seconds.
- `server-down`: server B is off for the first 30 seconds.

**The checks.** The same checks run after the update, after a restart and after a second restart, and fail when:

- a server has a member it didn't have before or lost one, or a member's role changed. A new member means the phone
  joined as somebody new.
- no member the server already had connects again after the start
- the native app doesn't send a DM key binding for the phone's member on each server, or the DM key or scope in it
  differs from the old app's. The DM key comes from the seed, so a different one means a different seed. The server
  logs every `dm:key:publish`, refused or not, so this works even when the server turns the binding down.
- the server kept the old app's binding and refused the native app's, which happens when the two are signed by
  different keys
- the native app's server list (`gryt.servers`), their order or their names differ from the old app's
- the DM isn't in the native app, is there twice, isn't in the conversation with the person it went to, or doesn't
  show the phone as its sender
- the phone can't write a new DM in that conversation, or the server doesn't get it
- the native app asks about notifications for a server the old app already had an answer for
- the old app's secure store file or the rows in its databases changed. A write that leaves the same rows is only a
  warning.
- `gryt.oldAppTaken` or `gryt.oldMessagesTaken` isn't set, logcat says the old app's data or messages couldn't be
  read, or an app crashed

`google_apis` images let `adb root` read both apps' files, so nothing is added to the app for this. Logcat, the server
logs and databases, screenshots and both snapshots are kept as a `phone-upgrade-<scenario>` artifact.

Bumping the React Native app or the server is one line each, `MOBILE_REF` and `SERVER_REF`. Keep `MOBILE_REF` at what's
on Play, since that's what phones upgrade from.

**Not covered in CI:**

- Accounts: signing in, staying signed in, account-tier servers and the identity service being down. There's no
  identity service in the job.
- DMs coming in after the update. The other person is wiped before the update, so nobody is left to write back. A
  second live client next to the emulator would cover it.
- Server pictures, and notifications reaching the phone. The build has no Firebase config.
- A phone linked from a desktop.

### iOS: by hand on the Mac, for now

The same test on a simulator. Keychain items survive an install over an app with the same bundle id on the simulator.
`simctl uninstall` deletes them, so never uninstall between the two.

1. Start two throwaway servers on loopback ports 5077 and 5078 with an open join policy, as `scripts/phone-upgrade/run.sh
   server-new` does.
2. Build the React Native app for the simulator from mobile at `MOBILE_REF`, as `phone-flows.yml` in Gryt-chat/mobile
   does (`expo prebuild`, `pod install`, `xcodebuild -configuration Release`). Bundle id `chat.gryt.app`.
3. Boot a fresh simulator and `xcrun simctl install` the app. Run the Maestro flows in `scripts/phone-upgrade/` with
   `appId` set to `chat.gryt.app`, in the order `run.sh old-app` runs them. Don't use `clearState` or `clearKeychain`
   after the phone's own identity has joined.
4. Save each server's `users` and `roles` tables, and the app's `servers` from
   `$(xcrun simctl get_app_container booted chat.gryt.app data)/Library/Application Support/chat.gryt.app/RCTAsyncLocalStorage_V1/manifest.json`.
5. Build the native app for the simulator with bundle id `chat.gryt.app` and a build number above the React Native
   one. `xcrun simctl terminate booted chat.gryt.app`, then `xcrun simctl install booted <Gryt.app>` over it.
6. Start it, and check what the Android job checks, three times, with a `simctl terminate` and a fresh start between.
   `check.py wait` works as it is. `before` and `after` read the Android apps' files, so on iOS compare the servers'
   members, roles and DM key bindings by hand, or add an iOS reader to `check.py`.
7. Do it again for the killed, offline and server-down starts.

A `macos` CI job can follow the same steps once it's worth the runner time.
