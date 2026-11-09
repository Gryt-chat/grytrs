# The port, and how much of it there is

The goal is a Rust client that follows Gryt's design and behaviour to the dot.
Every row names the TypeScript it comes from, so "done" means the geometry,
the copy and the colours are that file's rather than a reading of a screenshot.

Tick a row only once the Rust carries the source's own numbers.

Counted on 2026-11-09 against `origin/main`: the client is **138 socket
components, 52 settings components, 35 top-level components, 14 webRTC
components** and 385 other TypeScript files. This file lists all of them, so
the size of the job is written down rather than discovered.

## Client — done

- [x] `theme.rs` — `@gryt/ui/src/styles/theme.css`, the twelve-step scales verbatim
- [x] `ui.rs` — `Button`, `IconButton`, `Surface`, `Avatar`, `Badge`
- [x] `icons.rs` — Phosphor, extracted from `@phosphor-icons/react`'s defs
- [x] Shell — `mainApp.tsx`'s `flex gap-4 p-4`
- [x] `sidebar.tsx` — the server rail
- [x] `miniControls` — mute, deafen, leave, only while in a call
- [x] `ServerSidebar`, `ServerHeader`, `ChannelList` — the channel column
- [x] `MemberSidebar` — and `.member-row` in `style.css`
- [x] `MemberIdentityCard` — and `memberCard.css`
- [x] `MessageRow` — the message row
- [x] `MessageHoverToolbar` — the bar, its quick reactions and its divider
- [x] the reaction chips `MessageRow` draws under a message
- [x] `ChatEditor` — and `.chat-editor-*`
- [x] `VoiceParticipantCard`, `lib/voiceLayout.ts` — the tile grid
- [x] `SearchPanel`
- [x] `PinsButton` — its popover rows, as a panel
- [x] `WelcomeMessage` — the empty channel
- [x] a Markdown parser for the subset Gryt's messages carry

## Client — chat, next

- [x] `TypingIndicator` — a 16px avatar and 13px `neutral-11` at `2px 12px 4px`
- [x] `UnreadIndicator`, and `ChatView`'s "Jump to present" pill. There is no
      in-list divider in the real client; this port had invented one.
- [x] `UnreadScroller` — the sidebar's jump-to-next-unread. Measured off
      `ScrollHandle::bounds_for_item`, which is what `rowsOn`'s
      `getBoundingClientRect` does. Two gaps: the fade over each end is a
      `mask-image` and GPUI paints no mask, and nothing counts mentions per
      channel yet, so every pill reads "New activity" rather than "3 mentions".
- [x] `ChatView`'s loading rows — `text-xs text-gryt-muted`
- [x] `MarkdownRenderer` — its sizes, gaps and colours, and the faces it needs
- [x] `EmojiPicker` — and `emojiData.ts`, `emojiSearch.ts`, the whole catalogue
- [x] `EmojiText` — a shortcode becomes its glyph, through gemoji's own alias map
- [x] `EmojiAutocomplete` — and `emojiQuery.ts`, which mobile's `queryAt`
      matches. Up, down, Enter, Tab and Escape, driven from the debug socket
      with `type` and `suggest`.
- [ ] custom and server emoji — images at `/api/emojis/img/:id` rather than
      glyphs, so they need the emoji protocol first. Until then no
      autocomplete row carries the "custom" chip.
- [ ] `EmojiList` — the upload, rename and delete page. Settings, not chat,
      and it draws the custom emoji above.
- [x] the picker's own search box. The composer grew a `Role`, so the same
      text handling draws `@gryt/ui`'s `TextField` as well as the chat editor.
      It takes the caret as the picker opens, which is `autoFocusSearch`.
- [x] `AttachmentGrid`, `ImageAttachment`, `FileCard` — the 180px grid, the
      480px single picture, and the 220-340 card with its icon by media type
- [ ] `MessageAttachment`, `ChatMediaPlayer` — audio and video players. Blocked:
      GPUI draws no video and plays no audio, so this needs a decoder and an
      output device before any of its geometry matters.
- [x] `ImageLightbox` — the backdrop, the toolbar and the carets
- [x] `GlobalLightbox` — already the shape here: the lightbox's state sits
      beside the rest of the window's rather than under whatever opened it,
      and the element is the last child of the shell. What this row added was
      its other caller, the member card's avatar, which is the case the store
      exists for: the card closes under the picture.
- [x] `MediaContextMenu` — the right-click menu, over `@gryt/ui`'s
      `ContextMenu`. Three gaps: "Copy Image" wants image bytes on the
      clipboard and GPUI writes text only, so it is left out rather than drawn
      dead; the emoji submenu is a whole picker nested in the menu, so the
      smiley opens this client's own picker; and there is no Report row,
      because nothing here reports a message yet.
