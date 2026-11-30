# What goes in gryt-core, gryt-session and the apps

The desktop (macOS, Windows, Linux) and the phones (iOS and Android, through `gryt-ffi`) run the same
Rust core, so the two apps can't drift apart in how they do things. It's the Rust side of the
superproject's rule for `packages/core`: before writing something in one app, check whether the
other already does it.

## The crates

- **`gryt-core`**: logic and data. Identity, the protocol, the join handshake as a state machine,
  MLS, pairing, permissions, unread counts, parsing, the copy people read, and maths on sizes in
  plain numbers. Mostly pure functions.
- **`gryt-session`**: the runtime with no UI. It keeps servers connected, reconnects, and applies
  socket events to each server's `ServerState`. Commands go in, state changes come out.
- **`gryt-ffi`**: the C ABI the phones call. JSON commands in, JSON events out, over `gryt-session`.
- **App crates** (`gryt-desktop` now, Swift and Kotlin over `gryt-ffi` later): drawing, widgets,
  icons, animation, windows, menus, and the OS around them (Keychain, notifications, the tray,
  screen capture, codecs, file locations).

## Rules

1. No UI toolkit and no platform UI in `gryt-core`, `gryt-session` or `gryt-ffi`. That rules out
   `gpui`, AppKit, UIKit, the `windows` crate's `UI` features, GTK, winit and wgpu. `scripts/check-core-deps.sh`
   fails CI when one shows up in their dependency tree for any target. Run it before adding a
   dependency to them.
2. If both apps would otherwise write it, it goes in `gryt-core`. That includes wording, rules,
   limits and layout maths.
3. Pure functions and plain data go in `gryt-core`. Anything that holds connections, tasks or a
   server's state from one event to the next goes in `gryt-session`.
4. What the OS provides (storage, the seed, push tokens, locale date formats) comes in from the app
   through a callback. `cfg(target_os)` is fine for OS plumbing such as network interfaces, never
   for UI.
5. A type from the toolkit (a colour, an icon, a style) stays in the app. When a module has one,
   split it off and leave it behind, as `format_icon` and `emoji_group_icon` were.
6. Moving code out of an app: one area per PR, the code unchanged, the app's tests green after it.

`scripts/phone-targets.sh` builds `gryt-core` and `gryt-session` for the phone targets and runs
their tests on a simulator and an emulator (MOBILE.md).

## @gryt/core in Rust

Every module in `packages/core/src` on main, and where it lives here.

| `@gryt/core` | `gryt-core` |
|---|---|
| `account/keyBook.ts` | `key_book.rs` |
| `conversations/title.ts` | `dm.rs` (`conversation_title`) |
| `import/discordImportJob.ts` | `discord_import_job.rs` |
| `import/discordPackage.ts` | `discord_package.rs` |
| `import/unzip.ts` | `zip.rs` |
| `links/logos.ts` | `link_logos.rs` |
| `links/preview.ts` | `links.rs` |
| `links/providers.ts` | `links.rs`, `link_providers.rs` |
| `members/groups.ts` | `member_groups.rs` |
| `mls/content.ts` | `dm_archive.rs` |
| `mls/dmDriver.ts` | `mls_driver.rs`, `mls.rs` |
| `mls/interfaces.ts` | `mls_driver.rs` |
| `mls/pins.ts` | `member_keys.rs`, `peer_pins.rs` |
| `mls/reactions.ts` | `dm_archive.rs` (`apply_reaction`) |
| `mls/reencrypt.ts` | `reencrypt.rs`, its wording in `dm_info.rs` |
| `pairing/approver.ts` | `pairing_approver.rs` |
| `pairing/channel.ts` | `pairing_relay.rs` |
| `pairing/historyReceiver.ts` | `pairing_history.rs` (`Receiver`) |
| `pairing/historySender.ts` | `pairing_history.rs` (`Sender`, `tail`) |
| `pairing/historySnapshot.ts` | `history_chunks.rs` (`plan`) |
| `pairing/historyStore.ts` | `pairing_history.rs` |
| `pairing/interfaces.ts` | `pairing_new_device.rs`, `pairing_approver.rs`, `pairing_history.rs` |
| `pairing/newDevice.ts` | `pairing_new_device.rs` |
| `pairing/relayClient.ts` | `pairing_relay.rs` |
| `pairing/serverHistory.ts` | `pairing_history.rs` (`ServerStore`) |
| `permissions/channelRules.ts` | `scope.rs` |
| `permissions/folderRules.ts` | `scope.rs` |
| `profile/randomName.ts` | `random_name.rs` |
| `qr/qrArt.ts` | `qr.rs` (`art`, `art_of`, `svg`) |
| `reports/report.ts` | `bug_report.rs` |
| `servers/address.ts` | `add_server.rs`, `invites.rs` |
| `servers/joinBinding.ts` | `challenge_host.rs` |
| `terms/termsAgreement.ts` | `terms.rs`. The gate that stores the agreement is `gryt-desktop`'s `terms.rs` |
| `webrtc/senderStreamId.ts` | none. It isn't needed once WebRTC is gone |

