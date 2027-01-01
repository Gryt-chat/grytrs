# Phone upgrade: React Native app to the native apps

Work in progress. What the React Native app (Gryt-chat/mobile) keeps on the phone, what the native apps in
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

1. **Guest key scope (check first).** The React Native app derives each server's guest key under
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

## Upgrade test (not built yet)

Android, GitHub-hosted `ubuntu-latest` with KVM, no third-party action: `sdkmanager` for an emulator image, `avdmanager`,
`emulator -no-window`. Steps: build the RN app at a pinned mobile ref (expo prebuild + gradle, release signed with a
throwaway key made in the job), start a throwaway server, install, make an identity and join (Maestro, as mobile's
`phone-flows.yml` already downloads with a pinned checksum), read out the seed fingerprint and server list through
`adb`, build the native app with the same key and a higher versionCode, `adb install -r`, launch, and check the
fingerprint, servers and the member id on the server match.

iOS (Mac): same on a simulator: build the RN app for the simulator (as `phone-flows.yml`), install, join, then
`xcrun simctl install` the native build with the same bundle id over it, launch, and compare. Keychain items survive
an in-place install on the simulator; `simctl uninstall` would wipe them, so never uninstall between the two.
