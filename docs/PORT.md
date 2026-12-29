# The port, and how much of it there is

The goal is a Rust client that follows Gryt's design and behaviour to the dot.
Every row names the TypeScript it comes from, so "done" means the geometry,
the copy and the colours are that file's rather than a reading of a screenshot.

Tick a row only once the Rust carries the source's own numbers.

The `findings/` notes that rows below point to were porting notes for finished screens. They were removed, so read them in git history.

Counted on 2026-11-09 against `origin/main`: the client is **138 socket
components, 52 settings components, 35 top-level components, 14 webRTC
components** and 385 other TypeScript files. This file lists all of them, so
the size of the job is written down rather than discovered.

Animations, transitions, drags and resizes have their own list in
[MOTION.md](MOTION.md).

## Order of work

One area at a time, finished against the web client before the next one
starts. Decided 2026-11-23. The open rows for each area are further down.

1. **Direct messages.** Done (GRYT-2245). Over MLS both ways: text,
   replies, edits, deletes, reactions and files; a send made offline waits
   for the reconnect; the notice line and a local history that won't open;
   your devices listed, removed and announced when new; history for a new
   device, from your own devices or the other person; search inside a DM;
   comparing codes; `diagnose`; and Discord imports, sent and received. The
   Rust client only talks MLS, so the older sealed format isn't wanted
   (2026-11-23). A text send waiting for the connection survives quitting
   (#241), and hidden DMs stay hidden (#245). Checked live on 2026-11-23:
   editing from the pencil, comparing codes after a key changed, "Send my
   copy" on this side, and Rust to the phone and back. A just-linked device is
   added to every DM at once (GRYT-2256), and restoring from the 24 words
   lets a device removed from MLS set up again (GRYT-2254).
2. **Chat.** Done on macOS (GRYT-2263): the audio and video players play on
   AVFoundation, and on Windows on Media Foundation's media engine
   (`mf_player.rs`). Linux gets its own decoder later, as decided on
   2026-11-23.
3. **Settings.** Done on macOS (2026-11-24): the theme editor,
   typefaces, eyedropper, UI scale, video avatars and banners, the
   latency panel, and the voice settings kept across launches. The
   embedded server is in too (`embedded_server.rs`, below).
4. **The shell.** Done (2026-11-24): `NoticeDialog`, and the crash screen
   in place of `ErrorBoundary`, and `videoDebugOverlay` (`debug_overlay.rs`).
5. **Voice and video.** Done on macOS (2026-11-25), and the camera's rate
   control on Windows (#934). 4K at 240 fps stays open: neither machine's
   encoder reaches it end to end. Sound was first heard through the port on macOS on 2026-11-24.
6. **Services.** The server and the SFU, after the client. Both are done and ship as Docker images, along with the image worker.

Server administration, and identity and onboarding have no open rows.
Channels and threads have none.
Identity still has a gap outside the list: linking is half wired (GRYT-2256).
The protocol is in Core and checked against Gryt's own code both ways
(`pairing_crypto`, `history_chunks`, `pairing_envelope`, `pairing_relay`,
`pairing_new_device`, `pairing_approver`, and `scripts/pairing-harness`).
Account settings carry Gryt's `ScanToSignIn`: a 128px code your phone
scans to link this computer, with the typed code under it for a phone
without a camera. Leaving the page drops a code nobody scanned.
Both dialogs run it (`pairing_run.rs`). Link a device approves, and
Link this device stores the seed, servers, schemes, pins and account,
then restarts on them. A device with no servers joins them at once instead
and sends back its MLS devices, and the approving side adds it to every
DM (`add_own_device`), holding new-device notices meanwhile as Gryt does.
Checked between two port windows: the new one was added to 2 of 2 DMs, the
approver showed no notice for it, and it read a DM message sent after the
link. History from before the link goes across too (`pairing_history`,
#330): the approver seals its archive newest day first onto a server both
are on (`/api/link-history`), lists it in the envelope and in pages, and
the new device fetches, checks and files it. Checked: 268 of 268 messages
crossed, and the DM read the same on both. Messages archived while the
link runs go after the snapshot as its tail, those the new device can't
read, after a minute's late window (GRYT-2284). The Security page's recovery key
(`LocalIdentitySection`, `recovery_key.rs`) shows the 24 words and restores
from them: the seed is replaced, and the app starts again as Gryt reloads.
Older backup files import from the same panel, locked ones after their
password (GRYT-2502). The password is checked off the UI thread. Their keys
go in the Keychain next to the seed on macOS (a 0600 file where the seed is a
file too) and win over the ones derived from the seed, as in Gryt. The words
and the password fields are masked.

## Client — the look, redone first

Sivert put Gryt and the port side by side on 2026-11-09, and the parts you
see most didn't match: letters in a thick ring where Gryt has owls, the chat
on the bare page where Gryt has a card, clock times where Gryt says "3 days
ago". Those rows were ticked early against a looser bar. They're redone
here, ahead of everything else, against the TSX.

- [x] `@gryt/owl` as `owl.rs` in Core, and `Avatar` drawing it. The same
      seed gives the same SVG as Gryt for all 318 names in
      `tests/owl_fixtures.tsv`, which `scripts/owl-data.ts` writes from the
      real generator along with the artwork. `ui::avatar` and `ui::owl_fill`
      draw it in every place a person's face shows: the chat, the member
      list, the member card, DMs, groups, friends, voice tiles, calls.
      The member list's halo is gone, since Gryt's has none, and offline
      faces are at 0.4. See `findings/owls.md`.
      `owl.rs` also takes Gryt's options now: palette, scheme, ears, what
      each slot wears, tints and no background. `decode_worn` reads a
      member's `avatarWorn` code the way `decodeWorn` does. Gryt's own
      files under bun wrote 70 worn codes into `card_marks_fixtures.jsonl`,
      including short, padded, upper-case and broken ones. The Rust decodes
      and draws every one the same. The member list, the member card,
      chat, voice tiles and the call capsule now draw the designed owl
      first, then the picture, then the name's owl, as `resolveAvatarSrc`
      does. `owl_avatar.rs` holds that order. Like Gryt's
      `getSenderAvatarUrl`, chat takes the picture and the look from the
      member list before the message. A webhook gets no owl. DMs and
      groups now take the look from the participant, as Gryt does.
      Friends, the home page, new message, the group picker, incoming
      calls, search, the friend dialog and your own face take it from the
      member list. Only a friend request still draws the name's owl, since
      that row has no member list to read. Built and checked, not shot yet.
      Servers are eggs in Gryt, which is the rail's row below.
- [x] `ChatView` as a card: `--gryt-neutral-3` at `--gryt-radius-lg`. The
      old row's note said "on the page background: no card", which was
      wrong. The header leads with `HeaderGlyph`'s icon (a chat bubble,
      speaker, forum or robot) rather than `#`, and its buttons are search,
      pins and More, in that order. The composer's placeholder is
      `placeholderFor` from `chat_view.rs` in Core: "Message #General", the
      read-only line, or "Can't reach" a server that's down. 3 tests.
      The date divider is drawn by `MessageRow`, so it's that row's.
      More opens the channel's More menu (`more_menu` in `chat.rs`), and the
      placeholder asks `may_here` for the open channel.
- [x] `mergeMessages`, as Core's `message_merge.rs`, and the chat using it
      the way `chatEventHandlers` does. A history page is merged into
      what's shown, so a message that arrived while the page was loading
      stays. An older page lands by time, a live message that comes twice
      is drawn once, a later edit wins, and a deleted message can't come
      back in a late page. A page for a channel that's no longer open is
      dropped. 60 rows from Gryt's own function match. Built and tested,
      not run yet. Gryt's `selectChannel` picks the open channel too, as
      Core's `channel_selection.rs`: the open one while it exists, and the
      first text channel when there's none or it was deleted. 630 rows
      match. The saved last channel per server is Gryt's
      `lastSelectedChannels`, in the desktop's `last_channels.rs`. Opening
      a channel saves it in `%APPDATA%/gryt-rs/last-channels.json`, and a
      server whose list arrives with nothing picked opens it, unless it's
      voice. Checked: Random opened on server A, and after a relaunch it
      opened on Random again. The port used to ignore `chat:merge_user` and
      `chat:purge_user`. Both reach the chat now, through Core's
      `sender_merge.rs`. A merge hands one account's messages and reactions
      to another, in the channel and the open thread. A purge drops the
      account's messages and takes its reactions off everyone else's. 40
      lists match Gryt's `mergeSenders` and the purge handler's own code.
      `chat:attachments` puts a message's settled attachments in place, so
      a picture that finished processing shows without a reload. Text and
      edit time stay as they were. Run on server A: Echo posted into
      General while the port was opening it and fetching its history. The
      message showed once, with no id twice among the 30. Asking for an
      older page then found nothing, since the first message shown was
      already the oldest in the server's database.
- [x] Server mutes and deafens, as `useSocketEvents` and `textMute.ts`
      have them. `server:muted` and `server:deafened` used to be ignored, so
      the call bar's server mute only moved from the debug socket. Now both
      set it and show Gryt's toast. The spam filter's mute says when it
      lifts. A mute stops text too. Core's `text_mute.rs` keeps it per
      server. The composer shows "You're muted on this server until 3:45
      PM." with the read-only placeholder until it lifts. 46
      `parseMuteExpiry` rows and 323 steps from Gryt's own file match. They
      run under node, so dates parse the way V8 parses them. A member muted
      before signing in learns it from their own `server:clients` entry,
      found by socket id, as in Gryt. Kicking, banning, muting and
      deafening someone get Gryt's quiet "Kicked." style toasts now. A send
      the server refuses as muted sets the mute too, through `chat:error`.
      That's Gryt's `handleChatErrorEvent`, in Core as `chat_error.rs`. 199
      steps from Gryt's own handler match. They run under node with fake
      timers. A rate limit shows "Please wait 5 seconds..." in the composer
      while its countdown runs. Its toast isn't shown twice in two seconds.
      A server mute closes the mic, as `usePushToTalkGate` gates on
      `muted || serverMuted`, and lifting it opens it again. Mute and deafen
      from a hotkey, a window key, the rail or the tray refuse with Gryt's
      "You are server muted by an admin." while it's on.
      A contact refusal shows the server's words. Anything else shows the
      server's message or "Something went wrong. Try again in a moment."
      Gryt's retry queue has nothing to do here, since the port doesn't send
      optimistically. Gryt's message cache is in now, and the rate limit's
      hold on fetches with it. Each server keeps a copy of every channel it
      has shown or heard from. Core's `message_cache.rs` decides whether to
      fetch, as Gryt's `shouldFetchHistory` does. A channel opened again
      within two minutes shows its copy and isn't fetched. A rate limit
      holds the fetch until it runs out. New messages, history pages, edits,
      reactions, polls, pins, attachments, deletes, merges and purges reach
      the closed channels' copies too, as `chatEventHandlers` and `useChat`
      do. 464 rows from Gryt's own function match. Run on server A: four
      opens between two channels inside two minutes showed 12 and 26
      messages, and the server saw no fetch.
      The composer locks now, as `ChatView`'s `editorDisabled` has it, in
      Core's `chat_view.rs`. Offline, muted, or without permission to read
      or post, it goes to half opacity, takes no typing or clicks and shows
      no caret. A rate limit only changes the placeholder. Run on the dev
      servers. The owner's mute locked it, it stayed locked across a
      restart, and the unmute opened it again. The thread panel has its own
      box now, as `renderThreadComposer` has it. It says "Reply to thread…",
      or the read-only line where the channel takes no posts. A mute locks
      it the way it locks the channel's. It posts to the open thread, and
      the channel's box never does. Before this the panel drew the
      channel's own box, which sent into the thread whenever the panel was
      open, even for a line typed beside the chat. Checked on server A: with a thread
      open, a line from each box queued behind the terms dialog, one with
      the thread's id and one with none.
- [x] `MessageRow` again. Times are `formatMessageTime` in en-US, which is
      how Sivert's Gryt renders them: "1:05 PM", "Yesterday at 9:30 AM",
      "3 days ago", then "Oct 30, 2026". Each new local day gets
      `DateSeparator`, "Today", "Yesterday" or "Friday, November 6, 2026".
      Names take the role's colour, then the accent for your own. The
      timestamp is 12px `neutral-11` and "(edited)" is 10px `neutral-8`.
      The 51px avatar, `gap-3`, the 63px indent and the 5-minute grouping
      already matched. 2 tests.
      Join and leave lines were drawn as messages from "Unknown". The server
      marks them with `sender_server_id: "system"` and never sends
      `isSystem`. The port only looked at `isSystem`. They're event rows
      now, with their arrow, and their mention renders as a pill.
      Not re-checked here: the reaction chips and the reply quote, which
      have their own ticked rows. Role colours are used as the server sends
      them, where Gryt adjusts them for contrast against the theme, and an
      event row's text is 16px where Gryt's sits in a `text-sm` span.
- [x] `MemberSidebar` again. `groupMembersByRole` from `@gryt/core` is
      `member_groups.rs` in Core: online people under their role, highest
      rank first, then "Everyone else" (or "Members" when no role has
      anyone), then Offline. Names sort case-blind, the way `localeCompare`
      does at base sensitivity, except that accents still count. 2 tests.
      Names take their role's colour, at 0.7 when offline. Only In Voice and
      AFK get a status line now. The port printed "Online" or "Offline"
      under every name.
      The engine-state line is gone from the list, and `state` on the debug
      socket reports it as `engine`.
      Role colours go through `readableRoleColor`, ported later with the
      Core row for it. The group headings pin at the top while their rows scroll,
      as Gryt's sticky ones do, through `sticky.rs`.
- [x] The server rail and `ServerHeader`. Gryt draws a server with no
      icon as DiceBear's Planets (`generatedServerIconUrl`). This row said
      eggs, which was wrong. `planets.rs` in Core is the part of `@dicebear/core` 10
      that Planets uses, over the style exported by
      `scripts/planets-data.ts`, and it matches the real library for all 208
      seeds in `tests/planets_fixtures.tsv`. The rail draws it at 32px with
      `radius-md`. Per `iconOpacity`, the server you're on is at full
      strength, one that can't be reached is grey at 0.45, and the rest are
      at 0.5. Your own owl sits at the bottom at 40px.
      A server with an uploaded icon shows it from `/icon?v=<icon_url>`, as
      `serverIconSrc` does, and gets the planet only when it has none.
      The header is the name at 16px semibold and the caret. The port's
      status, latency and refusal text are gone from it. Only "Can't reach
      it" shows, while the server is down.
      `ServerStatusRing`'s connecting ring is `server_ring` in `main.rs`.
      The header's menu
      and the avatar's have their own rows under Comparing with Gryt.

## Client — done

- [x] `theme.rs` — `@gryt/ui/src/styles/theme.css`, the twelve-step scales verbatim
- [x] `ui.rs` — `Button`, `IconButton`, `Surface`, `Avatar`, `Badge`
- [x] `icons.rs` — Phosphor, extracted from `@phosphor-icons/react`'s defs
- [x] Shell — `mainApp.tsx`'s `flex gap-4 p-4`
- [x] `sidebar.tsx` — the server rail
- [x] `miniControls` — mute, deafen, leave, only while in a call
- [x] `ServerSidebar`, `ServerHeader`, `ChannelList` — the channel column
- [x] The channel column as icons (GRYT-2630), `useChannelIcons` and
      `iconsOnly`. At 960px and under, outside mini mode, the column is 56px
      of 40px squares with names in tooltips, which #926 had already done.
      This row adds the two parts it didn't have. The header is Gryt's
      icons branch: a 32px neutral `IconButton` with the initials in muted
      text inside the surface's own 16px padding, so 66px tall rather than
      50px. And the column glides between 200 and 56 on `SIDEBAR_SPRING`
      while the rows switch at once, as the web's inner div does.
      Checked with `width 961`, `width 960` (and a shot mid-glide), `width
      521` and `width 520` on the debug socket: the trigger probe went from
      198 by 56 to 28 by 32, centred on the column, and the menu still opens
      from it.
      A channel in a folder keeps its 14px indent in the icon column, the
      way Gryt's does, so its 40px square starts 20px into the 56px column
      and the column cuts off its last 4px. The server menu opens 8px off
      the window edge, as `@gryt/ui`'s `popupCollisionPadding` has it.
      `ui::edge_padded` does that, and the account, rail and list menus use
      it too. Still on GPUI's own snap: the row and user context menus, the
      plus menu and the member card.
- [x] `ConnectedUser` — the people under a voice channel, in its call card (`connected_user.rs`). With the camera dot and its card, the row peek, the right-click menu and the fade as a row leaves. The dot and the card both show the camera, through a second layer for the stream. Windows got its second layer in GRYT-2287.
- [x] `MemberSidebar` — and `.member-row` in `style.css`
- [x] `MemberIdentityCard` — and `memberCard.css`
- [x] `MessageRow` — the message row
- [x] `MessageHoverToolbar` — the bar, its quick reactions and its divider.
      It fades and rises in on the hover bar's spring (`MOTION.md`).
- [x] the reaction chips `MessageRow` draws under a message. They pop in and
      out, and the row makes room for them on springs (`MOTION.md`).
- [x] `ChatEditor` — and `.chat-editor-*`
      The box wraps and grows as `.chat-editor-textarea` does, to 66vh, then
      scrolls to keep the caret in view. Shift+Enter starts a line, and a
      paste keeps its newlines. Up, Down, Home and End move by row when no
      suggestion list is open. Its height springs the way the 0.36s
      transition moves (`MOTION.md`), and so do the staged files folding to
      36px. Once the text is taller than that, the wheel scrolls the box, and
      it stays where the wheel left it until the caret moves or the text changes.
- [x] `VoiceParticipantCard`, `lib/voiceLayout.ts` — the tile grid
- [x] `SearchPanel`
- [x] `PinsButton` — the popover under the pin button, `w-80` with its
      header and a `max-h-96` list, closed by a press outside or Escape. A
      row jumps to its message. The list says Loading until `chat:pins`
      answers, and after 6 seconds or a `chat:error` says it couldn't load,
      with Try again. Checked on the Mac with the server stopped: Loading,
      then the error after 6 seconds, and Try again loads it once it's back.
- [x] `WelcomeMessage` — the empty channel
- [x] a Markdown parser for the subset Gryt's messages carry. A written
      link opens only for http, https and mailto (`links::safe_href`); any
      other scheme stays plain text, as react-markdown's `urlTransform` does.
      Its irc and xmpp are left out on purpose.

## Client — chat, next

- [x] `TypingIndicator` — a 16px avatar and 13px `neutral-11` at `2px 12px 4px`,
      opening and shutting over about 0.15s as Gryt's does
- [x] `UnreadIndicator`, and `ChatView`'s "Jump to present" pill, which also
      shows once the list is more than two screens above the bottom
      (`useChatScroll`'s `farFromBottom`). The red "New" line goes above the
      first message that lands while you're scrolled up or the window is in
      the background, and goes three seconds after you're back at the bottom
      with the window in front (`NewMessagesDivider`). An earlier note here
      said the real client had no in-list divider; it does.
- [x] `useHistoryWindow` — a jump to a message that isn't loaded asks for the
      page around it (`chat:fetch` with `around`), then pages down with
      `after` until it meets the present. The pill shows while a window is
      open, and sending leaves it. A server without `around` gets the older
      paging. A window holds 300 messages, dropping the end furthest from
      the reader, and a channel list paged past 300 detaches into a window
      with the newest 50 kept (`history_window.rs`, GRYT-2286). Checked on a
      700-message channel: the 7th page up detached, `newer` held at 300.
- [x] `UnreadScroller` — the sidebar's jump-to-next-unread. Measured off
      `ScrollHandle::bounds_for_item`, which is what `rowsOn`'s
      `getBoundingClientRect` does. The fade over each end is 48px, as
      Gryt's `mask-image` is. GPUI paints no mask, so `list_edge_fade` lays a
      gradient from the window background over the end instead, while the
      pill shows. The pill counts mentions since
      the Core row for them, so it can read "3 mentions".
- [x] `ChatView`'s loading rows — `text-xs text-gryt-muted`
- [x] `MarkdownRenderer` — its sizes, gaps and colours, and the faces it needs
- [x] `EmojiPicker` — and `emojiData.ts`, `emojiSearch.ts`, the whole catalogue
- [x] `EmojiText` — a shortcode becomes its glyph, through gemoji's own alias map
- [x] Windows emoji with gradients. Segoe UI Emoji's COLRv1 glyphs now go
      through Direct2D's `DrawPaintGlyphRun`, so the port gets the gradients
      and shading Gryt's Electron draws (zed-gpui#10). Windows 10 has no
      `IDWriteFactory8`, so it should keep the flat layers. That isn't
      tested. Against Gryt at 16 px and 125%, the mean channel difference on
      an emoji line went from 21.3 to 11.8.
- [x] `EmojiAutocomplete` — and `emojiQuery.ts`, which mobile's `queryAt`
      matches. Up, down, Enter, Tab and Escape, driven from the debug socket
      with `type` and `suggest`.
- [x] custom and server emoji — `GET /api/emojis` needs no token, and the
      picture is `/api/emojis/img/:name`. The picker gains a "This server"
      group with a Sparkle in the rail, hidden while the server has none, the
      way `availableGroups` drops an empty group. Search runs over them first,
      and the shortcode list puts them above the catalogue with the "custom"
      chip. Picking one inserts `:name:`, which is `pickedText`.
      Inside a message it is a blank run of 1.4em with the picture painted over
      it (`Pills`), 1.0em of the standalone size when the message is only
      emoji. A wrapped one that straddles two rows draws nothing, and an
      animated one shows its first frame. Checked against a Rust server
      with two emoji: inline, bold, adjacent, and alone.
- [x] `EmojiList` — the rename and delete half. A 32px picture, the shortcode,
      a pencil and a trash per row, "Delete all" at the top, and both
      `ConfirmDialog`s. Rename checks the shape and the name being taken
      before it sends, and Enter and Escape work in the box as well as the
      two buttons. `DELETE` and `PATCH` go to the real routes with the
      member's token.
      It's the Emojis tab in server settings, and the side panel has it too
      (`gq emoji list`). The upload half is `emoji_upload.rs`.
      The toasts are Gryt's: deleted, deleted all and renamed on success, the
      server's message or `HTTP <status>` on failure, and the not-signed-in
      line when there's no token. A failed rename stays open with the
      server's message under it, as Gryt's does, rather than toasting. 1
      test. Checked live: a delete and a delete-all without
      `manage_emojis` toast the server's refusal. The success toasts are
      only checked by the test, since the test account can't manage emoji.
- [x] `ServerEmojisTab` — the upload half. "Choose files" is GPUI's own
      `prompt_for_paths`, and each pick becomes a row: a 32px preview read off
      disk, the derived shortcode in an editable field, the error and warning
      lines, and the two buttons. Then Clear all and Upload all (n). The POST
      is a real `multipart/form-data` to `/api/emojis/stage`, written out in
      `http.rs` rather than pulled in, and the bar over the picture is driven
      by how much of the body has actually gone out.
      `server:emojis:updated` is wired at the same time, so the list below
      catches up when the server finishes converting — without it the list
      sat one refresh behind, because staging answers with a job rather than
      an emoji.
      A zip is unpacked with Core's `images_from_zip` into a temp folder and
      its pictures join the list. The folder goes when the list empties or is
      cleared. Upload all runs six at once as Gryt does, and toasts how many
      were queued. A zip, the skipped files and each upload toast as Gryt's
      do. The queue card below is asked for when the tab opens, as it is for
      the side panel.
- [x] the emoji processing queue card — both events are on the session now.
      The amber box at warning-9 over 13% and 5%, "Processing N emoji(s)…",
      and a row per job with its shortcode and a chip. `queued` and
      `processing` only; the server sends up to 150 jobs including the
      finished ones.
      The chip is the same in both states, which is what `@gryt/ui` draws:
      `color="amber"` beside `tone="neutral"` is not one of `Chip`'s props,
      so it lands on the span and does nothing. Same for the two
      `color="yellow"` spans in the upload box, which the port now leaves
      plain as well.
- [x] `EmoteImport`, `EmoteRow` — the BetterTTV and emoji.gg importers.
      `emote_import.rs` in Core carries `sourceForUrl` and the five link
      patterns, the two emote shapes, `sanitizeName` and
      `preferredOfDuplicates`. The box is the link field and Fetch, the
      title, the two chips, Select all and Deselect all, the filter that
      only appears past ten rows, a row each with its checkbox, 32px preview
      from the source's own CDN, name field, the source's code where it
      differs, and a GIF chip. Then Clear and Import n.
      A real `emoji.gg/pack/...` fetch listed 14 and `goodnight` went all the
      way through: downloaded by our server, staged, converted, and on the
      list below.
      The listing is not cut: the name fields grow with it. The download bar
      follows the body as it arrives, and three rows import at once, which
      is what `useEmoteImport` does.
      One thing the shot shows that is not a port error: this sits in a 380px
      side panel, and its real home is a 1320px settings dialog, so the
      controls are squeezed onto each other. `ServerSettingsModal` is the row
      that fixes it.
- [x] the picker's own search box. The composer grew a `Role`, so the same
      text handling draws `@gryt/ui`'s `TextField` as well as the chat editor.
      It takes the caret as the picker opens, which is `autoFocusSearch`.
- [x] `AttachmentGrid`, `ImageAttachment`, `FileCard` — the 180px grid, the
      480px single picture, and the 220-340 card with its icon by media type
- [x] `MessageAttachment`, `ChatMediaPlayer` — audio and video players.
      On macOS they play (GRYT-2263): `avplayer.rs` drives AVPlayer through
      objc2, and `AVPlayerItemVideoOutput` hands GPUI's surface element 420f
      frames (#249). `media_player.rs` draws `VideoPlayer` and a compact
      audio bar, with one saved volume (#250). DM files are opened into the
      temp folder first (#251), the keys work (#252), and so does
      fullscreen (#254). The cursor hides over a playing video once the controls
      go, until the mouse moves (`cursor_hide.rs`; on Windows it clears the cursor and GPUI's
      WM_SETCURSOR brings it back on the next move, checked on 2026-12-02; Linux needs a hidden cursor style in the GPUI fork, GRYT-2265). On
      Windows `mf_player.rs` plays them through `IMFMediaEngine`, with the
      same `Player` calls as `avplayer.rs`. Video goes through
      `TransferVideoFrame` into a composition swap chain shown as an
      underlay, and the looping avatars read it back as BGRA. Checked on
      Windows between two port windows: an MP4 and a WAV posted to a
      channel played, the video moved and ended on the replay button, the
      WAV played to 0:03 of 0:05 with the app's audio peaking at 0.36,
      and fullscreen filled the screen with the controls over it. The
      lightbox, video avatars and DM files weren't tried there. Linux
      keeps the file card until it gets its own decoder.
      Leaving the channel or DM drops its players, as Gryt's rows unmount and a removed `<audio>` or `<video>` pauses; scrolling away keeps them playing, as in Gryt. Before, an MP3 kept playing in another channel. Checked on Windows (GRYT-2450) with an MP4, an MP3 and an Ogg Vorbis file in a channel: each played, paused and held its time, seeked from the bar while paused, and ended on play (audio, 0:12 of 0:12) or replay (video, 0:08 of 0:08). Starting one audio paused the other, and the video picture moved in PrintWindow captures. The Ogg played here, but Media Foundation only decodes Vorbis where the Web Media Extensions are installed.
      Received audio shows the length once it plays, not before. Gryt's
      `preload="metadata"` reads it up front, but here that would hand a
      stranger's file to the OS media parser before anyone clicks it
      (GRYT-2736). The video pill waits for play too.
- [x] `ImageLightbox` — the backdrop, the toolbar and the carets
      Since GRYT-2266 it moves the way react-motion-lightbox does: out
      of the thumbnail and back into it, on core's `lightbox_track` with the
      neighbours beside it (drag, flick, carets, keys, thumbnail row, sideways
      scroll), zoom by click, pinch, Ctrl+wheel and + −, pull down to close,
      and videos in the middle on the macOS player (#257 to #260).
- [x] `GlobalLightbox` — already the shape here: the lightbox's state sits
      beside the rest of the window's rather than under whatever opened it,
      and the element is the last child of the shell. What this row added was
      its other caller, the member card's avatar, which is the case the store
      exists for: the card closes under the picture.
- [x] `MediaContextMenu` — the right-click menu, over `@gryt/ui`'s
      `ContextMenu`. The file rows come in Gryt's order: Copy Image with the
      picture icon, Save As, Copy Link, a rule, then Open in Browser. A
      sealed file stops after Save As, as Gryt's opened one does. Report
      sits between Edit and Delete when the role has `report_messages`, the
      same row the message menu has. Checked on a file's menu on a local
      server, and pressing Report there got "Report submitted" back. Copy
      Image wasn't seen, since nobody had posted a picture there. The
      emoji row ends in a smiley that opens this client's picker beside the
      menu, which stays open, and a pick closes both. Gryt opens its
      submenu on hover; here it takes a click.
- [x] `LinkPreviewCard` — and `@gryt/core`'s `links/preview.ts` and
      `links/providers.ts`, which carry the card rule, the failure wording,
      the URL scan and the seventy-six sites we know by name. The provider
      table is generated by `scripts/providers.mjs` so the brand colours
      cannot drift. The site's own mark is drawn from `logos.ts`'s
      path data, which `scripts/providers.mjs` writes into `link_logos.rs`
      beside the table. The card has the dismiss button, drawn
      always rather than on hover. The linked site's own picture waits for
      `autoLoadEmbeds` or a trusted host, as `useLinkPreview` does; the
      server's copy needs neither.
- [x] `LinkEmbed` — the part of it that mounts cards under a message. The
      rest of it picks a player per URL, which is the row below. No cards in
      an encrypted DM or where `use_link_previews` is denied, as
      `MessageRow`'s `showsPreviews`, and none while a message is waiting.
- [x] `EmbedRenderers` — `ImageEmbed` and the `DismissButton`, which is what
      could be drawn. The 420px container, the 350px ceiling, cover, and the
      click that opens the URL. Its size comes from the picture rather than
      from `/api/media/metadata`, which exists so the box is the right shape
      before the bytes land; GPUI holds the layout to a frame either way.
      YouTube, Vimeo, Twitch, SoundCloud, Spotify, TikTok, Instagram and X on
      macOS and Windows ask first, as `AskFirst` does, then draw the player
      card, and a click on it plays the embed in a wry web view over the card
      (`webview.rs`, plan in `docs/webview-embeds.md`). The box is Gryt's:
      420 wide, 236 for video, 166 for SoundCloud, 152 or 352 for Spotify,
      325 by 578 for TikTok, 480 for Instagram and 460 for X until the widget
      says otherwise. Each web view sends its provider's own origin as
      `Referer` and may only navigate within it. Twitch and X load inside a
      small page served on a loopback port, because Twitch checks `parent`
      against the page around its player and X posts its height to it. The
      page's host is `localhost`, so that is the `parent`. An init script
      forwards X's `twttr.private.resize` message over wry's IPC handler and
      the box takes its size. Not seen working: Twitch may refuse a
      `localhost` page on a port, and macOS may refuse a plain `http` page
      in a web view. Linux, and Windows without the WebView2 runtime, keep
      the card below. X's "no results" message drops the embed and
      draws nothing, as a deleted post does in Gryt. `VideoEmbed` and `AudioEmbed` are
      the same block as `ChatMediaPlayer`. Providers without a web view draw
      `embeds::player`: the player's frame with the page's picture (the server's copy, or the
      provider's own once the reader would have said yes), a play button, the
      page title and "Opens in your browser". A click opens the page. No
      consent card, since nothing is loaded from the provider.
      Gaps in the web view: it hides while a dialog or menu is open
      and while it's partly scrolled out of the list, the dismiss button sits
      under it while it plays, and scrolling it away or switching channel
      stops the video.
- [x] `EmbedConsent` — the gate, and `trustedEmbedHosts` behind it. `embeds.rs`
      in Core carries `getEmbedType` and all eight detectors, so a kind that
      cannot be drawn is still known, and `fileFromElsewhere`, so a picture on
      this server is not asked about and one anywhere else is. Load, "Always
      load from <host>", and the Remove confirmation at its own 25rem.
      A removal is kept per message and link (`messageId:url`) under
      `gryt:dismissed-embeds`, the newest 1000, and an edit that changes the
      text brings that message's embeds back. Your own message loads without
      asking, and youtube-nocookie.com and twitch.tv start out trusted.
      The trusted list is kept as `trustedEmbedHosts` in the user store, as
      Gryt does, so a removed default stays removed. The dismiss button
      appears when the pointer is over the card, as Gryt's does.
- [x] `MessageCards` — and `@gryt/ui`'s `WebhookCard`. The app background
      inside a hairline box so the row's hover stops at the border, the
      payload colour as one dot and never behind text, fields on
      `--gryt-surface-raised` with a non-inline one taking its own row, and
      `drawsMessageText`, so the summary the server writes for a client that
      cannot draw cards is hidden by one that can. With a `url` the whole
      card is the link, as in Gryt: a pointer over all of it, the border
      going to `neutral-8` on hover on the quick fade, and the title
      underlined while the card's hovered. A link in the description, the
      author's link and a picture keep their own click. The author's name
      is a link when its `url` is http(s), and a picture opens the
      lightbox. `url` counts only as Gryt's `openableUrl` has it: http or
      https in any case, with no spaces. Hover on the card and on the
      author was checked against a webhook's card on a local server. No
      click was pressed, since it opens the browser, and the pictures
      weren't drawn, since that server won't fetch from a local address.
      The title and the fields' names and values select like message text,
      and a drag inside a linked card doesn't open the link. Gaps: the
      author's name and the footer aren't selectable, since they truncate
      with an ellipsis, and no `underline-offset-2`.
- [x] Selecting message text. Drag across message text to select it, in
      Chromium's `#05379b`: a drag runs on through the paragraphs, list
      items and table cells of a message and on into the messages above or
      below it, double-click takes a word and triple-click the paragraph.
      A click on text takes focus, so Cmd/Ctrl+C copies with nothing else
      focused, and a message's right-click menu has Copy while it is part of
      the selection. Built on `TextLayout::index_for_position` and
      `position_for_index` in `text_select.rs`, which keeps each painted
      line's layout. Lines are keyed by panel (the message list or a thread),
      message id and line, and ordered by the message's place in that
      list, so loading older messages doesn't move a held selection. A drag
      near the top or bottom of the message list or the thread panel scrolls
      it. A table copies with tabs between cells and a line per row.
- [x] `PollCard` — and `utils/polls.ts`: picks before you vote, bars after,
      and `poll:updated` patching the row rather than resending the message.
      Who picked an option is a tooltip, as in Gryt, with you as You and
      anyone not in the list as Someone. Whether this reader may answer checks every role they hold and
      `add_reactions` in the poll's channel. "Ends in" is computed per frame
      rather than on a thirty-second timer, which shows the same thing while
      the window draws.
- [x] `PollDialog` — a question, two to ten options with an empty row always
      waiting at the end, three switches, the role pills and the duration
      pills. The options move by their grip through `drag_list.rs`. The role
      pills come from the server's registry, by name with the role's colour,
      as `PollDialog` does. The switches are `ui::switch`, the port's `Switch`, which
      the invite, bot and sidebar dialogs use too.
- [x] `CollapsibleText` — the twenty-line fold and its toggle
- [x] `ProfanityBlur`, `ReplyPreviewText`, `MentionView` — and
      `mentionTokens.ts`, which is byte for byte the same in client and mobile.
      Two gaps GPUI forces: a highlight range cannot be rounded or padded, so
      a mention pill is colours only; and there is no blur filter on a text run,
      so a flagged word is covered in its own background rather than smeared.
      A role mention carries the role's name and colour, as Gryt's does.
- [x] `BotTag`, `PresenceDot` — and `memberStatus.ts`, which names and colours
      a presence in one place
- [x] `NameTag` — and `nameTags.ts`, the other file that is byte for byte the
      same in client and mobile. On the member rows, the card and the message
      header. Its tooltip says what the number means, as Gryt's does.
- [x] `GameIcon` — the 14px mark on the member list's activity line. The
      mirror's AVIF goes through `images.rs` like an avatar does, alpha item
      and all. An app id the mirror doesn't have answers 404, and the line
      goes without a mark.
- [x] `GameBand`, `gameCard.ts`, `richActivity.ts` — the Rich Presence band
      on the member card: the verb, the clock, the name, the party pips and
      the buttons, each checked again by `button_link` so a card from an older
      server cannot hand over a script. The clock is read per frame rather than
      on a one-second timer, which shows the same thing while the window
      draws. The icon slot draws the mirror's AVIF.
- [x] `gameDetectPrompt` as `game_detect.rs` in Core and a card in the
      toast stack: the game's icon, "Show Factorio on your card?", the line
      under it, and Wrong game?, Not this one and Show it. Wrong game? also
      opens the feedback form with "Gryt thought I was playing Factorio
      (427520), but it's actually: " in it. 1 test.
      `node scripts/gq.mjs game <app id> [name]` stands in for the scan.
      The scan is in now (GRYT-2446), as `game_programs.rs` in Core and
      `game_detect.rs` here: every ten seconds, while Rich Presence is on
      and `gameDetection` is set, the running programs are matched against
      the curated list (`curated_games.json`, 105 games and apps), and a
      known one with no answer gets this card. Not this one and Wrong game?
      store `hide`, Show it stores `show` in `gameDetectAnswers`, and a shown
      game goes on the card with the time it was first seen. A game that
      reports over the socket itself is neither asked about nor shown by
      its program. `presence detect on|off` and `presence answer <id>
      show|hide|forget` drive it on the debug socket. Checked against
      `gameList.ts` and `gameDetector.ts` on 120 random program lists and
      answer sets, 0 diffs, and with a program named like Factorio's app
      bundle on this Mac: it asked, Show it put Factorio on the member.
      The card's icon draws when the mirror has one: checked on Windows
      with Balatro's, which carries an alpha item. Factorio's 427520 isn't
      on the mirror, so the example above shows no icon.
- [x] `ChatEditorBar` — the reply and editing banners over the composer.
      This port had invented them: the real ones are `6px 12px` on
      `--gryt-neutral-4` behind a 3px left rule, accent-9 for a reply and
      warning-9 for an edit, square on that side and radius-md on the other.
- [x] `ComposerFormatBar` — the bar over a selection, with the four groups
      and the eleven buttons. The real one toggles formats on a Lexical node
      tree; this composer holds the Markdown itself, so the markers go in
      directly.
      The link row is in too. Link wraps the selection in `[...](https://)`
      and keeps the label selected, and while the selection is in a link a
      260 by 30 field ("Paste or type a link") sits 6px over the bar. Typing
      there rewrites the `(...)` part as you go, and Enter or Escape hands
      focus back to the composer. A link the bar just added comes off again
      if its address is still empty or `https://` when the selection
      collapses, moves to another link, or focus leaves for somewhere other
      than the composer. A click outside the bar blurs the field, since GPUI
      keeps focus where a browser would drop it.
      Checked on a local server in a text channel: made a link, typed an
      address, pressed Enter twice, and the server's copy of the message
      came back as `[docs](https://.../docs)` with its embed. Collapsing,
      Escape then collapsing, and clicking away each dropped an untouched
      link, and one with a real address stayed. A click in the text places
      the caret, shift-click extends the selection and a drag selects, so
      clicking back in collapses the selection and drops an untouched link as
      Gryt does. An address may hold balanced parentheses, as CommonMark
      allows, so a Wikipedia link stays whole in the bar and in the message.
- [x] `composerLexical` — not applicable. It turns a Lexical node tree into
      the Markdown the server receives, and this composer's text *is* that
      Markdown. Its rules live in `format_bar.rs` instead, which is where the
      `*` ambiguity it never has to think about had to be solved.
- [x] `MentionAutocomplete` — the `@` and `#` lists over the composer, with
      `ChatEditor`'s own `QUERY` rules: the sigil starts a word, a mention
      takes spaces and a channel takes hyphens, and nothing opens in the
      middle of a word. A pick writes `[@name](mention:id)`, which is the
      format `mentionTokens.ts` already defined. @everyone and @here are
      offered only outside DMs, where the server knows `mention_everyone` and
      the channel grants it, with `ChatView`'s hints. A message carrying one
      asks "Notify up to N people?" first, unless nobody else would get it.
      Roles are offered from the registry where `mention_everyone` is known:
      all of them for somebody who holds it, otherwise the mentionable ones,
      and a pick writes `[@name](role:id)`. A role's disc takes the role's
      colour, and a member with no avatar gets their generated face.
- [x] system rows — `MessageRow`'s joined and left lines
- [x] `SecurityNoticeBanner` — and `securityNotices.ts` with
      `compareVersions`. Gryt telling whoever manages the server that it is
      older than a published fix, read from the real `gryt.chat/changelog.json`.
      The feed is asked for again once a copy is six hours old, when a screen
      that reads it draws. A failed fetch is tried again after 5, 30 and 120
      seconds and then hourly, as Gryt's `RETRY_DELAYS_MS` and recheck do,
      and the window is woken when the next try is due. Dismissals are kept
      per server in local storage under Gryt's key, by notice id, so a later
      notice shows again. `hostedHere` is true for a
      server this app hosts (`embedded_server`), through `hostedServerAt`.
- [x] `MlsNoticeLine`, with `mls_notice.rs` in Core (client-rs#220): Gryt's
      line above the composer for a DM on MLS, and its Ask again, Rejoin,
      Remove unused devices and Ask for their copy. `NotEncryptedPopover`
      isn't wanted: DMs here are MLS only.
- [x] `UnreachableServer` — the 200px column with "Can't reach it" and the
      72px plug beside it. "Try now" is real: the connect loop waits on a
      `Notify` as well as its backoff, so the button cuts the wait short.
      "Check the connection" runs `ServerDoctor` (`doctor.rs`), the row
      below.
- [x] `ServerLoadingStates` — the 380px cards: the session ones, the
      refusal, the failure with its Retry. The `REFUSALS` set is carried over
      unchanged, which means two codes the server really sends get a Retry
      that can never work: `findings/refusals-missing-two-codes.md`.
- [x] `ServerDoctor` — and `lib/serverDoctor.ts`. Four of the six checks run
      here against real addresses: the server's `/health`, whether the socket
      is up, every advertised SFU address one at a time, and the WebSocket
      upgrade to the first that answered. `media` and `call` report as
      skipped with the reason — this client's voice is a separate engine
      process which owns the only peer connection. The running check turns
      `ui::spinner`.
- [x] `LocalHistoryProblem` (client-rs#221): an archive that won't open is
      left alone, with Try again and a confirmed Clear, and DMs wait.
- [x] skeletons — `ChannelSkeleton`, `UserSkeleton`, `ServerDetailsSkeleton`,
      `VoiceViewSkeleton`, and `@gryt/ui`'s `Skeleton` itself. White at 9%
      rather than a surface colour, for the reason its own comment gives: four
      points of luminance is invisible on a laptop at an angle. The pulse is
      `skeletons.rs`'s, as `MOTION.md` has it.

## Client — channels and threads

- [x] `sidebarTree.ts` — all of it in `sidebar.rs` in Core, not only what the
      list draws today: the drag and the reorder are the same arithmetic and
      splitting them would mean two copies of `effectiveParent`. 25 tests,
      including the ones `check-sidebar-tree.ts` pins.
      The channel column draws from it now. `server:details` carries
      `sidebar_items`, and a server that sends none still gets the flat list.
      A folder is a header with its label, a hairline out to the caret and no
      folder icon; a separator is `LabelledDivider`; a spacer is its own
      height clamped 0 to 500. Clicking a folder shuts it, and the unread
      pills measure the drawn rows rather than the channel list, since a
      separator is a row too.
      `folderRollup` is in. A shut folder wears its channels' unread and
      mentions as one badge and shows how many it holds. Holding the open
      channel, its label, rule and caret take the accent. A muted channel
      adds only to the count. Core's `folder_rollup` has its test. Checked
      with Build log shut over Design. The drag is in, for
      whoever can manage channels. A row dropped on another row lands where
      that row was. Gryt moves the rows under the pointer as it goes. GPUI
      has no drag that does that, so the port moves on the drop. Dragged
      24px or more to the right, a channel joins the folder above, as
      `resolveDropParent` decides. A folder carries its channels with it.
      Into a different folder, the channel's scope decides whether it
      follows the folder, keeps its own, or asks, with Gryt's Follow folder,
      Keep its own and Cancel. Checked on server A with `serverconfirm
      drop`: Random went above General, Announcements joined Build log and
      followed it, a channel joined Games, and everything went back. The
      question was drawn with `serverconfirm askmove`, since no channel
      there has permissions of its own.
- [x] `CreateChannelDialog`, `ChannelKindPicker`, `ChannelDescription`, and
      `channelKind.ts` in Core. The 32rem dialog with its name field, the four
      kind cards two to a row, the folder and notification `Select`s, the
      description, and Cancel beside Create. Creating is real: two upserts,
      `server:channels:upsert` then `server:sidebar:item:upsert`, both
      carrying `parentItemId` so a channel made in a folder is never drawn
      outside it first. `place_new_channel` picks the spot.
      The Tags block is left out, because `ForumTagsField` is the row below.
      A `Select`'s popup is `gpui::deferred`, or the blocks under it paint
      over it — GPUI.md has it.
      `ChannelDescription` is in the chat header now, beside the name behind
      its own 1px rule.
- [x] `NewFolderDialog`, `SidebarEditDialog`. The folder dialog names one
      before it exists and creates it, which is why a new folder is never
      blank: one with no name draws as "Folder" and is a row nobody can tell
      apart.
      The edit dialog draws one form per kind, and the title says which.
      A channel's is Gryt's paged one: Overview, Voice for a voice channel,
      Notifications and Permissions down the left, or along the top in a
      window under 640px. A type change that takes your page away goes back
      to Overview. A channel gets Name, Description, the kind picker, Default
      notifications, and for voice: eSports Mode, Require Push to Talk,
      Disable Noise Reduction, Max Bitrate and Enable Text Chat. eSports Mode
      turns the first two on and locks the third, as it does there. A spacer
      gets Height, clamped 0 to 500; a separator and a folder share one field
      and differ in the empty case.
      Default notifications is Gryt's radio cards now, not a dropdown:
      Everything, Only mentions and Nothing, 52px tall in a 448px column. The
      picked one has a 2px accent-9 border on neutral-4, the rest 1px
      neutral-6 on neutral-3, and none of them has a hover, as in Gryt. A
      click sets the level and it's written when the dialog closes, as the
      dropdown's was. Checked on a local server on a text and a voice
      channel: each card moves `editLevel` in `state`. As an admin, picking
      Everything and closing the dialog wrote `all` to the channel's
      `default_notification`, and it reopened on the saved level.
      Saving is real and was checked on the dev server: the voice channel
      came back with `esports_mode`, `require_push_to_talk`,
      `disable_rnnoise`, `max_bitrate` 128000 and `text_in_voice` all set,
      and the spacer at 48.
      Joining a voice channel applies its rules, as Gryt's
      `applyChannelSettings` does: eSports on, or push to talk on and noise
      reduction off, with a toast saying which. Leaving the call puts your
      own settings back. Not built or tried yet.
      Two blocks are left out. Both `ScopePicker`s — who may use a channel,
      who may use a folder — are their own component and their own pair of
      events, and belong with server administration. The Tags block is
      `ForumTagsField`.
      The permission matrix writes 600ms after the last click, as Gryt does,
      and when the dialog closes or another scope is picked first. The text
      fields write on the way out.
- [x] `ScopePicker`, `ChannelPermissionMatrix`, and `permissions/channelRules.ts`
      and `permissions/folderRules.ts` from `@gryt/core` in `scope.rs`. Both
      `SidebarEditDialog` blocks are drawn now.
      The dropdown is Everyone, each template, Custom last, with Follow
      folder first for a channel inside one. The sentence under it is the
      real `describeRules` / `describeFolderRules`, and the matrix is a row
      per permission and a column per role, low rank first, with the
      three-state cell: inherit, deny, allow. An inheriting cell shows what
      it inherits rather than nothing.
      Checked on the dev server: denying Guest `read_messages` wrote a rule
      and the sentence became "Guest will not see this channel at all";
      clicking twice more cycled through allow and back to inherit, which
      dropped the row.
      `permission_labels.rs` is generated by `scripts/permissions.mjs` from
      the client's own catalogue, so the 45 row labels cannot drift.
      Each cell's tooltip is `CELL_LABEL`.
- [x] `ForumTagChip`, `ForumTagsField`, and `slugifyTag` in Core. The chips
      and the bare input in one box, the line under it, and the X on each
      chip. A name keeps what was typed and the id is its slug, so
      "macOS Sonoma" is `macos-sonoma`. A duplicate, a full palette at forty
      and an empty draft all clear the field and change nothing, which is
      what it does there rather than saying no.
      This closes the Tags gap in both dialogs: creating a forum with Linux,
      macOS and Voice put all three on the dev server, and opening its edit
      dialog read them back.
      Backspace on an empty field pops the last chip there now. Not a gap: a
      tag has no emoji or colour in the editor, and Gryt's `ForumTagsField`
      has neither. The chip draws both when the server sends them, and
      nothing in Gryt sets them.
- [x] `ThreadPanel`, and the thread protocol under it: `thread:create`,
      `thread:fetch`, `thread:status:set` and `thread:tags:set` out, and
      `thread:created`, `thread:updated`, `thread:history` and `thread:error`
      back.
      The 380px panel with its header, the root above a divider, the replies,
      the tag row for a forum, and the composer. Mark solved and Reopen,
      Close topic, expand and close. Closed and locked both refuse a reply
      and draw the sentence instead, which is what `chat:send` checks.
      The rows and the reply box are the channel's own, the way the TSX takes
      `renderMessage` and `renderComposer` from its caller: `chat::row` grew
      a `row_of` that takes the list, and `chat:send` carries `threadId`.
      Checked on the dev server: opening a thread on a message, replying in
      the panel, the reply landing in the panel rather than the channel, and
      the header counting it.
      Typing in the panel goes out with the thread's `threadId`, and the
      channel's typing line skips any that carries one, as
      `useTypingIndicator` does. A DM's composer types to the DM.
      The panel follows the newest reply while you're near the bottom, and a
      wheel scroll near the top asks for the page before the oldest reply and
      holds your place when it lands (`thread_panel::follow`). `thread:deleted`
      closes the panel when it's the open thread. The panel has its own typing
      line above the box, from `thread_typing`. Reaching the top by any means,
      the wheel or a trackpad flick, asks for older pages, since each frame
      checks. The scrollbar here is only a thumb and can't be dragged. None of
      it has run: the scroll anchoring in particular wants a look on a long
      thread.
- [x] `ForumView` and `useForum`, with `forum.rs` in Core for the five
      filters, the counts, the row words and the 4000-character cap.
      A forum channel draws the index instead of the stream: the filter bar
      with its counts, the tag chips that narrow it, a row per topic with its
      title, tags, who and when, and the Solved or Closed chip on the right.
      New topic is a real dialog, and it stays open on a refusal so the text
      is not lost.
      Checked on the dev server: posting "Voice drops on Linux after an
      update" with the Linux tag, the counts moving to All 1 / Unanswered 1 /
      Mine 1, and the row opening in the thread panel with its root post.
      A row has `UnreadIndicator` beside its Solved or Closed chip, from
      `useThreadUnread` and `useThreadMentions`: replies since this window
      connected, and the mentions `mentions:list` holds per thread. Opening
      the topic clears both and sends `mentions:seen` with its `threadId`.
      Checked with a second member replying in a topic: the row went to 1
      in the accent for a mention, then 3 after two plain replies, and
      cleared when the topic opened. A reply while it's open doesn't count.
      One difference: a mention that lands in the thread on screen clears
      at once here, as the phone does. Gryt keeps it until the thread is
      opened again.
      One real decode bug this caught, in `findings/forum.md`: a current
      server sends both `created_by` and `creator_server_id`, and a serde
      alias makes that a duplicate-field error rather than the fallback the
      TypeScript gets from `??`.
- [x] `MarkAsReadItem` and `hideConversation`, with `mark_read.rs` and
      `hidden.rs` in Core, and the sidebar row menu they live in.
      Right-click a channel or a folder in the column and the menu opens off
      the pointer: the row's name as the group label, Mark as read, Copy
      channel mention on a channel, then Edit, Create channel in this folder
      or below, and Add folder for somebody who can manage channels. Mark as
      read is drawn dim when nothing is waiting, which is what says there is
      nothing to do rather than leaving the row out.
      A folder stands for its channels, read off the flattened rows rather
      than off what is on screen, so a shut folder still marks its channels.
      `mark_read::work_for` keeps the order the TypeScript has: the local
      clears, then `mentions:seen` with the threads, then `read:set`. The
      server scope sends one bare `mentions:seen` and a `read:set` per unread
      conversation, which is the asymmetry `findings/mark-as-read.md` is
      mostly about.
      Checked on the dev server with Kari posting into Random, Design and
      Rust from `gryt-connect`: Mark as read on the Build log folder cleared
      Design and Rust and left Random alone, and `read_markers` in the
      server's own SQLite had rows for both by the time the badge went.
      `NotificationLevelMenu` came later, with the notification prefs. It's
      the Notifications row under the label, on a channel or a folder, and
      it opens on hover. Beside it are Everything, Only mentions, Nothing
      and "Default (everything)", with the current one ticked. The Default
      label says what the scope inherits. When the global level beats the
      choice, a line under them says "Settings limits this to mentions" or
      "Everything is muted in settings". `rowmenu <id> notify` opens it from the debug
      socket. Checked with Random set to Nothing.
      Move up, Move down and Delete are in now. A move swaps the row with its
      neighbour in the server's order. While muted rows are hidden, it steps
      past them instead and puts the hidden ones back where they were, as
      `moveItem` does. Core's `restore_hidden_rows` is Gryt's
      `restoreHiddenRows`. Over 120 seeded sidebars, 1492 moves give the same
      `server:sidebar:reorder` payload as Gryt's own path. Delete asks first,
      in Gryt's words, then sends `server:sidebar:item:delete`, and
      `server:channels:delete` for a channel. Checked on server A: Random
      went down one and back up, and a channel made for the test was
      deleted.
      `hideConversation` is here whole — the store, the clamp, the split, the
      confirm wording and the Undo toast. The DM info panel's Hide calls it
      (`dm_info.rs`), and so does the debug socket's `hide <id> [name]`.
      Two real things this caught. One is in `findings/mark-as-read.md`: the
      server's rate limiter refuses the 34th `read:set` of a burst without
      answering, so Mark as read on a whole server stops there while the
      badge clears anyway. The other is this port's own: opening a channel
      cleared the badge here and never told the server, so it came back on
      the next connection. `open_channel` emits `read:set` now, the way
      `serverView`'s effect does. A message from someone else in the open
      channel sends `read:set` with its id as it arrives, as `useChat` does,
      and your own messages from another device don't count as unread.
      A DM counts as unread when a new message from someone else decrypts,
      never for its placeholder line, a reaction, an edit or a delete.
      One thing that came with it: a toast stack, since Undo lives inside a
      toast. `react-hot-toast`'s own geometry as `main.tsx` configures it,
      bottom right, dropped on a frame rather than on a timer. A background
      server's toasts move to the one on screen, since Gryt has one toaster
      for every server.

- [x] `DiscordMemberSection` and `DiscordOnlyBadge`, in
      `discord_members.rs`. Where `server_info.discord_bridge` says so, the
      member list asks `/api/discord/people` after the join and again on
      each `discord:people`, and lists them under the groups as On Discord,
      sorted online, idle, do not disturb, offline, then by name. Each face
      has the 14px Discord badge (11px beside a call), Idle and Do not
      disturb get their line, and offline is drawn back as for members. A
      click opens the plain card: Discord's band, the face, Only on Discord
      with the status, and what writing to them does. `discordpeople
      <json>` on the debug socket stands in for the route. Checked with
      four stand-ins: all four rows were drawn, the idle and do not disturb
      ones taller for their line, and Maja's card read Only on Discord ·
      Idle. The rows weren't seen in a screenshot, since the test server's
      59 members put them below the fold.

- [x] `ChannelPoster` and the channel's colour, in `poster.rs`. Core's
      `channel_poster.rs` reads `poster` and `color` off a channel the way
      the server's `normaliseChannelPoster` does, so an unknown layout is no
      poster. It's drawn above the first message once there's nothing older
      to load, and in place of the welcome text in an empty channel. All
      three layouts are in. Classic and centred take their fill and pattern
      from the same `card_vars` as a member card, seeded from the channel
      name, and the topic stops at 52ch, measured off the body font's "0".
      The colour tints the channel's icon in the list while it isn't open,
      and the glyph in the chat header. Checked on a local server with one
      channel of each layout.
- [x] The header strip and its scroll-driven wipe, `.chat-strip-*` in
      Gryt's `style.css`. The list's offset into the poster stands in for
      the view timeline, so the strip wipes in as the poster leaves and the
      poster's words lift away. Checked by scrolling Random on a local
      server: hidden at the top, half in at 45%, whole at the bottom.
- [x] `ChannelLookField`, the poster and colour editor in channel settings,
      on its own Look page for any channel that isn't voice. Poster and Fill
      menus, the ten colour presets for each colour, Channel colour with No
      colour, and the line patterns by group over the poster's first colour,
      with the poster drawn on top. Each click writes `server:channels:look`
      straight away rather than after Gryt's 400ms. Checked on a local
      server: Amber, Quiet, Teal, Classic, Gradient and Dots each reached the
      database, and the pattern survived the trip through Quiet.
- [x] The "Any other colour" swatch at the end of each row, Gryt's
      `<input type="color">`. It's 22px and shows the current colour, or
      #888888 when there's none, the way Chromium draws that input: an
      18 by 14 box with a 1px #777 border. There's no ring on it, since
      Gryt gives the input none. Those sizes come from Chromium's default
      styles, not from a measurement of Gryt. A click opens the theme
      editor's picker, which now lives in `colour_picker.rs`. A pick shows
      on the page at once and writes `server:channels:look` once the drag
      has been still for 400ms, and a preset click in between cancels the
      pending write. Checked on a local server where the client was owner:
      a square drag of about 90 moves and a hue drag each made one write,
      one `channel_look` row each in the audit log, and Channel colour and
      First colour both reached the database. Second colour and the
      eyedropper weren't tried. With a poster up, a First colour drag drew
      at about 10 frames a second, because every pattern swatch was derived
      and rasterised again for each colour. The swatches now keep the colour
      the drag started on and catch up on release, and the colour is handed
      to the Client at most every 50ms, so the poster re-derives at that rate.
      The picker and its swatch follow every move. Not measured since.

## Client — voice and video

- [x] `VoiceView` — the panel, with `voice_call.rs`, `voice_grip.rs` and
      `fake_participants.rs` in Core.
      This port drew the tiles as a band above the chat. The real one is a
      panel beside it, so the band is gone and the panel is a pane of its own:
      `--gryt-neutral-3` at `--gryt-radius-lg` with `p-3`, a header carrying
      the channel name at 17px weight 800 and the count beside it, the grid
      under that, and the call bar floating over the bottom 12px wider than
      the panel on each side — at preset 1 it needs 334 of its 352.
      `useAloneInCall` is in: the warning bar comes up at 30 seconds, Stay in
      the call sets the count back to zero rather than to the warning, and
      the call ends on the frame after "0s" is drawn.
      As in `VoiceView`, it only counts in a DM call and not while the call
      is still connecting, so a voice channel is never ended for being
      quiet. Stay in the call sends `still_here` so the SFU's clock restarts
      too, and the limit is the SFU's `call_alone_timeout_seconds` from
      `room_joined`, read as `parseRoomJoined` reads it (0 turns it off,
      120 when the SFU doesn't say).
      `voiceGrip.ts` is ported whole, so the panel's width is the real
      arithmetic: preset 1, the golden cut, full, hidden, with the chat's
      200px floor under it. The drag handle itself is the `VoiceGrip` row;
      the header has no grip button, as in Gryt.
      `gridCapacity` and the "+N" tile are in, including the detail that the
      tile costs a real person a slot.
      Checked on the dev server: joined, then 4, 9 and 13 participants with
      `fake`, the countdown at an SFU timeout of 25 seconds, and the grip
      walked round its four stops.
      `fakeParticipants.ts` came with it, because the grid changes shape at
      counts a two-person test server never reaches. Dev only there and here.
      The big one it turned up is in `findings/voice-view.md`: the default
      tile layout is bento, so every branch this row ported is behind a
      setting nobody has changed. That is the row under this one.
      Compared with Gryt in the same call at 1600x900: two people now draw
      296x330 like Gryt's, Leave has the sign-out icon outside DM calls, and
      the grip sits at the panel's middle. The bar's camera group is
      `CameraControl`, below. Tile avatars have `Avatar`'s outside ring, and
      the rail icon of the server you're in a call on has Gryt's 16px mic
      badge: accent once the call is live, warning before, a slashed mic
      when you're muted or it isn't up yet. The rail's call capsule now shows only while
      the call is off screen, as `MiniControls` does, at Gryt's 44px. The
      call stays with its own server while you look at another: the rail,
      the tray, mute, deafen and leave all act on that server, and joining
      voice somewhere else leaves it first. The per-call ticks follow it
      too: the connected settle and connect sound, peer join and leave
      sounds, and the AFK and silent-mic watches read the call's server,
      not the one on screen.
- [x] `lib/bentoLayout.ts` and `VoiceView`'s bento branch, as
      `bento_layout.rs` in Core. The default tile layout: 190 lines that
      search a few hundred candidate splits and score each one by how far
      every tile lands from the shape it wants, so a share gets six times an
      avatar's weight and a camera three.
      Ported line for line, in `f64` where the rest of the layout code is
      `f32`, because the winner is often a near-tie decided by summed
      logarithms.
      Checked against the real thing rather than by hand.
      `scripts/bento-fixture.ts` runs Gryt's own TypeScript under Node — 24
      strips the types itself and the file imports nothing — and prints
      every rect for 24 cases into
      `crates/gryt-core/tests/fixtures/bento.json`, which the Rust is
      asserted against to six decimals. Two hand-written tests written first
      were wrong and the fixture was right, which is the argument for doing
      it this way.
      `voiceTileLayout` is a field now, bento by default as it is there, with
      `tiles bento|meet` on the debug socket. Checked on the dev server at 9
      and 13 participants: the bento pack puts nine in four pairs and a wider
      last tile where the meet grid puts the short row on top.
      A watched share packs as `kind: share`, and a tile showing a camera as
      `kind: cam`, three times an avatar's weight. It has no `ratio` yet, so a
      camera is taken as 16:9 where Gryt reads the track's own size.
      One more in `findings/voice-view.md`: `capacity` comes from
      `gridCapacity` whatever the setting says, so the bento layout draws as
      many tiles as the *meet* grid had room for.
- [x] `VoiceView`'s screen-share half: `computeShareLayout`, `screenItems`,
      the share above or below the strip, and `SHARE_STRIP_MAX_SLOTS`. Each
      member's shared windows become tiles from `server:clients`'
      `screenShares`, with Core's `screen_items.rs` for `shareOf`,
      `shareCount` and the `screen:<id>#<n>` ids. A share is opt-in as in
      Gryt: a card with `Watch` until watched, then the picture with its
      title and a ✕ to stop. An unwatched share asks the SFU for no layers,
      so its frames stop at the SFU. Bento packs a watched share as
      `kind: share`, and the meet grid uses `computeShareLayout`. Your own
      share has a tile too, drawn from the frame the encoder gets (the video
      transport row below).
- [x] `VoiceView`'s dnd-kit reordering, with `voice_order.rs` in Core.
      Dragging a tile writes a `customOrder` rather than moving anybody: who
      is in the call is the server's business. The drawn list is that order
      filtered to who is here, then anyone here it has not heard of, so
      somebody who leaves and comes back lands where they were put and
      somebody new goes on the end.
      `prioritisedPeople` is in too, stable, which is what makes a drag hold
      within a rank and not across one. A camera or a share puts a tile in
      the first rank (`voice_view.rs`).
      GPUI's drag is not dnd-kit's. There the element itself moves under a
      transform at `opacity: 0.85`; here a `Ghost` view follows the pointer
      and the tile left behind takes the 0.85, which is as close as the two
      models get. `drag_over` dims the tile under the pointer, standing in
      for `closestCenter`.
      One thing GPUI has no hook for: the source is not told when a drag
      ends. The dimmed tile is cleared in `render` off `App::has_active_drag`
      instead — in `GPUI.md`.
      Checked on the dev server with `reorder fake-4 fake-0`, which runs the
      drop path: Guro moved from last to second and the order held.
      The one part a script cannot drive is the gesture itself — press,
      move, release into the window. `on_drag` and `on_drop` are wired and
      the code under them is checked; the pointer half is not.
- [x] `CallBubbles`, `IncomingCallCard`, `CallCapsuleFace`, with
      `call_bubbles.rs` and `call_clock.rs` in Core. `CallPopout` has its
      own row below.
      The bubbles are the call chat's live layer: what each person just typed,
      popping from their tile, newest loudest, gone in ten seconds. Typing
      dots on a tile with nothing said yet. The quote line, the reaction pill
      off the corner, the three-button action row on hover, and `LinkCard`
      over the preview cache this client already has.
      `IncomingCallCard` is the ring, bottom right over the toasts, with
      Answer and Decline. It is fed by `call:incoming` (titled from the
      conversation, falling back to the caller), ended by `call:withdrawn`
      or the server's `expires_at`, and Decline sends `call:decline`.
      When the caller's DM key changed and isn't trusted, the card adds Gryt's
      "compare codes on the call" line. `call:ringing`, the outgoing half, has
      no card in Gryt either: it is the DM header's Cancel, in the DM calls
      row. Answer opens the conversation with the call beside it.
      `CallCapsuleFace` is the rail's in-call face: the
      green double ring, the pill around it and the controls, and the card
      off it with the clock and the faces of up to five people.
      Checked on the dev server: a real `chat:new` from `gryt-connect` made a
      bubble and the ten seconds expired it; `bubble`, `ring` and `capsule`
      on the debug socket drew the rest.
      Three things the port says out loud rather than fakes. The glass
      variant over a camera is the fill and the border without
      `backdropFilter: blur(8px)`. The fork has `backdrop_blur` now (the
      dialog scrim uses it), and the bubbles blur 8px. The three-line clamp is
      `-webkit-line-clamp` and has no GPUI equivalent, so the text wraps and
      the tile clips it. And an older bubble only fades, where the real one
      also scales to 0.94.
      The one that matters is in `findings/call-bubbles.md`: the capsule is
      amber until a route answers, which is the same thing this port's three
      voice states already say, and the clock on the card starts then too.
- [x] `CallPopout`, in `call_popout.rs`. Pop out sits beside the corner
      fullscreen button, as on web. It opens a second GPUI window the way
      Electron opens `window.open`'s: 480×300, frameless, resizable down to
      320×180. Its 34px bar drags it and has the green dot, `<channel> ·
      <server>`, the pin and the close. Under it is the voice panel in
      `inPopout` mode: no header, no padding, no bar, everyone laid out. On
      hover, `MiniControls direction="popout"` is the capsule as a row. The
      main window hides its panel and gets the rail controls, and gets the
      panel width back when the popout closes, or when the call ends. The pin
      finds the window by its title and sets the floating level, as
      `toggle-always-on-top` does. `shot popout:<path>` draws it. Checked: it
      opened and drew, the main panel hid, and the call ending closed it and
      gave the width back. Not driven, since the debug pointer only reaches
      the main window: the pin, the close button and the resize.
- [x] DM calls from `useCalls` and `serverView`'s `startCall`, one-to-one
      and group alike. The DM header has Call (`send_direct_messages` and
      `start_calls`), which sends `call:ring` and joins the conversation's
      room. It turns into Cancel while `call:ringing` says this
      conversation is ringing, and into "In the call · 0:42" while you're
      in it, which brings a hidden voice panel back. The panel draws beside
      that conversation only, titled "Voice" as Gryt's is, and the info
      panel steps aside for it and comes back after. `voice:call:members`
      goes through `call_members` before the roster is held, so the other
      people get tiles and the alone timer counts them. `call:error` is a
      toast, and a refused ring shares the voice failure's toast, so the join
      that fails after it doesn't put a second one up. The capsule takes you back to the conversation, not to a
      channel. Checked on a throwaway server: the port rang Gryt's web client
      in a one-to-one DM, the web client answered, both showed two tiles,
      and hanging up in the port left the other side alone in the call. A
      group DM call keeps its messages and composer, and the info panel steps
      aside within a second and comes back after.
      `callRequest` is `call_request.rs`: Call on a friend's card on
      Messages home asks for the call and opens the DM, and the call rings
      once that conversation is the open one. Compare codes has
      "Call {name}" too.
- [ ] Video on Gryt's own transport: built and checked on Windows and macOS (`video_link.rs`, `h264.rs`, `h264_mac.rs`, `video_send_mac.rs`). On macOS the share keeps two frames in VideoToolbox at once, which holds 1080p at 240 fps end to end (240 in, from 210-220 with one at a time). `video_bench_mac.rs` measures it from a synthetic source through a local SFU. A share goes out as HEVC when every viewer drawing it says it decodes HEVC (the CODECS control, `SFU.md`), and as H.264 otherwise, so an older client or the browser still gets H.264. On the Mac it was measured on, HEVC took 4K from about 70 fps to 128 for the first five seconds and 90 to 110 after that, as the media engine slows under sustained load; 1080p stays at 240. Windows sends HEVC the same way through AMF, and decodes HEVC only where an HEVC decoder is installed (the Store's HEVC Video Extensions); it says so only then. The sender's own tile shows the frame it hands the encoder, texture to texture, so it never decodes its own share and sends HEVC whether or not it can decode it. Checked on Windows with the HEVC Video Extensions (GRYT-2551): the 160x90 test clip decodes one picture per frame, each matching the H.264 clip's. That decoder held every picture until the next frame's delimiter arrived, so a still share would sit one frame behind; each frame now ends with a delimiter of its own. Left: 4K at 240 fps on the Mac, which this media engine doesn't reach in either codec. The Windows PC's AMD encoder only reaches it with nothing else decoding on that PC: `share 240 2160 80000 pattern` holds about 203 fps at 3840x2160 through AMF, at 14 ms per frame with three in flight. A fourth in flight gave 202 fps at 18 ms, so the encoder is the limit. HEVC on the same encoder holds about 227 fps at 6.4 ms per frame, against 196 for H.264 in the same run at 40 Mbit/s. Windows decodes on the GPU into textures on the presenter's own D3D11 device, so a picture is copied texture to texture and never comes back to the CPU. A second window on the same PC received 4K at 51-58 fps in either codec while pictures came back to the CPU, and at about 150 with CS2 running on the same GPU once they stopped coming back, at 0.2 ms to decode and 0.3 ms to present. AMD's VCN encodes and decodes on one engine, and this card has one (AMF reports one HEVC instance, rated at about 6.1M 16x16 blocks a second, about 188 fps at 4K). Every decode on the sending PC takes encoder time: with CS2 running, 4K sent 138-141 fps while the sender decoded its own preview, and 179-185 without. 1080p and 1440p at 240 send 231-237 either way. With the codec forced and no viewer on the same PC, AMF's HEVC encoder holds 4K at 237-239 fps with CS2 running, at 6 ms a frame, so a Windows sender whose viewers are on other machines reaches 4K at 240. That isn't checked end to end yet, since it needs a viewer on another machine that decodes 4K at 240. AV1 through AMF was no faster (235-237 fps) and needed about half again the bitrate, and turning VBAQ off or using one reference frame changed nothing. Media Foundation's wrapper, the fallback, which stays on H.264, reaches 87 fps at 4K from system memory.
- [x] `FocusedVideoView`, `ShareTileBar`, `ScreenShareControl`: in, with `video_popout.rs`. Windows sends several windows too, one capture and encoder per track as on macOS, checked on Windows with two patterns, a window plus a screen, and removing and adding a pick.
- [x] `ScreenSharePickerModal`, `ScreenAudioSourcesModal`: in. Each picked window has its own sound switch, as in Gryt, and each window's sound goes out on that window's track: the voice helper's `share include` takes several pids (voice#175) and tags each capture's packets. `ScreenAudioSourcesModal` is Windows only, as in Gryt: a sliders button next to Share while sound goes out. With window shares it lists only the shared windows, each one's switch. With a screen share it also has `Everything except Gryt` and the open windows, and the ticked apps go out on the screen's track. A window's sound never goes out on another window's track, and a viewer plays each shared window's sound as its own stream with its own volume, as Gryt does with one audio stream per share. `sharepicker audio open|whole|app <n>` drives it. Checked on macOS with `sharepicker fake` and unit tests. Checked on Windows (GRYT-2346) between two port windows, with two tone windows playing: two shared windows sent their sound on 0x81 and 0x82, and muting one left the other. A screen share showed the sliders button, and the modal listed `Everything except Gryt` and the open windows. With one tone window ticked, the viewer heard it and went silent when that app quit, while the other kept playing. A viewer only gets share sound while watching the share. `share stats` on Windows counts `audioOut` and `audioIn`, as on macOS.
- [x] `CameraControl`, `CameraPreview`, `cameraFields`, on macOS, Windows
      and Linux. A webcam was checked by hand on 2026-12-11 and worked.
      Left: Keep my face centered on a real face on the Mac (Vision).
      Windows was checked by hand with a real face on 2026-12-11.
      `camera_mac.rs` runs an AVCaptureSession whose data output
      hands frames to a small Objective-C delegate, encodes them with the
      share's VideoToolbox encoder and sends them on track 0 of the call's
      video session, the track the share left for it. It runs at the
      camera's own size, as `cameraQuality` starts at native, capped to
      `cameraFps`, with the share's size-based bitrate floor. Turning it on
      or off sends `voice:camera:state` with stream id `camera`, and
      leaving the call turns it off. `node scripts/gq.mjs camera
      on|off|stats` drives it for now. Checked between two port windows
      through a local SFU: 1920x1080 at 30 fps out, 32 fps in at a 1.5 ms
      decode, 13 ms behind. macOS only asks for the camera from an app
      bundle with `NSCameraUsageDescription`, signed with a stable identity
      so the answer holds across rebuilds; `scripts/bundle-mac.sh` writes
      both the camera and microphone text. A camera shows in its owner's voice tile,
      over the avatar and under the name: `cameraEnabled` from the client
      list turns watching track 0 on and off, through the same watch list
      a share uses, so a rejoin asks again. Your own camera shows the captured
      frames as they are, with no encode and decode between. Camera and share tiles
      rank first, as `prioritisedPeople` does. Checked: the other window
      watched it without being asked, 1920x1080 at 31 fps, and its tile
      moved to the top. The call bar has `CameraControl` between the
      speaker and the share button, as a split pill, shown where
      `share_video` is allowed or the camera is on (`camera_ui.rs`). Off,
      it opens `CameraPreview` (`cameraPreviewFirst`, on by default) or
      turns straight on; on, it turns off, and its arrow opens
      `CameraMenu`. The preview runs the capture without sending: your own
      view, the Camera select (`cameraID`, every AVCaptureDevice), Show
      this preview first, Cancel, and Turn camera on, which starts sending
      the same capture from a keyframe. The menu has the Camera select and
      Turn camera off. Closing the preview stops it. Checked between two
      port windows: the preview drew and named the camera, Turn camera on
      sent it (the other window watched 1920x1080 at 31 fps), and pressing
      the button again turned it off. Both popups have Resolution and
      Frame rate: Native with the camera's own size and fastest rate
      (read from its AVCaptureDevice formats as `cameraCapabilities`),
      then the sizes and rates the camera reaches. The presets were
      dropped on 2026-12-10 (#1100); the web client still has them
      (GRYT-2655). A quality below native scales the capture output to its
      box. Mirror my own view (`cameraMirrored` against `cameraFlipped`)
      flips your own layer. Cameras fill their tile, as `object-cover`.
      The preview keeps its choices until Turn camera on, and Cancel
      discards them; the menu applies them at once. Checked: Native read
      1920x1080 at 60 fps on a Cam Link, 360p at 15 fps restarted the preview at 640x360, and Cancel stored
      nothing. The mirror isn't seen in a screenshot, since it's on the
      video layer. Settings → Voice & video → Camera
      (`camera_settings.rs`) has the Preview with its size chip, Camera
      Device, Video Quality (capped at what the camera reaches), Frame
      Rate and Mirror preview. The page runs the preview while it's shown
      and stops it once it isn't. Checked: the preview started at
      1920x1080 outside a call, the device select listed all three
      cameras, and leaving the page stopped it. The picture itself wasn't
      seen: the Cam Link had no signal and the built-in camera was shut.
      Flip camera (`cameraFlipped`) mirrors the capture connection
      itself, so the stream everyone else sees carries it and your own
      view only adds Mirror preview; `camera stats` reads `flipped` back
      from the connection, and it was true on the Elgato camera. Everyone
      else's `voice:framing` moves the crop of their camera tile, as
      `toObjectPosition`: a camera tile is a clipping box with the picture
      inside, covered and moved (`video_presenter::cover`, unit-tested).
      Keep my face centered (`faceFramingEnabled`, in the camera menu and
      on the Camera page) finds your face with Vision in the captured
      frames, as `detectFraming` does with MediaPipe: ten looks over two
      seconds, the median of at least three, the largest face. It sends
      `voice:framing:set` when the camera comes on, every five seconds if
      you moved past the deadzone, every fifteen unchanged, and the middle
      when the camera goes off (`face_mac.rs`, numbers in
      `gryt_core::face_framing`). Center it now does one look while
      following is off. Checked between two port windows: the second got
      the first's framing. Vision finding a real face wasn't seen, since
      no camera here had a picture.
      The rail's capsule has the camera too, as `MiniControls` does, where
      the call's channel allows `share_video` or the camera is on: on, it
      turns off; off, it brings the call back and presses the bar's button
      there. The preview has Keep my face centered between the quality and
      the mirror, as `CameraPreview` does. Checked: the capsule drew mute,
      deafen, camera, share and leave in Gryt's order with the call off
      screen. Not pressed, since that opens the camera; the preview's new
      switch wasn't seen for the same reason.
      `GRYT_RS_SYNTH_CAMERA=1` swaps the capture session for a moving test
      pattern (`camera_synth.rs`) that goes through the same preview, encode
      and send path, with one device named `Synthetic camera`, so all of the
      above is checked with no camera. Checked between two port windows: the
      preview opened with Camera, Resolution, Frame rate, the three switches, Cancel and
      Turn camera on; 360p at 15 fps restarted it at 640x360 and 15 fps; Turn
      camera on sent it (the other window took 360p at 14 fps); the menu's
      Turn camera off stopped it; Settings > Camera ran its preview.
      The capture now asks the camera for the chosen size and rate, as
      getUserMedia's constraints do: the format inside the quality's box
      with the smallest fitness distance (the sum of how far its width,
      height and frame rate are from what was asked, as Chrome scores it),
      and the frame duration for that rate. So 720p at 60 opens a 720p30
      camera at 720p rather than 480p60; Native asks for the largest size. Before, the camera ran on its default format and the
      encoder only dropped frames above the rate. Checked on 2026-12-10
      with the MacBook's built-in camera (GRYT-2276): Native opened its
      1552x1552 Center Stage format at about 24 fps and 3.5 Mbit/s, 720p
      reopened it at 1280x720, and a Windows port window in the same call
      decoded it with no freezes while the Mac drew the Windows camera.
      A window screenshot shows the video layers, so your own tile, the
      Settings preview and remote tiles were all seen with a picture.
      Restarting the camera quickly used to leave your own tile black, as
      the old presenter's late drop took the new one's layer (#1097), and
      the previews now draw on a surface of their own rather than your
      tile's (#1099). Not seen yet: Vision on a real face, since the
      camera here faced a desk. On Windows `camera_win.rs` captures through a
      Media Foundation source reader in NV12, picks the device's format the
      same way (`stream_quality::best_mode`), shows your own frames, encodes
      them with the share's H.264 encoder and sends them on track 0. Flip
      camera mirrors the frames before they're sent, and Mirror my own view
      flips your own tile in the video processor. The camera button, its
      menu, the preview and Settings > Camera are on for Windows.
      `GRYT_RS_SYNTH_CAMERA=1` works there too, feeding the same NV12 path
      from `camera_synth::draw`. Checked on Windows with it between two port
      windows: your own tile moved (6% of its pixels between shots a second
      apart), was still with the camera off and moved again after off and
      on, and the other window saw it move. A camera tile covers its tile
      there as it does on macOS: the video processor's source rect crops the
      picture to the tile's shape around the sender's `voice:framing` point.
      Checked between two port windows: no letterbox, and `framing 0 0.5` /
      `framing 1 0.5` from the debug socket moved the other window's crop to
      the picture's left and right edges. Keep my face centered runs on
      Windows too (#940): UltraFace through Windows ML on the GPU, 1.5 to
      5 ms a look, with a second look around the last face when the whole
      frame finds none. Checked by hand with a real face on 2026-12-11. The camera follows the viewers' reports through a live bitrate on the hardware encoder, and stops encoding while nobody watches, with a keyframe when someone comes back (#934).
      Checked with the synthetic camera and a Cam Link 4K at 1920x1080: about 31 fps watched, none while the viewer was out of the call, and 32-34 again each time over four rounds.
      The Cam Link had no signal, so its frames were black and rate control had nothing to react to. With a signal (2026-12-10), the 1 ms timer kept the rate at about 3.7 Mbit/s at 1080p30 where it had fallen to the floor (#1096), and releasing frames on the camera's own clock took a 60 fps camera from 56-58 fps at the viewer to 59.4-60.2 (#1098).
      Windows' camera privacy switch fails the open with E_ACCESSDENIED, which now reads "Camera access was denied. Check your permissions." as Gryt's NotAllowedError does, rather than "in use by another application". Unit-tested only: the switch is on here and wasn't turned off for it.
      The preview's Turn camera on and the menu's Center it now aren't dimmed any more. Pressed before the preview has a picture, Turn camera on toasts the preview's error or "Your camera is still starting." Center it now toasts "Still looking for your face." while a look runs.
      Turning the camera on or off from anywhere else closes the popup, as `CameraControl` does when `cameraEnabled` changes, so a call the server ends doesn't leave a preview stuck on "Starting camera…".
      The popup centres over the split button but stays inside the voice panel's left edge, 12px in for the menu, as `atPanelEdge` does. Native's detail in the preview reads the preview's own size and rate, and with no `cameraID` stored the Camera select ticks the camera it shows, as `CameraSelect` falls back to the first one.
      None of this paragraph has been built or run yet.
      Still left: Keep my face centered on Linux, which has no face detector yet. Not seen: Vision finding a real face on macOS, and the Windows camera privacy switch turned off.
- [x] `MicMenu`, `HeadsetMenu`, and `SplitControl` on the call bar. The mic
      and the headset each sit in a pill with an arrow on their left, as
      `@gryt/ui`'s `CallControls` draws them. The arrow opens the menu 12px
      above. The mic menu has the device select, a level bar, the muted
      line, Noise suppression and Open audio settings. The speaker menu has
      Default and every device. A mic that arrived since the last open is
      marked new. The engine lists its devices now and takes a chosen mic
      and speaker, from Gryt-chat/voice#139. On macOS the port reads the
      lists from CoreAudio itself at launch and each time a menu opens, so they fill with no helper, system defaults first; elsewhere it sends `devices`. The lists are the app's, so every server sees them (GRYT-2479). A moved system default, or the helper exiting, restarts the helper and re-sends a call's `start` line. A pick sends `mic` or `speaker`, which moves a
      running call. The pick is stored as `micID` and `outputDeviceID`, by
      the device's name, since the engine has no browser device ids. The
      level bar reads the mic before the gate and the mute, so it moves
      while muted, as Gryt's does. Noise suppression sends `denoise 1` or
      `denoise 0` to the helper, with the model's path, which runs
      DeepFilterNet. The model is a download of its own (`noise_model.rs`);
      untested in a call. Checked in a call on server A: both menus drew,
      the list showed every capture device, and picking another mic moved
      the call without the engine restarting. voice#139 merged on 2026-11-18,
      so the menus fill once the engine in use has it.
      A pick also moves the port's notification sounds to that speaker, as
      Gryt's `setNotificationOutputDevice` does (#1239).
- [x] `DeviceSwitchModal` — not a device picker: the "you have been
      disconnected because you joined from another device" notice. A 450px
      dialog over the backdrop, the orange warning glyph, Got it and a ✕.
      The event is wired for real rather than only drawable:
      `voice:device:disconnect` is in `protocol.rs` and
      `Event::DeviceSwitch` in `session.rs`, gated on
      `type == "device_switch"` the way the web client gates it. Three
      session tests cover the wire, including the gate and the `newDevice`
      field.
      Checked on the dev server with `switched` on the debug socket. Joining
      voice twice from one identity does trigger the server's own path, but
      which connection loses is a race, so the frame is asserted in a test
      rather than chased with two processes.
      Two things in `findings/device-switch.md`: the modal reads `message`
      and never draws it, so the server's own wording is discarded, and the
      "New connection from" panel is fed by a `newDevice` the server never
      sends. The port draws both, because the component is already right the
      day something fills them.
- [x] The server ending a call, as `useSocketEvents` hears it.
      `voice:kicked` used to end the call with "unknown" on the status line
      and no toast. It shows Gryt's toast now, the reason the admin gave or
      "You were disconnected from voice by an admin." The port ignored three
      more, and they end the call the same way now: `voice:error` for a
      `duplicate_connection` with the server's message, an empty
      `voice:stream:set`, and `voice:channel:joined` false. Session tests
      cover each. `voice:room:leave` goes the same way now. None of them
      stopped the engine, so it kept running, microphone and all, after the
      server had ended the call. Now it stops, as it does on Leave. If that
      server's on screen, its first text channel opens, as `useServerState`
      does. A hang-up from one server doesn't end a call on another. That's
      Core's `server_disconnect_is_ours`, which was ported a while back and
      never called. `server:kicked` and `server:session:replaced` end the
      call the same way now. A kick drops every token and shows Gryt's
      toast, "<server>: <reason>" or "You were removed from <server>." Then
      the server leaves the rail, as `removeServers` has it. Its session
      stops, and its rows leave the Messages column and the friends list.
      Its signed-out mark is cleared too. A call on a removed server ends.
      That's Core's `should_end_on_server_gone`, which nothing called
      either. With no server left the window shows the Welcome page
      (`welcome.rs`). A replaced session drops both
      tokens and shows the server's message, or "You signed in from another
      device or tab.", for eight seconds, with Gryt's arrows icon. Toasts
      carry an icon now, as react-hot-toast's `icon` option does: the server
      mute and deafen toasts, the blocked mic and headset presses and
      "already reported" have theirs too. Run on the dev servers. The
      owner disconnecting the port from voice drops the call, stops the
      engine and opens General, with Gryt's toast. Kicking it from Bokhylla
      does the same, and Bokhylla leaves the rail. Its session stops after
      one miss and doesn't retry. The kick's toast was lost with the server
      at first, since the port's toasts belong to a server and Gryt's are
      app-wide. A removed server's toasts now move to the one left on
      screen. The device switch wasn't run. The server only sends it once
      both clients have set a stream, and the port's clients don't yet. The
      replaced session can't be run at all. Gryt's client listens for
      `server:session:replaced`, but no server sends it: the dev server is
      the server's `main` (04aeddf), and that has no emit for it anywhere.
      So the port's handling stays as Gryt's, untested against a server.
- [x] `SpeakingHalo`, with `speaking.rs` in Core. The disc behind the
      avatar that grows with how loudly somebody is talking, in the voice
      tiles and in the member list.
      This is a fix as much as a port. The client had invented its own
      loudness curve — `(db + 60) / 60`, a -60 floor and a 0 ceiling — where
      Gryt's is `(db + 55) / 43`, floor -55 and ceiling **-12**. Ordinary
      speech at -20 dBFS read 0.67 here and 0.81 there, and nothing ever
      reached full, because 0 dBFS is a clipped signal. The smoothing was a
      flat 0.35 both ways against `SpeakingHalo`'s 0.45 up and 0.1 down.
      Checked on the dev server at four levels across the grid and the member
      list.
      One difference stated rather than guessed: the disc's colour is
      `hsl(hueFromId(id) 60% 62%)` out of `TILE_HUES`, which now lives in
      `@gryt/owl` and is not in this checkout. The shared checkout's working
      tree still has an old copy of the array, which is the kind of confident
      wrong answer `findings/speaking-halo.md` is about. The disc uses this
      port's own per-person colour instead.
- [x] `VoiceGrip` — the handle in the gap after the call panel. A 22×56
      pill at radius 11 with its three dots, centred in the 16px gutter and
      tucked to the edge at Full where there is no gutter. Dragging it moves
      the panel live and lands on the nearest stop on release, with every
      stop drawn as a rule and a label while the drag is going, the one you
      would land on lit.
      `stop_marks` and `step` went into `voice_grip.rs` with tests; the
      stops and the snapping were already there.
      GPUI has no pointer capture, so this is `on_drag` to start and
      `on_drag_move` on the window root — which GPUI's own docs name as the
      way to build a resize handle, since the pointer leaves the 22px pill
      the moment it moves. The arrow keys are `alt-left` and `alt-right`
      rather than plain arrows: nothing in this window takes keyboard focus
      yet, so they are window-wide and have to stay out of the composer's
      way.
      Checked with `grip drag 500`, `grip release`, `grip narrower` and
      `grip wider` on the debug socket: the marks lit Preset 2, the release
      landed on it, and the steps walked to Preset 1 and on to Full.
      It also found a geometry bug of this port's own: `ROOM` was the
      window's width less the columns, forgetting the root's own `p-4` and
      two of the three `gap-4` gutters, so the middle was 24px wider than it
      is. Both it and `MIDDLE_LEFT` are walked across the row now.
- [x] `VoiceSheetButton` and `MobileSheet`, with `narrow_layout.rs` in
      Core. The way back to a call from a layout with no room to draw one: a
      56px phone button at `bottom: 80, right: 16`, and a sheet that comes up
      from the bottom at 75% of the window with 12px top corners, over a
      `rgba(0,0,0,0.5)` backdrop on `--gryt-neutral-1`.
      `MobileSheet` came forward out of the shell row, because it is 107
      lines of chrome and the row in front of it could not land without it.
      All three sides are ported; only the bottom has a caller yet.
      `narrowLayout.ts` came with it and was on no row at all, like
      `bentoLayout.ts` before it: 203 lines that decide when the channel list
      folds to icons, when the member list goes to a strip of faces and then
      away, whether a thread sits beside the chat or over it, and whether the
      call panel fits at all. Eleven tests.
      Checked with `sheet` on the debug socket while the chat was on another
      channel: the call drew in the sheet, the button went while it was open,
      and the backdrop closed it.
      It caught a shortcut in this port: `voice_view::panel` keyed on the
      open channel, so the sheet drew empty from anywhere but the voice
      channel itself. The panel takes its channel, its box and whether there
      is a chat beside it as arguments now.
      The window here is wider than every step in `narrow_layout`, so none of
      it changes what is drawn yet — `MobileServerView` is the row that acts
      on it. The one worth knowing now is in `findings/narrow-layout.md`:
      `isTinyWindow` is guarded by `pointerFine`, so one-channel mode is a
      narrow *desktop* window and a phone takes a different view entirely.
- [x] `controls` — `packages/webRTC`'s call bar, with `call_controls.rs` in
      Core for its state language. The bar was approximated here; this is the
      real thing: `flex-wrap items-center justify-center gap-1.5`, 44px
      buttons with 20px glyphs, and the four states `CallControlButton` has
      rather than the two this port had.
      Idle rests on `--gryt-neutral-5`, off is `--gryt-danger-4` under
      `--gryt-danger-11`, live is `--gryt-success-6` under
      `--gryt-success-11`, and blocked keeps the *neutral* fill with danger
      text at 60% and a 9px padlock in the corner. That last one is the part
      the port had wrong by not having: red would read as muting yourself,
      and the padlock is what says an admin did it.
      Pressing a blocked control refuses out loud rather than doing nothing,
      with a toast that has an id so five presses leave one.
      Leave says two words for two things: Hang up with the phone glyph in a
      call, Leave with the sign-out glyph in a voice channel (GRYT-1785).
      Checked with `mute true` and `servermute mic` on the debug socket.
      Two halves stay out. The camera and share buttons are their own blocked
      rows. The split arrows go with `MicMenu` and `HeadsetMenu`, because a
      split pill exists to make an arrow and a button read as one control —
      drawing it with no arrow is a shape that means nothing.
      `findings/call-bar.md` has that, and why hanging up stops the camera
      inside `disconnect` rather than beside it (GRYT-305).
      It also fixed something from the last row: `VoiceSheetButton` drew at
      any width. `MobileServerView` is what renders it and that view is only
      used at a tiny window, so it is gated on `is_tiny_window` now, with
      `width <px>` on the debug socket to reach the narrow steps from a wide
      window.
      Mute and deafen follow `useAudioSettings`: deafen remembers whether you
      were muted and undeafen puts that back, and unmuting undeafens. Output
      is 0 while deafened or server deafened and the stored volume otherwise,
      including after a volume change or an engine restart (it used to come
      back at 1, dropping a 150%). The tray's Mute stays clickable while
      deafened and says "You're deafened. Undeafen to unmute." rather than
      greying out.
      New installs start the noise gate at 50, as `AUDIO_DEFAULTS` does
      since #1311, and the connect and disconnect sounds at 60 in both
      places that hold a default.
- [x] `useVoiceLifecycle` and `VoiceProvider`'s portable half, as
      `voice_lifecycle.rs` in Core. The parts of a call that are the app's
      business rather than the engine's: when to say it ended, what to say,
      and when to end it without being asked.
      The engine's five states are in, and this client's own signals feed
      them: a seat is Connecting, a route answering is Connected through
      `peer_connected_settles`, and `voice:room:leave` is Disconnected.
      Nothing is said while the engine is still trying — DISCONNECTED, not
      FAILED, which still has retries (GRYT-668). "It dropped" and "it never
      connected" are different sentences, chosen by a second flag that the
      current state cannot answer. A refused DM call says nothing, because
      whoever rang already did. Leaving a server ends a call in it from any
      live state, including FAILED, since a call waiting on a dead socket
      holds the microphone open (GRYT-1322).
      `adoptDevice` came from `VoiceProvider`: three answers, and the middle
      one is the point. The rest of that file is device settings and goes
      with `MicMenu`.
      Checked end to end with `voicestate` and `voicefail`: FAILED said
      nothing, the same error said "The call dropped" once the state reached
      DISCONNECTED, and a call that never came up said the network line
      instead.
      That check caught a real bug in the port. The error arrives before the
      state does, and taking it on the first tick threw away the reason, so
      nothing was said when the state finally caught up. It is peeked now and
      only cleared once it has been said — `findings/voice-lifecycle.md`.
      Real failures reach it now, not only the debug socket. An SFU join
      that fails and an SFU link that closes go to Reconnecting and are
      retried like `useSFU`'s recovery: five tries, 1.5 s doubling to a 10 s
      cap, each one a fresh `voice:join`. After the fifth the call is left
      with `reconnect-failed`, which says Gryt's words and plays
      `voice-failed.wav` on the disconnect sound's setting, as
      `useVoiceSounds` does. Any server's call is reported, not only the one
      on screen. The toast is `ServerErrorToast` inside react-hot-toast's
      error bar: the red 20 px error mark, the server's owl at 32 px as the
      rail draws it, the server name with the channel after a `#`, and the
      message below, for 8 s. A server's uploaded icon isn't used, since the
      rail doesn't use it either. A seat refused with no `retryAfterMs`
      ends the call with that toast and sound too, saying the server's
      `message`, then its `error`, then "Unknown error", as
      `roomCoordinator` picks it. A call room in a DM still gets the old
      generic refused toast, since Gryt leaves that to the call itself.
      Checked with a one-seat server: "No seats left (1/1)." came up that
      way, and the log shows the failed sound playing.
      A seat the server turns down with a bare string or a `retryAfterMs`,
      which is what it says while its SFU is down, now counts as one of those
      five tries, as `roomCoordinator` hands it to the same recovery. So does
      a grant that hasn't connected 20 s later, as in `sfuConnectFlow`, and
      the timeout drops the half-open SFU link before the next try. Before,
      a refusal had its own 2 s loop that ended on the server's raw words,
      and a frozen SFU left the call on Connecting for good. Leaving also
      sets the state back to Disconnected. It used to stay Connected, which
      resets the try count on every tick of the next call's retries
      (GRYT-2608). Checked on a private server and SFU pair. With the SFU
      stopped, a join gave up 31 s later with the "Could not reach" line,
      and a call that was up gave up with "The call dropped". With it
      frozen, each try timed out at 20 s and the fifth gave up at 151 s.
      Starting it again during the retries connected on the third try.

## Client — direct messages

Out of the POC's scope: they need MLS, and `packages/crypto` is read-only here.

- [x] `dmDirectory.ts` and the DM protocol, as `dm.rs` in Core. Every direct
      conversation across every connected server, newest first, never merged
      across hosts (GRYT-1134).
      `dm:list`, `dm:open`, `dm:opened`, `dm:left` and `dm:error` are in
      `protocol.rs` and `session.rs`, and the list is asked for as soon as
      the socket is up, the way `useDirectMessages` does it. `dm list` and
      `dm open <user id>` drive it from the debug socket.
      The store is the real thing: rebuilt on write, an empty answer drops
      the host rather than keeping a blank, and `sameList` compares what a
      row would draw rather than the reference, so a group renamed or joined
      is a change while a repeated answer is not.
      `conversationTitle` is rebuilt rather than copied: it lives in
      `@gryt/core`, which this checkout does not carry, the same gap
      `TILE_HUES` has. The empty-group case GRYT-898 is about is in.
      Checked on the dev server: the list comes back empty and every
      `dm:open` is refused with the server's own words, which is correct —
      `findings/direct-messages.md` has why a fresh server has no DMs at all.
      It caught a real bug on the way. `Event::Refused` marked the whole
      server unreachable, so one contact preference turning down one DM read
      as "Can't reach it" in the sidebar. `chat:error` had the same problem
      and nobody had noticed. A refusal after the handshake is a toast now.
- [x] `DmSpaceList`, with `dm_rows.rs` in Core. One row per conversation:
      the 40px face with a presence dot cut out of its corner, the name at
      15px going bold while unread, the server after it when the name
      clashes, the pin and the stamp on the right, and the preview under it.
      The stamp is `when`'s three forms — a time today, a weekday, then a
      date — and the dev server's own rows show all three.
      `dmPins` came with it: a pin carries the account as well as the server,
      pinning something already pinned moves it to the bottom of the group
      rather than adding a second, and a reorder leaves another account's
      pins alone. `previewLine` and `clashes` too, both with their reasons in
      `findings/direct-messages.md`.
      `fakeDms` is ported like `fakeParticipants`, because a fresh server
      refuses every `dm:open` and the list would otherwise have nothing in
      it. `fakedms` on the debug socket.
      The list lives in a Messages panel off the rail's own button, which was
      decoration until now. `DmSpaceSidebar` is the column it really belongs
      in, and the pinned/listed/hidden split with it.
      The pinned group is a `Reorder.Group` there and `drag_list.rs` here,
      into `Pins::reorder`. `GroupFace` landed later and the rows draw it now.
- [x] `DmSpaceSidebar`'s column, with its arithmetic in `dm_rows.rs`. 320px
      of `--gryt-neutral-2`: the Messages header with New, the Chats and
      Friends tabs, the search, then up to three groups — Pinned with its
      "Drag to reorder" note, Messages, and Hidden behind a toggle carrying a
      rule, a count and a caret. The footer says previews come from this
      device's history.
      `sidebar_panel`'s four states are in, and the friends tab wins over
      all of them because it is a tab rather than a state of the list. The
      search matches the server as well as the name, since the server is what
      tells two rows carrying one name apart.
      This is where `hideConversation` finally gets a caller: hiding a row
      from the debug socket puts up the Undo toast the earlier row built and
      moves it into the Hidden group.
      Checked on the dev server with `fakedms`: pinning moved a row into the
      Pinned group, hiding one moved it under the toggle and left the count
      at 1, and searching narrowed to one row and took the Pinned group with
      it — which falls out of the search running before the pinned split.
      `FriendsPanel` fills the friends tab, `FilteredContacts` is the strip
      a contact rule dropped, and New opens `NewMessageDialog`. Each has its
      own row below. The search box is a real field, and the list filters as you
      type. `dm find` on the debug socket types into it.
- [x] `DmFeeds`, as `dm_feeds.rs` in gryt-session. Every server's conversations into one
      store, which turned out to be a fix rather than a component: this port
      had a directory per connection, so the Messages column showed only the
      server being looked at and switching servers replaced the list.
      The previews and the server names moved with it. A preview keyed by
      host but held per connection left every other server's rows blank, and
      a name resolved as "the current server, else the host" printed a bare
      `127.0.0.1:5098` on the row that needed a name most — the clashing one.
      A connection going away forgets its rows, which is `forgetHost` in the
      effect's cleanup there.
      Checked with `fakedms` on both dev servers: ten rows interleaved by
      activity across two hosts, and the two Carlos naming Bokhylla and Gryt
      Rust POC with their own previews intact.
      One thing read and not copied: the publish and the forget are one
      effect there because StrictMode's cleanup ran the forget while the
      publish saw unchanged deps. Nothing here double-mounts, so they are two
      calls — `findings/direct-messages.md`.
- [x] `DmInfoPanel`, as `dm_info.rs` with `dm_info.rs` in Core. Both boards:
      a person at `p-2 gap-3` with their card as one row, the options bare
      under it, Pinned, Shared files and Hide conversation on the bottom; a
      group at `px-4 pb-2 pt-5 gap-5` with the 72px face, the note, Edit
      group, who is in it with a presence dot and a status, then the same
      files section and Leave group in `--gryt-danger`.
      336px, and it takes the member list's slot rather than being a third
      column — `sidePanel === "dm-member"` there, so the two never share the
      row. The conversation sits between it and the Messages column.
      The card row is `MemberCardView compact` from `@gryt/ui`, drawn from
      `memberCard.css` because `MemberCard` has no row of its own: a 48px
      face with a 13px dot, the name at 17px weight 800 and the status at
      12.5px in the presence colour, with Full card on the end.
      It found a dropped answer on the way. `chat:pinned` was written to
      `st.pins` behind a guard on the open channel, so a DM's pin list was
      thrown away and nothing said so. `pins={dmPins}` is a second `usePins`
      there for exactly that reason — both panels draw at once and one list
      would clobber the other.
      Checked with `fakedms` on the dev server: the person board with Carlo
      in voice and playing, the reencrypt line at 418 of 2093, the group
      board reading "4 with you" off three members, and the panel replacing
      the member list when the Messages column is closed.
      Full card opens `MemberIdentityCard` in place of the row, inline, and
      closing the panel puts the row back. `DiscordImportCard` is the
      import's row there. Shared files lists the attachments of every
      message in this device's MLS archive: `mls_desktop` loads the whole
      archive into the open conversation's list, so no separate archive read
      is needed.
- [x] `FilteredContacts`, with `contactFilter.ts`, `contactFilterStore.ts`
      and `contactPrefs.ts` as `contact_filter.rs` and `contact_prefs.rs` in
      Core. Three files PORT.md never listed, and the strip is useless
      without them: it draws what the guard held back.
      The guard is GRYT-1470's second check. The preferences go to the server
      on connect and the server is meant to apply them; this runs anyway on
      what the device knows, because a server that ignores them is the one it
      exists for. `installContactGuard` wraps `onevent` there, so a failing
      event reaches no listener — here it is one call at the top of the event
      loop, and `true` is returned either way so the event is dropped rather
      than the socket.
      The answers are kept under `gryt_contact_prefs` in the local store, in
      `contactPrefs.ts`'s own shape, and read before the first connect, so a
      fresh start sends what you chose rather than Friends/Friends over it.
      `direct_conversation_id` is the server's own derivation, sha256 over
      the sorted pair joined by a `\0`, first 32 hex. Pinned in a test
      against values taken from `packages/server` through node, because it is
      what makes `mismatch` possible: a `dm:opened` whose id does not derive
      from the two of you is claiming a conversation that is not the one it
      says.
      Thirty-one tests. The flood window slides rather than resetting, a
      stricter setting covers a conversation already open, the first `dm:list`
      baselines and later ones do not, a ring from somebody who may not
      message you cannot ring either, and a conversation and its messages are
      one row while a call is its own.
      The strip is `px-2 pb-2` with the toggle at `mt-2 px-2 py-1`: the word,
      a hairline rule, the count at 70%, the caret. Open, the note and one
      ghost row each — the name over what they did and which server — then
      Clear. Under the footer and outside the four panel states, since what
      was held back is not a conversation.
      Checked on the dev server with `contact try <name>`, which pushes a
      stranger's `chat:new` through the same path a real one takes: two held
      back at the default of friends, four messages collapsed to one row with
      a count, `contact messages everyone` letting the next one in with calls
      staying at friends, and the sixth new conversation in the window
      reading "in a burst" — `findings/contact-filter.md`.
      Opening a row admits it and re-asks that server for its list. A real
      `call:incoming` now goes through `judge_ring` before it rings, and a
      held one lands in the filtered list as a call. Tests only: written
      from reading, not built or run, and nothing was checked against a
      server.
      What the guard knows and what it held back are saved under the web
      client's keys and shapes, `gryt_contact_knowledge` per host and
      `gryt_contact_filtered` across hosts (`contact_store.rs`). A later
      `dm:list` goes through `judge_opened` item by item, so a re-list can't
      bring back a refused stranger, and the guard runs before the MLS
      worker sees the event.
      The strip is the message requests list since 2026-12-28 (`message_requests.rs`, see SERVER.md), with Accept
      and Delete on each, and what the guard holds back is in it as well. The guard is now one for all three
      apps: `contact_filter.rs` in Core decides and `let_in.rs` in gryt-session keeps the list, sealed. The
      two keys above are only read once, to start it.
- [x] `FriendsPanel`, with `friendList.ts` as `friend_list.rs` in Core and
      `friends.rs` in the client. The friends tab the column left a hole for,
      and the protocol under it: `friend:list`, `friend:request`,
      `friend:accept`, `friend:decline`, `friend:cancel`, `friend:remove`,
      `friend:request:incoming` and `friend:error`, none of which were here.
      `friendList.ts` is GRYT-1471 and the other half of the pair with
      `contactFilter.ts`. `reconcile` is asymmetric on purpose: a removal is
      believed because it only makes things stricter, and an addition needs
      an entry this device wrote on its own `friend:request` or
      `friend:accept` going out. A server that could write itself into the
      book could write itself past the `friends` contact rule as well.
      A friendship the server lists and the book does not becomes a row you
      answer by hand, because another device may well have said yes. The server may rename a friend and nothing
      else — `{ ...known, nickname }` keeps `since`, so the day you became
      friends is yours.
      Twenty-five tests, including the thirty-second ask grace: without it a
      `friend:list` already in flight when you clicked Add would clear the
      ask you just made.
      The panel is `px-2 pb-2`, sections at `px-2.5 pb-1 pt-3` with the count
      on the right and absent rather than empty when nothing is in them. A
      request row is `gap-1.5 px-2.5 py-2` with the line and the buttons at
      `pl-11`; a friend row is `gap-2.5 px-2.5 py-1.5` hovering to
      `--gryt-neutral-3` with the message button on the end. Each row names
      its server, and `clashes` is worked out over the friends only.
      The book is one store for the process, like the DM directory: the panel
      lists every server at once. The contact guard's friend gate reads it,
      so a new friend loosens `friends` straight away.
      Checked with `friend fake` on the dev server: Ole asking, Mira listed
      by the server and unconfirmed, Carlo and Al as friends because the
      fake asked for them first, and with `fakedms` running the two show
      "Online" and "Playing Factorio" against their presence dots —
      `findings/friends.md`.
      The book and the requests already announced are saved per host under
      `gryt_friends`, in `friendsStore.ts`'s shape. Incoming requests share
      the guard's flood window: five in ten minutes, then quiet.
      The card opens from a request row beside it, 12px to the right and level with
      the row's top, as the popover's `side="right" align="start"` does, through
      the card this client draws for `MemberIdentityCard`. For someone on a connected
      server other than the one in view it draws that server's member row,
      and its Message, friend, copy and block actions go to that server. Report
      goes to the card's server too. Mention stays off such a card, since the
      composer belongs to the server in view. A friend on none of the connected servers
      opens no card, as in Gryt, where the row only opens one when it has a member.
      The right-click menu on a friend row is `friend_menu.rs`: the name,
      Message, then Remove friend, which sends `friend:remove` at once with
      no confirm, as there.
- [x] `NewMessageDialog`, with `lib/newMessage.ts` as `new_message.rs` in
      Core. The + next to Messages, and `dm:group:create` and
      `dm:group:update` with it.
      The server never answers the asker: neither `dm:open` nor
      `dm:group:create` replies with anything but the conversation turning up
      in the directory. A one-to-one is found by the derived pair id; a group
      takes a before-and-after, since it is the one on that host that was not
      there before carrying exactly the people picked. Ten seconds is the
      only way out if nothing comes, and closing drops the wait — otherwise
      the conversation opens by itself after the dialog has gone.
      Eighteen tests. A bot is never offered, nor you; a server that has not
      answered `contact:reachable` offers everybody rather than nobody; and
      `noOneText` has four sentences for four reasons, each pointing at a
      different thing to do.
      The card is 440px at `--gryt-radius-popup`: the title and close, the
      two tabs where a server takes a group, the field holding the people
      picked as chips with the search on the end, the list at `max-h-80`,
      then the note and the Create group footer in group mode. A group row is
      a `px-2.5 py-2` label with a checkbox, `--gryt-neutral-3` when picked
      and 45% when they are on another server, with the line saying why.
      Checked on the dev server: the list sorted by name with the quiet ones
      reading "Gryt Rust POC · Offline", two picked showing as chips with
      Create group live, one picked reading "Pick one more. With only two of
      you, it's a direct message.", and a `dm:open` the server never answers
      giving up after ten seconds with "Gryt Rust POC didn't answer. Try
      again in a moment." — `findings/new-message.md`.
      The search is a real field and has the caret as the dialog opens.
      Backspace on an empty search takes the last person off, and Escape
      closes the dialog, as in Gryt. A create now opens the Name and picture
      step, which is Group settings without the add list and Leave, so the
      picture can be chosen there. The name in it is a real field, as in Group
      settings: 80 characters, saved on Enter, on leaving it and when the
      dialog closes.
      People come from every joined server: each one's members, permissions
      and `contact:reachable` answer are read, the answer is asked for from
      each when the dialog opens, and `dm:open` or `dm:group:create` goes to
      the person's own server. Checked with two servers: a person only on the
      other one is listed with its name, and picking them opens the DM there.
      A DM on another server, from here or from the list, switches to that
      server first and stays in Messages, as `DmSpaceSidebar` does.
- [x] `MessagesHome`, with `messages_home.rs` in Core, and `server:clients`
      with it. The middle of the messages space while nothing is open.
      `server:clients` had never been ported, and this row needs it: the
      member list says somebody is in voice, only that payload says which
      channel, and the tile exists to send you there. A friend in voice with
      no channel named falls through to Online, which is right: a tile with
      no channel is a button that goes nowhere.
      Ten tests. Three plurals live in two sentences: "1 of your friends is
      online" against "2 ... are", the ", N in voice" clause only where
      somebody is in one, and "has" against "have" on the waiting half. That
      half names two and counts the rest, and a group reads "your group with
      Saturday raid" so it does not sound like a person.
      Only confirmed friends, so the book from `friendList.ts` rather than
      what the server lists. One tile per channel rather than per person,
      since friends in the same one are one place to go.
      `padding: 48px 56px` and `gap-9`: the 28px heading with the summary at
      15px under it, the two large buttons with the shortcut in a pill, then
      In voice, Online and Offline. A mini card is 172x76 on
      `--gryt-neutral-3` with a 44px face and the dot cut out of the card's
      own colour; offline draws the face at 40% and leaves the dot alone.
      A voice tile is 260px: the server mark, the channel with its speaker,
      the server under it, Join, then a row per person at 28px with their
      game. No speaking ring, because you cannot hear a channel you are not
      in — `findings/messages-home.md`.
      Checked on the dev server with `fakedms` and `friend fake`: "2 of your
      friends are online, 1 in voice.", a Voice Chat tile with Carlo and
      Factorio under his name, and Al reading Online on a mini card.
      The waiting half of the summary reads each conversation's count on its
      own server, as `countFor` does. Checked with an encrypted DM from a
      second member: the summary read "1 of your friends is online." and
      then their name with "has new messages.". Opening the DM cleared the
      count it reads, but the home without that half wasn't seen, since
      nothing on the debug socket shuts an open DM. The card opens a menu
      with Message, Call and Open card (Open card only for a member of the
      server you're viewing), as Gryt's does. It's the friend row menu's
      popup, opened 8px to the card's right with their tops lined up.
- [x] `FriendButton`, `FriendRequestDialog` and `friendButtonSteps.ts`, as
      `friend_button.rs` in Core and in the client. GRYT-1573, on top of
      GRYT-1471.
      `friendButtonSteps` is a switch over the five friend states that
      returns the buttons and what each should say. The hint is part of the
      step rather than decoration added later, so the same string is a
      tooltip in a compact header and a caption on a card. Four states offer
      one button, incoming offers two, being friends offers none.
      One step asks before it fires: cancelling your own outgoing request.
      Its buttons are "Cancel request" and "Keep waiting", because a dialog
      about cancelling would otherwise have Cancel on both of them meaning
      opposite things. Accept and decline do not ask. The request is already
      in front of you.
      `confirm` is in the action union but is not a server action. It writes
      to this device's book and sends nothing, since the server already
      thinks you are friends. That is GRYT-1471's gap showing up in a button.
      Ten tests, the caption rule among them: a single step that asks first,
      and only where the row is not compact.
      The dialog is 24rem with their name in the title, the server under it,
      their card, then Accept and Decline sharing a row. A request already
      answered still opens and says so. A state this device has not worked
      out yet offers rather than refuses, because a client that has not
      loaded the list should not claim you already answered.
      The toast a request raises now carries "See who it is", which opens
      that dialog. `toasts::Action` grew a second variant for it.
      Checked on the dev server with `friend fake` and `fb`: Accept and
      Decline on Ole's card, "Requested" with its caption on Justin's, the
      confirm dialog naming him, and Carlo's request reading "You've already
      answered this one." — `findings/friend-button.md`.
      The compact row drops to bare icons only once `isTinyWindow` says so,
      and carries the hint as a tooltip there. The dialog's card is the member card drawn inline, without its
      action row, as `MemberIdentityCard inline` is.
- [x] `GroupDialog`, `DirectMessagePrivacyNotice` and `dmKeyWarningToast`,
      as `group_dialog.rs` and `dm_privacy.rs` in Core and in the client.
      `dm:group:add` and `dm:group:leave` came with them.
      A group has no owner, and the copy says so twice: the description
      changes with `create_groups` but both halves end on "Nobody can remove
      anybody else." Adding is one way once picked, since there is no Save to
      cancel out of (GRYT-1350), so a ticked row is locked. Somebody already
      in stays listed whatever `contact:reachable` says (GRYT-1815) — a rule
      turned on after joining would otherwise drop them out of their own
      group's list. An emptied name unnames the group rather than doing
      nothing. The name is a real field. It saves on Enter, on leaving the
      field, and when the dialog closes, by Done or Escape.
      Unknown reads as unencrypted on purpose, which is the one line in the
      notice that is a security decision rather than copy: of the two ways to
      be wrong while the keys are fetched, understating the protection costs
      nothing. A one-way conversation takes the plaintext link too, because
      sealed-and-one-way is not the sealed case.
      Twenty-one tests across the two. The three plaintext reasons are
      ordered, so a changed key is named ahead of a missing one; and
      `serversHave` gives "and 1 more server" at three names and "2 more
      servers" at four.
      The group card is 440px: title, description, the 80px square with
      Choose a picture and its caption, the name field with its 80-character
      cap and hint, then Add people at `max-h-60`, then Leave group in
      `--gryt-danger` opposite Done.
      The toast grew a `stacked` shape for this one. `toast.error` takes a
      render function there so the buttons sit inside the body, and the
      warning truncated to one line at 350px said nothing.
      Checked on the dev server with `group` and `seal`: Al, Carlo and Justin
      ticked as "Already in" with Jonas addable, all three notice sentences
      with the shield switching, and the stacked warning counting four
      servers — `findings/group-and-privacy.md`.
      Choose a picture is the platform picker and a POST to
      `/api/uploads/group-icon`. The notice sits at the top of the
      conversation, above the messages and only while the conversation isn't
      plaintext, as `ChatView` draws it; the info panel no longer has it.
- [x] `GroupFace`, as `group_face.rs` in Core and in the client. The gap the
      DM list and the info panel have both been standing in for.
      Rounded rather than round, and the radius scales with the size off
      `--gryt-radius-md` instead of being fixed, so a 40px face and a 72px
      one are the same shape. A fixed radius would make the small one nearly
      circular and the large one nearly square.
      `gridTemplateAreas` there, so GPUI has none and the cells are worked
      out in Core instead. Nine tests, including one that every layout covers
      the square exactly. Three faces is the layout that does not split
      evenly. `"a b" "c c"` puts the third across the whole bottom row, and
      the obvious arithmetic gives three quarters and a hole.
      You go on the end of the list, to fill the grid when the group has
      fewer than four other people. `members` is everybody but you, so a
      group of two would otherwise draw one face and look exactly like a
      direct message. The cap bites before you do, so a big group shows its
      first three members.
      Checked on the dev server: the 2x2 on Saturday raid in both the row and
      the 72px panel header, and a new two-member fake group showing the
      three-face layout with you across the bottom —
      `findings/group-face.md`.
      Where there's no picture it draws the member's owl, as
      `resolveAvatarSrc` does.

## Client — server administration

- [x] `ServerSettingsModal`'s shell, as `server_settings.rs` in Core and in
      the client. The dialog, the rail and which tabs exist; every page
      inside is its own row below.
      The gate is the union of what the tabs ask for, fourteen permissions
      wide. The comment names the bug behind that: the old "owner or admin"
      gate kept a role built for moderating reports off the screen reports
      live on. `needs` is any-one-of, so somebody who can view bans without
      acting still gets the tab.
      It caught a real bug on the way. `known` there is
      `Array.isArray(list)`, so a server that predates permissions sends no
      list and nothing is filtered, while one sending `[]` is saying you have
      nothing. `#[serde(default)]` on a `Vec<String>` made those the same
      answer, so a guest on a modern server read as "too old to say" and saw
      every tab. `ServerInfo.permissions` is an `Option` now, and
      `Session::can` was reading it the same wrong way.
      Eight tests: hosting is the one tab that isn't about a permission, a
      tab shows only the pages its holder may open, and an unknown tab or
      page falls back to the first rather than to a blank page.
      1320x860, which the comment attaches a measurement to: 1040x700 was
      chosen for a column of fields and then inherited by the role editor,
      which is a table of every role against every permission. Both
      dimensions give way to the viewport before they clip.
      Checked on the dev server with `settings perms`: nothing held reads
      "Your role does not include any of the permissions these settings
      need.", `manage_roles` alone opens Members, Role editor and Channel
      permissions across three groups, and a server that sent no list shows
      all fourteen — `findings/server-settings.md`.
      The version lines carry the server's own, the SFU's and the media
      worker's, with an update chip on each that has one.
- [x] `ServerSettingsModal`'s newer layout (GRYT-2442, part 1): nine tabs
      with no headings, Overview, Settings, Members, Invites, Roles, Emoji,
      Moderation, Integrations and Hosting, and the open tab's pages listed
      under it. Each page names the page this port already drew, so nothing
      was redrawn. Settings is `ServerOverviewTab` a part at a time: Profile,
      Uploads, Chat, Joining. `MOVED_TABS` is `moved`, so `bans` or
      `role-editor` from older callers still land.
      Replace user is "Replace with another account" in each member's menu
      on Everyone (GRYT-2462), opening `ServerUserReplaceTab` in a dialog
      with that member picked; `replace-user` lands on Everyone.
- [x] `ServerHomeTab` (GRYT-2442, part 2), as `server_home.rs` in Core
      and in the client: the server's picture, name and address, Invite a
      friend, the member, message and online counts, the storage meter for
      `manage_server`, and Needs you for people waiting and open reports.
      `storage.rs` in Core reads `storage:overview`. The Cloud plan chip and
      transfer meter wait for the Cloud screens.
- [x] `storage/StorageTab` and `FreeUpSpaceDialog` (GRYT-2442, part 3), as
      `storage.rs` in Core and `storage_tab.rs` here. Hosting now shows for
      `manage_server`, as in Gryt, and holds it: space used by kind, the
      biggest channels and files, and Free up space, which asks the server to
      count before it deletes.
      For a server this app hosts, Hosting shows too and starts with that
      server's card from My servers (`HostedServerControls`), after the plan
      and before storage. Checked with a server the app hosts.
- [x] `StorageTab`'s `FilesView` and `StorageFull` (GRYT-2442, part 4), as
      `storage_files.rs` and `storage_full.rs`. The table sorts by its
      headers, searches 250ms after the last key, filters by type, pages by
      50, and each row has Preview, Go to message and Delete. Ticks stay per
      server until a restart, as `storageSelection.ts` keeps them until a
      reload, and deletes go 500 ids at a time. `StorageFull` sits above the
      composer once an upload comes back `storage_full`.
- [x] `ServerDiscordTab` (GRYT-2442, part 5), as `discord_bridge.rs` in
      Core and here: Discord under Integrations for the owner where the server
      offers the bridge. The step bar, the app and token form, Connecting,
      a bad token, a missing intent, the invite link while the bot isn't in,
      the copy's progress with Pause and Try again, and Live with which way,
      what crosses and new channels. It asks again every 3 seconds while it
      waits. The token field is `Composer::masked` (GRYT-2466): `*` per
      byte so every index lines up, no copy or cut. Not `•`, which is three bytes.
- [x] `ServerDiscordTab`'s `Setup` and `DiscordBridgeSections` (GRYT-2442,
      part 6), as `discord_setup.rs`: step 3's which way, channels, people
      and start pages (an empty server skips channels and becomes a copy),
      the channel matches, the Discord people with their sync switch and
      member, and Members posted to Discord. Live has the last three too,
      with Edit matches. The member picker is `select::combobox_small`: the trigger
      becomes a field you type in, over a filtered list, with "No member by
      that name" when nothing matches (GRYT-2474).
- [x] `DiscordLinkDialog` and `DiscordOffer` (GRYT-2442, part 7), as
      `discord_link.rs`. Link Discord sits in the server menu while
      `server_info.discord_live` is on and posts the `/link` code; the offer
      sits under an empty channel's welcome for the owner while
      `discord_offer` is on, until Not now.
- [x] `useCloudUsage` and `CloudUsageTab` (GRYT-2442, part 8), as
      `cloud.rs` in Core and `cloud_usage.rs` here. While settings are open
      and an account is signed in, Gryt Cloud is asked for this server's
      plan; where it answers, Hosting shows (with the cloud icon) and starts
      with the plan, storage and this month's transfer, and the home page
      gets the plan chip and both meters.
- [x] `PlanModeBanner`, its "Your card was declined" dialog, and
      `PausedServer` (GRYT-2442, part 9), as `plan_mode.rs` in Core and here,
      from `server_info.plan_mode` and its three dates. The banner sits over
      the channel like `SecurityNoticeBanner`; a paused server shows in place
      of its channels. The renew amount and the declined day come from Cloud
      usage, asked for the owner (`plan_usage`) while the plan has a problem
      (GRYT-2474). Renew shows its amount in the running app; the declined
      day only in `what_happened`'s test.
      `server:plan_mode` shows Gryt's toast (`planModeRefusalText`), and a
      join it refuses gets `ServerLoadingStates`' "Taking longer than
      expected" card after 10 s, as Gryt does, instead of a skeleton for good
      (GRYT-2475). Its Retry sends `server:join` again on the open socket.
- [x] `ServerGone`, `ServerAway` and `CloudWelcome` (GRYT-2442, part 10),
      as `cloud_away.rs`. A server that doesn't answer is asked once for a
      410 from `/info`, and a `*.gryt.host` one also asks the Cloud console;
      gone, paused or down then shows in place of "isn't answering". An
      invite link with `welcome=1` sets the welcome flag, and the owner's
      next empty channel greets them once. The cheering owl hops every 1.6s and 28
      pieces of confetti burst and fall every 3.2s (`cheer.rs`, GRYT-2474).
      The wings swing and the pieces spin, as in Gryt. Both hold still under
      reduced motion.
- [x] `ServerOverviewTab`, as `server_overview.rs` in Core and in the
      client. The name, picture and description, and the nine sections of
      switches under them.
      Three normalisers, and one is a security decision: an unrecognised
      join policy reads as `invite`, because `approval` exists on the server
      as room to grow and a client that has never heard of it must show the
      server as harder to get into rather than easier. The other two fall
      back without the same stakes.
      A blank limit is no limit rather than zero. Blank, unparseable, zero
      and negative all come out as "use the default", since a limit of zero
      bytes would stop every upload on the server.
      Twelve tests, including the round trip: a limit typed in megabytes
      survives being floored to bytes and shown again.
      Two sections are absent rather than empty. An older server sends
      neither `media` nor `externalEmojis`, and a switch drawn off for a
      setting the server has never heard of would be a lie. Inside Uploads
      there is a second state: the video switch is `media.video &&
      videoProfiles`, so a host that cannot do video shows it off and locked
      with its own line under it.
      Saving is on blur and only where it changed, so there is no Save
      button, and a switch the server refuses flips back.
      Checked on the dev server with `settings perms` and `overview`: the
      read-only heading without `manage_server`, the editable one with it,
      and both conditional sections with the video switch locked off against
      a live emoji switch — `findings/server-overview.md`.
      `server:settings:get` on open (again after 3 s if unanswered), and
      `server:settings:update` with the changed field from every switch,
      picker and text field (GRYT-2336). Clear icon shows only while
      `iconUrl` is set, confirms, then sends the DELETE and asks for the
      settings again. Checked on a Rust server: the file and the row went.
      Clicking the icon tile opens the platform picker and posts the file to
      `/api/server/icon`, refusing a file over 25MB or not a PNG, JPEG, WebP, GIF
      or AVIF by its extension, then asks for the settings again.
- [x] `ServerRolesTab`, with `lib/memberFacts.ts` as `member_facts.rs` in
      Core. Who holds which role, and the facts every surface showing a
      member has to answer the same way.
      `memberFacts.ts` exists because rank and permission used to be one
      question asked of a four-rung ladder. They are two now: rank decides
      who may be acted on, permissions decide what the action is, and the
      server enforces both again.
      Somebody's rank is the highest role they hold, not the first. Taking
      whichever the server listed first would let a moderator ban an admin
      who also holds `member`. `outranked` is a strict `>`, so two
      moderators cannot act on each other.
      Ownership is not a role to hand out, which shows up three times: owner
      is filtered out of what can be given, the owner's chip has no remove,
      and an owner gets no picker at all.
      Eighteen tests across the two. A role nobody has heard of ranks below
      everything, a server that defined its own rank overrides the built-in
      ladder, amber marks "no account" and nothing else, and permanent is
      the one ban with no minutes.
      `server:roles`, `server:roles:list`, `server:roles:add`,
      `server:roles:remove` and `server:role:updated` came with it, along
      with `identityTier` on a member row. The payload carries `roles` from
      a server that knows about more than one per member and `role` from an
      older one, and `held()` answers either way.
      Checked against the real dev server: the owner row with a violet chip,
      no remove and no actions menu; my own admin row with a picker but no
      menu, since equal rank does not outrank; and the member rows with all
      three — `findings/server-roles.md`.
      Give a role and a chip's remove send `server:roles:add` and
      `server:roles:remove`, and every later `server:details` refreshes this
      client's own role and permissions (GRYT-2337).
      Kick and Ban sit behind the row's actions menu and a confirm, and the
      invite column is the "Joined with" line, described in the Members tab
      row further down.
- [x] `ServerRoleEditorTab`, with `roleOrder.ts` and `roleColorPresets.ts`
      as `role_order.rs` in Core. The roles down the left, the one you
      picked on the right.
      Ranks are spread across 1 to 90 rather than counted 1, 2, 3. Two
      bounds sit in one line. The step is clamped at 1, so a server with
      more than 90 roles cannot compute zero. The rank is clamped at 1 too,
      so the tail of a long list cannot go negative. The owner's 100 sits outside
      the range, so no arrangement can tie with it. `ranksAfterMove` returns
      only what changed, so a drag that shifts two neighbours sends two
      updates.
      Ties are broken by id, or two roles seeded at the same rank swap
      places between renders.
      An id cannot be renamed. So a new role is held locally until it has a
      name rather than minted on the button press, and the id line shows
      the slug while it can still change.
      Fifteen tests, including a 200-role list where nothing falls below 1,
      and the colour wrap, where ten taken hands back the first again.
      The owner is shown rather than hidden, or the grid looks like it's
      missing a role. Its panel offers a colour and says why: the
      role editor can lock you out of your own server, and the owner is the
      one thing that cannot be edited into doing so.
      `Role` grew `color`, `isSystem`, the two `autoGrant` halves and
      `memberCount` to carry it.
      Checked on the dev server: Owner, Admin, Moderator, Member, Guest in
      rank order; the owner's colour-only panel; and Moderator reading
      "id: mod — built in" with 25 permissions held. See
      `findings/role-editor.md`.
      The grid of every role against every permission is
      `RolePermissionGrid`, in its own row. Dragging a role is
      `drag_list.rs` into `ranks_after_move`, the owner staying put.
- [x] `ServerBansTab`, `ServerAuditTab`, `ServerJoinRequestsTab`, with
      `actorName.ts`, as `moderation.rs` and `actor.rs` in Core.
      An empty actor is the server rather than a gap. The server writes
      `plugin:<id>` when no member acted, and GRYT-938 is the "by " clause
      going missing, which reads as nobody. A bare `plugin:` falls back to
      the server too, or it prints "the  plugin".
      The same moderator reads two ways across the modal. The bans tab
      passes the nickname the server resolved and the audit tab passes only
      the id. `server:audit` carries no nickname field. So it's "by Sivert"
      on one tab and "by u-sivert" two clicks away.
      Three wire shapes from one server: `server:bans` is snake_case,
      `server:audit` and `server:joinRequests` are camelCase. Each struct
      carries both as a serde alias.
      A date that won't parse is shown as it came. `toLocaleString` on an
      invalid date gives "Invalid Date", so the raw value goes on screen.
      Unban and a join decision are both answered on their own event and
      neither sends a fresh list, so both tabs ask for one. Two moderators
      can be in the same queue, and only the row being decided goes dead.
      A permanent ban is danger and a dated one is warning, which are
      different answers. The audit log has no cursor, so its limit of 100
      is the whole tab.
      21 tests. Checked on the dev server: three bans showing all three
      actor kinds, the audit log with its pretty-printed `meta`, two people
      waiting, one row mid-decision, and the empty queue. See
      `findings/moderation-tabs.md`.
      Unban sends `server:unban` with the Gryt id, as the modal does.
      Checked on a Rust server: the ban row went and "Unbanned." showed.
      The note's "Who can join" is bold, through `ui::with_bold`, which
      came with the user replace row.
- [x] `ServerBotsTab` as `bots.rs` in Core and in the client. 448 lines on
      its own, so `ServerWebhooksTab` is the row under this one.
      You are agreeing to a list and the list is the bot's. The operator can
      untick what a bot asked for and there's no control for adding
      anything else, so the approve payload is a subset of `requested` and
      never a superset. Every tick starts on, so taking one away is the
      only work.
      Seeded once per registration. `server:bots` arrives again after every
      emit, and without the guard each arrival would put back every tick
      that had been taken off.
      A bot already in that asks for more sends its granted set plus the
      ticked half of the new ask. Sending only the new half would take away
      everything it holds as the price of answering. That's GRYT-2006, and
      `rank` only goes with that second kind of answer.
      A bot asking for more is drawn twice: a card at the top asking, and a
      row below saying what it holds.
      Two keys for the same bot. `decide` is keyed by `botId` and `revoke`
      by `registrationId`, because a registration made in advance has no bot
      id until somebody claims the token. The tick map is keyed the same
      way.
      The claim token arrives on `server:bot:registered` rather than in the
      list, so the card is the only place it exists. The policy switch reads
      only the exact word `request`, so an unexpected answer leaves the door
      shut.
      16 tests. `scripts/permissions.mjs` now carries the description as
      well, because the tab draws it under every label.
      Checked on the dev server: Automod asking for two more with its
      granted pair ticked and dead, Welcomebot's three, the claim token
      card, and the answered list with its truncated ids and "waiting to be
      deployed". See `findings/bots.md`.
      The copy button writes the token to the clipboard, which came with
      the webhooks row.
- [x] `ServerWebhooksTab` as `webhooks.rs` in Core and in the client.
      The one settings tab on HTTP. It calls `GET`, `POST`, `PATCH` and
      `DELETE` on `/api/webhooks`. A REST answer is the webhook itself, so
      the list gets patched in place rather than asked for again. A create
      goes on the front, and a PATCH answer is spread over what was there.
      There are no choices on create. A new webhook goes into the first
      text channel as "New Webhook", and you rename and move it on the
      card.
      The URL is the secret. The token is in the path, and it's drawn in
      full under every card. The bin deletes on the first click with no
      confirmation.
      A blank name never saves, so clearing the field and clicking away
      leaves the server on the old name while the field shows nothing.
      The loading line is `Loading...` with three full stops, where every
      other tab writes an ellipsis.
      15 tests. Every call went to a real dev server: the existing webhook
      loaded, create put a new one at the front, a rename and a channel
      move came back merged, a blank
      name sent nothing, copy put the URL on the clipboard, and delete held
      on a fresh `GET`. See `findings/webhooks.md`.
      The bans, audit, requests and bots tabs only loaded on Refresh until
      now. The TSX fetches on mount, so `load_settings_tab` asks for the list
      when any of the five opens.
      A click on a card's name puts a real field there, and typing saves
      600 ms after the last key, as Gryt's does. Leaving the field saves
      at once, but in GPUI a click on something that takes no focus
      doesn't leave it. `hook list` prints each name as the server last
      sent it. The channel picker is the shared `select` menu, and a pick
      sends a `PATCH`. Clicking the avatar opens the platform picker, uploads to
      `/api/uploads/webhook-avatar` and patches `avatar_file_id` onto the hook.
- [x] `ServerEmojisTab` in the dialog. The tab was already ported and hung
      off the side panel, because the settings dialog didn't exist yet. Now
      `emoji_upload::tab` draws the upload box, the queue, the importers
      and the list in one `gap-4` column, and the dialog's Emojis tab and
      the side panel both mount that one function. The text fields live on
      `Client`, so `emoji_fields()` lends them to whichever place draws it.
      Checked on the dev server: the intro, the upload box, the importer and
      the seven emoji. Four of them are AVIF and drew no picture then. The
      list reads them through `images.rs`, which decodes AVIF now; that
      hasn't been rechecked on this tab.
- [x] `ServerInvitesTab` as `invites.rs` in Core and in the client, with
      the address helpers from `@gryt/core` and the client's `common`. The
      shared checkout has no `core` submodule, so `address.ts` came off
      GitHub.
      Copying an invite on a local server refuses. A link naming 127.0.0.1
      would point whoever opens it at their own machine (GRYT-135), so Copy
      writes nothing and shows what's wrong and what fixes it.
      The open-server link is stricter than an invite. An invite will name a
      LAN address and the code-less link won't. `isPublicHost` draws the
      line: loopback, private ranges, CGNAT, `nas` and `.lan` all fail it.
      The role picker can't tell a refusal from an empty list. The dev server
      answered `server:roles:definitions:list` with `forbidden ...
      (manage_roles)`, and the tab then tells somebody who can't open the
      Role editor to go and use it.
      The numbers parse the way JavaScript does: "12abc" is 12, "0" falls
      through to 1, the ceiling is 1000, and an expiry only counts above
      zero.
      `loading` and `creating` are set and cleared around an `emit` that
      doesn't wait, so Refresh and Create never actually disable.
      27 tests. Checked on the dev server: a real create came back as
      `bandnight` at the front, Copy refused on the loopback host, and Revoke
      set only the flag. See `findings/invites.md`.
      The role picker is the shared `select` menu, and the expiry text
      redraws every minute while the tab is open.
- [x] `ServerUserReplaceTab` as `user_replace.rs` in Core and in the
      client. It hands an existing membership to a different account, and
      needs `replace_identity`.
      Picking a member in the second field sends the wrong kind of id. The
      field is "New Gryt User ID" and its hint says to pick a member, but a
      pick fills it with that member's server user id. `MemberInfo` carries
      no Gryt id at all. The server only checks that the new id is
      non-empty, differs from the old one and isn't another member's Gryt
      id, so a server user id passes. Going by the code, the target's
      identity becomes a string no account holds, and if they own the
      server, ownership moves to it too. The permission check here blocked
      sending the real emit, so this comes from reading the code. Replace
      now refuses a server user id in the second field with a toast, and
      so does Gryt (GRYT-2565).
      The copy says Keycloak throughout, which isn't true on a server with
      its own identity service. Any `server:error` ends "Replacing…". The
      member list refresh is redundant, because the server broadcasts it.
      10 tests. `ui::with_bold` puts a bold stretch inside one `StyledText`
      run, so the confirmation's name sits in its sentence.
      Checked on the dev server: both dropdowns with real members and join
      dates, Kari picked as the target, Jonas picked in the second field,
      and the confirmation. See `findings/user-replace.md`.
- [x] `ServerPermissionTemplatesTab` as `templates.rs` in Core and in the
      client. The matrix is `ChannelPermissionMatrix`, already ported in
      `scope_picker.rs`, which now takes a `Target` so a cell click reaches
      either the sidebar dialog's rules or the template being edited.
      Deleting a template opens its channels to everyone. The bin deletes on
      one click, and the server moves every channel and folder on it to
      Everyone. The server's comment counts that as safe, because nobody
      gets put out of a voice room. But a "Staff only" template exists to
      keep channels closed. Nothing warns at the bin, though the row says how
      many channels it is.
      A fresh list replaces the open template's name and rules, on purpose,
      so unsaved edits go when anybody saves any template. A new one goes
      without an id, or the server would make one called `__new__`.
      10 tests. Checked on the dev server: the real list request was refused
      for `manage_roles` and the tab showed "No templates yet". With a filled
      list, "Staff only" opened with its matrix, a cell cycled to allow, and
      the warning showed above Save. See `findings/permission-templates.md`.
- [x] `RolePermissionGrid` as `role_grid.rs` in Core and in the client, in its
      own Surface under the role editor. `ChannelPermissionMatrix` and
      `ScopePicker` were already done in the row about the sidebar dialog.
      Two layouts, picked by the container. The matrix draws when the name
      column and three role columns fit, 464px, and with fewer than three
      roles it never does. Otherwise it's the ladder, each role showing what
      it adds to the rank below.
      The comparison starts on the two editable roles closest in rank. The
      filter is a plain substring over the label, id and description, so
      "ban" finds "Upload a banner image" too. Five permissions are drawn as
      dangerous, and `kick_members` isn't one of them.
      One tick saves the whole role, so the port builds the save from the
      role definition, and a test checks that a tick keeps the invite flag, the
      auto-grant pair and `mentionable`. A draft fallback to an empty list
      never runs in normal use and can only bite in a race.
      17 tests. `scripts/permissions.mjs` now emits the groups too. The
      settings page takes a `ScrollHandle`, so `settings scroll` reaches what
      sits below the fold.
      Checked on the dev server with filled definitions: the matrix, the
      comparison down to "2 differ", the filter, and the ladder at 640 wide.
      See `findings/role-grid.md`.
      The two "When somebody joins" pickers are real selects now.
- [x] `ServerRoleEditorTab`'s other panels as `role_settings.rs` in Core and
      in `role_editor.rs`: mention, invite, auto-grant, and "When somebody
      joins" under the grid. The first role-editor row didn't list them.
      Editing an existing role commits as you go, each change saving the
      whole role. A new role waits for "Create role", because its id comes
      from the name.
      The invite note has a sentence for a built-in role, and the checkbox
      has a `disabled` for one. Neither can show, because the whole block is
      hidden for a built-in role.
      Auto-grant needs both numbers, says the copy, but a blank field saves as
      null and nothing stops you filling in only one.
      The guest default is disabled with a reason when the server says it
      takes no guests. When the server doesn't say, it stays live with a
      footnote, because the server might take guests.
      10 tests. `ui::with_italic` sets the *and* in the auto-grant note in the
      italic face.
      Checked with filled definitions: Trusted's panel with both checkboxes
      and the 7 days and 50 messages, and "When somebody joins" with the tier
      unknown and with accounts only. See `findings/role-settings.md`.
      New role is ported: held as `role_new` with the next free colour and
      rank 5, its name field takes the caret, and leaving it saves under the
      slug. A taken slug toasts instead, and the bin discards it. The list
      now comes from `server:roles:definitions` too, or a new role stays
      missing until the next `server:details`. Checked on a Rust server:
      "Trusted Friends" saved as `trusted-friends` with `#df6862`.
      The colour swatches pick, and the two auto-grant fields take input and
      save on blur when a number changed. A new role shows the same panels as
      an existing one: the mention and invite ticks and the auto-grant
      fields are held with the draft and go out with it when the name is
      left. Nothing here was built or run.
- [x] `ReportsPanel` as `reports.rs` in Core and in the desktop crate: the
      Reports tab, fetched each time it opens. People come first, then
      messages. Each attachment gets its image or file card. A message card
      confirms delete, close and ban, and a person card confirms kick and
      ban. Loading, a refusal, a lost connection and an empty queue each
      draw their own state.
      13 tests. `node scripts/gq.mjs reports fake|loading|error|confirm ...`
      fills it without a real queue.
      Checked against the dev server, which has no reports, and with a fake
      queue. With only `view_reports` and `manage_reports` the person card
      loses kick and ban, and the message card keeps all three, as Gryt does.
      See `findings/reports.md`.
      Clicking an image opens the lightbox, above the settings dialog.
- [x] `ReportUserDialog` as `report_user.rs` in Core and in the desktop
      crate, with `useReportUser` and the `useBlocks` list behind it. The
      reason is required and capped at 1000 UTF-16 units, the same count JS
      uses. The block offer starts ticked and is left out for somebody
      already blocked. Reporting sends the block as well, without waiting,
      and hides a DM with them.
      9 tests. `Composer` gained `max_utf16` for `maxLength`.
      `node scripts/gq.mjs reportuser open|fill|tick|block|submit|close`
      drives it.
      Checked against the dev server with a made-up id: it refused with
      `User not found`, and six seconds later the toast said the server was
      too old. Gryt does the same, because the hook only listens for its
      two answers. See `findings/report-user.md`.
      The field is three rows tall and wraps, as Gryt's `minRows={3}` is,
      and the member card's Report button and the user menu's Report open
      it. Checked with a 158-character reason, which wrapped onto the third
      row with the counter under it.
- [x] `reportDialog` as `bug_report.rs` in Core and in the desktop crate,
      with `buildReport` and `describeAttached` from `@gryt/core` and the
      status messages from `submit.ts`. Both kinds, the two folds, the log
      box with its changing line, the error box and the thanks screen.
      `http.rs` gained `post_with_headers` for `X-Gryt-App` and reads
      `Retry-After`.
      11 tests. `node scripts/gq.mjs bugreport open|fill|logs|attached|json|send|url|close`
      drives it, and `url` points it somewhere other than the real service.
      Checked against a local stand-in answering 429, 413 and 202.
      Nothing went to the real service. See `findings/bug-report.md`.
      Reports are signed as Gryt's are: an ES256 assertion in
      `X-Gryt-Identity`, from the key derived under `gryt:reports`, with the
      public key in the header and `bh` the hash of the posted bytes. A seed
      that won't open costs the signature, not the report. The field is five
      rows. The log box attaches the last five minutes of stderr, then
      the call timeline. The reader drains the pipe and drops what a
      stalled terminal can't take, so stderr never blocks. The account menu, About and the game-detection toast open the form.
- [x] `ServerNoticePanel` as `server_notice.rs` in Core and in the desktop
      crate, with `useServerNotice` behind it. `ServerDoctor` was already
      ticked further up. The server sends a kind and a version, and every
      word shown is in the client. The version is checked against `x.y.z`
      again on the way in, and anything else is dropped without a word.
      6 tests. `node scripts/gq.mjs notice <json>|off` hands it a payload.
      Checked with a version carrying a hostname, which was dropped, and
      with `1.4.2`, which drew. See `findings/server-notice.md`.
      Dismissals are kept under `gryt.dismissedNotices`, as Gryt keeps them.
- [x] `ServerReleaseNotes`, with `useVersionStatus` behind it. Opening
      Server settings sends `server:version:check` when you hold
      `view_server_status`, and `server:version:status` comes back into
      `Shared`. The version lines under the rail show the server, the SFU
      and the media worker the way Gryt's do, with a warning chip for each
      one that has an update. The server's chip opens What's new on the
      releases between the running version and the newest, on that
      server's channel. How to update sits under them, with three routes:
      Gryt CLI, Docker Compose and the desktop app. The commands are in a
      raised code block. The foot links to the server changelog. The copy is in
      Core's `whats_new.rs`. Checked against the dev server, which runs
      0.0.0 with 1.12.7 out. `node scripts/gq.mjs whatsnew server` does
      what the chip does, and the snapshot now carries the version status.
      Gryt's 16px spinner sits between the version and its chip while
      the check is out, and goes when `server:version:status` answers.
      `gq whatsnew checking` holds it on for a shot. The version shrinks with
      an ellipsis before the chip can leave the rail. The notes come from
      the changelog fetched at launch. Gryt fetches it again when the
      newest release isn't in it, so here "loading" and "didn't load" never
      show. On a server this app hosts, How to update says there's nothing
      to do instead of listing the three routes. Checked with a server the
      app hosts.
      The commands can't be selected with a
      click, since GPUI has no `user-select: all`.
- [x] `ServerPluginsModal`, `PluginPanels` as `server_plugins.rs` in Core
      and in the desktop crate, with `pluginCapabilityWording.ts`, the
      `server_info.plugins` parsing and `readPanel`. The dialog lists every
      plugin and what it may do, in words. It marks a `messaging` plugin
      with no copy here and drops a homepage that isn't http(s). Panels draw
      under the member list, sorted by addon id.
      7 tests. `node scripts/gq.mjs plugins open|close|set|panel|nopanels`
      drives both.
      Checked against the dev server, which names no plugins, then with four
      fake ones and two fake panels on Bokhylla, where the member list is
      short enough to see them. See `findings/server-plugins.md`.
      The server menu's Plugins opens the dialog (`server_menu.rs`).
      Addons fill the panels too, as wasm (ADDONS.md), and the list is read
      again on every `server:details`.
- [x] `EmoteImport`, `EmoteRow` — the same row as the ticked one under
      emoji, which has the details.
- [x] `DiscordImportDialog`, `DiscordImportCard`, `DiscordImportReceipt` as
      `discord_import.rs` in Core and in the desktop crate, with the
      formatting from `utils/discordImport.ts`. All three steps, the card's
      five states in the DM panel's import slot, and the receipt. "Import
      from Discord" in the DM panel opens the dialog now.
      8 tests. `node scripts/gq.mjs discord open|dms [expired]|next|job <state>|receipt|close`
      puts it in each state.
      Checked with `fakedms` on Carlo's DM: each step, the expired links
      turning red, and the running, missing and done cards and the receipt.
      See `findings/discord-import.md`.
      The import runs now, in `discord_job.rs` on Core's
      `discord_import_job.rs`, and the other side's import arrives tagged.
      `discord package <path>|pick <name>|start` drive it headlessly. Dates
      are in the computer's timezone, with the skeletons Gryt's options
      give: the language's own words on macOS and en-US elsewhere, as chat
      times are. The year in the picker stays UTC, as Gryt's does. Checked
      on the dialog's last step an hour ahead of UTC: the links' deadline
      read Mon, Dec 14, 12:41 AM, where UTC would have said Sun, Dec 13.
      Fixed on the way: the DM panel showed whenever a DM was selected, so
      it stayed beside a server channel after the Messages space closed.
      Gryt only shows it inside the space.
- [x] The Messages space's layout. Gryt swaps the channel column for the
      conversation list, and the info panel takes the member list's place.
      The port had drawn the list beside the chat and kept the channels, so
      a selected DM sat next to `#General`. Now the list takes the channel
      column's slot. The middle is `MessagesHome` until a DM is picked. The
      right is the DM's info panel, or nothing.
      With a DM picked, the middle is the conversation over MLS. A device
      with no MLS session shows Gryt's "isn't set up for end-to-end
      encryption here" line there, where Gryt draws it under an empty feed.
      Fixed on the way: the empty stand-ins for the voice panel and its grip
      each took a `gap-4`, so every view had 48px between the left column and
      the chat where Gryt has 16.
      Checked with `fakedms`: the space empty, with Carlo open, and closed
      again.

## Client — identity, devices and onboarding

- [x] `MainIdentity`, `identityClaimPrompt`, `saveWordsDialog`
      as `identity_prompts.rs` in Core and in the desktop crate.
      `MainIdentity` draws nothing, so it's `main_identity_changes` with
      tests. The two dialogs draw with their copy and widths: 36rem with
      the buttons in a row, and 30rem with the words panel.
      `node scripts/gq.mjs identity claim|words [shown]|off`.
      See `findings/identity-prompts.md`. `keyResetDialog` is gone, as
      Gryt dropped it in client #1241 (GRYT-2463).
      The claim's answers work (`guest_claim.rs`, `guest_claims.rs` in Core):
      the guest history and the yes/no per scope in local storage as Gryt keys
      them, the join signing a `gryt:link` proof on a yes, the rejoin, the
      outcome toast, Ask me later for this launch, the rail's "I've used this
      server before", and sign-out forgetting the answers. Checked on a
      Gryt server trusting a test CA: a yes moved the guest, owner included,
      onto the account; a no kept them apart. 40 seeds' links signed here
      pass the server's own `verifyIdentityLink` with the TS guest sub.
      There's no stored profile for `MainIdentity` to write into.
- [x] `signInApproval` and `linkedDeviceToast` as `pairing.rs` in Core and
      in the desktop crate.
      Core also has the words `linkDevice` and `approveDevice` use:
      `newDeviceWords`, `approverWords`, `deviceCap`, `useSecondsLeft`, and
      the line and grouping from `linkedDevices`. The dialogs are 28rem.
      The toast stays up 30 seconds, with Close and Your devices.
      `node scripts/gq.mjs pairing signin [reset]|warning|words|linked [servers]|off`.
      Checked sign-in with a reset date and the words open, and the toast
      on 3 servers. `handoverRequestDialog` and `approveThisDevice` are
      gone, as Gryt dropped them in client #1240 and #1241 (GRYT-2463).
      The sign-in half works now (`account_key.rs`): a certificate the
      identity service holds for approval opens `SignInApproval` with the
      sign-in kept, Use these words takes the words' seed and certifies that
      sign-in under it, I've lost every device asks for the 30-day reset,
      the code to type shows in the dialog itself, with Gryt's "Approve this
      device" copy and numbered steps, and moves into the link dialog once
      it's typed (a device with guest servers gets Show the code and the
      link warning instead), and at launch a reset that isn't
      yours opens the warning, whose Stop sends `reset/cancel`. An account
      with several keys sends the one-time `claim`, and "kept" shows the
      toast that this device holds the account key. A key the service no
      longer knows gets a new certificate, or waits for approval like a new
      sign-in (GRYT-2463).
      `SaveWordsDialog` asks on the device that made the seed, shows the words
      and remembers Remind me tomorrow. The words panel saves the file and
      shows the code. Checked against a test identity service: the proofs on
      status, reset, reset/cancel and both certificate requests pass the
      service's own `verifyProof` and name the seed key `identity-seed.ts`
      works out, and after the words the second request named the new
      seed's key. The words field is masked, as Gryt's password field is.
      Use these words isn't greyed out while the field's empty. Use another
      account signs out first, as Gryt's `loginAnotherAccount` does, so the
      next account doesn't inherit this one's answers to linking a guest.
      Deleting the account clears them too. A sign-in waiting for approval
      is kept in the Keychain next to the account, so quitting doesn't lose
      it, and at launch it asks again. The certificate request names this
      device's type, not always Mac. Off macOS the account file is 0600
      (GRYT-2565).
      The approve ask is in (`approve_ticket.rs` in Core, `approve_ask.rs`):
      a device told `approval_required` keeps the ticket and sends
      `device:approve:ask` on every join and to every server when a new
      ticket comes. A signed-in device that isn't waiting itself checks
      `device:approve:asked` as `checkApproveTicket` does (the identity
      service's ES256 key from its JWKS, this account, not expired, each
      `jti` once, three an hour) and shows Gryt's toast with Not me and
      Approve. Approve opens Link a device, Not me sends
      `device:approve:deny` and opens "That wasn't you?", and the waiting
      device gets "Your other device said no" with Ask again and the words.
      The toast has no device icon, and it shows on the server the ask came
      through, so it waits there when that server isn't open (GRYT-2565).
- [x] `linkDevice`, `approveDevice`, `pairingParts` as `linking.rs`, with
      their copy in Core's `pairing.rs`. The QR code is `qr.rs` in Core, our
      own encoder. It picks the same version and mask as `uqr`.
      `tests/qr_matches_uqr.rs` checks it against 320 codes from
      `scripts/qr-fixtures.ts`, at all four ECC levels.
      `parsePairingCode` is ported too. The dialogs are 26rem and 28rem.
      12 tests in `pairing.rs`.
      `node scripts/gq.mjs link new <phase> | link approve <phase> | link off`.
      Checked the code with a renewed note, the emoji compare, linked with
      history and a restart, a wrong code, and the confirm step on a server
      that's at 5 devices.
      The dialogs run on `pairing_run.rs`, with the emoji from the real
      exchange. The code has no letter spacing, since GPUI has no tracking. Progress with no total
      sits at a third where Gryt's slides.
- [x] `AuthLoadingOverlay` and `welcome` as `first_run.rs` in Core and in
      the desktop crate, with Gryt's `logo.svg` copied into the assets. The
      splash covers the window on `--gryt-bg`. It shows the wordmark and the
      48px owl, a 168px hairline with a runner crossing it every 1.4
      seconds, and one line under it. That line turns into the slow one
      after 5 seconds, or names the account service when it's down or
      you're offline. The welcome is 27rem: Sivert's message in a bubble
      and the two buttons, Get a tour with the 18px owl and I'll look
      myself. 1 test.
      `node scripts/gq.mjs firstrun splash [slow|down|offline]|welcome|off`.
      Checked the welcome and the splash with accounts down and with the
      runner moving.
      `Dialog.Popup`'s 16px gap between children was missing from the
      shared popup. It's in now, so the identity, pairing and linking
      dialogs got it too.
      Both open at launch now. The splash is up on the first frame and
      fades out over 450ms easeInOut (150ms with reduced motion), and the
      welcome opens behind it until it's been closed once, kept as
      `gryt.hasSeenWelcome` in local storage the way Gryt keeps it. Any
      close counts, as in Gryt, and so does `firstrun off`. Checked live on
      a fresh profile, a relaunch after closing it, and the fade with
      `firstrun splash` then `off`.
      Gryt's splash waits for Keycloak to settle, which is a token refresh
      for a kept session and up to 12 seconds when accounts are down. The
      port reads the account from disk and has nothing to wait for, so it
      only fades, and the slow and accounts-down lines only show from the
      debug socket. The splash line swaps where Gryt crossfades it. The
      Norway flag shows as the letters NO, since Windows has no flag emoji.
- [x] `OnboardingTour`, `GuideOwl` and the tour's `steps.ts` as `tour.rs`
      in Core and the desktop crate, with `owl.rs` drawing the owl from
      Core's `guide_owl`. Gryt's tour has been the owl since GRYT-2041, with
      no card or cursor. Core has the six steps in Gryt's current words, with
      mood, point, enter and viaIfHidden, the clock (3.6s hello, 260ms fade,
      500ms force, 420ms hops, 650ms settle, 1.3s flight, 2.5s to wait for a
      control, 2.6s goodbye) and where the owl sits. Every control the tour
      names carries an `anchor`, the way `data-tour` does. The hops really
      click them, so the avatar opens its menu, Settings opens, the X closes
      it and the add-server dialog opens on Join. The bubble, the n/6 pill
      with Skip, Back and Next, the 8px cut with its accent ring, Escape and a
      second Escape all work as Gryt's do. 9 tests.
      `node scripts/gq.mjs tour [n|off|escape]`. Checked on Windows: all six
      steps land, then the goodbye closes it.
      The scrim is one painted path, the window with a rounded hole cut out by
      the even-odd fill, so the hole's corners are round like the ring's.
      The owl ducks behind the ring and drops its bubble and controls while a
      masked field is focused, as `usePasswordFocused` does. The paws throw the
      web's shadow 4 units up, at one drawn pixel since 4 units are under half a
      pixel at 96px, without the 1.5 blur. A target below the fold is scrolled to
      once per step by the least scroll (`scroll_nearest`), on the settings pages,
      the add-server dialog and Welcome, which call `tour::follow`. The owner tour
      (`ownerTourSteps`) is in: four steps over server settings, with `server-name`,
      `server-join`, `server-uploads` and the Roles tab as anchors. It starts once per
      device for the owner of the server in view, kept as `gryt.hasSeenOwnerTour` in
      the local store, and from Show me around on the server's profile page. The
      web's one Overview tab is Settings pages here, so the steps open Profile,
      Joining and Uploads.
- [x] `termsPrompt` as `terms.rs` in Core and in the desktop crate, with
      `@gryt/core`'s `termsAgreement` from the published 0.32.0. Sending
      from the composer waits on it, the way `ChatEditor` does: the draft
      stays in the box while the 32rem dialog asks. Agree stores the
      agreement in `gryt-rs/terms-agreement.json` next to the install id,
      then sends and empties the box. Not now leaves the draft. Newer terms
      cover older ones. 2 tests. `node scripts/gq.mjs terms [off]`, and
      Agree there really sends "hello". Checked the dialog.
      `whatsNewSince` is `whats_new.rs` in Core, using the
      `compare_versions` that `security_notices.rs` already had. It covers
      which releases to show after an update, betas folded into one entry,
      and a server's releases ahead. 4 tests.
      `vaultUpgradePrompt` draws nothing and only acts for a signed-in
      account, so there's nothing to port until accounts are.
      Enter and Escape answer Not now on the terms dialog, as Gryt's
      focused Not now does. Tab doesn't move to Agree. Search isn't gated,
      the same as in Gryt.
- [x] `whatsNew` and `WhatsNewDialog` as `whats_new.rs` in Core and in the
      desktop crate. The releases are the `app` and `server` lists from the
      `changelog.json` fetch the security notice already made. Core has the
      kind order with security first, the labels, the area headings in the
      site's order with Other last, the dates, and every line the dialog
      says. The dialog is 28.75rem and at most 38rem tall, with the body
      scrolling between the greeting and the foot. It has the logo mark,
      the newest release's picture when it's on gryt.chat, a pill per
      change, the security block in danger red, and an area heading with
      its icon. Read the post sits inline at the end of the line, and the
      foot has Read more or Full changelog with Done. The same dialog does a server
      that's behind. 3 tests, on top of `whatsNewSince`'s 4.
      `node scripts/gq.mjs whatsnew [version [seen]] | whatsnew ahead <server version> | whatsnew off`.
      Checked 1.15.5 alone, 1.15.5 since 1.15.2, and a server on 1.12.4,
      all with the real changelog.
      It opens by itself the first time a version runs, as `WhatsNew` does.
      The version it last showed is in `gryt-rs/whats-new-seen`. With nothing
      recorded and no server joined it just records the version, and it only
      records once the dialog has shown. Not run: the port's own version is
      0.1.0, which has no line yet.
      The area headings pin at the top while their rows are on screen and the
      next one pushes them off, as `position: sticky` does. GPUI has no sticky,
      so a copy is drawn over the heading from the section's measured span.
      The pill column is as wide as the widest pill drawn, measured from an
      invisible copy of each pill, and under 380px of card each pill goes above
      its own change. The card is the window less 3rem, up to 28.75rem.
- [x] `updateAnnouncement` and `serviceStatusBanner` as `update_toast.rs`
      and `service_status.rs` in Core, and `service_banner.rs` in the
      desktop crate. Core has the toast's state machine from
      `updateToastState.ts`: Announced raises the toast, the other statuses
      only move it along, and a dismissed one stays down until a retry. It
      also has `serviceStatus.ts`'s picking of the newest live announcement,
      the reach check and the choice of banner. The strip runs across the
      top above the panels, tinted with the tone's 9 step at 10%, with its
      glyph, the Status page link and a dismiss keyed on the text. The
      toast has the version pill, the progress bar while it downloads, and
      the subtitle with its action. 4 tests.
      `node scripts/gq.mjs banner outage|warning|information <message>|unreachable|offline|off`
      and `node scripts/gq.mjs update announce <v> [store|waiting]|download <pct>|ready|installing|failed|uptodate|off`.
      Checked the unreachable and outage strips, and the toast downloading
      and ready.
      `browserBanner` only shows in a web browser, so the desktop app never
      draws it, the same as Gryt's Electron build.
      `service_watch.rs` does the watching, as `ServiceStatusBanner` does.
      Launch checks the issuer once with the 6 second timeout, and asks the
      status page and the site only when that fails. While you're signed in
      or launch found trouble, it reads the announcements every 60 seconds,
      probes accounts only when nothing is announced, and shows the strip
      after two failures in a row. A later check that reaches accounts
      clears launch trouble, so a guest stops watching. 1 more test.
      `GRYT_RS_STATUS_PAGE` points it at another status page.
      Checked live against a local status page and issuer: the unreachable
      strip at launch, the newest live announcement taking over on the next
      read with the archived one skipped, and the strip going and the
      polling stopping once the issuer answered.
      A dismissed strip stays dismissed across runs, keyed on its text and
      kept as `serviceStatusDismissed` in the user store, where Gryt keeps
      it in `localStorage`.
      The port asks the OS whether it's offline, as Gryt does with
      `navigator.onLine`, and checks again the moment it's back (`os_online.rs`).
      Offline skips the probes and shows the offline strip. macOS uses
      SCNetworkReachability, Windows polls INetworkListManager every 3
      seconds, and Linux polls NetworkManager's State over D-Bus every 3
      seconds, with no NetworkManager counting as online. The state
      mappings are unit-tested; none of it was built or run. Waking is
      covered by the timer, which is due when the machine wakes, where Gryt
      also listens for the tab becoming visible. Gryt's quiet sign-in retry
      once accounts come back isn't here. On macOS and Windows the updater raises the toast itself, and its
      action downloads or restarts (see `updater.rs` below).
- [x] `InviteAcceptModal` and `leaveServer` as `invite_dialog.rs` in Core
      and `invite_accept.rs` in the desktop crate. Core has
      `inviteDialogView`: which line to say, when the code field and the note
      show, and whether the button is Accept Invite, Ask to join, Join, Sign
      in to join or Go to Server. It also reads `/info` and has every line
      both dialogs say. The invite dialog is 26.25rem and looks the server up
      for real. It tries the scheme remembered for that host first (plain
      when there's none), and the other scheme only when nothing answered,
      with Gryt's 8 second ceiling, and remembers the one that answered, as
      `useServerJoin` does. A 404 reads as private. A 410, or nothing
      answering, asks Gryt Cloud about a `.gryt.host` address and says it
      was closed, is paused or is down, with `cloudStatusLine`'s words. The
      icon comes over the scheme that answered (GRYT-2565). It shows the
      96px server picture, round, with the generated planet when there's no
      icon. Under that come the name, the description, the address in mono
      and the member count. Go to Server switches to it when it's already in
      the rail. The leave dialog is 28rem, with the danger button for a
      leave and the primary one for a remove. 5 tests. Remove from sidebar
      runs `removeServers`. Leave server sends `server:leave` and takes the
      server off on `server:left`, as the web's `leaveServer`: up to five
      tries six seconds apart, then off anyway with Gryt's warning. A refusal
      (`owner_cannot_leave`, `leave_failed`, `not_registered`, or a bare
      string) keeps the server and shows the server's words. The tries run
      on the 100ms engine timer, so a hidden window still finishes a leave.
      `node scripts/gq.mjs leaveserver confirm` presses the dialog's button.
      Checked a leave and an owner's refused leave against a throwaway server.
      A listed server refused for want of a code doesn't count as joined, so
      an invite for it joins and its open socket sends `server:join` again.
      `node scripts/gq.mjs accept <host> [code|-] [refused] [asked] [guest] | accept off`
      and `node scripts/gq.mjs leaveserver leave|remove|off`. Checked an
      invite with a code, one to a server you're in, one to an address
      that never answers, and the leave dialog.
      Join does one join first, like the add-server dialog's. Getting in
      adds the server with the code and switches to it. A refusal shows
      the server's message under the code field. An approval wait shows
      Gryt's alert. Checked with a wrong code against an invite-only
      server, which answered "Invalid invite code." `node scripts/gq.mjs
      accept join` presses Join. Sign in starts the account sign-in
      (`account.rs`), and the dialog passes whether an account session is
      stored, so a signed-in account isn't asked to sign in. The code
      field normalises as you type, as Gryt runs `normalizeCode` on each
      change: whitespace goes and it lowercases, and when that changes the
      text the caret goes to the end, as a controlled input's does. It's
      the same field as the add-server dialog's code, which Gryt normalises
      the same way. Checked by typing a code with capitals and a space into
      an invite from a local server, which came out "abcd".
- [x] `discovery` and `useLanDiscovery`, with the raw mDNS browse from
      `electron/lanDiscovery.ts`, as `lan_discovery.rs` in Core and
      `discovery.rs` in the desktop crate. Core builds the `_gryt._tcp` PTR
      query and reads replies, compression pointers included, into servers
      from their PTR, SRV, TXT and A records. One instance seen on loopback
      and on the LAN keeps the LAN address. The desktop binds 5353 with
      SO_REUSEADDR, set through a few lines of Winsock since std can't, and
      joins the multicast group. It queries every 15 seconds. The broadcast
      button under the rail's + opens the pane, with a count of new servers
      on it. The pane takes the server view's place and has the header with
      Look again and the intro. It searches for 4 seconds before the empty
      state. Each card has the server's icon at radius-md, the name, a New
      chip for this visit, the address and Join. Servers already in the
      rail are left out by address, the way Gryt does. 4 tests, and the
      parser read a real capture from Bokhylla. `node scripts/gq.mjs discovery`.
      Checked it live: both local servers turned up over mDNS. They show
      as not joined, since the port reaches them on 127.0.0.1 and mDNS
      gives the LAN address. Gryt compares addresses the same way.
      Join looks the server up, then does one join first. Getting in adds
      the server and switches to it. A refusal shows on that card. When
      it's about an invite, Use an invite next to it opens the add-server
      dialog. Checked against an invite-only server on the LAN, and the
      card said "Invite required to join this server." `node
      scripts/gq.mjs discoveryjoin <name>` presses it. Add a server opens
      the add-server dialog. On macOS it browses and resolves through
      mDNSResponder (`DNSServiceBrowse` and `DNSServiceResolve` in
      `dns_sd.rs`), as Gryt does with `dns-sd -B` and `-L`, so the address
      is the SRV host name and a server that leaves is dropped. When that
      can't start it falls back to the sockets, IPv6 as well as IPv4, as
      the App Store build does: `ff02::fb` joined and asked on each
      interface with a link-local address (`ipv6_browse`), the SRV target
      standing in for the sender. Not seen on a Mac yet. The cards are one column wide as
      `auto-fill, minmax(280px, 1fr)` makes them (`card_width`, from the grid's
      measured width), so a short last row keeps the column width.
- [x] `lanServerMemory.ts`: the servers on this network you've already
      looked at, kept per device in `%APPDATA%/gryt-rs/lan-servers.json`
      under Gryt's own `lanServersSeen` key. A server seen once isn't New
      again after a restart, and one that drops off the network and comes
      back isn't either. Before this, the seen set lived in memory, so
      every launch counted every server as new. The port has no dismiss
      button yet, so `lanServersDismissed` is kept as it is and not used.
      Gryt's move from the old per-user keys has nothing to move here.
      Checked: opening Discovery saved both dev servers' LAN addresses, and
      after a relaunch neither card was New.
      The socket loop, the 15-second re-query and the seen set moved into
      `gryt-session`'s `lan_scan.rs` (GRYT-2523), so the phone apps run the
      same code. The desktop keeps the file and the cards. The query asks for
      multicast replies, as the TS does, since on Apple unicast answers go to
      the system responder's socket. If 5353 can't be bound the scan reports
      "couldn't listen on port 5353" and finds nothing: servers answer to
      the group on 5353, so another port would never hear them. 4 tests
      against a fake responder.

## Client — settings (52 components)

- [x] `settings`, the user settings dialog's shell, as `user_settings.rs`
      in Core and in the desktop crate. Core has the destinations as the
      desktop release build has them, how a saved tab resolves (a bare
      destination, a bare page name like "audio", or "account/security"),
      and `settingAnchorId`. It also has the 73-entry search index, which
      `scripts/settings-index.ts` writes from Gryt's own `settingsSearch.ts`,
      and `matchSettings` with its typo tolerance. The fixture test runs 20
      queries through Gryt's matcher and checks the order matches. The
      dialog is 60rem wide and at most 700px tall. It has the close button,
      a search field with its clear button, and the 220px rail with You,
      App and Servers headings. A category opens to show its pages, with
      the rule down the left, and Support Gryt is pinned at the bottom in
      the accent. Typing searches, and a hit lands on its page. The New
      device linked toast and the approve dialog's Your devices button open
      it on Security. 2 tests in Core plus the fixture test.
      `node scripts/gq.mjs usersettings [tab]|off`, and `type` writes into
      its search while it's open. Checked Security, a search for "mic", and
      Support.
      A hit scrolls its setting to the middle of the page and flashes it
      for 1.6s (`anchored`), and Enter picks the first hit with the query
      kept, as Gryt's. `node scripts/gq.mjs usersettings hit <query>` does
      what Enter does. Checked "mic" then Enter: Audio opened on Microphone
      volume, lit. A category's pages open and close on Gryt's 180ms tween,
      (0.4, 0, 0.2, 1) on height and opacity, rather than a spring.
- [x] The settings drawer (GRYT-2468), `settings_drawer.rs`. Below
      `useRoomForSettingsRail`'s width both dialogs put the rail in a drawer
      behind a menu button, over a scrim, sliding on `PANEL` rather than
      180ms ease-out. Replaces `SettingsPicker`. User settings' search
      sits in the drawer. Picking a page shuts it; a category with pages
      keeps it open. `settings drawer` opens it from the debug socket.
      Checked mid-slide and settled at width 700.
- [x] A DM message that gives up sending (GRYT-2465): `Message.failed`, kept in
      the MLS task's `Store` for the run, drawn dimmed to 0.5 on `QUICK` with
      the reason under it ("Not sent. ... Press Send to try again.") and its
      text back in the composer, as `useMlsConversation` does. Files don't come
      back. A send the server refuses fails at once; one held offline fails
      after its five minutes. Delete in the message menu drops the row.
      `dm failed <text>` draws a row. Checked with a rate-limited send.
      Channel sends queue too now (`send_queue.rs`, after Gryt's `SendQueue`).
      A channel send that gives up (GRYT-2667) keeps its dimmed "Failed to send" row with
      no links, and its text replaces the composer's once that channel is open, as Gryt does.
      The row shows at once, says "Waiting for the server" while the socket's
      down, goes again under the same nonce after 10s with no echo, and fails
      after five minutes or a second refusal. A mute or a non-retryable error
      fails it at once. After a reconnect the held sends go one at a time, in
      order: the next waits for the last one's echo or its 10s, as `SendQueue`'s
      flush does. Checked by unit tests only, not in the running app.
- [x] The DM info panel's toggle (GRYT-2469): `dm-info-toggle` in the DM header,
      after Search, open by default. Its slot folds on `PANEL` (`dm_info::slot`),
      with the row's 16px gap taken back, as `dm-info-slot` does. Pressing it
      with DM search open shows the panel and closes the search. Not here: the
      panel stepping aside for a call, which is in the DM calls row.
      `dm info x` presses it from the debug socket. Checked open and shut.
      `settingsComponents` moves to the account and profile row below,
      since nothing uses it until a page does.
- [x] `yourDevicesSettings`, `serverIdentitySettings`, and the parts of
      `settingsComponents` they use, `SettingsContainer` and `SettingGroup`,
      in `user_settings.rs`. Your devices has its heading and Add a device,
      whose Link a device opens the approve dialog. `MessageKeySection` only
      shows for a signed-in account, so it doesn't show here. Server
      identities has its heading, the line about remembering keys, Known
      servers with its count, and the dashed empty state. `fingerprint`
      groups a key id by eight the way the page does. 1 test. Checked both
      pages with `usersettings devices` and `usersettings servers/identities`.
      The device list under Add a device is `OwnDevicesSection`, read from
      MLS in `user_settings.rs`. Server identities reads the pins
      now. That has its own row under Known gaps.
      See `findings/settings-components.md` for why Gryt's advanced settings
      aren't cyan, which the port copies.
- [x] `profileSettings`, in `profile.rs`. The page has the All Servers tab
      and one per server, the 96px owl with its camera badge and hint,
      Nickname with its line for each tab, Sync to all servers, What you are
      doing, and the user ID with a copy button. Saving a name on All
      Servers changes the name new servers get and tells every server with
      `profile:update`. A server's tab tells that one only. The activity
      goes to every server with `presence:activity`. Both save on Enter and
      when the box loses focus. The user ID is `device:ephemeral`, which is
      what Gryt shows when it can't store anything, and the port can't.
      Checked on both dev servers: a Bokhylla rename reached only Bokhylla
      and was put back, and an activity reached server A.
      Changing and removing an avatar work now, as `processAndUpload` and
      `handleRemoveAvatar` do. The camera badge opens the file picker. A
      still PNG, JPEG or WebP opens Frame your picture first, the
      `PictureCropDialog` the server picture uses, with `AVATAR`'s circle:
      the frame dims round it, and the card beside it wears the cut, as
      the web's `preview` does. Use this sends a 256px PNG. GIFs, animated
      WebP and video go up as they are. `profile avatar-crop <path>` opens
      it. The box maths matches Gryt's `pictureCrop.ts` on 400 cases in
      `tests/picture_crop_fixtures.json`, from
      `scripts/picture-crop-fixture.ts`. The card stays 320 wide, so the
      dialog is 32px wider than Gryt's. Not in: the dialog's arrow and
      plus/minus keys (GRYT-2405). Checked on two Rust servers: a corner
      pulled in 100px gave a 214px box of an 800 by 500 picture, and the
      cut went up to both. A
      picture over the limit is cover-cropped to 256px and stepped down
      until it fits. It goes to every server the tab covers that lets you
      upload one. Each of those then gets `avatarWorn: null`,
      `avatar:updated` and `members:fetch`. The limit is Gryt's: the
      smallest a server states, and never over 5 MB. Gryt tries WebP before
      JPEG, and `image` only writes lossless WebP, so the port goes straight
      to JPEG. Checked on both dev servers. A 96px green PNG came back from
      server A as 40,200,90 at 256px. A 10.8 MB one went out as a 35 KB
      JPEG, and Remove cleared both servers. Use this avatar everywhere is in
      on a server's tab, when that server has a picture of its own. Like
      `asUploadableAvatar`, it fetches the picture, draws anything but a GIF
      or WebP as PNG, since the server hands back AVIF, and sends it to
      every server. Checked: a picture put on server A only went to both,
      and Remove cleared both again. With five or more servers the tabs
      become a select, as `SERVERS_BEFORE_DROPDOWN` has it. That one's built
      and not seen, with only two dev servers. Video avatars and video
      banners play on the member card and the DM panel on macOS, muted and
      looped as `CardVideo` does. Each frame is drawn as an image, so the
      avatar can be round. A video goes up as it is (mp4, WebM, QuickTime,
      up to 25 MB), only to servers whose `server_info.video_profiles` says
      they take one, with the web toasts for none or some. Use this avatar
      everywhere sends a video to those servers and its still to the rest,
      as `copyVideoAvatar` does. Checked: refused by a server with no
      worker, taken by one whose worker says `video-v1`. The copy is built
      and not seen, with one server. On a card coloured whole, a video
      banner's frames are cut to the banner's shape and faded the way its
      picture is, as the web card's `mask-image` does (GRYT-2271). The owl designer is in. The camera badge asks first, as
      `AvatarChoiceDialog` does: design an owl, or upload a picture. The
      designer is `owl_designer.rs` in both crates, with `encode_worn` in
      `owl.rs`. It has the rail with its counts and new badges, the grid of
      your owl with each option swapped in, Colour with time of day and
      ears, Worn before, Surprise me, Copy link and Save as in all four
      formats. GPUI's own SVG renderer draws the rasters. Use this owl sends
      a 512px PNG and the worn code. A server that won't take a picture
      gets the code alone. Sync sends the stored code with the name.
      Checked on both dev servers: a teal owl in a bear hat went to both
      as a PNG, and both stored `----aw----acabab`. The 1024px PNG, WebP,
      JPEG and SVG all wrote, and the link came out as
      `ui.gryt.chat/avatars?name=Sivert&worn=…`. The tiles spring on hover
      and press as Gryt's do: 1.03, 0.96, and 1.04 and 1.06 for the one worn,
      on `ease-spring` over 500ms, in `press_scale.rs`. A new look fades in
      over the last for 250ms, ease-out, as `OwlPreview` does. A
      `gryt://owl` link opens the designer on its look, as below. The
      copy button's tooltip is Copy User ID, then Copied!. What you're playing has
      the Rich Presence and watched-programs sections. The tab lives in memory. The activity
      is stored under `activity` and goes out on the first frame. `profile:media-refused` is handled as
      `registerServerSocketEvents` does. A refused avatar or banner shows
      "That avatar couldn't be processed, so you still have your old one.
      Try a different file." Then the port sends `avatar:updated`, and the
      server sends the member list again. `profile:updated` needs nothing
      here. The server sends the member list right after it, and that's
      where the port reads your own name and avatar. `profile:error` is in:
      each server's refusal is kept and listed under the card page's
      preview as `<server>: <message>` in danger text, and Save clears
      them, as `cardSettings` does. The preview column scrolls, where Gryt
      scrolls the whole body, so the list stays reachable under Used
      before. Checked by renaming to `bot-x`, which the server refuses. The
      media refusal was checked with a local image worker: a PNG with a
      corrupt body was refused and the toast above showed.
      This device keeps your avatar now, as `avatarStore.ts` does, in
      `avatar_store.rs`: an upload any server took, or the owl's PNG, or a
      picture picked with no server to send it to. All Servers shows it,
      with Remove avatar, and a server's tab falls back to it and to the
      stored owl. Remove asks first, as `ConfirmDialog` does, and on All
      Servers the line reads "from Changes apply to all servers", as in
      Gryt (GRYT-2377). Removing it everywhere forgets the kept copy. Sync
      to all servers sends the kept picture or removes it everywhere, says
      Syncing..., and goes only to servers that are up. A server holding
      your video copies that instead, since a video's still isn't kept
      here. `syncAvatarToHost` is in too: the first member list after a
      join puts the kept picture on a server that has none of yours.
      What you're playing has its line under it. The avatar dims while it
      works and its tooltip is `bestSize`. Checked on two Rust servers with
      image workers: a picture on Alpha was kept, Sync put it on Beta,
      Remove on Beta's tab asked and cleared Beta only, a restart put it
      back on Beta, Remove on All Servers cleared both and the kept copy,
      and Sync then said "Profile synced to 2 servers".
- [x] `cardSettings`, `CardPresetTile`. Video banners go up where a server
      takes video (`card_page.rs`). The Core half is in.
      `card_style.rs` is `@gryt/ui`'s `cardStyle.ts` and `patterns.ts`: it
      reads a member's card style, checks it again, and turns it into the
      codes people share and back. `card_patterns_data.rs` holds the 306
      tile ids, generated from `cardPatterns.json`. 9 tests, taken from
      `check-member-card.ts`. JavaScript's `Number()`, `Math.round` and
      `URLSearchParams` each have a small Rust copy, so a pasted code reads
      the same way. `card_colour.rs` is `colour.ts`: the card's colours
      from the member's pick, with whichever ink keeps muted text at 5:1
      while moving the pick least. It gives what Gryt's own file gives for
      20 colours and 6 gradients, all 92 lines of
      `card_colour_fixtures.tsv`. Those came from running that file under
      bun. `card_vars.rs` is `cardVars.ts`: the card's attributes and
      variables, the pattern's ink and layers, and how strong the pattern
      can be before muted text drops under 4.5:1. It matches Gryt's for 12
      styles, 3 owls and both appearances, the 72 cases in
      `card_vars_fixtures.jsonl`. It also matches the 55 patterned cards in
      `card_vars_pattern_fixtures.jsonl`: dots, weave, contours, the two
      gradients, 3 tiles and 3 marks, over five colourings.
      `card_builtins.rs` is
      `builtinStyles.ts`: the five ready-made styles, the swatch, and
      Surprise me. `banner_colours.rs` is the pixel half of
      `bannerColours.ts`. Gryt's own files under bun wrote the 70 lines of
      `card_extras_fixtures.jsonl`: the five styles, 60 Surprise me cards
      from a seeded mulberry32, and 5 test banners. The Rust matches all of
      them. Surprise me draws its numbers in the same order, so a seed gives
      the same card on both. `card_pattern.rs` is `patternSvg.ts` and
      `scatter.ts`: the SVG each pattern draws, as the CSS layers the card
      puts over its banner. It reads the 306 tiles from
      `data/card_tiles.json`. That's Gryt's `tiles.generated.ts` written out
      as JSON, with pattern.monster's licence beside it. Gryt's own files
      under bun wrote the 109 lines of `card_pattern_fixtures.jsonl`: 6
      draws over the classic patterns, 7 tiles and 3 kinds of mark, plus 3
      scatters and 4 seeds. The Rust gives the same strings for all of them.
      `card_marks.rs` is `marks.ts` and `grytMark.ts`: the Gryt mark, a
      member's own owl head and a unicode emoji, the three things a scatter
      pattern strews. They match Gryt's for those 70 codes and 5 emoji. An
      image emoji needs a fetch, so it's left out, as it is in `marks.ts`.
      The page is in now, with your card drawn beside Open the card editor.
      The editor is the 64rem dialog, with Copy link, Paste link, Undo
      changes, Save and Close, Surprise me, and the card on the right. Its
      Colour pane has Owl colour, Solid and Gradient with the angle, Colour
      fills, Banner fade, Banner height and Outline. About you has
      pronouns, bio and status line. Save sends the whole card to every
      server as `cardUpdatePayload` does, in Core's `card_editor.rs`. The
      member card's renderer takes a preview now, which draws the buttons
      other people get and wires none. The colours are typed as hex, since
      GPUI has no colour input. Checked on server A: the saved card opened
      in the editor, and pronouns saved, reached the server and cleared
      again. The Pattern pane is in too. Every pattern is a swatch in your
      card's colours under its group, with Selected: above them, and Pattern
      covers picks the banner or the whole card. Customise pattern has Size,
      Rotation, Line weight, Strength, the fade, and the pattern's colour
      with Use the card's own, Shuffle and Reset. The Held at line shows when
      the strength gets turned down. Gradient stops with a position read now,
      which the Gradient and Dusk patterns need. Dusk's middle stop is drawn as two
      gradients, since GPUI's take two stops. It's only been checked on
      screen, not saved with a pattern yet. From your avatar is in as well.
      An owl is drawn 64 wide with GPUI's own SVG renderer, and an uploaded
      picture is fetched and decoded on its own thread. Both are then read
      by `banner_colours.rs`. A swatch makes the card solid in that colour
      across the whole card. Checked on server A with Sivert's owl and with
      an uploaded picture, which was removed again. Banners are in now. The
      member list's `bannerFileId` is read, and the picture is fetched once
      and cut to the banner's size. GPUI has no masks, so the card's fade
      goes into the picture's own alpha. A pattern only shows over the
      picture when Pattern sits puts it in front, as in Gryt. About you has
      the Banner group, with Upload a banner, Change banner and Remove
      banner, on the servers where you hold `upload_banner_image`. Save
      sends the banner first, and the card only goes if a server took it,
      as `sendBanner` does. From your banner is on the Colour pane.
      Checked on both dev servers: a picture went up, read as four colours,
      faded into a card coloured whole, and came off again. The crop dialog
      is in too. A still PNG, JPEG or WebP opens Frame your banner first.
      Drag moves the picture, and the wheel or the slider zooms it up to 4x.
      It never leaves a gap in the frame. Use this cuts it to 960 by 492 and
      sends a PNG, which is what Gryt sends where there's no WebP encoder. A
      GIF still goes up as it is. If every server refuses the banner now,
      the card stays unsaved and the banner stays picked, as in Gryt.
      Checked on both dev servers with a grid picture zoomed to 2.5x and
      dragged into its corner, and with a 10 MB GIF that both refused. A
      pinch zooms too, about the point between the fingers, through GPUI's
      `on_pinch`. Checked with a synthetic pinch of 0.5 from the debug
      socket: zoom went from 1 to 1.5. On macOS a video banner can be picked
      too, an mp4 or WebM where a server takes video, as `cardSettings`
      offers it. The preview plays it from its file, and Save sends it
      only to the servers that take one. `bannerHint` is the line over the
      buttons. Checked: with no server taking video, an mp4 gave Pictures
      only and wasn't picked. The upload to a server that takes it isn't
      checked, since the test server has no worker. Presets are in. Every Save keeps the card under Used
      before, below the preview, with the banner it had. The newest come
      first and 12 are kept. They're in `card-presets.json` in the port's
      data folder, with the banners as files in `card-presets/` next to it.
      Gryt uses IndexedDB. Picking one puts its colours and its banner back
      in the editor, and Save sends them as usual. The × forgets one. Gryt's
      one-time move of the old `memberCardHistory` swatches is left out,
      since the port never had them. Checked on both dev servers. Three
      Saves kept three presets. The same card saved again with a banner
      replaced its copy without one. Picking it brought the banner back.
      The banner picture is also rounded at the card's top corners now.
      With a game is in too, ticked by default as in Gryt. The preview
      shows your own game, or Gryt's sample Minecraft one when you aren't
      playing. The label says Show your game while you are. Light app and
      Dark app are in now. The preview is drawn in the theme in use at that
      appearance through `theme::scoped`. It starts on the window's. A card
      takes its own light or dark variables from the same place, so cards
      in a light window are light too. Checked: Light app drew the card on
      the light surface with the window dark, and Dark app put it back. The icon pattern draws
      now, and Choose icon is in. `card_icons.rs` holds every Phosphor
      icon's regular weight, 1512 of them in 660 KB.
      `scripts/card-icons.mjs` writes it from the same defs Gryt's
      `phosphorIcons.ts` reads. Before, a card with the icon pattern drew
      nothing. The chooser searches by name, with the current icon first
      and 48 at a time. Checked on server A: coffee found coffee and
      coffee-bean, and picking it strewed cups over the banner. Choose
      emoji is in for the Unicode set. It opens the chat's emoji picker
      under the button, with no Recently used group. A pick goes on the
      card rather than on a message. Checked on server A: the default ✨
      drew, and 🦉 strewed owls with the button reading Choose emoji · 🦉.
      Server emoji are in the chooser now too, under This server, picked
      as `server:<name>`. The card draws one from its picture, looked up on
      the server on screen as Gryt does. The picture is shrunk to 128px and
      sent to the SVG renderer as a PNG data URL. Checked on server A with
      an emoji uploaded for the test and deleted after. It strewed over the
      banner, and the emoji swatch showed it too.
- [x] account and profile: `ToggleSetting` and `SliderSetting` from
      `settingsComponents`, `accountSettings`,
      `localIdentitySection`, `messageKeySection`, `recoveryWords`,
      `ownDevicesSection`. The shared switch is `ui::switch`, at Gryt's 40 by
      24 with an 18px thumb. `ToggleSetting` is `user_settings::toggle`.
      `accountSettings` signs in for real (`account.rs`): the browser opens
      Gryt's Keycloak with PKCE, a listener on 127.0.0.1 takes the code
      (Keycloak allows any loopback port), the identity service certifies a
      fresh account key with the seed's proof, and the app starts again
      answering challenges with that certificate where a server takes the
      account tier. The tokens, key and certificate are one Keychain item;
      a certificate near its end is renewed at launch. Every identity-service
      call refreshes the access token first when it's within 30 seconds of
      its end, as `getValidElectronToken` does, and a running app refreshes
      it ahead of time on `keycloak.ts`'s schedule, backing off 30 seconds
      to five minutes while Keycloak doesn't answer. A rejected refresh
      signs this device out with Gryt's "session has expired" toast
      (GRYT-2565). Signed in, the page
      has the Gryt account chip, Email and Gryt ID hidden until clicked,
      the note and Sign out, and the account menu has Signed in as, Use
      another account and Sign out. With the GrytRS profile the seed comes
      from iCloud Keychain, so it's the account's. Checked live: signed in
      to a real account and joined the test server on the account tier.
      Signed out, the page is as before: the No account chip, the info
      Alert, Sign in with Gryt (Waiting for sign in while the browser has it)
      and Sign in with your phone. Signed in, it also has Registered (the
      token's `created_at`, when the realm sends it), Manage your account
      (Change password, Change email, Recovery codes) and Delete account,
      each a `kc_action` round trip; a deletion signs this device out.
      The actions weren't run live. With advanced settings on, Auth server
      takes your own Keycloak realm and identity service
      (`gryt_custom_auth`, `gryt_custom_identity`), refuses an issuer
      without its identity service, and Back to Gryt clears both; signing
      in then says Sign in with your own auth.
- [x] `displaySettings` and `@gryt/ui`'s `Slider`, in `display.rs`. The
      slider is a 6px track on surface-raised with the accent filled to the
      value and a 16px thumb in the text colour, inside `py-2`. A press
      jumps to where it lands and a drag follows the pointer. The page has
      two sliders. Chat font size goes from 10 to 24, with a preview line in
      that size. Standalone emoji size goes from 12 to 96 in steps of 4,
      with a 😀 preview. Both reach the chat. Messages are set in the chat font size, with headings
      at 1.4, 1.2 and 1.1 times it and code at 0.85, as Gryt's ems are. A
      message that's only emoji is drawn at the emoji size, line height
      1.25, the way `.emoji-only` does. `is_emoji_only` has 1 test.
      `node scripts/gq.mjs display <font> <emoji>` sets both. Checked the
      page and the chat at 20px.
      UI scale is the window's zoom, further down. A slider drag keeps
      following the pointer past the track's ends, as a pointer capture does.
      `is_emoji_only` asks the port's emoji catalogue. Gryt tests
      `\p{Extended_Pictographic}` instead. A glyph the catalogue lacks
      doesn't count here. Both sizes are stored between runs, in
      `local-storage.json` under Gryt's `theme.*` keys. No emoji-only message was on the
      dev server to look at.
- [x] appearance: `appearanceSettings`, `themeEditorPanel`, `themeLibrary`,
      `themePreview`, `importThemeDialog`. These pages need `@gryt/theme`,
      which is coming to Core as `theme/`. `theme/oklch.rs` is its
      `oklch.ts`: OKLCH to and from hex, the dark and light hue and neutral
      scales, the alpha overlays and WCAG contrast. Gryt's own file under
      bun wrote 189 rows, and the Rust gives the same numbers and strings
      for all of them. `theme/create.rs` is `createGrytTheme.ts`: the
      tokens Gryt ships, and every CSS variable a theme turns into, with the
      scales and the motion and font overrides. `theme/motion.rs` is
      `motion.ts`. 32 rows from Gryt's own code match, the default dark and
      light themes among them. `theme/document.rs` is `theme.ts`: a theme
      as a document, and the link and JSON it travels as. It reads and
      writes them the way Gryt does, down to a JSON key like `toString`
      counting as a colour, because JS's `in` finds it on every object. 149
      rows from Gryt's own file match: 54 links and JSON documents, 25
      random themes encoded, read back and turned into variables, and the
      small checks for names, hex and font stacks. `Number()`, `String()`
      for numbers and `URLSearchParams` now live in Core's `js.rs`, where
      the theme and the card share them. `theme/presets.rs` is
      `presets.ts`: Gryt's 47 presets in its ten collections, with the data
      in `data/theme_presets.json`. Each one's link and CSS variables match
      Gryt's in both appearances, 94 cases. That's all of `@gryt/theme` in
      Core. `theme/editor.rs` is the theme editor's logic from `@gryt/ui`:
      the contrast report, generating a theme and repairing one, with the
      labels the editor shows. `theme/share.rs` writes a theme out as code
      or JSON and reads one back. Gryt's own code wrote 117 rows: 20
      generated themes, the 47 presets and three broken links, each
      checked, repaired and shared, plus 40 contrast fixes and 7 imports.
      The Rust matches all of them. Contrast ratios are compared to ten
      places, since JavaScriptCore's `pow` and the CRT's differ by an ulp on
      some inputs. `theme/fonts.rs` is the editor's font list.
      `theme/saved.rs` is the client's `useCustomThemes`: the saved list,
      its storage, and which theme is in use. Gryt's own hook ran under bun
      with stand-ins for React and `localStorage` and gave 30 rows. The
      Rust matches all of them. That includes a bug in `@gryt/theme`. A
      theme with `lightHue: null` comes back from storage or a link with
      Gryt's violet light hues, so a saved Ember is violet in light mode. 39
      of the 47 presets have a null `lightHue`. The port keeps the bug,
      since the fix belongs in `@gryt/theme`. `theme/settings.rs` is the
      client's `useTheme`: appearance, accent, grey, radius, the emoji and
      chat font sizes, message style and UI scale. It reads from any store,
      with Gryt's defaults and clamps. 67 rows from Gryt's own hook match,
      odd stored values among them. An appearance of `blue` stays `blue`,
      and an emoji size of 500 stays 500 until somebody moves the slider.
      The window takes the theme now. Every colour goes through
      `theme::rgb` and `rgba`. They look the dark default up in a table
      built from `create_gryt_theme` for the theme and mode in use. A tint
      written as `(token << 8) | alpha` keeps its alpha. Every alpha step is
      in the table, so the components' own copies of them follow too. Three
      steps share a dark value with another but part from it in light, so
      each is nudged by one to be its own key. The Theme page has Mode, with
      System following Windows, and Typefaces from Google, stored under
      `googleFontsEnabled`. Checked: Light recoloured the whole window,
      survived a relaunch, and the title bar's text stayed readable. The
      theme library is in too. Gryt's 47 presets sit in their ten
      collections, with Yours after them once a theme has been imported.
      The collection holding the theme in use starts open. Each row draws
      `ThemePreview`, the server view at a fifth of its size in that theme's
      own colours. Picking one stores `preset:<id>` under
      `theme.custom.active`, or nothing for Gryt's own. The window takes it
      at once. The pencil opens the theme in the generator, and an imported
      one also has Copy link and Delete with Gryt's confirm. Checked:
      Dracula recoloured the window and Gryt's own put it back. Import a
      theme is in too. It reads a generator link or its JSON with
      `decode_gryt_theme` and fills the name from the link. Then it shows
      Gryt's preview of buttons, a chip and two bubbles in the incoming
      theme, with a Light switch. Save and use it keeps it under Yours and
      puts it in use. The preview is drawn with `theme::scoped`, which swaps
      the colour table while those elements are built. Checked: junk and bad
      JSON each gave Gryt's message. A Nord link saved as Nord from a link
      and survived a relaunch with Yours open. Delete through its confirm
      put Gryt's own back. Copy link wasn't pressed. The theme editor is
      in, in part. Open editor on the Theme page floats Gryt's panel over
      the app, and the window draws the draft as it changes. The header has
      Revert, Link and close, and the footer Not saved and Save as new
      theme. The top row has Preset, Name, Generate and Dark or Light. Under
      it are the editing line and the two checkboxes. Then every colour as
      a swatch and a hex box with its contrast warning, the six scale strips
      and the five radius sliders. Dragging the header moves it, and the
      spot is kept under `theme.editor.position`. Checked: a typed accent
      recoloured the window at once, Nord from Preset loaded with its name,
      and Revert put Gryt's own back. Type, the contrast report and Load
      one back are in now. Each role picks from Gryt's listed faces or
      Something else, with a Family name box and a line set in the face.
      The report lists all thirteen checks with their ratios and AAA, and
      Fix the text colours runs `repair_draft`. Load one back reads JSON or
      a link and switches to the appearance it was made in. Checked: text
      at #444444 failed 2 of 13, and the fix brought all 13 back. The Nord
      link loaded. Comic Sans MS typed into Body drew the sample in it.
      Motion is in now, which finishes the editor's fields. Speed is the
      multiplier with its readout, and Curve is Spring, Smooth, Linear or
      Draw one. The graph draws the named curves' samples. A bezier gets
      two handles to drag over the faint shipped spring, with the
      `cubic-bezier` line under it. A square slides on the draft's own
      curve, there and back at the scaled `springSoft`. Checked: the spring
      drew in its box, and a drawn curve's handle moved to 0.6, 1.3 and
      redrew above it. The port draws two animations, the splash runner
      and the spinner, and both have fixed timing in Gryt too, so neither
      follows a theme. The hover fades and the chat
      pops and reveals take their speed from the editor's duration
      multiplier (read off `--gryt-dur-fast`) by stretching the spring in time. The
      other springs stay at their shipped speed. The swatch opens a picker now. Gryt's
      is `<input type="color">`, which in Electron opens Chromium's own: a
      saturation and value square over a hue strip. The port draws the
      same two, both draggable, with the maths in `theme/picker.rs`. The
      hue holds when you drag into grey. Checked: the strip at 0 and the
      square's top right turned the accent #ff0000 across the window. The
      swatch was opened from the debug socket, not by a click. The
      eyedropper beside the strip is in now. Chromium's picks a colour from
      anywhere on screen. The port captures the monitor under the pointer
      with GDI, shows it frozen in a borderless window over that monitor,
      and a click reads the pixel. Escape or a right click gives up.
      Checked: a pick inside the port's window read #1a1d24, the same pixel
      a capture of the window has there, and the accent took it. Cancel
      closed the cover and picked nothing. Not checked: a real click,
      Escape, and a second monitor at another scale. There's no loupe like
      Chromium's. The warning's tooltip names the check and its ratio. The radii
      follow the theme now, read from its `--gryt-radius-*` variables. Gryt
      Rounded's 8px corners reached the channel pill, the avatars and the
      panels. A shape drawn with GPUI's own `rounded_full()` stays round,
      the composer among them. Fonts follow the theme too. A stack that
      starts with Atkinson keeps the bundled faces. Anything else draws in
      the first face in the stack this machine has, with CSS's generic
      names read as Segoe UI, Georgia and Consolas. Checked: Comic Sans MS
      typed into Body in the editor redrew the whole window in it. Bold and
      italic inside a message keep their weight and slant under a theme's
      own face, as highlights merged over the line's own. Checked with a
      message of plain, bold and italic in Comic Sans MS, and with a table
      and a heading above it. Headings stay in the body face. Gryt's
      client never uses `--font-display`, and only the ui docs site sets
      headings in it.
      The two sizes, the message style and its side are stored between
      runs now. Typefaces from Google fetch the faces a theme names (#263,
      after #262 let a TLS close without `close_notify` end a response). The
      eyedropper uses AppKit's `NSColorSampler` on macOS, with its loupe
      (#264). CSS's generics land on Helvetica Neue and Menlo on a Mac
      (#265). UI scale and Ctrl/Cmd +, − and 0 are the window's zoom, added
      to the GPUI fork in zed-gpui#14 (#267). Not tried: a real mouse while
      zoomed, since the debug pointer skips the platform path.
- [x] `messageStyleSettings`, in `message_style.rs`. The page is in under
      Appearance > Messages, with both groups of cards and Gryt's drawn
      previews. Compact is in the chat. The time sits in a 60.58px column,
      which is 8.5ch of Atkinson Hyperlegible Next at 11px, measured on
      app.gryt.chat. The name and the message follow on the text's
      baseline. A system line puts its time in the same column.
      `node scripts/gq.mjs msgstyle <style> [left|right]` sets both.
      Checked the page and the chat in compact. With yours on the right,
      cozy flips the avatar and the name line, right-aligns the text and
      indents a continuation from the right. Compact reverses its row and
      puts its time on the far side. Bubbles hug their text, at most 85% of
      the row or 680px, with 10px of padding. Yours are accent-4 and
      everyone else's neutral-4, a step lighter on hover. Your own bubbles
      on the right have no avatar. Checked all three styles on both sides
      on server A.
      Both choices are stored between runs the same way.
      Mini mode (a window 520px or narrower, with a mouse) keeps only the
      open channel, drawn flush: no server rail, channel list, voice panel
      or member list. Compact there puts the time and name at the start of
      the first line and the text wraps back under them. A message that
      opens with a quote, code or a picture gets them on a line of their
      own. Checked in a 480px window on the Mac.
      In the direct messages space the list fills the window until a
      conversation is picked, and a back button in its header returns to
      the list. The list has no pin toggle there, as on the web.
      A conversation's header there has the back button, the chat glyph,
      the name, then presence (or how many are online in a group) and the
      server chip. Search and the info toggle aren't in mini mode, as on the
      web.
      In a right-aligned message, a poll's question and footer go right with
      it. Its options stay left, since `.poll-option` sets `text-align:
      left`. A link card and an attachment go right, because nothing in
      them resets the alignment.
- [x] `twoPersonLayoutPicker`, in `tile_picker.rs`, under the tile layout
      and only for the two grids, since Fill the view places two people
      itself. One large, one small is the hero with you in the corner,
      which is what the voice view always did. Same size now hands two
      people to the grid instead. Each swatch comes from the layout code
      under the grid rule that's picked, with the corner tile ringed so it
      shows at that size. Checked the page under Biggest tiles. The tile
      picker uses the same card for its options now.
- [x] `tileLayoutPicker`, in `tile_picker.rs`, on the Voice page under
      Voice & video. It offers Fill the view, Match Google Meet and Biggest
      tiles. Each one has a swatch drawn by the layout code the voice view
      runs. The grids show nine tiles at 880 by 495, and bento shows a
      share, two cameras and three people. Picking one sets the voice view's
      layout. Biggest tiles is new to the port. It's Gryt's `large` rule,
      the area rule at every size. `compute_grid_layout` and
      `grid_capacity` take it now. 1 new test, 15 in all. Checked the page
      with Meet picked: four tiles over five, as Gryt's comment says.
      The rest of `voiceSettings` is in now: eSports mode, the AFK timeout
      and the connect and disconnect sounds.
- [x] `SmileySettings` and the smiley half of `remarkEmoji.ts`, as Core's
      `smileys.rs`, with the 137 smileys in `smileys_data.rs` generated from
      Gryt's own `SMILEY_MAP` by `scripts/smileys.ts`. A smiley becomes its
      shortcode before the message is parsed. The longest one wins at each
      place. It needs whitespace or the edge on both sides, and code spans
      and fences are left alone. The Chat page has the switch, on by
      default, then Enable All, Disable All and a chip for each smiley in
      Gryt's ten categories. A chip shows the emoji and its first smiley of
      three characters or fewer. A switched-off chip is dimmed, and that
      smiley stays as typed. The same
      script ran Gryt's `preprocessSmileys` on 14 cases, and the Rust
      matches all of them. A reply's preview line converts them too, the
      way `ReplyPreviewText` does. Both settings live in memory.
- [x] voice and video: `voiceSettings`, `audioSettings`, `cameraSettings`,
      `screenShareSettings`, `SoundSettings`, `pushToTalkModal`, `latencyPanel`
      Started: `audioSettings`'s first two sections are in
      `audio_settings.rs`. The voice preset select shows Core's `preset_of`.
      Picking one does what `choosePreset` does: it sets auto gain and the
      compressor through the helper's `effects`, and for low latency also
      the gate and volume. eSports holds push to talk while it's on. The
      input mode is the pill tabs. The rows land within 1px of Gryt's.
      The helper now gets the full effects line once it starts, with the
      compressor on as `AUDIO_DEFAULTS` has it.
      Then Input, Voice Processing and Output. Microphone volume, the noise
      gate and its release, the three switches with their status lines, the
      auto gain target, the compression amount and output volume. The gate
      block is at body size like Gryt's. The settings are Core's
      `voice_effects::Audio`, and `transport_effects` turns them into the
      helper's line as `@gryt/voice` does. eSports and a path with no stage
      on are lean, with no limiter, and eSports gate smoothing is 0.3. 128
      rows from Gryt's own `transportEffects` and `effectValues` match.
      The Voice page's AFK timeout is in, 1 to 30 minutes, stored as
      `afkTimeoutMinutes`. In a call, that long with no input and nothing
      said sends `isAFK` in the voice state, and any input or speech clears
      it. Core's `voice_afk.rs` is that watch. Checked at 1 minute: the
      server got `isAFK: true` a minute after the join.
      The Devices section is in. Microphone and Speaker each have their
      refresh button, and the engine's device list fills them when the page
      opens. A pick does what it does in the call bar's menus. With no mic
      stored, Gryt stores the first one. The port shows it without storing
      it, so opening the page never moves anyone's mic.
      The meter is in too. The page runs the engine's mic with no call, as
      `useMicrophone(true)` does, and a call takes over from it. The gate's
      slider has the level under it and a marker on it, green once the gate
      would open, with Gryt's attack and release. Under it is the Raw Input
      and Processed line and GATED, OPEN or QUIET. Raw Input is the gate's
      own 0 to 100 level, as `getGateLevel` gives Gryt. Processed is the
      engine's level after the effects on that scale, where Gryt measures it
      with an analyser, so the two can read a little differently. Test
      microphone plays your voice back through the engine. All of it comes
      from Gryt-chat/voice#139's monitor mode. The silent-mic warning is in
      too. If the mic gives exact silence for eight seconds in a call,
      Gryt's toast comes up once per visit, with Open settings and Don't
      show again. It listens before the effects and the mute. The Audio page's switch turns it back on,
      stored as `micSilentWarningDismissed`. Checked on Steam's silent mic:
      the toast came 8 seconds into the call. The spectrum box is in too,
      Gryt's Audio Spectrum (Raw Input): 32 bars from the engine's
      AnalyserNode-style spectrum, 256 points at 0.8 smoothing, or 128 at
      0.3 in eSports, from Gryt-chat/voice#177. Untested on a real mic and
      in a call. Not here: pushing the key itself. Noise reduction sends
      `denoise` to the helper, off in eSports, from the stored
      `rnnoiseEnabled`; untested in a call. Push to talk works now. The key is a fourth binding
      on the background hook, and it only counts while push to talk is on.
      Holding it opens the mic and letting go closes it. Mute wins over a
      held key. Switching to push to talk starts closed. With no key bound,
      Gryt's Bind push to talk dialog comes up and takes a key or the
      middle or a side mouse button. Cancel goes back to voice activity.
      The Hotkeys page shows the key's row first while the mode is on. The
      mode and the key are stored as `inputMode` and `pushToTalkKey`. A
      call used to start sending whatever the state was. It starts from
      the gate now, so a muted join stays quiet too. Checked with F24 sent
      into Windows during a call. Holding it opened the mic, letting go
      closed it, and three presses in a row opened it once. With mute on, a
      held key stayed closed, and F24 in voice activity did nothing. After
      a restart the mode and key were back and the new call started
      closed. Not checked: a real mouse button, or whether your own
      speaking ring follows the key, as Gryt's does. eSports has no frame
      size to switch: the engine sends 2.5 ms frames in every mode, as
      Gryt's own transport does. The engine's
      settings are stored now, in `%APPDATA%/gryt-rs/user-store.json`:
      volume, the gate and its release, auto gain and its target, and the
      compressor and its amount. They're loaded at launch and saved on
      every change, under the keys Gryt's `userStorage.ts` uses. Core's
      `user_store.rs` is that store and `loadAudioFromCache`. 8 rows from
      Gryt's own function match, a blank `micID` and a stored null among
      them. Gryt keeps one store per signed-in user, and the port has one
      identity, so it has one file. Noise reduction, the eSports preset and
      the output volume are stored too (`rnnoiseEnabled`,
      `eSportsModeEnabled`, `outputVolume`), and the engine starts on them:
      a stored eSports sent `effects 50 1 200 0.3 0 -20 0 50 0` and a stored
      150 sent `output 1.5` at launch. Checked
      across a relaunch. With the volume at 80, the gate at 12 and the
      compressor at 20, the next launch sent the engine
      `effects 80 12 200 0.8 0 -20 1 20 1`. The engine used to start on
      Gryt's defaults, so the stored values only reached it after a slider
      moved. It gets the stored ones at start now. Clicking a preset
      or a tab hasn't been driven yet,
      because the debug socket can't press them.
      `screenShareSettings` is in, in `screen_share_settings.rs`: Quality
      with Gryt's 17 sizes, Frame rate (30 to 120, and 144 to 240 with
      Experimental on, marked Native past 60), Gaming mode, Codec, Bitrate,
      SVC layers and Experimental, stored under Gryt's keys with its
      defaults. Only H.264 is encoded here, so Codec offers Auto (H.264) and
      H.264, and SVC layers stays greyed out with Gryt's line, as on a
      machine with nothing newer. The picker starts a window at the stored
      quality, and a share asks for Bitrate when it's set, otherwise the
      estimate with gaming mode's half again (Core's `share_kbps`).
      Checked: Bitrate at 4 Mbps sent a share out with a 4000 kbps target.
      Someone else joining or leaving your call plays `peer-join.wav` or
      `peer-leave.wav`, on your connect and disconnect switches and volumes,
      as `usePeerVoiceSounds` does. The people already there when you join
      don't count, and an arrival wins when both happen. Core's
      `peer_change` and `peers_in_channel` have the rules, with tests. Only
      someone whose `hasJoinedChannel` is set counts, as in Gryt. Checked
      with two port windows in one call: Wren leaving played the leave
      sound, and coming back played the join sound.
- [x] notifications: `notificationSettings`, `notificationOverrideList`
      and `serverNotificationList`, on `notificationPrefs.ts` as Core's
      `notification_prefs.rs`. The store has the global ceiling and a level
      for each server, folder and channel. The most specific one wins, and
      a channel's default from the server only quietens. The page in
      `notify_prefs.rs` has the level as a toggle group. Under it, each
      server has its picture and a Default / Everything / Only mentions /
      Nothing select. Then come the channels and folders set differently.
      A server the ceiling beats says "Limited to mentions by your global
      level". A
      muted channel now drops its badge, and the rail leaves it out of both
      counts (GRYT-1465). 3 tests. `node scripts/gq.mjs notify global|
      server|channel|folder ...` sets levels. Checked by muting Random with
      3 mentions on it: its badge went and the rail fell from 4 to 1.
      The level now decides desktop notifications, the badge and the
      sounds too. On macOS they're the dock badge and UserNotifications. On
      Windows it's a red count over the taskbar button (Electron has none
      there) with the taskbar flash, and silent WinRT toasts under a
      `Gryt` Start-menu shortcut the port writes, which stay in the
      notification centre and open the channel on a click. The toast
      carries the sender's face, cut to a circle, the way Gryt's does. A
      click on a toast from an earlier run opens its channel too. That goes
      through a COM activator, which the `AppUserModelId` registry key
      names. A clicked toast leaves the centre. With the port closed, COM
      starts it through the per-user `LocalServer32` command with
      `-Embedding`, and the window comes up. Checked on Windows by asking
      COM for the activator from a normal shell (the earlier
      `REGDB_E_CLASSNOTREG` came from a sandboxed test whose registry writes
      Windows never saw). A real click on an old toast is still to be done.
      The right-click level menu
      on a channel and a folder is in the channel-menu row.
- [x] `serverPreferencesSettings`, in `user_settings.rs`. It has the
      Adding servers heading and one switch, which hides the offer in the
      add-server dialog. Gryt keeps that in local storage, and here it
      lives in memory. Checked with `usersettings servers/adding-servers`.
- [x] `chatSettings`, with `ToggleSetting` from `settingsComponents` and
      `@gryt/ui`'s `Switch` as `ui::switch`, in `user_settings.rs`. The
      switch is Gryt's: 40 by 24 with a 1px border on surface-raised and an
      18px thumb, which moves 16px and takes the background colour when on.
      Blur profanity is on by default, as in Gryt, and turning it off stops
      the chat blurring flagged words. Load link embeds automatically is the
      flag the embed cards already read. With it off, the sites you chose to
      always load from are listed, each with Forget. Checked the page with
      gryt.chat and youtube.com trusted, via
      `node scripts/gq.mjs embed trust <host>` and `usersettings chat-notifications/chat`.
      `SmileySettings` under the divider has its own row. Both switches are
      kept app-wide in the user store as `blurProfanity` and
      `autoLoadEmbeds`, as Gryt keeps them. The trusted sites aren't stored
      yet (GRYT-2575).
- [x] `privacySettings`, with `@gryt/ui`'s `Toggle` and `ToggleGroup` as
      `ui::toggle` and `ui::toggle_group`, in `user_settings.rs`. Who can
      send me messages and Who can call me set the global rule in
      `contact_prefs`, the same one the contact filter already reads. Nobody
      for messages pins calls to Nobody and greys the other two out at 50%,
      the way `disabledState` does. Checked Friends and Nobody, with
      `node scripts/gq.mjs contact messages <rule>` and `usersettings account/privacy`.
      The rule is kept on the device as Gryt keeps it, under
      `gryt_contact_prefs`. It goes to every server on connect and on each
      change, as `contact:prefs:set`.
- [x] `supportSettings` in `user_settings.rs`. Three cards, for GitHub,
      GitHub Sponsors and Ko-fi, each with buttons that open the page in the
      browser and carry the out-arrow. The GitHub and Ko-fi marks aren't
      Phosphor's. They're Gryt's own from `lib/brandIcons.tsx`, copied into
      `assets/icons/brand-*.svg` and listed in `icons::BRANDS`. Checked the
      page with `usersettings support`.
- [x] `hotkeySettings`, with `lib/hotkeys.ts`'s combo grammar as
      `hotkeys.rs` in Core and the bindings in the desktop crate's
      `hotkeys.rs`. Gryt ships with every hotkey unset, so the port does
      too: its own Ctrl+Shift+M and Ctrl+Shift+D are gone. The page shows
      Toggle mute, Toggle deafen and Disconnect, each with its combo in a
      mono chip ("Not set", or "Ctrl + K"), Edit and Clear. Edit listens and
      the next key press becomes the combo, while Escape cancels. A combo
      turns into a window key binding, rebuilt with the composer's on every
      change. Disconnect is a new action that leaves the voice channel. 3
      tests. `node scripts/gq.mjs hotkey listen|set|clear <action>`, and
      `press <keystroke>` sends a key through the window. Checked it end to
      end: Ctrl+K caught as the mute combo, then mute and unmute, and the
      old Ctrl+Shift+M doing nothing.
      The hotkeys work in the background now, as Gryt's do through
      `uiohook-napi`. `global_hotkeys.rs` runs a low-level keyboard and mouse
      hook on its own thread. It only watches, and passes every event on.
      `hotkey_match.rs` in Core is the matching from `electron/main.ts` and
      `parseCombo`. A key is matched by its scan code, which is what uiohook's
      keycodes are, so `KeyA` stays the same physical key on any layout. A
      press matches exactly, once per hold, and a release ignores modifiers.
      The middle and side mouse buttons can be bound, caught by the hook
      while Edit listens. While the hook runs, the window binds no hotkeys
      of its own, so a press fires once. The bindings are kept in the user
      store as `muteHotkey`, `deafenHotkey` and `disconnectHotkey`, as
      `useAudioSettings` keeps them. Checked: mute bound to F24, two injected
      F24 presses muted and unmuted once each with the tray following, and
      after a restart the stored F24 still muted. Not checked: a mouse
      button, since injecting a side button would go to whatever app is in
      front. A modifier on its own isn't caught.
      As in `useGlobalHotkeys`, mute, deafen and disconnect don't fire
      while a text field has focus, so typing the bound letter into a
      message doesn't toggle anything. Push to talk and a mouse binding
      still do.
      Push to mute is in, as `useGlobalHotkeys`' `ptm`: in voice activity
      its row takes push to talk's place, holding it mutes and letting go
      unmutes, and a press while already muted does nothing, so letting go
      doesn't unmute you. Stored as `pushToMuteKey`, and unbound while push
      to talk is on.
      On macOS the hook is a listen-only CGEventTap. That needs Input
      Monitoring, where Gryt's uiohook tap needs Accessibility (GRYT-1286),
      and an Accessibility grant counts too. Setting a hotkey asks with the
      system's dialog, as Gryt does, and the tap starts once it's granted,
      at the next hotkey change or launch. Until then the window binds the
      keys itself.
      `hotkey_match.rs` maps Mac key codes to the same keys. Checked with
      the app in the background: mute on F20 toggled once per held press,
      and push to talk on Cmd+F20 held and let go with Command up first.
      Not checked: the dialog itself, or a mouse button.
- [x] `AboutSettings` from `aboutSettings.tsx`, in `user_settings.rs`. It
      shows the wordmark in bold at 20px, this port's version in mono, the
      copyright and the licence link, with Terms of use and Privacy policy
      as underlined links. GitHub opens the repo. Give feedback and Report a bug close
      settings and open the bug report dialog on that kind. Show me around
      closes settings and starts the tour. Checked the page with
      `usersettings about`.
      Blocked in part. The version is the crate's own, read from `CARGO_PKG_VERSION`. The Updates
      page beside it is `updates_page.rs`, with the updater below.
- [x] `developerSettings`, in `developer.rs`, as Settings > Developer.
      Gryt shows it in a dev build, and this port is one. It has the Dev
      build only chip, both groups and the query-string note. A bare `h2`
      measured 16px at weight 400 on app.gryt.chat, and the title's drawn
      that way. Fake participants drives `fake_participants.rs`: people in
      voice, people in the server across online, AFK and offline, how many
      are muted, the last one deafened, and whether they talk.
      `node scripts/gq.mjs dev <field> <value>` changes one the way the page
      does. Checked with 4 in voice, 6 in the server, 1 muted and one
      deafened.
      Fake chat plays Gryt's nine scripts with the fakes as the cast, into
      the channel on screen. `Command::Deliver` hands each line to the
      session's own message handler, so nothing reaches the server. Checked
      for 20 seconds with 5 fakes: a link preview, two lines landing
      together, and no `chat:send` in the server's log. `dev chat on|off`
      starts and stops it.
      Muted and deafened fakes only go silent, since tiles take other
      people's mute badges from `server:clients` and the fakes aren't in it.
      Fake screen share does nothing yet: the switch is stored and nothing
      reads it. The query
      string doesn't apply, since the port has no URL. The choices live in
      memory.
- [x] the rest: `securitySettings`, `desktopSettings`, `advancedSettings`,
      `addonsSettings`, `UpdatesSettings` from `aboutSettings`.
      `gameDetectPrompt` was ported with its own row. The add-ons page's
      logic is in Core as `addons.rs`: `capabilities.ts` with its labels,
      risks and grants, and the manifest checks and release-tag reading
      from Electron's `addonManager.ts`. 67 rows from Gryt's own files match.
      Security has its page now, for a device with no account. Message key
      warnings is the switch, stored under `gryt_dm_key_warnings_off` as
      Gryt does. The toast's Don't warn me writes it too, so it lasts past a
      restart. The 24 words are the recovery key section
      (`recovery_key.rs`). Message history on this device shows the one
      line (the archive is always sealed with the identity seed here, so
      only the keychain line of Gryt's three) and, when the archive won't
      open, Try again and the confirmed Clear. Opening… shows until the
      DM engine is up. Persist server access tokens is left out,
      since the port keeps tokens in memory and signs in again each launch.
      Passkeys show for an account, with rename and remove against
      Keycloak's account API, and Add passkey runs the
      `webauthn-register-passwordless` action in the browser, as Electron
      does (`passkeys.rs`). Checked: with the key stored, a
      relaunch showed the switch off. Addons has its page too. It reads
      `%APPDATA%/gryt-rs/addons`, one folder per addon with a
      `manifest.json`. It keeps the ones `is_valid_manifest` passes, as
      Electron's `addonManager` does. Each card has its banner or the
      placeholder colour, the Plugin or Theme chip, the version, Reload on
      disable, and the switch. A plugin that asks for capabilities gets the
      risk badge and a switch each. Both are stored under Gryt's
      `addons.enabled.` and `addons.capabilities.` keys. Open Addons Folder
      opens it. A plugin whose `main` is wasm runs when switched on
      (ADDONS.md, GRYT-2449): its status line and panel show, and turning it
      off takes them down. `messaging` goes both ways as `plugin:message`
      (GRYT-2454): two clients running `presence` on a Rust server running
      its server half each saw both games in the Playing now panel, and a
      game stopping left the other's panel. The activity card (GRYT-2453)
      goes to the Rich Presence card (`rich_presence.rs`). A theme addon
      applies the `--gryt-*` variables in its `styles` files over the
      active theme, when it's switched on or off (GRYT-2452). Other CSS in
      them does nothing, and light/dark selectors aren't told apart. The update
      check is left out too. Checked with
      two test addons: both listed, and a stored enable and grant showed
      on. Advanced has its own row below. The update check's logic is in Core now.
      `semver.rs` is our own, and does only the five things Gryt's updater
      asks of npm's `semver`: `valid`, `prerelease`, `compare`, `gt` and
      `rcompare`. `update_feed.rs` is `updateFeedPin.ts`: which release a
      Check for Updates points at, the tags newer than what's held,
      GitHub's rate-limit reset and the message for a failed lookup.
      `semver` 7.7.4 and Gryt's own file ran under node and gave 56
      versions, 1225 comparisons, 144 feed choices, 18 tag lists, 10 header
      sets and 5 messages. The Rust matches all of them. On macOS GrytRS
      updates itself (`updater.rs`, GRYT-2283): 10 s after launch, every
      10 minutes and when the window gets focus (at most every five minutes) it reads Gryt-chat/grytrs's `releases.atom`, takes the newest
      tag with a `latest-mac-rs.yml`, downloads its zip, checks the sha512
      and that the unpacked app is signed by Gryt's team, and swaps it in
      once nobody's in a call and the window is behind something. The app
      restarts in under a second, and "Gryt updated to vX" with What's new
      shows when the window is next looked at. A downloaded update that
      hasn't been swapped in goes in when you quit (`apply_on_quit`). The Mac
      app installs from a DMG, and the zip is only for the updater. An app
      that isn't in Applications can't update, and the update bar says so. `GRYT_RS_UPDATE_FEED` points
      it at a stand-in, in any build; `scripts/update-manifest.sh` writes the manifest and its
      `.sig`. Only a manifest signed with a key in `update_sign::KEYS` is installed.
      The restart comes back to the same window frame (windowed, maximized
      or fullscreen) and server, with each server's last channel as before.
      Settings > About > Updates is `updates_page.rs` (GRYT-2439): the
      running version and What's new, Automatic updates (off, a check only
      announces and nothing downloads until asked), Beta releases behind
      Gryt's confirm (it takes the newest release on that channel, older
      when leaving beta, and restarts into it), the status line, and Check
      for Updates or Restart and update to vX. The toast follows the same
      checks: download now and try again download, restart and update now
      swaps straight away. Stored as `gryt_rs_auto_update` and
      `gryt_rs_beta_channel`. Gryt's Built-in server switch is left out,
      since GrytRS has no slim build. `node scripts/gq.mjs update
      check|restart|auto on|off|beta on|off|confirm`. Checked against a
      stand-in feed: auto off announced v0.1.1 with download now, beta on
      downloaded 0.2.0-beta.1 to ready, and Restart and update from a
      Gryt-signed scratch bundle swapped the app.
      The download is read in chunks against its Content-Length, so the
      status line and the toast say "Downloading v1.2.3… 42%" as
      electron-updater's progress does, and the whole file is still checked
      against the manifest's SHA-512 and size before it's unpacked.
      Not yet: a translocated app (it waits until moved).
      On Windows the same updater runs when the app was installed by
      `GrytRS-<version>-win-x64-setup.exe` (`gryt-launcher`, `scripts/bundle-win.sh`).
      The install is per user under `%LOCALAPPDATA%\Programs\GrytRS`, with
      `GrytRS.exe` beside one `app-<version>` folder per version and a
      `current` file naming the one to start. An update unpacks next to the
      running version, switches `current` and restarts through the
      launcher, and an update replaces the launcher too. A version that fails to stay up for 20 s twice is rolled
      back on the next start and skipped by later checks. Shortcuts,
      `gryt://`, Start with Windows and the toast activator point at the
      launcher. Checked against a loopback feed in a scratch profile: setup
      installed 0.1.0 in half a second, 0.1.0 found 0.1.1, downloaded it and
      restarted into it with its arguments kept, two faked failed starts
      rolled back to 0.1.0 and the next check skipped 0.1.1, a manifest
      edited after signing was refused before the zip, and `--uninstall`
      removed the folder and every registry entry pointing into it.
      Not yet: Windows code signing, so SmartScreen warns on the setup.
      Plugins run as wasm, not JavaScript (ADDONS.md).
      Desktop is in, as far as it goes. It has Minimize to tray on close,
      which writes `closeToTray` into `gryt-config.json`, and only shows
      while the tray is up. Checked: on by default, and with it off a
      `WM_CLOSE` quit the port instead of hiding it. GPUI can't draw without the GPU, so Hardware acceleration
      has nothing to turn off. Open at login shows when the Mac app runs
      from a `.app`, writes `startWithWindows` and registers through
      `SMAppService.mainAppService`, as Electron's `setLoginItemSettings`
      does. Gryt leaves Start minimized off on the Mac. Checked: the service
      answers its status, and the switch stays hidden in a bare binary.
      Registering wasn't run on this Mac. On Windows it's Start with Windows,
      which writes the `chat.gryt.rs` value under `HKCU\...\CurrentVersion\Run`
      as `"<exe>" --gryt-autostart` and clears Task Manager's
      `StartupApproved` entry for it, as Electron does. The port quotes the
      exe; Gryt's own value isn't quoted. Each launch rewrites or deletes the
      value to match the setting. Start minimized on login shows under it
      while it's on, and a launch with `--gryt-autostart` and that on starts
      hidden in the tray. Gryt defaults Start with Windows to on because its
      installer is what runs it, and the port does the same once its own
      installer put it there; a bare exe starts with it off. Checked on Windows: both rows draw, turning it on wrote the
      value and turning it off removed it (`reg query`), a launch with the
      flag logged `tray visible false` and the tray brought it back, and a
      plain launch showed the window. Not checked: a real sign-in, and
      whether the window flashes for a frame before hiding. Updates are
      on for an installed app, see `updater.rs` above.
- [x] Settings helpers with no page of their own, in Core: `server_order.rs` is `serverOrder.ts`, the rail's order.
      `voice_preset.rs` is `voicePreset.ts`, which preset the voice switches
      add up to. `last_view.rs` is `lastView.ts`, the page to open at
      launch. `hosted_servers.rs` is `hostedServers.ts`. `scope.rs` has
      `folderMoveAction` now, for dragging a channel into a folder. 135 rows
      from Gryt's own files match, `normalizeHost` among them. Gryt keeps a
      host dragged twice in the rail order twice, and so does the port.
      Where each stands now: `voice_preset.rs` feeds the audio page's
      preset. `hosted_servers.rs` feeds the embedded server
      (`embedded_server.rs`). `server_order.rs` is in, with dragging in the rail as
      Gryt's `Reorder.Group` has it. Drop a server on another and it takes
      that place, and the server on screen stays on screen. A merge keeps
      the survivor in the earliest place of its group (`merged_order`), as
      `useServerManagement` does, and the launch opens the remembered view,
      else the top of the rail. The order is
      saved in `%APPDATA%/gryt-rs/server-order.json` and put back at launch,
      with any server not in it after. Checked with the debug socket's
      `railorder`, which calls the same drop: Bokhylla moved above server A,
      the saved order said so, and a relaunch opened Bokhylla at the top.
      A real mouse drag hasn't been tried, since the port isn't driven by
      the mouse here.
      `last_view.rs` is wired in now, as `useRememberView`, through the
      desktop's `last_view.rs`. At launch the port reads
      `%APPDATA%/gryt-rs/last-view.json` once and opens that server, its
      Messages space and the conversation, or Discovery. A server since
      removed falls through to the top of the rail. After that it writes
      the view whenever it changes, checked twice a second. An open DM
      with no messages is saved as none, as Gryt does. Checked: switching
      to Bokhylla wrote it, opening Discovery wrote `discovery` and closing
      it wrote Bokhylla again, and the relaunch opened on Bokhylla rather
      than the top of the rail.
- [x] The rich-presence game list (GRYT-2503), as `game_list.rs` in Core and
      the desktop crate. Core reads `games.json` the way `gameListCache.ts`
      does and ships the same snapshot (about 24,700 names, 1.4 MB) for names
      before the first fetch. The desktop fetches it from the repo once a day
      while Rich Presence is on and keeps it as `rich-presence-games.json`
      next to the other stores. A name comes from your own, the curated list,
      the download and the snapshot, in that order, and the download's program
      names go into the detection index, so a game outside the 105 is spotted.
      Ids no list knows are sent to the reports service (`/v1/unknown-apps`)
      every ten minutes, 20 at a time, once each per run. `presence flush`
      sends now. This replaces the "still missing" notes under
      `gameDetectPrompt` and `richPresence` below.
- [x] `richPresence`, the socket half (GRYT-2446), as `discord_ipc.rs` and
      `rich_presence.rs` in Core and `rich_presence.rs` in the desktop crate.
      Core has the frames, one game's connection, the card a game's activity
      becomes and the board (newest card wins, hidden apps, the 15 second
      throttle, the log), none of it with a socket or a timer. The desktop owns
      `discord-ipc-0` when nobody listens on it and yields to whoever does,
      looks again every 3 seconds once that program is gone, and removes the
      file when it lets go. The card and the line go to every server as one
      `presence:activity`, and a join sends both again. Nothing starts until
      `richPresenceConsent` is set. `GRYT_RS_DISCORD_IPC_DIR` moves the
      socket to a folder of its own, so a test never touches the Discord that
      runs here. `presence [consent on|off|hide <id>|unhide <id>]` on the debug
      socket answers with the state, holder, card and log.
      Checked against `discordIpc.ts` and `richPresence.ts` from main two ways.
      `scripts/presence-fixture.ts` runs them over 100 random game
      conversations and 100 random board runs and Core's test replays both: 0
      diffs. Then a fake game on both sockets, one that sets, changes and
      clears and one that listens: the replies are the same bytes, the cards
      are the same and arrive 15 and 3 seconds apart on both, the log and the
      seen list are the same, and the Rust server shows the card on the member.
      The settings half is in (GRYT-2498), as `rich_presence_page.rs` in Core
      (the copy, the socket line, the held notice, local names) and the desktop
      crate: Turn on with its how-it-works note, the socket line, Showing now,
      the apps seen with Hide and Name it, What Gryt receives, the Spot games
      and apps switch with its answers, and Turn off. `profile presence log|how|edit <id>|type <text>|save`
      drives it on the debug socket.
      Still open: game icons. On Windows the socket is the pipe
      `\\.\pipe\discord-ipc-0` (first instance exclusive, so nothing is
      ever joined), and who holds it is the first Discord-family process in a
      Toolhelp snapshot, as `tasklist` does in TS. Checked on Windows
      (GRYT-2497): the same 8 test conversations against Gryt's own
      `createRpcHost` on one pipe and the port on another come back as the
      same bytes and end the same way, including the Close frames for a bad
      version, id, opcode or size. Those used to be lost, since
      `DisconnectNamedPipe` drops what the game hasn't read yet. The card
      reaches the server and shows on the member card, the pipe goes on
      consent off, and the app yields while something else holds the pipe and
      takes it within 3 seconds of it going. Not checked with a real game or
      Discord running.
- [x] `presenceHelper`. `gryt-helper` is its own binary (`crates/gryt-helper`,
      built beside the desktop one). It holds `discord-ipc-0`, or the next free
      slot and moves down once that frees, answers games with Core's
      `Connection` and passes their activity to the app over a private socket
      (`helper.sock`, owner-only folder, same one-line JSON as `helperChannel.ts`).
      The app uses it whenever it answers and takes the socket back when it
      goes; with the switch on, the app waits 15 seconds for it before
      opening its own. The Gryt helper box in the Rich Presence settings turns
      it on: a LaunchAgent in `~/Library/LaunchAgents` on macOS (a plain
      agent rather than SMAppService, which needs the helper inside a signed
      bundle with its plist; it works unsandboxed and can be tested against
      a scratch folder) and an autostart entry on Linux. Checked with a fake
      game, a held slot and the helper killed and restarted under the app;
      the entries only against a scratch folder, never registered for real.
      On Windows it's a Run value (`reg.exe`, as TS) and the helper holds the
      pipe. That was checked for real on Windows 11, on the live HKCU Run key
      with both pipes moved to private names. Turning it on writes
      `GrytHelper`, REG_SZ, with the quoted helper path and no arguments,
      which is what Gryt's `helperStartup.ts` writes, and starts the helper.
      Running that value's command line by hand starts it too, and the app
      moves over to it. Off deletes the value and quits the helper.
      StartupApproved isn't touched either way. A launch with the switch on
      starts the helper, and a launch with it off deletes a stray value.
      Starting at sign-in wasn't tried. Gryt and the port share the value
      name and the helper pipe on purpose: users are asked to run one
      client at a time, so there's only ever one helper. Every launch
      applies that app's switch, as Gryt's `syncAtLaunch` does. With it off
      the value is deleted. With it on the helper starts, and the value
      stays as the last turn-on wrote it.
      `bundle-mac.sh` copies the
      helper in but hasn't been run.
- [x] `watchedPrograms` and `howItWorks`, as `watched_programs.rs` in Core
      and on the Profile page under What you're playing. It asks first and
      reads nothing until you allow it. After that it reads the running
      programs every ten seconds, but only while the list has something on
      it. A change to the list makes it look again straight away. The list
      and the consent go in `gryt-global.json`, as Gryt keeps them. The
      process list comes from a Toolhelp snapshot rather than `tasklist` on
      Windows, so nothing gets spawned, `ps -axo comm=` on macOS and
      `/proc/<pid>/comm` on Linux, as TS reads them. While a listed
      program runs, servers get its name as your activity line in place of
      the typed one. Each server
      also gets the line again on every join now, since it's kept per
      connection and a reconnect left it blank. `node scripts/gq.mjs
      "profile watch ..."` drives it. Checked with `PING.EXE` added as
      Pinging. It showed under the name in the member list within a second
      and cleared one poll after ping stopped. It came back on its own
      after a restart, and Stop and forget cleared the list, the consent
      and the line.
- [x] `myServersSettings`, as the page Gryt shows on a build with no server
      bundled, which this port is. It has the "My servers" heading and the
      line saying there's nothing to run here and joining somebody else's
      works as normal.
      Checked with `usersettings servers/my-servers`.
- [x] `createServer`, `embeddedServerLogs`, in `create_server.rs` and
      `my_servers.rs`. `embedded_server.rs` is `embeddedServerManager.ts`, and Core's
      `embedded_config.rs` is `embeddedServerConfig.ts`: each server is a
      folder under `gryt-rs/gryt-servers/<id>` with Electron's `config.env`,
      line for line, and its data in `data/`. `gryt-server` and `gryt-sfu`
      run as processes of their own, not in this one. The log view needs each server's output on its own, and the
      server prints with `eprintln!`. gryt-server also keeps 48 process-wide
      statics (mDNS among them), so two servers in one process would share
      them. And it's what Electron does. One SFU serves every server, gets
      `AUDIO_UDP_PORT` and `VIDEO_TRANSPORT=true` on the media port for the
      port's own voice, and stops with the last server. The first server
      downloads these programs, `gryt-server host` runs them in a process of
      its own, and each server has a media worker (`IMAGEJAIL_SOCKET=self`).
      `node scripts/gq.mjs hosting` lists them, and `hosting create|start|
      stop|dismiss|clear|autostart|logs` drive them. Checked: a folder made
      by Electron's `generateConfig` and run by the TS server first opened
      unchanged under the Rust server, with the same identity key, owner and
      messages. A new one wrote the same `config.env` keys and shared the
      first one's SFU ports. Stop and start kept its messages, and a taken
      port gave Gryt's sentence. Every up, non-loopback IPv4 interface is
      advertised, as `os.networkInterfaces()` gives them: `getifaddrs` on macOS
      and Linux, `GetAdaptersAddresses` on Windows (not run on Windows yet).
      One thing differs from Gryt: an exit names the last error line rather
      than `exitDetail`'s pick.
      With both binaries beside it, Add a server opens on Gryt's two doors,
      then On this computer or Gryt Cloud, then the create form with the
      name, a free port offered and checked 400ms after typing, and Let
      others on my network find it. Create starts it, puts it in the rail and opens it.
      My servers shows a card per server with Start or Stop, Open, Start
      automatically with app, Server logs, and the error with Dismiss. The
      logs pane filters by source and level, follows the tail and clears.
      `gq.mjs adddialog step|name|port|lan|create` and `hosting pane` drive
      them. Checked: a
      server made from the dialog joined as owner, took a message, stopped, started and still had it. A taken port showed
      Something else is using this port, and the card's log pane showed the
      server's lines under Server. The server picture is `PictureCropDialog`
      in `picture_crop.rs`, held until the first join and then sent to
      `/api/server/icon`. `adddialog picture <path>` and `adddialog crop
      use|cancel|reset|move|resize` drive it. Checked: the box math, the
      cropped picture in the form, and the upload after the join. The arrow
      and +/- keys move and resize the box (#563). On Windows, once Create
      has run for five seconds, the form says to allow Gryt on the network,
      as `createServer.tsx` does.
- [x] `addServer`, in `add_server.rs`. The join step is in. Gryt goes
      straight to it on a build with no server bundled, which this port
      is. The rail's + and discovery's Add a server open it. The field
      takes an invite link or an address. It rotates its four examples
      every 3 seconds while it's empty and looks the server up 450ms after
      the last change. The preview shows the name, the server's own
      description, the account chip and the member count, or Joined for a
      server already in the rail. `node scripts/gq.mjs adddialog <address>
      [refused] | join | off` drives it, and `parse_server_input` has
      tests. When the field's empty, it offers community.gryt.chat, the
      server Gryt runs, once that answers `/info`. Picking it fills the
      field in, and Hide forever hides it. A lookup that's redirected on
      http tries https, which is where `fetch` ends up. Checked: the offer
      showed Gryt Chat with 42 members.
      Join does one join first, with the key the session will use, like
      `joinServerOnce`. A server that lets you in goes in the rail, and the
      window switches to it. A refusal stays in the dialog. If the server
      turns you away for having no code, the dialog shows the code field
      and the server's message. If you're waiting for approval, it shows
      Gryt's alert and puts the server in the rail without switching.
      What's typed in Say who you are goes out with the join.
      `describe_join_error` turns the server's errors into Gryt's lines,
      with tests. Checked by starting on server A alone and joining
      Bokhylla from the dialog. Also checked against a third server that's
      invite-only and owned by another key. The dialog showed the code
      field and "Invite required to join this server." A server waiting
      for approval is greyed in the rail at 0.4 with no ring, and asks
      again every minute. Once it gets in, a toast says "You were let in
      to" and its name. Checked against a second throwaway server set to
      admit by request. Approving the request in its database let the
      next ask in.
      Added servers live in memory, and every session uses
      `--secure` as given at start.

## Client — the shell around it

- [x] `titlebar`, in `titlebar.rs`. The OS titlebar is hidden the way
      Electron's `titleBarStyle: "hidden"` hides it. In its place is a 36px
      strip on `neutral-1` with a `neutral-a3` line under it and "gryt.chat"
      centred in 12px semibold mono at `neutral-a9`. The strip is the drag
      region. Minimise, maximise and close sit on the right as 46px buttons
      with Segoe Fluent glyphs. They stand in for the ones `titleBarOverlay`
      draws. Close goes red on hover. The window opens at Gryt's 1600x900
      again, with a 300x300 floor. The app and every overlay sit under the
      strip. That keeps dialogs and the splash off the drag region, like
      `--titlebar-inset` does in Gryt. The two context menus and the tour
      place things by window position, so they take the 36px back off.
      With a dialog open, the strip stays clear.
      It isn't checked side by side yet. The button width, the hover colour
      and the glyphs are guesses at what Electron draws. The 0.5px letter
      spacing isn't there, since GPUI has none.
      On Linux the buttons are Phosphor's regular minus, square, copy and
      x, since Segoe isn't there. The window asks for client-side
      decorations, so KDE doesn't add a bar of its own. GPUI ignores
      control areas on Linux, so the strip starts the move itself, a
      double click maximises, and a 6px band round the edge resizes.
      Checked under cage and Xvfb only, not on a real KDE desktop yet.
      On a tiling desktop (Gryt's `drawsWindowButtons` list, read from
      `XDG_CURRENT_DESKTOP`) there's no strip at all, as Gryt passes
      `--gryt-no-window-chrome` there. `titlebar::height()` is 0 then, so
      the menus and the tour still line up.
- [x] `gryt://` links, from `handleDeepLink` and `parseLookLink` in Gryt's
      `electron/main.ts`. `deep_link.rs` in Core reads them by the same
      rules: an invite needs a host, a card or owl only passes plain, short
      values, and anything else is the sign-in coming back. `links.rs` opens
      them. An invite opens the join dialog, an owl opens the designer on its
      look, a card opens the editor with its style unsaved, and a sign-in
      link is left to the loopback listener `account.rs` already waits on. A link on the command line is opened once the
      window is up. A later launch with a link hands it to the copy already
      running, then exits, which is Electron's `second-instance`. They
      talk over a Unix socket in a folder only this account can open, or a
      named pipe on Windows that only this account can open (GRYT-2735). It isn't a single-instance lock, so a second port
      can still run as the Echo member. On Windows every launch registers
      `gryt://` under `HKCU\Software\Classes\gryt`, pointing at the running
      exe, as Gryt's `setAsDefaultProtocolClient` does, so the last client
      started owns it. Elsewhere it takes `--register-protocol`. On macOS the
      bundle's `CFBundleURLTypes` claims
      `gryt://` and GPUI's `on_open_urls` queues what the system opens. Checked: an owl, a
      card and an invite each opened from a second launch, an owl opened on
      a cold launch, junk was refused, and a link with nothing running and no
      server named exits with a message. The Windows registration wasn't run. On macOS an
      `open -a` of a scratch bundle delivered a link to a cold and a running app.
- [x] `trayVoiceState`, `MobileServerView`. The tray is in, as `tray.rs`.
      GPUI has none, so it's `Shell_NotifyIconW` on a thread of its own, with
      a hidden window for its clicks, through a few `user32`, `shell32` and
      `gdi32` calls rather than a crate. `tray.rs` in Core holds Gryt's rules
      from `electron/main.ts`. The icon is Gryt's own `tray-idle`, `-live`,
      `-muted` or `-deafened`. The tooltip reads "Gryt — muted — Bokhylla".
      A left click shows or hides the window. The right-click menu has
      Show/Hide Gryt, the voice section with Mute and Deafen while in a call,
      and Quit. The update entries wait for an installer. Closing the window
      hides it in the tray while `closeToTray` is on, the default, read from
      `gryt-config.json` as Gryt does. The icon comes back after Explorer
      restarts. Checked: Windows took the icon. Through a call it went idle,
      live, muted, deafened, muted, live and idle, with mute and deafen run
      through the menu's own command path. A `WM_CLOSE` hid the window and
      left the process running, and Show brought it back. Not checked: a
      real click on the icon or its menu, since that wants the mouse.
      On macOS it's an `NSStatusItem` with Gryt's `trayTemplate` and the
      same menu, rebuilt each time it opens, as Electron's mac tray is.
      Closing the window hides the app while `closeToTray` is on or a call
      is up, and quits otherwise. The Dock brings a hidden app back. The
      menu's commands run from the frame timer, since a hidden window
      doesn't render. Checked over the debug socket (`tray close` goes
      through `windowShouldClose:`, `tray menu [n]` fills and picks the
      menu): hidden and back, hidden in a call with the setting off, quit
      when idle with it off, Mute and Deafen and Quit from the menu while
      hidden. Not checked: a real click in the menu bar or on the Dock.
      `MobileServerView` is the phone layout, picked for a coarse pointer,
      which a desktop window with a mouse never takes.
- [x] `FullscreenChrome` and the voice view's fullscreen. The corner button
      shows when the grid is at least 424px wide. It puts the window into
      fullscreen with the voice panel alone in it, as `requestFullscreen` on
      the panel does. `FullscreenLabel` takes the header's place, with a
      green dot, the channel, the server and how many people, and "Esc to
      exit". "Leave fullscreen" sits beside the controls. The label and the
      bar fade after three seconds with no pointer or key, as `useIdle` has
      it. Esc, that button, or the call going away ends it. The glow behind
      a tile now uses one disc per 8px of radius, from 24 up to 96, because
      a fullscreen tile showed rings with 24. The cursor hides when idle, as
      Gryt's `cursor: none` does: GPUI has no such style, so the OS hides it
      until the pointer moves (macOS and Windows; not on Linux yet). Checked with the
      debug socket's new `fullscreen`: on, idle after three seconds, then
      off. The label's text was black at first and is the theme's now. Esc
      and the two buttons haven't been pressed, since nothing here drives
      the port's mouse or keyboard.
- [x] `ConfirmDialog`, in `confirm_dialog.rs`, on `@gryt/ui`'s
      AlertDialog. It's a 512px popup with 20px padding and a 16px gap, over
      black at 60%. The TSX's `mt-2` and `mt-4` add to that gap, so the
      description sits 8px further down and the extra fields and buttons
      16px further. Cancel, an optional second answer and the
      confirm button wrap to the right, and the confirm button can be
      danger or primary. The typed phrase is there too. `phraseMatches`
      moved to Core's `confirm_phrase.rs` with 2 tests. A click outside does
      nothing, as in Gryt. The reports confirmations used their own copy and
      now use this one. Checked with `reports confirm ban m-spam`.
      The backdrop is AlertDialog's: black at 60% behind a 3px blur, its
      `bg-black/60` and `--gryt-backdrop-blur`, through `ui::scrim`, the one
      every modal uses. Checked with the kick confirmation on a local
      server, where the page behind came out dimmed and blurred.
- [x] A crash, in `crash.rs`. In GPUI a panic ends the process, so a
      panic on the main thread opens the app again with `--crashed
      <message>`, leaving out an invite or a link. Every panic writes its
      text, place and the recent log to `last-crash.log` in the profile,
      since a Windows release build has no console. The new launch opens
      Report a bug as "Gryt crashed", with that file attached as the log
      (the box can be unticked). This replaced Electron's native
      `render-process-gone` dialog on 2026-12-14. The hook
      arms again when the form closes, so a crash at startup can't loop.
      The debug socket's `panic` forces one.
- [x] `NoticeDialog`, as `confirm_dialog::notice`: the same popup with one
      OK button and no Cancel. The sound settings' upload messages use it,
      as on the Voice and Notifications pages in Gryt, where the port used
      to show toasts. `node scripts/gq.mjs notice-dialog <title>|<text>`
      shows one. Checked: it draws, and OK closes it. Escape closes it, and
      cancels any `ConfirmDialog` and the dismiss-embed dialog (the topmost
      drawn). `confirm_dialog::escape_closes` gives the same Escape to the
      add-server, create channel, group, compare codes, device switch,
      Discord link, invite, Server Doctor, friend confirm and request, new
      message, poll, server settings, What's new, report user, bug report
      and theme import dialogs, and to the plus, account, list, rail,
      server, user, channel row and call device menus.
- [x] `ServerConfirmDialogs`' member half: Disconnect, Kick and Ban, on
      `ConfirmDialog`. The member menu has Gryt's moderation items after the
      volume now. Disconnect from voice sits on its own, then Server mute and
      Server deafen, then Kick and Ban. Each shows only where your rank is
      over theirs and you hold its permission. Ban asks for their name typed
      back, and has Gryt's reason, duration and delete-content fields. The
      Roles tab's ⋮ menu opens the same two dialogs with that tab's wording.
      Core's `server_confirm.rs` has the items and wording, and the session
      sends `server:deafen` and `server:ban` now. Ban has no Revoke the
      invite they joined with, since the port doesn't ask
      `server:member:invite`. And the menu has no Roles submenu. Channel
      delete is in, from the sidebar menu. The folder move is in, with the
      sidebar's drag. Checked on server A: Echo's menu showed all
      four items, and a kick with a reason reached the server, which kicked
      Echo. The Roles tab's menu is built but not seen, since the port's
      member there doesn't hold manage_roles.
- [x] `connectionToasts`, `friendRequestToast`. The connect loop now
      gives up the way `useSockets` does. The wait doubles up to 10s, and
      after 15 misses in a row it stops. Then a red toast says "Gave up
      reconnecting to Bokhylla. Open it to try again." for 8 seconds. Only
      Try now or Retry starts it again. Once it connects, the count starts
      over. The friend request toast already existed. It now stays
      10 seconds, says "Somebody" when there's no nickname, and shows once
      per person per server, the way `firstNoticeOf` does. The copy is in
      Core's `connection.rs`, with 1 test. Checked by stopping server B and
      waiting the tries out.
      Coming back to the window tries a server that gave up again, as
      Gryt's focus handler does. The network returning doesn't, since the
      port has no hook for it. The seen
      list for friend requests lives in memory. Gryt saves it with the
      friend book. A toast belongs to its server here, so a background
      server's toast shows when you open that server.
- [x] `debugOverlay` and `microphoneDebugOverlay`, in `debug_overlay.rs`,
      and the Advanced page that turns it on. The page has Show advanced
      settings, and under Diagnostics, Show microphone debug overlay. The
      overlay is Gryt's 320px panel, 20px in from the right, with the green
      title, the sections and the level bar. It reads the voice engine:
      your own level, the noise gate and volume, mute and deafen, the
      call's state, the server ping and the engine's round trip. Gryt's
      WebRTC numbers have no counterpart, so they're left out. Gryt's panel
      is `neutral-a3` behind a 12px blur. This one is that tint laid over
      the background and blurred 12px, as the dialog scrim is. It drags the
      way Gryt's does, with the rubber band at the window's edges and the
      fling, and it comes back to its corner when it's shown again. The
      header has Gryt's grip icon, and its status wraps when it's long.
      `networkDebugOverlay` isn't mounted anywhere in Gryt and its numbers
      are made up, so there's nothing to port. `callStatsRecorder`
      is `call_stats.rs`. Checked in a screenshot with the debug socket's
      new `overlay`.
- [x] `videoDebugOverlay`, in `debug_overlay.rs`, with Show video debug
      overlay on the Advanced page, stored as `showVideoDebugOverlay`. The
      panel opens 680px in from the right as Gryt's does, titled Video
      Debug with Streaming, No video or Disconnected. Its numbers come from
      Gryt's own transport: Connection (RTT while connected, the path,
      the state), Outbound #1 while sharing (codec, fps, bitrate, target,
      encode time, drops, encoder) and an Inbound per watched stream
      (size, fps, bitrate, decode time, how far behind the sender, freezes,
      decoder). The WebRTC rows (ICE, RTCP, QP, NACK) have nothing to read
      and are left out. Checked idle, while sharing, and watching a share
      in a two-window call: Inbound read 650x488, 47 fps, a 1.8 ms decode
      and 10 ms behind the sender. The rest of the Advanced
      page is in. Voice quality is Gryt's slider, 96 to 510 kbps in steps of
      6. It's stored as `voiceBitrateKbps` and sent to the engine at launch
      and on every move. Gryt's default went from 192 to 510 on main, and the
      store's fixtures were made again from it. Show peer latency is the
      sixth stored switch, on by default. A peer's tile shows the round trip
      to them after their name. Its colour comes from half that time, as
      `LatencyBadge` does it on the own transport. Your own tile shows none,
      and neither does a tile under 110px. The tiles know who's who from the
      SFU's `audio_senders` now, as `useSFU` does. Before that the port
      matched the engine's sender numbers to the member list by position, so
      levels and volumes could land on the wrong person. The latency panel
      is in, `latency_panel.rs`, first under the switch as in Gryt. Gryt
      reads WebRTC's stats; here RTT is the engine's slowest round trip
      and Jitter buffer its deepest wait, `worst()` as `useVoiceLatency`
      takes them, and the estimate is half that round trip. The rows the
      engine has nothing for (AudioContext, RNNoise, jitter, packets, the
      measured bitrate) read "—". The rating chip is neutral, as Gryt's is,
      since its Chip has no colour prop. The SFU address is hidden behind
      Show addresses. Checked idle and in a two-window call through a local
      SFU: RTT 0.0 ms on loopback and a 43.5 ms jitter buffer. The
      Experimental voice connection switch isn't either, since the port has
      no WebRTC to go back to. Checked in a call with Echo on server A:
      Echo's tile read 20ms in green, and mine read nothing.
- [x] `ServerStatusRing`, with the geometry in Core's `server_ring.rs`
      and the drawing in `server_ring` in `main.rs`. It's a 22% dash that
      sweeps round the icon's rounded square every 1.6s, 3px outside it.
      It's grey (`neutral-10`) while connecting and amber (`warning-9`)
      while reconnecting. The connect loop now keeps a link state per server:
      connecting, up, reconnecting, or down once it gives up. The rail
      reads it the way `iconOpacity` does. A server that's reconnecting
      shows at full strength, and one that gave up is greyed at 0.45. 3
      tests. Checked by stopping server B. The rail icon's picture also had
      square corners sticking out past its border, and it's rounded now.
      `starting` is in: a hosted server booting gets the accent sweep at
      full colour, checked with a shot while one started. `settling` isn't,
      since the port sets a status the moment a server is added. The dash has square ends where the SVG's
      are round. GPUI's stroke has no cap option.
- [x] `LabelledDivider`. Already drawn where Gryt uses it: the date
      separator in the chat and the separator in the channel list.
- [x] `UserContextMenu`, in `user_menu.rs`, with the item list in Core's
      `user_menu.rs`. A right-click on a member row opens it at the
      pointer, in the same popup as the channel menu. For someone else it's
      their name, their role underneath, then Message, the friend step,
      Mention, Copy ID, Block or Unblock, and Report. Block and Report are
      red, and Unblock isn't. Message needs `send_direct_messages` and
      Report needs `report_messages`. For you it's your name, a rule, Edit
      Profile and Copy ID. Copy ID shows a "Copied user ID" toast. Unblock
      is a new `user:unblock` emit. 3 tests. `node scripts/gq.mjs usermenu
      <id>` opens it from the debug socket, and both versions were checked
      that way.
      The volume came later, once the slider was ported. Under a rule
      there's "Volume" and the percent, with the slider from 0 to 200 under
      that. Once it's moved off 100 there's another rule and Reset volume.
      The volume is kept per person and sent to the voice engine as that
      person's gain. `node scripts/gq.mjs volume <id> <n>` sets one, and
      the menu was checked at 150%.
      Pop out video, Disconnect from voice, server mute and deafen, Kick
      and Ban came later, and voice tiles open it too. Roles is a submenu
      of the roles below your own, highest first, with a tick on the ones
      they hold. A click gives or takes away that one role, as
      `server:roles:add` and `server:roles:remove`, and closes the menu.
      Core's `server_roles::assignable` picks them, with 1 test. The popup flips to the other side
      of the pointer at the window's edge, as Base UI's positioner does.
      A volume stays with the person when the member list reorders: gains
      are keyed by the SFU's sender id, looked up from the member's id, and
      sent again when the sender list changes. A name in the chat doesn't
      open it, and neither does Gryt's: `UserContextMenu` wraps the member
      list, the sidebar's voice rows and the voice tiles, and the chat's
      avatar opens the member card, which has no volume.
- [x] `ServerChip`, in the DM conversation header (#232).

## Core — the logic the client and the phone share

`@gryt/core` is the package both apps read. Everything here is a port into
`gryt-core` so the Rust client and a future Rust mobile core agree.

- [x] identity — P-256, the certificate and the assertion
- [x] the Socket.IO subset and the Gryt protocol
- [x] the SFU's own signalling
- [x] signed file URLs — `utils/fileUrl.ts`
- [x] `voiceLayout.ts`
- [x] `groupMembersByRole` and the role colour band. The grouping was
      ported with `MemberSidebar`. The band is `readableRoleColor`, as
      Core's `role_color.rs`. Gryt writes it as CSS: the colour in OKLCH,
      its lightness clamped to 0.68 to 0.95 on the dark theme (0 to 0.48 on
      light) and its chroma capped at 0.16. Here it's the same maths, from
      sRGB to OKLab and back, with each channel clipped. Names in the member
      list and in the chat go through it. To check it, 15 colours went
      through the same CSS on app.gryt.chat, on both themes. Chrome's
      results are in `tests/role_color_fixtures.tsv`. Lightness and chroma match to
      0.0001, hue to 0.05 degrees, and the painted pixel to one step per
      channel. The port only has the dark theme, so the light band isn't
      used yet.
- [x] `useUnreadTracker` and GRYT-2047, with `useMentionTracker`, as
      Core's `unread.rs`. Every join asks `read:list` and `mentions:list`.
      A conversation the server holds a read marker for takes its count,
      and one without keeps what this window counted. Mention counts are
      replaced by each answer, and `mention:new` adds one. A mention in the
      conversation on screen counts as read as it lands, and
      `mentions:seen` goes out. Opening a channel does the same. The badge is
      `UnreadIndicator`'s: the larger of unread and mentions, in the accent
      when any of it named you. The rail, the channel rows and the scroller
      pill all use it. Mark as read clears both. 4 tests.
      `node scripts/gq.mjs mentions <channel> <n>` sets a count, and the
      snapshot carries both maps. Checked on the dev server, where both
      lists come back empty, then with 3 and 1 mentions set by hand.
      The rail's number is `useServerChannelUnread` and
      `visibleServerMentionCount`, as Core's `rail_totals`, with a test. The
      unread half counts only conversations set to Everything, adds their
      threads' replies and leaves direct messages out. The mention half
      leaves out what's set to Nothing. The global level changes neither.
      Thread mentions are kept apart now, so opening a channel leaves them
      for the thread. Checked live with a second member writing into three
      channels and a forum topic: with one channel on Only mentions and the
      forum on Nothing, the rail read 2 in the accent (2 unread, 1 mention).
      Back on Default it read 6, the global level at Nothing left it at 6,
      and the server at Nothing took it to 0. A new direct message didn't
      move it. A channel row adds its threads' replies to its own badge, in
      the open channel too, and draws none when muted.
      Suppress @everyone and @here was checked live too, with the owner
      sending into a channel a second window wasn't looking at: an @everyone
      made it 1, switching Suppress on took it to 0 and kept a second one
      out, a mention by name made it 1, and switching Suppress off again
      counted all 3.
- [x] mentions: parsing, rendering and counting. Parsing and the pills were
      ported with `mentionTokens.ts` and the composer, and counting is the
      row above.
- [x] the permission catalogue and `mayHere`, as Core's `permissions.rs`
      from `lib/permissions.ts` and `usePermissions`. `can` says yes unless
      the server listed what you hold and knows the permission. A server
      that sent no catalogue is checked against the frozen pre-catalogue
      list.
      `can_in` takes a channel's `myPermissions` for the fourteen channel
      permissions, and an older server's `canSend` and `canJoin` narrow the
      server-wide answer. `held_role_ids` falls back to the one role. The
      channel fields are parsed, and `role_ids` is kept from `server:info`:
      a role mention notifies and highlights for every role you hold, not
      only the main one, as `heldRoleIds` does. The composer's
      placeholder, the forum's post gate and deleting someone else's
      message ask `may_here`, so an allow on one channel works for a role
      that can't post elsewhere (GRYT-1418). 4 tests. Checked on the dev
      server: `general` carries 14 answers, and the snapshot's `mayHere`
      reads them. The client's other permission checks stay server-wide,
      since none of them is one of the fourteen.
- [x] the voice tile's colour, `tileColor.ts` and the colour half of
      `speakingIndicator.ts`, as `tile_tint.rs`. A tile takes the designed
      owl's colour first, then the avatar's, then the owl the id would get,
      then a hue hashed from the id. The avatar's colour is banded, and its
      lightness is capped so white text keeps 4.5:1. It matches Gryt's own
      functions for 305 members in `tests/tile_tint_fixtures.jsonl`, hues
      and the gradient's CSS included. `TILE_HUES` is in it too, which the
      voice view's comments said was missing.
- [x] The desktop's voice tiles take `tile_tint` now. The tile's gradient,
      the speaking ring and the halo are all in the person's own hue. GPUI
      has no radial gradient, so the tile is 24 stacked discs, with alphas
      picked so the blend is straight along the radius. For Sivert that's
      hsl(170 60% 33%) in the middle to hsl(170 67% 16%) at 75%. In a
      screenshot the corners read 14,68,59 where the CSS gives 13,68,59.
      Points along the radius are within 5 levels of a straight blend. The
      port's members don't carry an avatarColor, so a tile takes the owl's
      colour, then the hashed hue. It hasn't been put next to Gryt's own
      window, since the dev Electron isn't running.
- [x] `MutedBadge`, in the tile's top-right corner for anybody muted or
      deafened, a step darker than the tile. Other people's state comes off
      `isMuted` and `isDeafened` in `server:clients`, and yours is local. It
      replaces the microphone that sat next to your own name, which Gryt
      only draws on a compact tile. Measured on a 555px tile: 28px across,
      12px in from the top and right, 22,80,71 against 22,80,70 from
      hsl(170 57% 20%). The debug snapshot's `voiceClients` showed the
      server echoing the mute back.
- [x] `server-pins.ts` and the messages in `serverAuth.ts`, as
      `server_pins.rs`. A server's identity key is pinned the first time it
      proves itself, and it's filed under the key, so it follows the server
      to a new address. A later proof is checked against the pin. A
      different key at a known address is refused and blocked, unless the
      server hands over vouches signed by the key it had, up to 16 hops. An
      address that proved itself before and stops is refused too. Gryt's
      own file ran under node through 131 steps: first joins, a server
      moving address, rotations one and three keys behind, broken vouch
      chains, and about 45 malformed or forged proofs. Every decision,
      refusal message and stored pin matches. In six of them Gryt's code
      throws instead of deciding, on a null header or a curve that isn't
      P-256 for example, and its connection then hangs. `server_pins.rs`
      returns `Thrown` there, so the session can refuse instead.
- [x] `chatEditorMentions.ts` and `findMentionLinks`, as `edit_mentions.rs`:
      a message being edited, split into plain runs and mention pills, and
      the text the pills send back. It matches Gryt's own code for 300
      random messages in `tests/edit_mentions_fixtures.jsonl`, with every
      mention kind, broken links, code spans and fences. It skips links
      inside code and won't take a `]` into a label, as Gryt's does.
      `mentions.rs`' own link finder does neither.
- [x] The composer draws mentions as pills now, as Gryt's `MentionNode`
      does. Before, a picked mention showed as raw `[@Name](mention:id)`
      text, both while writing and while editing. Picking a member writes
      `@Name`, with the name tag when two members share it, and picking a
      channel writes `#name`. What's sent is the link, through
      `reserialize_edit_segments`. The caret steps over a pill. Backspace at
      its end and Delete at its start take it whole, and an edit that still
      lands inside one turns it back into text. Editing a message loads its
      mentions as pills through `parse_edit_segments`. They're drawn in
      accent-11 on accent-a3 at 600, without Gryt's rounded corners and 2px
      padding, which a GPUI text run can't have. Checked with the debug
      socket's new `composer`. Echo picked into `hi @Ech` sent
      `hi [@Echo](mention:…)`, and `#Ran` sent `[#channel](channel:random)`.
      Backspace at the pill's end took `@Echo` whole. A stored message with
      two mentions loaded as two pills, and its wire text matched the
      message byte for byte. The composer wasn't painting run backgrounds
      at all, so the pills had no tint until it called `paint_background`.
      On screen the tint is 43,44,67, which is accent-a3 over the field's
      26,29,36.
- [x] `heldVoicePresence.ts`, as `held_presence.rs`. A member whose socket
      changed, after a server restart or a reconnect, keeps the voice state
      they had until the new socket says where they are or their media
      stops. A second socket for the same person loses to the one in voice.
      It also finds your own entry by your serverUserId once your socket's
      gone from the roster. It matches Gryt's own code for 300 rosters in
      `tests/held_presence_fixtures.jsonl`, key order included, both alone
      and with `preserve_order` on.
- [x] The voice view draws from the roster now, as `VoiceView`'s
      `visibleClients` does. A channel shows whoever `server:clients` puts
      in it, one tile a person, plus your own while you're joining. Each
      roster goes through `hold_voice_presence` first, as
      `useHeldVoicePresence` does. The port can't see anyone else's stream,
      so only your own presence is held. Before, it drew everyone whose
      member presence said `in_voice`, which put every voice user on the
      server in every voice channel. It also missed Echo, whose member
      presence stays `online` while it's in voice. Checked on server A with
      Echo. Its tile showed about 9 seconds after `gryt-connect` started,
      which is how long it takes to join, and it stayed with me in the call
      and after I left. A unit test covers two channels. `call_members` is
      applied before the hold, so a DM call's people show too.
      The roster's order is serde_json's map order. That's the server's
      order while `preserve_order` is on, and GPUI turns it on in the app. A
      Core-only build sorts the ids.
- [x] `linkPreviewRetry.ts`, as `preview_retry.rs`: what to do after a link
      preview fails. A 4xx is refused for good. A 429 backs off from 5s,
      doubling, under a 60s cap, for up to eight tries, and takes
      `Retry-After` when it asks for longer. A 5xx or a dropped request gets
      two more tries, after 2s and 8s. Each wait gets up to a quarter on top
      so a screenful of cards spreads out. It matches Gryt's own code for 400
      failures in `tests/preview_retry_fixtures.jsonl`, with the clock and
      the jitter pinned. V8 reads junk like `abc 12` in `Retry-After` as a
      date in 2001 and waits 0. The port takes it as no hint on purpose, so a
      garbled header falls back to the doubling wait instead of none.
- [x] The desktop's `previews.rs` uses `preview_retry` now. A 4xx is
      remembered as a refusal. A 429 backs off for up to eight tries, and
      a 5xx or a request with no answer in 25 seconds gets two more, after
      2 and 8 seconds with jitter. Running out of tries stops the skeleton
      too. Before this, a 5xx or a network error was never asked again:
      the URL stayed in the asked set, so the card stayed a skeleton for
      good. Checked through a stub that answered 503 twice: the port asked
      again after 2.2 and 8.2 seconds, and the third ask went through.
- [x] `streamQuality.ts`, as `stream_quality.rs`, with the three tables it
      reads from `@gryt/voice`: the quality sizes, the 30fps bitrates and the
      camera rates. That covers the screen and camera presets and their names
      ("Smooth · 60", "full, 30 fps"), Native's frame rate snapped to what the
      camera reaches, and what each shared window's sender is told. It matches
      Gryt's own code for 300 cases in `tests/stream_quality_fixtures.jsonl`,
      an unknown quality's NaN bitrate included. The camera and screen share
      settings use it.
- [x] `lib/reports/callTimeline.ts`, as `call_timeline.rs`: a line a second
      about the call, which a bug report adds to its logs. Each line has the
      socket ping, the round trip, jitter, the jitter buffer, packets lost
      since the last line, the bitrate, the estimated round trip and whether
      the window was visible and focused. It keeps the first line and the
      newest 299. It matches Gryt's own module for 60 runs of starts, samples
      and ends in `tests/call_timeline_fixtures.jsonl`, three of them past
      the cap. The clock is passed in. Gryt reads `Date.now` itself.
- [x] The port's bug report carries the call timeline now, through
      `call_stats.rs`, which is `CallStatsRecorder`. Joining a call starts
      it and leaving ends it. Every second between gets a line with the
      voice server's socket ping and the engine's round trip, averaged over
      the members. The port now pings the voice server every second during
      a call to get that.
      The engine reports no jitter, buffer, loss or bitrate, so those read
      `?`. GPUI can't tell a hidden window from one behind others, so
      `visible` is always set, and only `focused` is real. Ticking "include
      logs" captures the lines. The port keeps no console tail, so they're
      all it holds. Checked in a call on the dev server: six lines a second
      apart, then "call ended after 6s", all in the report's logs.
- [x] `messageSearch.ts`' snippet marks and filter token, as
      `message_search.rs`. `snippetParts` splits a search hit on the
      server's `\u{2}`…`\u{3}` marks. A start with no end after it now reads
      as plain text with the marks dropped, as Gryt does. `SearchHit::runs`
      used to highlight everything after it. `activeFilterToken` finds the
      `from:`, `in:`, `has:`, `before:` or `after:` being typed at the end of
      the box. Both match Gryt's own code for 400 cases in
      `tests/message_search_fixtures.jsonl`. `parseSearchDate` is
      `parse_search_date`, with today's local date passed in so core reads no
      clock. The search box's `before:`/`after:` chips use it. `yesterday` is
      the day before today. Gryt subtracts 24 hours, which lands a day early
      in the first hour after a spring-forward. `groupByDay` stays in
      `search_panel.rs`, which starts a new day header when the local date
      changes.
- [x] `lib/callMembers.ts`, as `call_members.rs`. The server leaves a DM
      call's id off the clients in it. `voice:call:members` only goes to the
      call's room, so hearing it proves who's in the call. This writes each
      call's id back onto the members the server still has in a channel, and
      forgets a call once its list comes back empty. It matches Gryt's own
      code for 300 runs in `tests/call_members_fixtures.jsonl`.
- [x] `lightboxGallery.ts` and `memberInvite.ts`, as `gallery.rs`.
      `gallery_of` is a message's pictures and videos in the order they were
      sent, for the lightbox. It leaves out anything still processing,
      refused, or sealed and not decrypted yet. Gryt keeps SVGs and videos in
      it, and the desktop's own gallery in `chat.rs` does too. `invite_state` is
      how a member's invite reads on the Members tab: its note or code, dead
      when revoked or deleted, and "3 of 10 used" while it still exists.
      `Attachment` reads `open_sealed` and `local_url` now. Both match Gryt's
      own code for 200 cases each in `tests/gallery_fixtures.json`.
- [x] The desktop's lightbox pages through `gallery_of` now. A sealed file
      that isn't open yet stays out, and so does everything when there's no
      server to load from. Videos stay out too until the port can play one.
      A click opens at that file's place in the gallery, and a single
      picture pages through the message's others, where it used to open on
      its own. Checked with a message holding a picture and a text file: the
      lightbox had just the picture. A test covers three pictures with a
      video, a text file and a processing one between them.
- [x] The Members tab in server settings shows how each member got in,
      from `server:members:invites`. It's asked for when the tab opens or
      refreshes, and only when the server says you hold `manage_invites`.
      A member who came in on one gets "Joined with" and the note or code,
      struck through once the invite is dead, then "revoked" or "deleted".
      A live one has Revoke beside it. A revoke from anywhere marks the
      row dead straight away. Checked as the owner on server A: the server
      answered with nobody, which is right, since nobody on any dev server
      joined with an invite. So the line itself hasn't been seen yet. A
      session test covers a live invite and a deleted one. The code and use
      count are the tooltip, as in Gryt.
- [x] `soundPresets.ts`, `soundPresetValue.ts` and `audioVolume.ts`, as
      `sound.rs`. It has the seven message sounds and six ringtones. A
      preset is stored as `preset:<id>` in the same setting as an uploaded
      file. A setting plays the file, the preset, or the list's first for
      anything else. The volume curves are there too: the cubic
      `sliderToGain`, its inverse, and the linear output gain the port's own
      slider already uses. All of it matches Gryt's own code in
      `tests/sound_fixtures.json`, NaN included. The port can't play a sound
      yet, so nothing picks one.
- [x] `utils/recentReactions.ts`, as `recent_reactions.rs`. It reads and
      writes the stored string and leaves where it's kept to the caller.
      Recent sorts by last use and frequent by count, and the later use wins
      a tie. Both are padded with the six defaults. A record bumps every copy
      of that reaction, since the older string list can hold one twice. It
      keeps the 30 most used. All of it matches Gryt's own code in
      `tests/reactions_fixtures.json`, broken storage and the older list
      included. The desktop uses it now, through `reactions.rs`. Every
      reaction you add is recorded per server in
      `%APPDATA%/gryt-rs/recent-reactions.json`, under Gryt's own keys. The
      hover bar and the right-click menu show your four most used, and the
      picker's Recently used row shows up to 16 by last use, custom emoji
      included. Checked by reacting 🔥, 🦉, 🔥 on server A: the menu then
      read 🔥 🦉 👍 ❤️.
- [x] `utils/desktopAway.ts`, as `desktop_away.rs`. You're away after five
      minutes out of focus or five minutes with no input, and coming back to
      the window counts as input. Gryt sends whether you're away to each
      server as `push:presence { background }`, so a message you're reading
      here doesn't buzz your phone too. The caller feeds in focus changes,
      input and a 15-second tick. It matches Gryt's own `watchAway` in
      `tests/away_fixtures.json`. The desktop feeds it now, in `away.rs`:
      window activation, mouse moves, clicks, the wheel and keys at the
      root, and the 15-second tick. A flip goes to every server as
      `push:presence { background }`, with no token, the way Gryt sends it.
      Each new connection sends the current value on join, and the contact
      prefs again too. Before this, a reconnect dropped the contact prefs
      until you changed them, since every connection is a new session.
      Checked through a proxy that unmasks the frames: `false` on join,
      `true` 60 seconds after starting unfocused, and `true` again after a
      cut and rejoin. Input over the debug socket clears it, and with
      system idle on the next tick sets it again, since the OS saw no real
      input. So coming back by focus or input still needs a real mouse.
      Windows reads the computer's idle time too now, with
      `GetLastInputInfo` against `GetTickCount`, the difference taken on the
      32-bit counts so it survives their wrap at 49.7 days. So on Windows,
      as on macOS, you're away after five minutes with no input anywhere,
      and using another app counts as being here. Linux still only sees
      input in this window. `state` shows `away` and `systemIdleMs`.
      Checked on a local server: `systemIdleMs` climbed past 190 seconds
      and went back to 0 on real input. Input sent through the debug socket
      doesn't reset it, since Windows only counts real input. The flip to
      away wasn't seen live, because the machine was never idle for five
      minutes while it was watched. That part is Core's, and its fixtures
      cover it.
- [x] `lib/identityClaimOutcome.ts`, as `claim_outcome.rs`. It's what the
      server did with a yes to moving this device's guest onto your
      account: the toast for each `identityClaim` answer, and whether the
      guest is gone. Only a join within 20 seconds of the click gets the
      toast, since every rejoin reports the stored yes again. Gryt keeps
      that in a module-level map, and here it's a `ClaimWaits` the caller
      owns. `guest_claim.rs` calls it on every join.
- [x] `utils/memberKeyWording.ts`, as `key_wording.rs`: "Same key since
      yesterday", "for 12 days", or the date once it's past a month, and
      the three sentences for a key change. The date is the local one, so
      the caller passes its UTC offset. Both match Gryt's own code in
      `tests/claim_outcome_fixtures.json`, including dates either side of
      Oslo's summer time. Nothing calls it, and nothing will: Gryt deleted
      `memberKeyWording` when the card lost its key section in #1207.
- [x] `utils/reconnectGrace.ts`, as `reconnect_grace.rs`. A drop that's
      back within 3 seconds never shows: no amber ring, no banner, no
      toast. A close on purpose is reported straight away, and a socket
      put down during the grace shows nothing. Gryt's `setTimeout` is a
      deadline here, which the caller ticks. It matches Gryt's own
      `watchReconnects` on 300 runs in `tests/reconnect_grace_fixtures.json`.
      The connect loop uses it now. When a live session drops, the amber
      ring, the "Can't reach it" card and forgetting its DM and friend
      rows all wait 3 seconds. A retry that fails inside that time waits too.
      A first connect that fails, or giving up, still shows straight away.
      Before this, every blip flashed the unreachable card for at least
      the 1 second backoff. Checked through a proxy that cuts the socket
      (`state` now reports `link`): a 1 second cut stayed Up the whole
      time, and an 8 second one showed at 3.15 seconds and was back at 15.
- [x] `bannerCrop.ts`, as `banner_crop.rs`. It's the profile banner's crop:
      zoom over cover between 1 and 4, no edge of the picture pulled inside
      the frame, zooming about the cursor, and the source rectangle a 960 by
      492 render draws from. `is_still_picture` says which uploads get
      cropped: PNG, JPEG and a WebP whose VP8X flags don't say animated. It
      matches Gryt's own code in `tests/banner_crop_fixtures.json`, a
      zero-sized picture or frame and its NaNs included. The port has no
      banner editor yet, so nothing calls it. Rendering and encoding the WebP
      wait until it does.
- [x] `utils/zipReader.ts`, as `zip.rs`, with our own raw deflate in place
      of the browser's `DecompressionStream`. The inflate is about 200 lines
      and needs no new crate. It follows zlib, since that's what Chrome
      runs. So it refuses an incomplete code, a distance too far back, or
      whole bytes after the last block. The reader takes a byte
      slice or a `File`, so a big data package is read in pieces the way
      Gryt slices its `Blob`. Stored entries sniff a UTF-16 BOM, because
      Chrome's `Blob.text()` does. Deflated ones go through
      `Response.text()` in Gryt, which doesn't. It matches Chrome on 120
      deflate streams and Gryt's `openZip` on 90 zips, damaged ones
      included, in `tests/zip_fixtures.json`. Nothing in the desktop opens
      a zip yet.
- [x] `@gryt/core`'s `import/discordPackage.ts`, as `discord_package.rs`.
      It finds the DMs in a Discord data package and reads one, with
      mentions, emoji and channel links made readable. It reads the JSON
      the way Discord writes it, raw newlines and trailing commas
      included, and reads CSV messages too. A wrapping folder, old and new
      folder names and Windows slashes all work. Field lookups follow JS
      key order, so it keeps its own JSON value that holds that order.
      V8 also reads `+0100` with no colon and a bare `2023-04-12Z`, so
      those work too. A bare number, which V8 reads as a month of 2001,
      isn't read as a time here. It matches Gryt's own code on 120 made-up packages
      in `tests/discord_package_fixtures.json`. The import dialog reads
      packages with it.
- [x] `extractImagesFromZip` from `emojiFileUtils.ts`, as `images_from_zip`
      in `emoji_files.rs`, on `zip.rs` in place of fflate's `unzipSync`.
      `zip.rs` gained `read_bytes` for it. Every entry is unpacked first,
      the way fflate does, so one broken entry refuses the whole zip.
      `__MACOSX/` copies and folders are passed over, and the rest are kept
      or counted as not a picture, empty or too large. It matches Gryt's own function on
      80 zips in `tests/emoji_zip_fixtures.json`, cut and damaged ones
      included. The emoji tab reads dropped and picked zips with it, in
      `emoji_upload.rs`.
- [x] The 24 words and the keys a guest works out from them, as `seed.rs`:
      `seed-words.ts` both ways with its error messages, the guest P-256 key
      per server from the client's `identity-seed.ts`, and `dm-keys.ts`'s
      X25519 key and shared secret. 126 rows from Gryt's own code in
      `tests/crypto_seed_fixtures.jsonl`, written by `scripts/crypto-fixtures.ts`.
      The port signs in with it now. Without `--secret` it's a guest: the
      seed is made once and kept in the macOS Keychain (`seed_store.rs`), and
      each server's key is worked out at its challenge, under `srv:` and the
      server's lineage once it's pinned, as `identityScopeFor` does. On
      Windows the seed, imported identities and sign-in are files encrypted
      with DPAPI for the Windows user (`dpapi.rs`), which is what Electron's
      safeStorage does there. A file still in the clear from an older build
      is encrypted in place the first time it's read (GRYT-2232). Checked on
      Windows: a guest seed written by main came back as the same 32 bytes
      from the encrypted file, a restart read it, and a new guest's seed was
      encrypted from the start.
- [x] DM key bindings, comparison codes and peer pins, as `dm_binding.rs`,
      `comparison_code.rs` and `peer_pins.rs`. A binding verifies or fails with
      `dm-key-binding.ts`'s own reason, in its order. The sixty digits match
      from either side. Pinning, comparing and forgetting follow `peer-keys.ts`
      step by step, store included, and so does the person-key half: checking a
      member's person key binding, adding it to their pin, and which person
      keys a DM trusts. 71 rows from Gryt's code in
      `tests/crypto_binding_fixtures.jsonl`, and the other way round, 12 of 12
      bindings signed here verify in `@gryt/crypto` (`--example dm_bindings`).
      Nothing calls them yet.
- [x] DMs sealed before MLS, as `sealed_message.rs`: `message-keys.ts` and
      `conversation-encryption.ts`. One content key per message under
      AES-256-GCM, wrapped for each recipient with the DM shared secret, and
      attachment keys sealed beside the body. `decideSealing` too: sealed for
      everyone with a pinned key, plain if anyone can't be. 41 rows from
      Gryt's code open the same here, tampering and wrong keys included, and
      the other way 9 of 9 messages sealed here open in `@gryt/crypto`
      (`--example sealed_messages`). `seal_for_conversation` and `open_row`
      are the send and receive halves for a group DM: crypto-parity seals
      group messages here that open in `@gryt/crypto`, and opens
      TS-sealed group rows here the way `useChat` draws them (open, locked,
      broken).
- [x] MLS identity, as `person_key.rs` and `device_certificate.rs`: the
      Ed25519 person key per server from the seed, the JWT that binds it to the
      identity, and the device certificate that is each leaf's `basic`
      credential, with `mls-authentication.ts`'s check on top. Certificates
      signed here are byte for byte Gryt's, and every broken binding and
      certificate fails with Gryt's reason. 75 rows in
      `tests/crypto_mls_identity_fixtures.jsonl`. The MLS groups come next.
- [x] MLS groups, as `mls.rs` on OpenMLS 0.9: KeyPackages (30 days from an hour
      back), reading one as the server and `readMlsKeyPackage` do, create, add,
      join from a Welcome, encrypt and process. Every leaf is checked with the
      device certificate, as ts-mls's authentication service does. Commits go
      out as public messages with the ratchet tree. `tests/mls_matches_gryt.rs`
      runs it live against ts-mls through `scripts/mls-peer.ts`. OpenMLS pads
      the ciphertext to 256 bytes, where Gryt pads the plaintext; both hide length
      to the same step.
- [x] MLS removes, updates, external joins and the DM rules, in `mls.rs`: a
      device of somebody already in the DM can let itself in, a lost device
      takes its old leaf back, and a commit from anyone else is refused, as
      `processMlsMessage` refuses it. Joins between Rust and the TS apps need
      `@gryt/ts-mls` 1.6.4-gryt.2, which writes `external_pub` as RFC 9420
      does. A GroupInfo the older apps uploaded can't be read here until the
      next commit replaces it.
- [x] MLS state as bytes, in `mls_store.rs`: the leaf key, certificate,
      OpenMLS's storage and the app's own records in one snapshot, sealed with
      AES-256-GCM under a key from the seed for that server. A device restored
      from it carries on in its groups and still opens Welcomes for KeyPackages
      it published before. `@gryt/core` keeps the same in its `MlsStateStore`.
- [x] The `mls:*` wire: requests with ack ids and binary attachments, and the
      server's pushes, through `transport::run_with_mls`. `--example mls_probe`
      joins a server as a guest and publishes KeyPackages through it. The
      server takes them, and the last-resort one comes back as bytes.
- [x] The MLS driver, receiving half, as `mls_driver.rs`: this device and its
      KeyPackages on the server (topped up, last-resort one renewed), Welcomes,
      and each group's log, saved sealed after every step. A seed that no longer
      certifies the stored device replaces it, as `dmDriver.ts` does after
      linking. `tests/mls_driver_live.rs` runs it against a real server: it
      joins from a Welcome, reads a message, and after a restart from its saved
      state catches up on one it missed.
- [x] The MLS driver, sending half: opening a DM's group, keeping its devices in
      step with the server's list (claimed KeyPackages checked against the pins),
      commits that retry on a stale epoch, joining by itself from the GroupInfo,
      a new group when nobody is left, asking to be added, and `modeFor`. A send
      with no answer goes again as the same bytes. Offline, the app holds the
      text in its outbox and sends it on the reconnect, or fails it after five
      minutes, as Gryt does. Two drivers
      open a DM and talk both ways in `tests/mls_driver_live.rs`. Adding your own
      new device is `add_own_device`.
- [x] Keys from the member list, as `member_keys.rs` (`member-keys.ts`): DM
      and person keys pinned on first sight, never from your own row, and no
      person key while the DM key is disputed; your own row flagged when the
      server shows a key you didn't publish. `publish` sends this device's two
      bindings, and `PinnedPeople` is the driver's pins. In the live test two
      clients publish, pin each other off the member list and talk over MLS.
- [x] What goes inside a DM message and this device's archive of them, as
      `dm_archive.rs` (`content.ts` and `applyContent.ts`): messages, edits,
      deletes, reactions and shared history, every field checked, and only
      the sender editing or deleting. The archive is sealed under the seed
      with its own key. Imports, bundles and Gryt's Unicode reaction check came
      later, in #230 and #236.
- [x] DMs in the desktop over MLS, in `mls_desktop.rs`: one driver per server on
      the connection's runtime, its sealed state and archive under `gryt-rs/mls/`,
      the peer pins in `peer-pins.json`, the computer's name on the device
      certificate, and a Welcome for a DM not listed yet held until it is. An
      open DM draws its archive in the chat pane with its own header and
      placeholder, and the composer sends it over MLS. Checked against
      `--example mls_echo_bot` on a throwaway server: the message went out, the
      bot read it, and its answer showed in the DM. Replies, edits, deletes and
      reactions go the same way, checked both ways against the web client.
      Files too: sealed per file as `@gryt/crypto` does (`sealed_attachment.rs`),
      uploaded as ciphertext, and opened by the image loader or into a temporary
      copy (`sealed_files.rs`). A send made offline waits for the reconnect.
      An open DM shows its newest 50 rows, and Load older messages shows 50
      more, as `useMlsConversation` pages the archive. A jump to an older row
      widens it first (GRYT-2666). Checked on a throwaway server: with 60
      rows in a DM, picking row 2 in Search in this chat showed it marked,
      with Jump to present below.
      Report on somebody else's row sends this device's copy, sender and
      text, as `mlsReportCopy` does, and shows only once `server:info` says
      the server takes it. A sealed group row is reported by the DM's own id.
      Checked on a local server: Report on the other person's row stored
      their text and sender, and your own row has no Report.
- [x] Group DMs sealed as Gryt seals them (GRYT-2582), in `group_dm.rs`. MLS is
      one-to-one on the server, so a group goes over `chat:send` with a sealed v1
      envelope for every member when each has a pinned key, file keys inside it,
      and plain with "Send this without encryption?" when somebody can't be
      sealed to, asked once per conversation and set of blockers as
      `useChatSend` does. Rows come from the server's history and open where
      they arrive; one sent before you joined says so, and one that won't open
      says that. The header says Not encrypted while it's plain. Checked on a
      throwaway server with two echo bots and a keyless member: the envelope
      had a key for each of the three, the keyless member brought up the
      prompt, and after a restart the history opened again. Older pages load
      with Load older messages, by `chat:fetch` before the oldest row as
      `useChat` does, and a row sent in the clear gets the red dot and its
      tooltip as `MessageRow` draws them (GRYT-2584). Checked on a local
      server with a member who has no key: the prompt named them, and the row
      sent in the clear got the dot while the sealed one didn't. A `chat:error` with no nonce, which is how the
      server refuses a page, clears Loading older messages (GRYT-2666).
      A reaction on one of its rows goes out as plain `chat:react`, as
      `useChatActions` sends one for any row that isn't MLS.
      Not encrypted in the header opens Gryt's popover: why, Ask to update or
      Compare codes, and Stop marking messages here. A sealed message has no Edit until
      GRYT-2583 settles how an edit is sealed. Deleting one of its rows sends
      plain `chat:delete`, as `confirmDelete` in `useChatActions` does.
- [x] What a DM tells the server and the phone, as `dm_preview.rs` (`dm-preview.ts`)
      and `Flight::for_content` (client-rs#712): only a new message asks for the
      "Update Gryt" line, and the notification line is sealed to each phone whose
      preview key its own leaf signed. 88 rows from `@gryt/crypto` match byte for
      byte. The phone side, registering a key and opening one, isn't wired (GRYT-2501).
- [x] A device that reads a message for a group it isn't in asks to be added after
      three seconds, as `notAddedLater` does (client-rs#713).
- [x] MLS — the whole of `packages/crypto`. Every file has a Rust side:
      `identity-backup.ts` is `identity_backup.rs` (client-rs#718, file import
      in client-rs#810), and `openDeviceName` is `device_name::open`, which no
      TS app calls. `add_own_device` adds only the new device, in DM order with
      progress (GRYT-2500), 20 groups at once as Gryt does (GRYT-2549).
      `scripts/mls-interop.mjs` runs the web client's driver and
      crypto against `--example mls_echo_bot` on a Rust server: both ways, a
      reaction, the placeholder line, the sealed preview, and a second device
      linked with `addOwnDevice`. Given the bot's exe it starts the bot itself and also checks each
      side joining a DM by itself from GroupInfo the other left. On 2026-12-14 against the web
      client's main: 22 of 22. The client before crypto 0.18.1 fails the Rust device's join. The two Ed25519 edge cases in `CORE.md` (GRYT-2534) wait on a decision.

## Services

The server and the SFU came after the client (decided 2026-11-18). The rest are listed so the shape of a full Rust Gryt is written down.

- [x] `packages/server`: ported, 0 diffs in `scripts/server-parity` (`SERVER.md`).
- [x] `packages/sfu`: ported, 0 diffs against the Go SFU (`SFU.md`). WebRTC is not ported, since the own transports replace it.
- [x] `packages/auth`: Keycloak and its realm. Not code to port.
- [x] `packages/crypto`: every export has its `gryt-core` side (map in `CORE.md`), 0 diffs in `scripts/crypto-parity` apart from two Ed25519 edge cases (GRYT-2534).
- [x] `packages/image-worker`: ported, 0 diffs in `scripts/image-parity` and `scripts/video-parity` (`IMAGE_WORKER.md`).
- [x] `packages/reports`: ported, 0 diffs in `scripts/reports-parity` (`REPORTS.md`).
- [x] `packages/push`: ported, 0 diffs in `scripts/push-parity.mjs` (`PUSH.md`).
- [x] `packages/bot`: ported as `crates/gryt-bot` (#510, #511, #512, #589).
- [x] `packages/cli`: ported, 0 diffs in `scripts/cli-parity` (`CLI.md`).
- [x] `packages/voice`: the engine is native already, and this client drives it over its pipe.
- [ ] `packages/mobile`: plan in `MOBILE.md`. The native apps in `apple/` and `android/` are at step 19:
      video receive and the camera work on both, and screen share is what's left (GRYT-2640). Step 20,
      the cut-over, waits on a test on real phones.

## Known gaps that are not UI

- [x] The Mac sender changes a share's size when its bitrate is cut, through
      `video_rate::AutoSize` as Windows does. It opens a new VideoToolbox
      session at the smaller size and keeps the capture as it is, since
      VideoToolbox scales a frame that doesn't match its session (unit-tested).
- [ ] Linux (GRYT-2588, under GRYT-2451). `gryt-desktop` builds on Linux
      with GPUI's Wayland and X11 backends, and its tests pass there.
      `scripts/linux-build/Dockerfile` has the libraries it needs. Under
      Xvfb it opens a window and draws text in the bundled Atkinson faces.
      Their family names are the names `theme.rs` asks for, so they load
      on Linux as they are. The titlebar is under `titlebar` above.
      Voice (GRYT-2600): `gryt-voice` from the voice repo's
      `node native/tools/build-helper.mjs <target dir>/gryt-voice` goes
      next to `gryt-desktop`, where it's found as on macOS. In Docker, two
      clients on a PulseAudio sine source joined a channel on the Rust
      server and SFU and each heard the other. A new default mic or
      speaker shows up through `pactl subscribe`, which is started again
      every 5 seconds while the sound server is down, and is handled as
      on macOS. Notifications (GRYT-2601) go to the XDG notification
      server over zbus as "GrytRS", with the sender's picture as
      `image-path` (the PNG Windows puts in its toast), and a click opens
      the channel. The click's `ActivationToken` raises the window on
      Wayland through the GPUI fork's `activate_window_with_token`. In
      Docker under dunst a message from a second client showed up and the
      click opened its channel, back when this went through GPUI. Unread messages set the urgency
      hint on X11, where Windows flashes the taskbar. They also send the
      count and an urgent flag for `chat.gryt.rs.desktop` as a Unity
      LauncherEntry signal, as Electron's `setBadgeCount` does. That's the
      only attention on Wayland (GPUI's is a no-op there), and it only
      shows where the task manager or dock reads it, as KDE Plasma's and
      Dash to Dock do.
      Not checked on a desktop yet, and the picture and the token not at all.
      `--register-protocol` (GRYT-2602)
      writes `chat.gryt.rs.desktop` (the app id, also the Wayland app_id)
      and the owl as its icon under `$XDG_DATA_HOME`, and makes it the
      `gryt://` handler with `xdg-mime`, as Gryt's AppImage does. Inside
      an AppImage it points at `$APPIMAGE`. In Docker
      `xdg-open gryt://owl?...` started a second copy, which handed the
      link to the running one. It hands over its `XDG_ACTIVATION_TOKEN`
      (or X11 `DESKTOP_STARTUP_ID`) too, and the running copy activates
      with it (not checked yet). A sign-in callback is the Electron app's,
      so it's logged and dropped. The seed, imported
      identities and the sign-in (GRYT-2603) live in the Secret Service
      (GNOME Keyring, KWallet) under service `gryt-rs`, as keytar files
      them. An old 0600 file is moved in and only deleted once the keyring
      gives the same bytes back. With no Secret Service on the bus at all
      the keys stay in (or a new seed goes to) a 0600 file, and a banner
      with Try again says so until the keyring takes them. Any other
      keyring error, a second matching item, or a file that differs from
      the keyring with nothing to say which is right, is an error, never
      a new seed. The keyring is opened once per run, so a dismissed
      prompt isn't asked again until Try again. Checked
      in Docker with gnome-keyring on a headless D-Bus. When UDP is
      blocked (GRYT-2604) the engine can't do TLS on Linux, so the
      desktop runs a relay on 127.0.0.1 (`ws_relay.rs`): the engine
      speaks plain ws to it and it opens the wss to the SFU. In
      Docker, with UDP to the SFU dropped by iptables, two clients
      still heard each other over `/audio-ws`, and the relay's TLS
      side reached a public wss endpoint. Sounds
      (GRYT-2616) are WAV on every platform and play on Linux by
      running `pw-play`, or `paplay` when there's no `pw-play`; with
      neither, one log line and no sound. In Docker the ringtone and
      the message sound played to a PulseAudio sink, and the ringtone
      to a PipeWire one. Every sound goes to the speaker picked in the call bar's
      menu, as `setNotificationOutputDevice` does: NSSound's playback
      device on macOS, the waveOut device on Windows (matched by the first
      31 characters of its name), and the sink `pw-play` or `paplay` is told
      to use on Linux. A name nothing matches plays on the default.
      Written from reading and not built or run. The tray (GRYT-2626) is a StatusNotifierItem
      on D-Bus with the macOS and Windows menu, icon and tooltip. In
      Docker it registered with a stub StatusNotifierWatcher, again
      after the watcher restarted, and its menu read back over D-Bus.
      Hide unmaps the window with the GPUI fork's `hide_window` (X11 and
      Wayland), and Show maps it again and activates it, with the token
      KDE hands over through `ProvideXdgActivationToken`. Both run from
      the frame loop's tick, since a hidden window doesn't render. Not
      checked yet. With no watcher on the bus, closing the window
      quits. Global hotkeys (GRYT-2627) go through the GlobalShortcuts
      portal, which KDE Plasma 6 and Hyprland have. Each set hotkey is
      bound with its key as the preferred trigger, and the desktop can
      ask to confirm it or pick another. A mouse button is bound with
      no trigger. With no portal nothing is global. Mute, deafen and
      disconnect work while Gryt is in front, push to talk doesn't, and
      Settings says so. In Docker, against a stub portal, the shortcuts
      arrived with their triggers, and its Activated and Deactivated
      signals toggled mute and held push to talk.
      Video tiles (GRYT-2631) decode through the distro's
      libavcodec, .so.58 to .62, opened with dlopen. VA-API is used when
      FFmpeg can open it, software otherwise. H.264 always works. HEVC only
      when that libavcodec has a decoder, and the SFU is told so the way
      Windows does it. AV1 goes through libdav1d if a sender ever sends it.
      Each frame is turned into BGRA on the decode thread (about 2 ms at
      720p, 5.5 ms at 1080p) and uploaded as a GPUI image. With no
      libavcodec there's one log line and the tile stays black. In Docker a
      `gryt-connect` camera clip played in the call grid under Xvfb, and the
      box in it moved between two screenshots a second apart. VA-API hasn't
      run on real hardware yet. The camera (GRYT-2633) captures through
      V4L2 (`camera_linux.rs`): every `/dev/video*` that can capture and
      stream YUYV, NV12 or MJPG is listed by its card name, and the mode is
      picked with `stream_quality::best_mode`, with MJPG only where it's
      faster than raw at that size. MJPG decodes through the same
      libavcodec. H.264 is encoded there too, with h264_vaapi, then
      libopenh264, then libx264, whichever opens first. With none of them
      there's one log line and the camera says it isn't available on this
      machine. Your own tile, the preview, the menu and Settings > Camera
      work as on Windows. Camera tiles fill their tile, and Mirror my own
      view flips your own. Sending pauses while nobody watches and follows
      the viewers' rate as on macOS (only libx264 takes a new rate while
      open). Everyone else's `voice:framing` moves the crop of their camera
      tile, as on macOS. Keep my face centered isn't there. In
      Docker with `GRYT_RS_SYNTH_CAMERA=1` the sender's own tile and the
      other client's tile both moved, and the SFU stopped getting frames
      once the other client left. Only libx264 has run, and no real camera.
      Screen share goes through the ScreenCast portal, whose own dialog
      picks the screens or windows, and reads each stream from PipeWire.
      It's scaled and encoded as the camera is, and the size drops with
      the bitrate through `AutoSize`. There's no share audio, which matches
      Gryt: its Electron app asks for loopback audio on Windows only and has
      no native capture helper on Linux. Under Wayland the portal's dialog is
      the picker and shows its own previews, as it does in Gryt.
      Under X11 (no `WAYLAND_DISPLAY`) the port lists windows from
      `_NET_CLIENT_LIST` and screens from RandR, draws their thumbnails with
      GetImage in the same picker as the other platforms, and captures the
      pick by polling GetImage into the same scale and encode path
      (`x11_share_linux.rs`, on the x11rb 0.13.2 GPUI locks, with randr and
      the shm feature, which is protocol code and adds no crate). Frames go
      through MIT-SHM GetImage into a System V segment, and plain GetImage
      when the server has no SHM. A screen's rectangle is read when the share
      starts and again every three seconds. A window under a non-compositing
      manager can show what covers it, and a minimised one gives no picture.
      Compiled in CI, not run.
      In Docker the portal calls ran up to xdg-desktop-portal-wlr, which
      can't capture under the pixman renderer (it wants a dmabuf format).
      A GStreamer BGRx stream on PipeWire was captured, scaled and encoded
      (`a_pipewire_node_captures_and_encodes`). A full share from KDE or
      GNOME to a viewer hasn't run yet. `scripts/bundle-linux.sh` makes a
      tarball and `scripts/appimage-linux.sh` turns it into an AppImage, with
      appimagetool 1.9.1 pinned by sha256. The release job builds it, and from
      the release after 1.0.0 it updates itself as the Windows and macOS builds
      do (GRYT-2761). CI checks the desktop builds on Linux. No Flatpak yet.
      Nothing has run on a real Linux desktop yet.
- [x] Voice packets cross the SFU both ways. A route only answers once
      someone else is in the call, because the SFU forwards a member's
      packets and probes to the others and never back to them. So the old
      check, alone in the room, could never route. With Echo as a second
      member, through a second `gryt-voice` and a UDP relay, about 4,000
      packets went each way in 10 seconds and both engines took route 0.
      The port's window then read "voice engine live" and Connected. The
      engine's `started 0|1` answer is logged now. One earlier run had an
      engine with no UDP socket at all, which that line would have
      explained. It didn't happen again.
- [x] The port asks servers to prove who they are now, as `guardSocket`
      does. Each connection sends `server:identify` first and holds the
      join until `server_pins.rs` has checked the answer. Five seconds of
      silence counts as no proof. Pins are kept in
      `%APPDATA%/gryt-rs/server-pins.json`, one file for every server.
      Removing a server forgets its pin, as `removeServers` does. A refusal
      shows Gryt's wording on the failure card and in a 12-second toast,
      and the server waits for Retry, which asks again. Adding a server
      checks too, as `joinServerOnce` does. Where Gryt's check throws and
      the connection hangs, the port refuses instead. Checked on the dev
      servers: both were pinned on first join and trusted on a relaunch.
      With their two pins swapped, both were refused as a different server
      and blocked. Retry was refused again with the "Blocked:" wording, and
      with the pins put back both joined.
- [x] The Server identities page reads the pins. Blocked servers come
      first, newest first. Each shows the reason, the fingerprint it
      expected and the one it got, Gryt's advice and Unblock. Known servers
      follow, most recently seen first, with the date they were first
      trusted, the fingerprint and Forget. A click on a fingerprint copies
      it. Both buttons ask first, with Gryt's wording. Unblocking also
      retires the key it expected, unless another address still expects
      it. "Click to copy" and "Forget this server" are tooltips, as in
      Gryt. Checked on the dev servers with the debug
      socket's `identities`: a blocked 5099 was unblocked, kept the key
      5098 still uses, and joined on Retry. Forgetting 5099 dropped its
      pin, and the next launch pinned it again.
- [x] Five switches are stored between runs now, under Gryt's keys in
      `user-store.json`: blur profanity, load embeds automatically, show
      advanced settings, the microphone overlay and hiding the official
      server. The first two lived on each server's own state, so turning
      one off on server A left it on for server B. They're app-wide now, as
      Gryt has them. Checked across a relaunch with all five flipped, using
      the debug socket's `switch <key> on|off`.
- [x] Per-person volumes are stored between runs, as Gryt's `userVolumes`
      in `user-store.json`. It's one map for the whole app, keyed by the
      server user id. Servers make those ids themselves, so a volume set on
      one server doesn't follow the same person to another, as in Gryt. The
      slider runs 0 to 200 in steps of 1 and a missing entry is 100%.
      Moving the slider stores the value, 100 included, and Reset volume
      deletes the entry. The engine gets the percent over 100 as that
      sender's gain, on the call's server rather than the one on screen.
      It's sent again whenever the SFU's sender list changes, so someone
      who joins later or rejoins gets theirs. Gryt has no per-person mute
      to store. Reading and writing the map is core's `user_store`, with 1
      test. Checked with two clients in a voice channel on a local server:
      `volume <id> 150` wrote the entry and sent a 1.5 gain for that
      member's sender. After a relaunch the menu showed 150% and joining
      sent the gain again. When the other member left and rejoined on a new
      sender, the gain moved with them. Reset volume in the menu removed the
      entry and sent 1. Not checked: two servers at once, or by ear.
- [x] The message style, its side and the two Display sizes are stored
      between runs now. Gryt keeps them in `localStorage`, which belongs to
      the device. So the port has a second file for them,
      `local-storage.json`, next to `user-store.json`. They're written
      through `ThemeSettings`' setters, so the keys and clamps are Gryt's.
      Checked across a relaunch with bubbles on the right, a 20px chat font
      and 40px emoji.
- [x] Leaving a call closes the SFU link now. It used to stay open until
      the SFU dropped it. The one task that joins calls waited on it, so a
      join on another server sat at Connecting. A grant for another call
      replaces the old link too. Checked on the dev servers: a join on A, a
      leave, a join on Bokhylla and a join back on A each got their own
      engine session.
- [x] Sound has been heard through the port, on macOS on 2026-11-24. Two
      port windows on one Mac, each with its own `gryt-voice` and identity,
      joined one call through a local SFU with `AUDIO_UDP_PORT` set. The
      Mac's mic went through one engine and the SFU into the other, and came
      out of AirPods. On Windows the default recording device was Steam's
      silent mic, so it's still unheard there.
- [x] Avatars draw on real servers now. Every Gryt server re-encodes
      avatars to AVIF, which GPUI can't read, so the port turns on
      `image`'s `avif-native`. That's Mozilla's `mp4parse` for the
      container and VideoLAN's dav1d for the picture, the decoder Chrome
      and Firefox ship. The pixels go to GPUI as PAM, a header in front of
      the raw RGBA, so nothing is compressed a second time. On Windows
      dav1d comes from vcpkg, and `scripts/restart.sh` points the build at
      it. A test decodes a thumbnail a dev server wrote and lands within 2
      levels of what sharp reads from it. On server A, Sivert #1's avatar
      decoded live. `findings/avif-avatars.md` has the history.
- [x] Access tokens are refreshed now. The port read `token:refreshed` but
      never sent `token:refresh`, so an expired token was never replaced.
      Each connection has a timer on Gryt's `tokenRefreshSchedule.ts`, in
      Core as `token_refresh.rs`. It fires six minutes before the token's
      `exp`, give or take a per-host offset, then every four minutes until
      an answer plans it again. It sends the refresh token, or the access
      token when there's none. 69 rows from Gryt's own files match, with the
      real `jwt-decode` under `getTokenExpiryTime`. With no token at all
      Gryt sends `server:join` there, and the port leaves that to its own
      join. Run on the dev servers, whose tokens last 15 minutes. Server B
      refreshed 7.5 minutes after launch and server A a little later, the
      per-host offset apart, and each did again on the new token. After the
      first tokens' expiry a message went out and came back, and neither
      server dropped. The port logs each refresh as `token    refreshed on
      <host>` now. `token:error` is handled too, as
      `useSocketEvents` does. The access token goes, and a refresh follows
      when there's a refresh token. For `refresh_token_invalid`,
      `refresh_token_expired`, `membership_required` and `banned` the
      refresh token goes as well, with a toast, since sending it back would
      loop. `token:revoked` is handled with Gryt's `sessionRecovery.ts`, in
      Core as `session_recovery.rs`. 353 steps over 60 runs match Gryt's own
      `planRecovery`. After a revocation the port retries after 1, 2, 4, 8
      and 16 seconds. It uses the refresh token, or a fresh join when there's
      none or the reason is `identity_merged`. A sixth revocation within two
      minutes of the fifth retry gives up. `signed_out_elsewhere` and
      `user_token_version_mismatch` stop at once, with "Your session was
      ended". `signedOut.ts` is in Core as `signed_out.rs`. 1213 rows from
      Gryt's own file match, with its `in` quirks and key order. A deliberate
      end of the session marks the server. A challenge from a marked server
      goes unanswered, with "You signed this device out." The card has
      Gryt's "Use this server here again" button. Gryt's other button, "Sign
      in", needs a Gryt account, which the port doesn't have. The mark lives
      in memory until the port stores anything, so it lasts through a
      reconnect but not a restart. The desktop's copy of the access token
      and file key follows `token:refreshed` now. It only took them at join,
      so after a refresh it kept the old ones. `token:invalid` drops both
      tokens and shows Gryt's toast. Gryt then reloads the page after two
      seconds. The port sends a fresh join to that server instead, which is
      what the reload does for it.
- [x] The port signed any challenge, whatever host it named. Gryt's
      `challengeHostMatches` is in Core as `challenge_host.rs` now. 1332
      rows from Gryt's own file match. A challenge for another host goes
      unanswered, as in `useSocketEvents`. Adding a server shows
      `joinServerOnce`'s "This server identified itself as" error.
      `gryt-connect` still gets through to the local test server, so the
      host the server names is the one the port dials.
- [x] Settings had no counterpart in Gryt. It does now: the user settings dialog and its drawer (#657), under Client — settings.
- [x] No custom titlebar, so the window wears the OS one. Fixed by the
      `titlebar` row.
- [x] Tables, rules and images in a message's Markdown. Tables and rules
      go through Core's `md_blocks.rs`, which splits a message the way
      `remark-gfm` and `remark-breaks` do in `MarkdownRenderer`. A table
      needs a delimiter row as wide as its header. It can interrupt a
      paragraph and runs until a blank line or another block. Each row is
      padded or cut to the header's width. `---` or `===` under a paragraph
      makes it a heading, and `***`, `- - -` and `___` are rules. 59
      messages through Gryt's own remark plugins match. The table is drawn
      as columns, each as wide as its widest cell, and cells don't wrap.
      Gryt's is as wide as the message and wraps. Headings were never bold,
      since every run named the regular face. They are now, and so is a
      table's header row. Run on server A. `![alt](src)` follows
      `MarkdownRenderer`'s `img`, in Core as `md_image.rs`. A picture on the
      message's own server draws under its line, at most 420px wide and
      300px tall, and opens in the browser on a click. One anywhere else is
      a link with its alt text, so reading the message doesn't show your
      address to that host. 501 rows from Gryt's own `imageIsLocal` and
      `isGrytEmojiUrl` match, run under node so `new URL` reads each
      address. An emoji image is drawn inline now. Run on server A.

Read `GPUI.md` first: it holds the things GPUI does that cost time to find,
and every one of them is silent rather than an error.

- [x] The port starts the way Gryt does now, with no arguments. Servers
      used to come only from the command line, one `--secure` flag covered
      them all, and with none the app quit, so a double-clicked GrytRS.app
      did nothing. Each server's scheme is found once and remembered under
      `serverSchemeOverrides` (`server_scheme.rs`, #325). The joined servers
      are kept under `servers` in the user store, named as they come up and
      dropped when removed. A launch with none on the command line opens
      them, and with none at all it shows Gryt's Welcome page (`welcome.rs`):
      the join form on the page, the two ways to start your own, and the
      community chip. Checked: a fresh profile opened on the Welcome page, an
      added server was saved with its name, and the next bare launch joined
      it again.

## Comparing with Gryt

Gryt's own Electron client runs beside the port on the same dev server, as
the same member, at the same 1600×900 client size. The two are compared
pixel by pixel, state by state.

- Run Electron from a client worktree at origin/main, in the scratchpad. Its
  `main.ts` gets a local guard: with `GRYT_COMPARE_USER_DATA` set it uses that
  folder and opens debugging port 9333. Without it the dev build shares the
  installed Gryt Chat's data and single-instance lock.
- Join the port as the same member: Gryt's own `exportLocalIdentities` gives
  the key, and `d` goes to `--secret`.
- `scripts/cdp.mjs` drives Electron and reads its DOM (`rects` for positions
  and sizes). `scripts/compare.sh <name>` sizes the port, captures both and
  writes a diff sheet. `bounds.ps1`, `pair.ps1` and `zoom.ps1` measure and
  crop.

The first pass, on General, found and fixed these. Six of the nine font
names were wrong, so plain text, semibold, extra bold, bold italic and both
mono faces fell back to Segoe UI Emoji. The port never sent `members:fetch`,
so a rejoin had no member list until somebody else joined. The server header
was 6px short, the channel list had no 6px scrollbar, and the send button
showed with an empty box. `shot.ps1` was cropping 8px off the wrong side,
which made everything look 8px out.

Still open from that pass:

- [x] The voice channel row draws Gryt's badges after its name: a gamepad
  for eSports mode, a keyboard for push to talk, a "RAW" tag with noise
  suppression off, and a gauge for a bitrate cap. The SVGs came off Gryt's
  own DOM. The name truncates, and every row keeps Gryt's empty unread slot,
  which takes a gap. The row's ink now covers x 100 to 235, as Gryt's does.
- [x] A message with a thread says how many replies it has. `useThreads`'
  summaries are in Core as `thread_summaries.rs`, filled from each
  `chat:history` page and merged from `thread:created`, `thread:updated` and
  `thread:deleted` the way Gryt spreads them.
- [x] The composer sits within 2px of Gryt's. The typing line was a 13px
  strip under it all the time. It's above the composer now, only while
  someone types, as `TypingIndicator` has it, with the first typer's avatar
  and their `#2`.
- [x] A join line's text is `--gryt-neutral-11`, as Gryt's is. Markdown in a
  system row came out at full brightness.
- [x] Text sat low everywhere. Atkinson asks for its typo metrics: ascender
  796, descender 251, line gap 150. Chrome centres the first two in the line
  box. DirectWrite also counts the gap and puts it above the baseline, so
  GPUI's text lands 0.075em lower, about 1px at 14px. The 0.145em measured
  before was that plus the line-height bug. The font's licence allows no
  changes, so `ui::lift` takes it back. It reads the inherited font size and
  moves the text up at paint time, so layout doesn't move. It's on button
  labels (83 of them), channel and member rows, the headers, message text, the
  date separator and the member card. On General the member list and message
  text now sit on Gryt's exact pixel rows. Text drawn anywhere else still sits
  low until it's wrapped too.
- [x] Mention pills are rounded now, in the chat and in the composer. GPUI
  paints a run's background as a plain rectangle. So the tint comes off the
  highlight and goes behind the text instead. It has an 8px radius and
  reaches 2px past each side, as Gryt's padding has it. In the chat it covers
  the font's ascender and descender, 1.047em, centred in the line. That's how
  Chrome draws an inline span's background. Gryt's composer pill is
  `inline-flex`, so there it's the full line tall. A pill that wraps gets a
  piece on each row. A test covers that, but nobody has seen one yet. Checked
  on server A with a message from Echo naming Sivert #2, Druid, #General and
  a hidden channel, and with two pills in the composer.
- [x] A user pill says the member's name as it is now, the way
  `MarkdownRenderer` reads it from the member list. When somebody else here
  has the same name, it adds their `#1` or `#2`. The tag is mono, medium and
  neutral-10 inside the pill. Gryt also draws it at 0.85em, which a run
  can't. A message that names you rests on accent-a3, as `MessageRow`'s
  `restingBg` does, and hovering it still gives neutral-4. Core's
  `mentions_viewer` and `mass_mention_hits` are Gryt's `mentionsViewer` and
  `massMentionHits`. Code spans and fences don't count, and a mass mention
  only counts from a person. 600 cases from Gryt's own files match, emoji and
  accented text among them. The first try panicked on a message starting
  with 📊, because the code scan stepped by bytes. It steps by characters
  now. Found beside Gryt's own client on Echo's message, where the pixels
  that differ went from 5.45% to 4.27%.
- [x] Deleting the last character in the composer froze the port.
  `stop_typing` held the target's lock through an `if let` and locked it
  again inside. Sending never hit it, since a send clears the field another
  way. Checked by typing and deleting back to empty over the debug socket.
- [x] The members column lines up with Gryt's to within 1px, section labels
  and rows both. Gryt puts its sections in one column with no gap of its
  own, inside the list's `gap-1`. The port put them straight in the list, so
  that 4px landed between sections too.
- [x] The pinned-messages button draws Gryt's icon: the speech bubble with a
  circle cut out of its corner and a smaller pin in the gap. The first copy
  dropped the mask and the pin's offset, so the two overlapped.
- [x] The member card is Gryt's own now: the banner in their card's colours,
  a 64px picture over it, the tier chip, the fingerprint and icon buttons.
  Someone with no card gets the one `generatedCard.ts` rolls from their name.
  That's `card_generated.rs` in Core, checked against 198 names run through
  Gryt's own code. It opens 8px left of the row, level with the row's top,
  and stays on screen. On Jonas's card the chip, the fingerprint box, the
  buttons and the bottom edge land on the same pixel rows as Gryt's.
- [x] GPUI squashes a gradient's angle to the box's shape and only spans the
  short side, so a 187deg banner came out diagonal. The card paints its
  gradients from a canvas that knows the box's size and corrects both.
- [x] A member row under the pointer, or with its card open, is drawn on
  their card the way `.member-row-card` has it. The card's banner colours sit
  under a shade that's darker on the left, and a name with no role colour
  turns white. Jonas's open card went from 4.56% different to 4.01%.
- [x] `Avatar`'s `ring-1` is a box-shadow outside the circle. The port drew a
  1px border inside it, which took a pixel off the picture all round and showed
  as a dark ring on a coloured row. It's an outside ring now, on every avatar.
- [x] The card's ••• menu has Gryt's three items: Copy ID, Block or Unblock
  (not on your own card), and Copy card style under a rule. The two copies
  show Gryt's toasts. The menu hangs 4px under the button, 190px wide, in the
  card's colours. The card stops clipping while it's open, as
  `.gmc.menu-open` does. A click outside shuts it.
  `node scripts/gq.mjs card more|id|block|style` drives it. Checked on Echo's
  card: the ID and the style's share code reached the clipboard, and Block
  went to the server and turned the item into Unblock, then back. Sivert #1's
  card shows the violet circle from the AVIF picture. Escape shuts the menu,
  the arrows move round its items and wrap, and Enter picks one. The first
  item has the keyboard when it opens. It isn't marked until a key moves it,
  the way Chrome's `:focus-visible` stays off after a click. Checked with
  `press`: two downs and Enter copied the style, up from the top went to the
  last item, and Escape shut the menu and left the card open.
- [x] "Who they are" opens now and shuts with the card, as Gryt's `<details>`
  does. It lists the account, the join date and how often they've changed
  their name and when, never the old name. Core's `describe_renames` matches
  Gryt's `describeRenames` on 19 cases run under node with the clock fixed.
  Bad dates and a future time are among them. `node scripts/gq.mjs card who`
  opens it. Checked on Echo's card. The message key rows, the key-change
  warning and "Check this is really them" aren't on Gryt's card any more.
  Gryt moved them into the Compare codes dialog in client #1207 and left the
  card with account, joined and renames, which is what the port's has. That
  dialog is `compare_codes.rs`, with "Call {name}" in it.
- [x] The banner draws the card's pattern. Core's `pattern_assets` is
  `usePatternAssets`: a tile from the 306, the Gryt faces, the member's own
  owl, or a unicode emoji. The pattern's SVG has no size of its own, so the
  port wraps it in one the banner's size, 318 by 164 or 96. It's drawn at the
  window's scale, since GPUI draws an SVG at one pixel per unit. On a card
  coloured whole it fades out like Gryt's `--fade` mask, done here as an SVG
  mask. `gryt-connect --card <json>` sets a card style, as `profile:update`
  with `cardStyle`. Checked on Echo's card with `waves-1` and `my-owl`. Not
  compared side by side with Gryt yet. A pattern that covers the whole card
  goes over the card's colour, unfaded. Its height follows what's on the
  card. So the layer measures itself and asks for one more frame when that
  changes, like when the drawer opens. Checked with `waves-1` covering Echo's
  card. The icon pattern and server emoji draw now, see the Choose icon and
  Choose emoji notes under Card settings.
- [x] The message menu has Gryt's items and rules now. Quick reactions need
  `add_reactions`. Open thread or Start thread comes after Reply, and Report
  needs `report_messages`, sent as `chat:report` with a toast for either
  answer. Pin needs `manage_messages` in a channel, edit needs
  `edit_own_messages`, and deleting your own needs `delete_own_messages`. The
  emoji are plain text at 14px, the picker button carries Base UI's submenu
  caret, and items are 36px tall. Every label lands within 1px of Gryt's.
  Report was tried once on a local server, on a file's menu, and got
  "Report submitted" back.
- [x] `cdp.mjs rclick x,y` right-clicks for real. Gryt leaves the reaction
  row out of a menu opened by a synthetic event, since that's how the hover
  bar's ••• opens it, so a dispatched `contextmenu` shows the wrong menu.
- [x] The emoji picker floats where Gryt's does. "Above" mode is
  right-aligned to the message box, 6px above it when there's room, else
  below, and kept 8px inside the window. The port drew it inline under the
  message. It's one scrolling list now, as `EmojiPickerContent` has it:
  This server, Recently used, then every category with its heading. Recently
  used is the last 16 reactions, which `react` records per server
  (`reactions.rs`). The rail
  takes the clock for it, follows the scroll and jumps to a section on click.
  The footer counts what's listed, 1883 here like Gryt's. Glyph emoji sat 4px
  low at 28px, so they take `EMOJI_LIFT_EM` on top of the 28px line Gryt's
  `leading-none` gives them. The picker went from 6.34% different to 4.63%.
  The rail's jump and highlight haven't been driven yet, since the debug
  socket can't click or scroll the picker.
- [x] The format bar sits where Gryt's does. Its anchor is inside
  `.chat-editor-wrapper`, which starts after the 44px attach button and its
  10px gap, 1px in past the border. The port anchored it to the whole
  composer, 55px to the left and 1px high. The composer's own line now takes
  the text lift. A selection is Chromium's default highlight, `#05379b` as
  measured here, since Gryt styles no `::selection`. That colour comes from
  the system, so it may differ on another machine. With "this" selected, the
  state went from 5.95% different to 3.44%.
- [x] `cdp.mjs shot` finishes every running animation before it captures.
  Electron's window sits behind the port, hidden, so its entrance animations
  barely move and a capture caught the format bar at 0.93 scale.
- [x] Settings, on the Profile page, lands on Gryt's rows from the heading to
  Sync to all servers. The server switcher is `@gryt/ui`'s `Tabs` now: a pill
  list on surface-raised, with the chosen tab on the accent in on-accent
  text. They're `ui::tab_list` and `ui::tab`, for the DM panel to use too.
  The labels take Gryt's 20px and 16px lines instead of the inherited 1.5.
  A plain field is `TextField`'s medium size, `min-h-11 px-4 py-2.5
  text-sm`, so every plain field in the app is 44px now. The search field
  keeps the picker's 40px. Page headings go through one `heading` helper,
  which takes the text lift. The page went from 6.17% different to 4.90%.
- [x] The settings rail and page draw Gryt's 6px scrollbar once they
  overflow, and give it the room `::-webkit-scrollbar` takes. The chosen
  sub-page's highlight was already right, and it now ends at x 554 like
  Gryt's. Profile went down to 4.61% different.
- [x] `ui::scrollbar` can be dragged by its thumb, and a press on the track
  pages by one view height, as a native scrollbar does. The track is 10px
  wide with the 6px thumb on its right, and it takes pointer events only
  while the content overflows. The message list's bar does the same through
  `ListState::set_offset_from_scrollbar`, without freezing the content height
  during the drag. Each bar has its own element id from its caller. Checked on the
  message list: a thumb drag and a track press.
- [x] Every settings page shares `group` and `toggle`, and they let the
  line height default to 1.5. Titles are 20px lines now and descriptions
  16px, with the text lift. The Enable row is Gryt's 24px. Smiley groups
  are labelled at 16px on 24px, and a chip's emoji gets its 1.4 line as a
  ratio, so a chip is 30.4px tall. Chat & notifications went from 7.84%
  different to 5.40%, with its rows within 1px of Gryt's.
- [x] The small select every settings page shares has Gryt's 16px up-down
  caret instead of a triangle, a 20px line and the text lift. A
  notification row is 20px and 16px lines, so the rows under it stop
  drifting down 4px. Five pages had a plain 16px `h2` drawn by hand, and they
  share `plain_heading` now. Notifications went from 5.97% different to
  5.09%, every row within 1px or 2px of Gryt's.
- [x] The message style cards take Gryt's 20px and 16px lines, so they're
  182px tall like Gryt's and Your messages no longer sits 6px low.
  Appearance › Messages went from 6.38% different to 4.56%, every row
  within 1px. Gryt's cards are `flex: 1 1 180px`, so Compact comes out 10px
  wider than the other two, where the port's three are equal.
- [x] Privacy's two toggle groups run the full width of the page, as
  Gryt's do. A `flex` wrapper around each made them hug their buttons. The
  rows were already within 1px. The page went from 5.68% different to
  5.12%.
- [x] Voice & video › Voice opens with Gryt's eSports mode switch and its
  status line. It's the same state the Audio page's eSports preset sets, so
  turning it on there or here does the same thing. The block lands within
  1px of Gryt's. The connect and disconnect sounds are Gryt's new marimba
  ones, defaulting to 60% with Reset back to 60%, as Gryt has had them
  since 2026-11-23.
- [x] About's text takes the lift and lands within 1px of Gryt's. A link
  in running text on the settings pages is `--gryt-accent-11`, `#c3c1ff`,
  as Gryt's is. It was the accent. About went from 4.97% different to
  4.35%. The two show different version numbers, since they're different
  builds.
- [x] A channel's right-click menu takes Gryt's 20px and 16px lines and the
  text lift, so it's 152px tall like Gryt's and every row lands within 1px.
  Gryt's menus have no shadow, so the channel menu, its Notifications
  submenu and the message menu don't draw one any more. The submenu opens
  2px right of its row and level with it. Its check comes after the label,
  in 14px accent-11, as Gryt's radio items have it. It sat 6px further
  right and 8px higher. GPUI paints a border after the children, so the
  parent menu's edge drew a line down the submenu. It paints deferred now.
  The channel menu went from 3.76% different to 3.67%, and the submenu from
  3.61% to 3.45%. The submenu comes out 1px wider, since its longest label
  renders 1px wider. `gq rowmenu <id> @x,y` opens the menu where a pointer
  would. A trusted right-click from `cdp.mjs` doesn't reach Gryt's hidden
  page after a reload. A synthetic `contextmenu` does, and the channel menu
  takes either.
- [x] The server name at the top of the channel list opens Gryt's server
  menu now. It has Copy invite link on an open server, Copy server address,
  the server's Notifications submenu and Mark as read. Below those come
  Create channel, Create folder and Server settings for whoever's allowed
  them, and last Plugins, Remove from sidebar and Leave server. It opens 8px
  under the name, centred on it, and lands within 1px of Gryt's. The menu
  is 1px wider, from its longest label. Manage server shows for a server
  this app hosts when you can't open Server settings, and the rail's
  right-click menu has it under Server settings for any server this app
  hosts, as Gryt gates them. It opens Settings on My servers, scrolls that
  server's card into view the way `scrollIntoView` nearest does with 16px
  to spare, and flashes it. Checked from the rail menu. Server settings carries Gryt's two chips: a warning
  "!" when the server, SFU or media worker has an update, and a danger count
  of waiting reports plus bots waiting or asking for more. Opening the menu
  asks for the version, reports and bots the viewer may read.
  Copy invite link reads the join policy, which only reaches the port
  through `gq overview join`, the same as the invites page.
  `gq servermenu [notify|off]` opens it. Gryt's opens from ArrowDown on the
  focused trigger, since Base UI's menu ignores a synthetic click.
- [x] Your avatar at the foot of the rail opens Gryt's settings-and-account
  menu: Settings, then Give feedback and Report a bug. It's 176px wide, 8px
  above the avatar and 8px in from the window edge, as Gryt's is. Every edge
  lands on Gryt's, and its text sits 1px low. The avatar sits in Gryt's 32px
  button now, with the 40px picture spilling 4px over each side. That puts
  it 4px lower than it was, and the menu anchors to the button. Sign in
  and the account items are there too (`account_menu.rs`).
  `gq accountmenu [off]` opens it.
- [x] A right-click on a server in the rail opens Gryt's menu for it. It
  has the server's name, Invite to server, Copy invite link on an open
  server, the server's Notifications submenu and Mark as read. Then Server
  settings, Doctor, Remove from sidebar and Leave server, with Copy server
  address last. It opens 2px off the pointer, as Gryt's does, and the rows
  it shares with Gryt's land within 1px. Settings, invites and Doctor work
  on the server on screen, so for another server they switch to it first.
  Gryt opens that server's settings without switching. Mark as read only
  works on the server on screen. `gq railmenu <ix> [@x,y]` opens it.
- [x] The rail menu has Merge now. Entries whose pins name the same server, by
  the key it was first pinned under, get "Merge with the other entry…" after
  Doctor. The confirm is Gryt's, with "Keep {host}". Merging drops the others
  the way Remove from sidebar does, pins included. The kept entry takes the
  group's earliest place in the rail, and a last channel if it had none. If
  you were looking at a dropped one, you end up on the kept one. "I've used
  this server before" needs a signed-in account, which the port doesn't have,
  so Gryt wouldn't show it either. Checked with `localhost:5099` beside
  `127.0.0.1:5099`. The second address was trusted as the same server, Merge
  offered it, and the merge left one entry, in second place and on screen,
  with the other pin gone. Gryt's confirm has `\u2014` in JSX text, so it
  shows those six characters. The port shows the dash it meant.
- [x] Suppress @everyone and @here is on the rail's right-click menu now,
  under Hide muted channels. With it on, an @everyone or @here no longer
  counts toward a mention badge, and the pill in the message draws plain.
  The port's session passes each mention's kind up now, so `mentions:list`
  is counted again from the rows that are left, as Gryt does. Flipping the
  switch asks the server for that list again. The rule is `suppressed` and
  `mention_counts` in Core's `unread.rs`. It has unit tests rather than
  fixtures, since Gryt keeps `suppressed` private to its module. Checked
  against a live @everyone from a second window, as the mentions row above
  says. The rail menu now lands
  within 1px of Gryt's width. `gq suppress on|off` drives it.
- [x] Hide muted channels is on the rail's right-click menu now.
  `hidden_muted_rows` in Core is `hiddenMutedRows`, and it matches Gryt's
  own for 200 random sidebars in `tests/muted_rows_fixtures.jsonl`. It
  leaves out a muted channel, unless it's the one open, the call you're in
  or one naming you. It also leaves out a folder whose channels all went.
  The rest of the list closes up, and Gryt's Hidden line sits under it with
  the count. Pressing that line shows them all again. It lands within 2px
  of Gryt's. The switch keeps the menu open, as Base UI's checkbox items do.
  The setting is held in memory, like the port's notification levels. A
  sidebar spacer used to shrink to nothing once the list overflowed, so the
  rows under it sat 48px high. It's `flex_none` now. `gq hidemuted on|off`
  and `gq sidebar scroll <px>` drive it.
- [x] A right-click on the channel list itself, between or under the rows,
  opens Gryt's menu for the whole server. It has This server, the
  Notifications submenu, Hide muted channels and Suppress @everyone and
  @here. With `manage_channels` it adds Add channel and Add folder, then
  Add separator and Add spacer. A separator or spacer goes after the last
  item as stored. Core's `palette_position` does that, ported from Gryt's
  `getInsertPosition`. A spacer starts at 16px. It opens 2px off the
  pointer and lands within 1px of Gryt's. It's 1px wider. A right-click
  on a row stops there now, so the row's own menu still opens. That part is
  checked in code only, since the port takes no real pointer from a script.
  `gq listmenu [@x,y]` opens it.
- [x] Who can send me messages and Who can call me are on the rail's and
  the channel list's right-click menus, as this server's own answer or
  Default. Default names what it follows, as in "Default (friends)".
  Picking one leaves the menu open, as Base UI's radio items do. The
  Notifications choices do the same now. They used to close it. The port
  now sends `contact:prefs:set` to each server, which it never did before.
  It goes on every join and on every change, with that server's answer
  resolved. The server log shows it arrive and come back. The global answer
  from Settings → Privacy is written to every server's copy, since each
  server keeps its own state here. The submenu lands within 1px of Gryt's.
  `set_server_rule` and `menu_choices` are in Core's `contact_prefs.rs`.
  `gq listmenu @x,y messages|calls` opens it.
- [x] With GPUI in the build, serde_json has `preserve_order` on, and two
  of Core's theme tests failed when `gryt-desktop` was built alongside. The
  app was never affected. `theme_json`, `theme_code` and the share links
  write their keys in an order the code sets. The tests compared presets
  and saved themes by reading the JSON back into a `Value` and printing it.
  That sorts the keys only while `preserve_order` is off. They sort
  explicitly now. Core passes 872 of 872 alone, and Core and the desktop
  pass 971 of 971 together. This row said the app's theme links might not
  match Gryt's. That was wrong.
- [x] Rows higher up the message list are still a little off each, and that
  adds up going up. The root now sets 1.5 like Gryt's, and the name line,
  date separator and section labels carry their own 16px or 20px.
  Measured against Gryt's Electron at 1600×900 and 125%, an ordinary row is
  now 0.4px taller than Gryt's, 71.2 against 70.8. The name line matches to
  the pixel. The 0.4 is GPUI snapping the box's -2px margin to 2 device
  pixels, written up in `GPUI.md`. A 58.8px row is 73.5 device pixels, so
  nothing whole matches it. The composer is 0.8px short for the same reason,
  which puts the bottom message 1.9px low. The bigger gap was Markdown: Gryt's
  block margins collapse, and the port added them up. A heading, a table and
  a rule came to 229.6px against Gryt's 197.8. The port now works out one
  collapsed gap per pair of blocks from Gryt's stylesheet, keeps a blank
  line as a new paragraph, and sets headings at 1.3. The same message
  measures 197.6. Gryt keeps a picture's space too, from the size
  the message stores, and so does the port now: a grey box while it loads
  or when it never does. A 600x300 picture drew 480x300 here, 60px of
  blank under it, and now draws at the stored size capped at 480, or 620
  from a 1500px window as the CSS has it. Measured on a Retina Mac at
  1600x900 against Gryt in a browser: the lines over 400px of list differ by at most
  0.6px, which is device-pixel snapping.
  The drift that grows going up was those 2px margins. At 125% GPUI snaps
  each one to 2 device pixels where Gryt has 2.5, so a follow-on row came
  out 0.8px taller and a group start 0.4px, and 60 rows up a message sat
  38px above Gryt's. A group start is 87.5 device pixels there, so no one
  row can match it. The box's bottom margin now takes what the rows below
  it leave over, so the halves add up the way Chromium's do. Measured in a
  text channel on a local server, 80 messages from two people, at 1600x900
  against Gryt in a browser at the same zoom: rows 1, 10, 30 and 60 from the
  bottom were 0, 6, 18.8 and 38px off at 125%, and are now 0, 0.4, 0.4 and
  0.4. All 80 rows are within half a device pixel at 125% and 175%, and
  exact at 100% before and after. Compact rows take the same correction but
  weren't measured. Bubbles have no 2px margins and are unchanged. 110%
  wasn't measured and probably still drifts, since 8px padding and 24px
  lines don't land on whole pixels there either.
- [x] The hover toolbar showed wherever the real pointer was over the port's
  window, so a capture could carry it. `compare.sh` now moves the pointer
  off the window through the debug socket first, and GPUI drops the hover.
  Looking at it turned up a real gap too. The bar sat 18px into the
  message at `right: 8px`, so on a short message it ran off the left. It
  follows `hoverBarPlacement` now: 4px above the highlight's far end, or
  at its start when the message is narrower than the bar.

## How to work on it

```bash
GRYT_SECRET=<b64> ./scripts/restart.sh   # rebuild and relaunch
node scripts/gq.mjs state                # read the window
node scripts/gq.mjs help                 # drive it
powershell -ExecutionPolicy Bypass -File scripts/shot.ps1 shots/x.png
```

On Windows, AVIF needs dav1d from vcpkg, once per machine:

```powershell
git clone --depth 1 https://github.com/microsoft/vcpkg.git "$env:LOCALAPPDATA\vcpkg"; & "$env:LOCALAPPDATA\vcpkg\bootstrap-vcpkg.bat" -disableMetrics; & "$env:LOCALAPPDATA\vcpkg\vcpkg.exe" install dav1d:x64-windows-static-md --disable-metrics
```

`scripts/restart.sh` finds it under `%LOCALAPPDATA%\vcpkg`, or `VCPKG_ROOT`.
A plain `cargo build` needs the four `SYSTEM_DEPS_DAV1D_*` variables the script
sets. On macOS it's `brew install dav1d`, on Linux `libdav1d-dev`, and
pkg-config finds it.
- [x] An addon's card without Rich Presence consent (GRYT-2660). Addon cards
      go to their own board when Rich Presence is off, so `running()` stays
      false and game detection does not start. Turning consent on moves them
      to the main board, turning it off moves them back.