## @gryt/crypto in Rust

Every export of `packages/crypto/src` on main, and its `gryt-core` side. `scripts/crypto-parity/run.sh`
runs the TS exports against them on generated inputs, both ways: what one side seals the other opens,
and keys, codes and errors come out the same. Where TS throws and Rust has an `Option`, `None` is the throw.

| `@gryt/crypto` | `gryt-core` |
|---|---|
| `attachments`: `SEALED_ATTACHMENT_TYPE`, `SealedAttachmentKey`, `sealAttachment`, `openAttachment` | `sealed_attachment.rs`: the same names, `seal`, `open` |
| `base64`: `base64Url`, `base64UrlDecode` | `identity::b64url`, `server_pins::base64url_decode` |
| `comparison-code`: `COMPARISON_CODE_DIGITS`, `ComparisonSide`, `comparisonCode` | `comparison_code.rs`: `DIGITS`, `Side`, `comparison_code` |
| `conversation-encryption`: `ConversationMember`, `SealDecision`, `decideSealing`, `sealForConversation`, `openForConversation` | `sealed_message.rs`: `SealDecision`, `decide_sealing`, `seal` then `serde_json::to_string`, `open` |
| `crockford`: `CROCKFORD_ALPHABET`, `normalizeCrockford`, `crockfordEncode`, `crockfordDecode` | `pairing_crypto.rs`: `CROCKFORD` (private), `normalize_crockford`, `crockford_encode`, `crockford_decode` |
| `device-name`: `DEVICE_NAME_MAX_BYTES`, `sealDeviceName`, `openDeviceName` | `device_name.rs`: `MAX_BYTES` (private), `seal` and `seal_with_nonce`, `open` |
| `dm-key-binding`: `VerifiedDmKeyBinding`, `signDmKeyBinding`, `verifyDmKeyBinding`, `es256Valid` | `dm_binding.rs`: `Verified`, `sign`, `verify`, `es256_valid` |
| `dm-key-binding`: `P256Verify`, `setBindingSignatureVerifier` | None needed. They hand the check to a phone's native P-256, and Rust is native |
| `dm-keys`: `DmKeyPair`, `deriveDmKeyPair`, `dmPublicKey`, `dmSharedSecret` | `seed.rs`: `DmKeyPair`, `dm_key_pair`, its `public_key`, `dm_shared_secret` |
| `dm-preview`: `DmPreview`, `generateDmPreviewKeyPair`, `sealDmPreview`, `openDmPreview`, `signDmPreviewKey`, `verifyDmPreviewKey` | `dm_preview.rs`: `DmPreview`, `generate_key_pair`, `seal` and `seal_with`, `open`, `sign_key`, `verify_key` |
| `history-chunks`: `HISTORY_KEY_BYTES`, `HISTORY_CHUNK_MAX_RECORDS`, `HISTORY_CHUNK_MAX_BYTES`, `HISTORY_CHUNK_MAX_RAW_BYTES`, `HistoryRecord`, `HistoryChunkEntry`, `HistoryManifest`, `generateHistoryKey`, `planHistoryChunks`, `sealHistoryChunk`, `openHistoryChunk`, `parseHistoryChunkEntry`, `parseHistoryManifest` | `history_chunks.rs`: `KEY_BYTES`, `MAX_RECORDS`, `MAX_BYTES`, `MAX_RAW_BYTES`, `Record`, `Entry`, `Manifest`, `new_key`, `plan`, `seal`, `open`, `parse_entry`, `parse_manifest` |
| `identity-backup`: `IdentityBackupEntry`, `IdentityBackup`, `ParsedIdentityBackup`, `parseIdentityBackup`, `isIdentityBackupEntry` | `identity_backup.rs`: `Parsed`, `parse`. `pairing_envelope::read_key` is `isIdentityBackupEntry` |
| `member-keys`: `MemberKeyState`, `evaluateMemberKeys` | `member_keys.rs`: `MemberKeyState`, `evaluate` |
| `message-keys`: `SEALED_MESSAGE_TYPE`, `WrappedKey`, `SealedMessage`, `SealedFileKey`, `OpenedMessage`, `Recipient`, `sealMessage`, `openMessage` | `sealed_message.rs`: the same names, `Opened`, `seal`, `open` |
| `mls-authentication`: `TrustPersonKey`, `deviceCertificateOf`, `createMlsAuthenticationService` | `device_certificate.rs`: `read`, `credential_trusted`. `Mls::new` takes the trust closure |
| `mls-device-certificate`: `MAX_DEVICE_NAME_BYTES`, `DeviceCertificate`, `signDeviceCertificate`, `readDeviceCertificate` | `device_certificate.rs`: the same names, `sign`, `read` |
| `mls-device-certificate`: `generateDeviceSignatureKeyPair`, `generateDeviceId` | `mls::MlsDevice::create` |
| `mls-person-key`: `PersonKeyPair`, `VerifiedPersonKeyBinding`, `derivePersonKeyPair`, `signPersonKeyBinding`, `verifyPersonKeyBinding` | `person_key.rs`: `PersonKeyPair`, `Verified`, `derive`, `sign_binding`, `verify_binding` |
| `mls-group`: `MlsDevice`, `createMlsDevice`, `MlsTrust`, `MlsGroupState`, `MLS_KEY_PACKAGE_LIFETIME`, `MLS_KEY_PACKAGE_BACKDATE`, `generateMlsKeyPackage`, `readMlsKeyPackage`, `createMlsGroup`, `mlsWelcomeRefs`, `joinMlsGroup`, `MlsCommit`, `addMlsMembers`, `removeMlsMembers`, `updateMlsLeaf`, `encryptMlsMessage`, `MlsProcessed`, `processMlsMessage`, `decryptMlsMessage`, `mlsGroupInfoForJoining`, `mlsGroupInfoDeviceIds`, `joinMlsGroupExternally`, `mlsGroupMembers` | `mls.rs` on OpenMLS: `MlsDevice`, `MlsDevice::create`, `Mls::new`, `MlsGroup`, `KEY_PACKAGE_LIFETIME`, `KEY_PACKAGE_BACKDATE`, `new_key_package`, `read_key_package`, `create_group`, `welcome_refs`, `join`, `Commit`, `add`, `remove`, `update`, `encrypt`, `Processed`, `process` (for both), `group_info_for_joining`, `group_info_device_ids`, `join_external`, `members` |
| `mls-group`: `mlsGroupInfo`, `inspectMlsMessage`, `encodeMlsGroupState`, `decodeMlsGroupState`, `forgetMlsSecrets` | OpenMLS's `group_id` and `epoch`; `gryt-server`'s `mls_wire::parse_group_message`; `mls_store.rs`; OpenMLS deletes used secrets itself |
| `mls-provider`: `MLS_CIPHERSUITE`, `mlsCiphersuite`, `grytMlsCryptoProvider`, `ed25519Valid`, `Ed25519Verify`, `setMlsSignatureVerifier` | `mls::CIPHERSUITE` and `openmls_rust_crypto`. Ed25519 checks are ed25519-dalek's `verify_strict` |
| `pairing`: `PAIRING_KEY_BYTES`, `PAIRING_SESSION_ID_BYTES`, `PairingKey`, `createPairingKey`, `pairingCommitment`, `PairingSession`, `NewDeviceSessionInput`, `startNewDeviceSession`, `ApproverSessionInput`, `startApproverSession`, `PairingQr`, `ParsedPairingQr`, `formatPairingQr`, `parsePairingQr`, `formatPairingCode`, `parsePairingCode`, `decodePairingSessionId`, `encodePairingSessionId` | `pairing_crypto.rs`: `KEY_BYTES`, `SESSION_ID_BYTES`, `PairingKey`, `PairingKey::from_bytes`, `commitment`, `Session`, `start_new_device` and `start_approver` (their arguments), `Qr`, `QrRefusal`, `format_qr`, `parse_qr`, `format_code`, `parse_code`, `crockford_decode` and `crockford_encode` with 16 bytes |
| `pairing`: `PAIRING_CODE_LENGTH`, `PAIRING_CODE_BITS`, `generatePairingCode` | `CODE_BYTES` (private). Nothing makes codes here: only the TS test fakes call `generatePairingCode` |
| `pairing-emoji`: `PairingEmoji`, `PAIRING_EMOJI` | `pairing_crypto::EMOJI` |
| `pairing-envelope`: `PAIRING_ENVELOPE_VERSION`, `PAIRING_ENVELOPE_MAX_BYTES`, `PairingAccount`, `PairingServer`, `PairingPin`, `PairingHistory`, `PairingEnvelope`, `decodePairingEnvelope`, `encodePairingEnvelope` | `pairing_envelope.rs`: `VERSION`, `MAX_BYTES`, `Account`, `Server`, pins as JSON, `History`, `Envelope`, `decode`, `encode` |
| `peer-keys`: `PeerPinStore`, `PEER_PINS_KEY`, `PeerPin`, `PeerKeyDecision`, `PersonKeyDecision`, `listPeerPins`, `getPeerPin`, `pinPeerKey`, `markPeerCompared`, `forgetPeerPin`, `forgetPeerPinsForScope`, `evaluatePeerKey`, `evaluatePersonKey`, `pinPersonKey`, `trustPinnedPersonKeys` | `peer_pins.rs`: `Pins` (the store is the app's; desktop keeps `peer-pins.json`), `PeerPin`, `Decision`, `PersonDecision`, the map itself, `get`, `pin_peer_key`, `mark_compared`, `forget`, `forget_scope`, `evaluate`, `evaluate_person`, `pin_person_key`, `trusts_person_key` |
| `scope`: `IdentityScope`, `asIdentityScope` | A plain `&str` |
| `thumbprint`: `jwkThumbprint` | `identity::jwk_thumbprint`, and `PublicJwk::thumbprint` for a key |
| `seed-words`: `SEED_BYTES`, `BACKUP_WORDS`, `assertUsableSeed`, `seedToWords`, `wordsToSeed` | `seed.rs`: the same names in snake case |

The MLS groups aren't in the parity script. `tests/mls_matches_gryt.rs` runs them live against ts-mls,
and `scripts/mls-interop.mjs` runs the web client against a Rust server. Two Ed25519 edge cases still
differ (GRYT-2534): `verifyDmPreviewKey` accepts a small-order key, and noble's cofactored check
accepts a signature with torsion in R that `verify_strict` refuses. The script lists them as known.

## Still in gryt-desktop

Logic with no UI that both apps need, not moved yet:

- **The rest of the event handler.** `spawn_session` in `main.rs` is about 650 lines. Nearly
  every event now changes `ServerState` through a method (GRYT-2495), and gryt-ffi's event path
  calls the same methods. That includes the sidebar and scope picker, picking a channel after
  `Channels`, a message and whether it notifies, typing, emoji jobs, search answers,
  `UserReplaced`, the report-a-person answers, server notices, `Reachable` and the voice and
  call events. The friend store is `gryt-session`'s `friends.rs`. Still changing `Shared`
  directly: the storage tab (`StorageOverview`, `StoragePurged`, `StorageFiles`,
  `StorageDeleted`, `StorageError`), `Blocks`, `VersionStatus`, `ProfileError`, `Stale`,
  `Undecodable`, `IdentityRefused` and what `Ready` sets outside `apply_ready_info`. The DM list
  arms belong to GRYT-2490. Webhooks change in `apply_webhook_answer`, from HTTP answers rather
  than events. What stays in the desktop around the moved methods is UI: toasts, timers, which
  panel or dialog is open, sounds and OS notifications, the last channel per server, and the
  server-mute toast's time, which needs the locale callback below.
- **Dates and times.** `message_time`, `day_label`, `mute_lifts_at`, `short_month_date` and
  `compact_clock` in `main.rs`. The wording belongs in core, but the date format comes from
  `locale_mac.rs`, so it needs a locale callback from the app first.
- **The markdown inline parser.** `markdown.rs` parses and styles in one pass with GPUI's
  `HighlightStyle`. Split the marks from the styles, then the parser joins `md_blocks.rs`.
- **Custom emoji.** `custom_emoji.rs`: `Custom`, `escape`, `valid_name`, `filter` and reading the
  `/api/emojis` list. Fetching and caching pictures stays.
- **Link previews.** `previews.rs` fetches and retries with core's `preview_retry`. The fetch
  loop and its cache go to `gryt-session`.
- **Call stats.** `call_stats.rs` samples the call timeline from global state. It belongs with
  the call in `gryt-session`.
- **Guest claims.** `guest_claim.rs` decides when to offer claiming a guest identity, over
  `Shared`.
- **Avatar uploads.** `avatar_change.rs`: `mime_of` and the upload targets. Resizing uses
  `image`, which core doesn't have.

Other agents own these right now: the DM list and `dm_feeds` (GRYT-2490, which takes
`guard_lets_in` and `settle_new_message` with it), storage and seed callbacks (`seed_store.rs`,
`user_store_file.rs`, `linked_devices.rs`, the account store in `account.rs`), push, the voice
engine in the same process (`voice.rs`), and MLS (`mls_desktop.rs`, `pairing_run.rs`).

Staying in the app: the tray, the debug socket, the embedded server, H.264 and capture, and the
addon host. iOS doesn't allow the JIT that `wasmtime`'s Cranelift needs, so addons on a phone
would need an interpreter first.