- [ ] `LinkEmbed`, `LinkPreviewCard`, `EmbedRenderers`, `EmbedConsent`
- [ ] `MessageCards` — webhook cards
- [ ] `PollCard`, `PollDialog`
- [x] `CollapsibleText` — the twenty-line fold and its toggle
- [x] `ProfanityBlur`, `ReplyPreviewText`, `MentionView` — and
      `mentionTokens.ts`, which is byte for byte the same in client and mobile.
      Three gaps GPUI forces: a highlight range cannot be rounded or padded, so
      a mention pill is colours only; there is no blur filter on a text run, so
      a flagged word is covered in its own background rather than smeared; and
      a role mention draws as somebody else's because this client has no role
      list to check against.
- [x] `BotTag`, `PresenceDot` — and `memberStatus.ts`, which names and colours
      a presence in one place
- [x] `NameTag` — and `nameTags.ts`, the other file that is byte for byte the
      same in client and mobile. On the member rows, the card and the message
      header. No tooltip, because this client has none yet.
- [ ] `GameIcon` — waits on rich presence: it draws `richActivity` on a member
      and nothing on this client carries one yet. Its own row below.
- [ ] `RichPresenceCard`, `gameCard.ts`, `richActivity.ts`, `gameDetectPrompt`
- [ ] `ChatEditorBar`, `ComposerFormatBar`, `composerLexical`
- [ ] `MentionAutocomplete`
- [x] system rows — `MessageRow`'s joined and left lines
- [ ] `MlsNoticeLine`, `NotEncryptedPopover`, `SecurityNoticeBanner`
- [ ] `LocalHistoryProblem`, `UnreachableServer`, `ServerLoadingStates`
- [ ] skeletons — `ChannelSkeleton`, `UserSkeleton`, `ServerDetailsSkeleton`,
      `VoiceViewSkeleton`

## Client — channels and threads

- [ ] `sidebarTree.ts` — folders, categories and ordering
- [ ] `CreateChannelDialog`, `ChannelKindPicker`, `ChannelDescription`
- [ ] `NewFolderDialog`, `SidebarEditDialog`
- [ ] `ThreadPanel`, `ForumView`, `ForumTagChip`, `ForumTagsField`
- [ ] `MarkAsReadItem`, `hideConversation`

## Client — voice and video

- [ ] `VoiceView` — the whole thing, not only the tile grid
- [ ] `CallBubbles`, `CallPopout`, `IncomingCallCard`, `CallCapsuleFace`
- [ ] `FocusedVideoView`, `ShareTileBar`, `ScreenShareControl`
- [ ] `ScreenSharePickerModal`, `ScreenAudioSourcesModal`
- [ ] `CameraControl`, `CameraPreview`, `cameraFields`
- [ ] `MicMenu`, `HeadsetMenu`, `DeviceSwitchModal`
- [ ] `SpeakingHalo`, `VoiceGrip`, `VoiceSheetButton`, `controls`
- [ ] `useVoiceLifecycle`, `VoiceProvider`

## Client — direct messages

Out of the POC's scope: they need MLS, and `packages/crypto` is read-only here.

- [ ] `DmFeeds`, `DmSpaceList`, `DmSpaceSidebar`, `DmInfoPanel`
- [ ] `MessagesHome`, `NewMessageDialog`, `FilteredContacts`
- [ ] `FriendsPanel`, `FriendButton`, `FriendRequestDialog`
- [ ] `GroupDialog`, `DirectMessagePrivacyNotice`, `dmKeyWarningToast`
- [ ] `GroupFace` — a group's four faces. Only a `DirectConversation` has one.

## Client — server administration

- [ ] `ServerSettingsModal` and its tabs: `ServerOverviewTab`, `ServerRolesTab`,
      `ServerRoleEditorTab`, `ServerBansTab`, `ServerBotsTab`,
      `ServerEmojisTab`, `ServerWebhooksTab`, `ServerAuditTab`,
      `ServerJoinRequestsTab`, `ServerUserReplaceTab`
- [ ] `RolePermissionGrid`, `ChannelPermissionMatrix`, `ScopePicker`
- [ ] `ReportsPanel`, `ReportUserDialog`, `reportDialog`
- [ ] `ServerDoctor`, `ServerNoticePanel`, `ServerReleaseNotes`
- [ ] `ServerPluginsModal`, `PluginPanels`
- [ ] `EmoteImport`, `EmoteRow`
- [ ] `DiscordImportDialog`, `DiscordImportCard`, `DiscordImportReceipt`

## Client — identity, devices and onboarding

- [ ] `MainIdentity`, `identityClaimPrompt`, `keyResetDialog`, `saveWordsDialog`
- [ ] `linkDevice`, `approveDevice`, `approveThisDevice`, `pairingParts`,
      `signInApproval`, `handoverRequestDialog`, `linkedDeviceToast`
- [ ] `AuthLoadingOverlay`, `welcome`, `OnboardingTour`, `TourCursor`
- [ ] `termsPrompt`, `vaultUpgradePrompt`, `whatsNew`, `WhatsNewDialog`
- [ ] `updateAnnouncement`, `browserBanner`, `serviceStatusBanner`
- [ ] `InviteAcceptModal`, `leaveServer`, `discovery`

## Client — settings (52 components)

- [ ] `settings`, `settingsComponents`, `SettingsPicker`
- [ ] account and profile: `accountSettings`, `profileSettings`, `cardSettings`,
      `CardPresetTile`, `BannerCropDialog`, `localIdentitySection`,
      `messageKeySection`, `recoveryWords`, `ownDevicesSection`,
      `yourDevicesSettings`, `serverIdentitySettings`
- [ ] appearance: `appearanceSettings`, `themeEditorPanel`, `themeLibrary`,
      `themePreview`, `importThemeDialog`, `displaySettings`,
      `messageStyleSettings`, `SmileySettings`, `tileLayoutPicker`,
      `twoPersonLayoutPicker`
- [ ] voice and video: `voiceSettings`, `audioSettings`, `cameraSettings`,
      `screenShareSettings`, `SoundSettings`, `pushToTalkModal`, `latencyPanel`
- [ ] notifications: `notificationSettings`, `notificationOverrideList`,
      `serverNotificationList`, `serverPreferencesSettings`
- [ ] the rest: `chatSettings`, `privacySettings`, `securitySettings`,
      `hotkeySettings`, `desktopSettings`, `advancedSettings`,
      `developerSettings`, `addonsSettings`, `richPresence`, `presenceHelper`,
      `watchedPrograms`, `gameDetectPrompt`, `supportSettings`,
      `aboutSettings`, `howItWorks`
- [ ] servers: `addServer`, `createServer`, `myServersSettings`,
      `embeddedServerLogs`

## Client — the shell around it

- [ ] `titlebar` — Gryt draws its own; this port uses the OS one
- [ ] `trayVoiceState`, `FullscreenChrome`, `MobileSheet`, `MobileServerView`
- [ ] `ErrorBoundary`, `NoticeDialog`, `ConfirmDialog`, `ServerConfirmDialogs`
- [ ] `connectionToasts`, `friendRequestToast`
- [ ] `debugOverlay`, `networkDebugOverlay`, `microphoneDebugOverlay`,
      `videoDebugOverlay`, `callStatsRecorder`
- [ ] `UserContextMenu`, `LabelledDivider`, `ServerStatusRing`, `ServerChip`

## Core — the logic the client and the phone share

`@gryt/core` is the package both apps read. Everything here is a port into
`gryt-core` so the Rust client and a future Rust mobile core agree.

- [x] identity — P-256, the certificate and the assertion
- [x] the Socket.IO subset and the Gryt protocol
- [x] the SFU's own signalling
- [x] signed file URLs — `utils/fileUrl.ts`
- [x] `voiceLayout.ts`
- [ ] `groupMembersByRole` and the role colour band
- [ ] `useUnreadTracker` — and GRYT-2047, the server-side read position
- [ ] mentions — parsing, rendering and counting
- [ ] the permission catalogue and `mayHere`
- [ ] MLS — the whole of `packages/crypto`

## Services

Nothing here is in the POC's scope, and the plan says no existing repo is
replaced. Listed so the shape of a full Rust Gryt is written down.

- [ ] `packages/server` — 116 TypeScript files. Socket handlers, the REST
      routes, SQLite, object storage, the auth middleware. Review-required.
- [ ] `packages/sfu` — 21 Go files. Already a compiled service; a Rust port
      buys less here than anywhere else.
- [ ] `packages/auth` — Keycloak and its realm. Not code to port.
- [ ] `packages/crypto` — published to npm, and the one place where getting
      the bytes wrong makes messages already sent unreadable.
- [ ] `packages/image-worker` — 4 files, and it hands stranger-uploaded files
      to an image decoder. See `findings/avif-avatars.md`.
- [ ] `packages/reports` — 27 files, a public POST endpoint.
- [ ] `packages/push` — the APNs and FCM keys.
- [ ] `packages/bot` — 8 files, the bot SDK.
- [ ] `packages/cli` — 33 Go files.
- [ ] `packages/voice` — 47 TypeScript files over a C engine. The engine is
      already native and this client drives it over its pipe.
- [ ] `packages/mobile` — 122 files. The plan splits it: the UI becomes Swift
      and Kotlin, the logic joins `core-rs`.

## Known gaps that are not UI

- [ ] Voice connects and the engine takes its session, but no route has
      answered, so levels stay flat. `target/gui.log` has the line.
- [ ] Avatars are initials on any real server: `findings/avif-avatars.md`.
- [ ] Settings has no counterpart in Gryt, whose own is a modal. What is here
      drives the voice engine.
- [ ] No custom titlebar, so the window wears the OS one.
- [ ] Tables, images and `hr` are not in this port's Markdown parser.

Read `GPUI.md` first: it holds the things GPUI does that cost time to find,
and every one of them is silent rather than an error.

## How to work on it

```bash
GRYT_SECRET=<b64> ./scripts/restart.sh   # rebuild and relaunch
node scripts/gq.mjs state                # read the window
node scripts/gq.mjs help                 # drive it
powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/x.png
```
