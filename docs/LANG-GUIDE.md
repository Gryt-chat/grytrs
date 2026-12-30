# Moving the text into the language files

For whoever moves an area's strings, person or agent. How it works, what to write for each kind of
string, and the areas. For translators there's [TRANSLATING.md](TRANSLATING.md).

## How it works

- The English text is the key. `tr("Search")` gives the translation, or "Search" when there's none.
- It's looked up when it's shown, so a new language shows on the next frame.
- `crates/gryt-core/src/lang.rs` has it all. The phones call the same names through `gryt-ffi`.
- `node scripts/lang.mjs` collects the texts into `crates/gryt-core/lang/gryt.pot` and brings each language up to date.

| | Rust | Swift | Kotlin |
|---|---|---|---|
| Import | `use gryt_core::lang::tr;` and `use gryt_core::{trf, trn};` | `import Gryt` | `import chat.gryt.core.tr` and so on |
| Text | `tr("Search")` | `tr("Search")` | `tr("Search")` |
| With values | `trf!("{who} left", who = name)` | `trf("{who} left", ["who": name])` | `trf("{who} left", "who" to name)` |
| With a count | `trn!(n, "{count} file", "{count} files")` | `trn(n, "{count} file", "{count} files")` | the same |
| Two meanings | `trc("verb", "Pin")` | `trc("verb", "Pin")` | `trc("verb", "Pin")` |
| In a constant | `msg("Search")` | `msg("Search")` | `msg("Search")` |

## Rules

1. Don't change the English. The one exception is a sentence glued together from pieces, which becomes one
   text. List those in the pull request.
2. The text has to stand in the call, in quotes. The script can't see through a variable.
3. Translate whole sentences. Never add an "s", an "and" or a full stop to a translated piece.
4. Values go in named gaps. Pick a name a translator understands: `{who}`, `{server}`, `{file}`, `{count}`.
5. Never translate something that's sent to a server, saved, compared or used as an id. Translate it where it's shown.
6. A function in core that returns text for the screen translates it itself, so the phones get it done.
7. Don't touch `crates/gryt-core/lang`. Whoever merges runs the script, or every branch conflicts there.
8. Only edit your area's files. If a constant of yours is shown in somebody else's file, see below.

## Before and after

### A text on the screen, a tooltip, an aria label, a toast

```rust
.child("Pinned messages")                          .child(tr("Pinned messages"))
.aria_label("Clear selection")                     .aria_label(tr("Clear selection"))
.tooltip(ui::tip("Add reaction".to_string()))      .tooltip(ui::tip(tr("Add reaction").to_string()))
toasts::line(id, "Copied".into(), tone, now)       toasts::line(id, tr("Copied").into(), tone, now)
```

`lift()` and `to_uppercase()` go around `tr()`, never inside.

### A constant

`msg()` gives a `Msg`, not a `&str`, so the compiler lists every place that has to say `tr`:

```rust
pub const TRY_AGAIN: &str = "Try again";           pub const TRY_AGAIN: Msg = msg("Try again");
.child(plan_mode::TRY_AGAIN)                       .child(tr(plan_mode::TRY_AGAIN))
```

When a place that shows it is outside your area, put `tr(...)` around it there and nothing else. It's one word on one
line, so it merges.

A test can still say `assert_eq!(TRY_AGAIN, "Try again")`. For a key or a comparison use `TRY_AGAIN.english()`.

### A table

```rust
pub const MODES: [(&str, &str); 2] =               pub const MODES: [(&str, Msg); 2] =
    [("light", "Light"), ("dark", "Dark")];            [("light", msg("Light")), ("dark", msg("Dark"))];
MODES.iter().map(|&(id, label)| row(id, label))    MODES.iter().map(|&(id, label)| row(id, tr(label)))
```

### format!

```rust
format!("Leave {name}?")                           trf!("Leave {server}?", server = name)
format!("{name} joined")                           trf!("{name} joined", name)
```

### A count

```rust
format!("{n} file{}", if n == 1 { "" } else { "s" })     trn!(n, "{count} file", "{count} files")
format!("Delete {n} {}", if n == 1 { "file" } else { "files" })
                                                         trn!(n, "Delete {count} file", "Delete {count} files")
```

`{count}` is filled in for you. For 12,345 instead of 12345, add `count = lang::number(n)`. With two counts in one
sentence, make two texts and join them with ` · `, or pick the count that matters.

### A sentence glued from pieces

```rust
format!("{app}{}", if mine { ", including you" } else { "" })
if mine { trf!("{app}, including you", app) } else { app }
```

When a word in the middle is bold or a link, keep the sentence whole with a gap for it. `spans!` fills it like `trf!` and also
gives the range of each value. On the desktop, `ui::bold_in` draws those bold and `ui::line_with` puts an element in each gap.

### A list, a number, a date

```rust
names.join(" and ")                                lang::list(&names)
format!("{} {d}, {y}", MONTHS[m - 1])              Moment::utc(ms).show(tr("{mon} {day}, {year}"))
d.format("%b %-d").to_string()                     crate::at_pattern(ms, tr("{mon} {day}"))
```

`lang/dates.rs` has the names a pattern can use. Swift dates take `.locale(Lang.locale)`. Kotlin ones follow by
themselves if you make the formatter when you use it, not in a top-level `val`.

### A placeholder and a settings heading (desktop)

A field keeps its placeholder, so give it the English and it's translated as it's drawn:

```rust
Composer::search(cx, target, "Search emoji")       Composer::search(cx, target, msg("Search emoji").english())
```

`user_settings::group`, `heading` and `display::setting` do the same, because the settings search finds a row by its
English title. Give them `msg("...").english()`, or `msg` isn't collected.

### Swift

```swift
Text("Notifications")                              Text(tr("Notifications"))
.accessibilityLabel("Play \(name)")                .accessibilityLabel(trf("Play {name}", ["name": name]))
Text("\(n) \(n == 1 ? "ban" : "bans")")            Text(trn(n, "{count} ban", "{count} bans"))
let options = [("left", "Left")]                   let options = [("left", msg("Left"))]   and tr(label) where it's shown
```

A `static let` or a top-level `let` is made once, so `tr` in one stays in the language the app started with. Use `msg`.
There's no `Msg` type here, so look for the constant's uses yourself. `EmojiPicker.swift` shows a text that's also a key.

### Kotlin

```kotlin
Txt("Notifications", c.text)                       Txt(tr("Notifications"), c.text)
contentDescription = "Play $name"                  contentDescription = trf("Play {name}", "name" to name)
"$n ${if (n == 1) "ban" else "bans"}"              trn(n, "{count} ban", "{count} bans")
private const val TITLE = "Pinned"                 private val TITLE = msg("Pinned")   and tr(TITLE)
```

`title.uppercase()` is fine around `tr`. A `remember { tr(...) }` is not.

### One word, two meanings

Two texts that are the same in English are one entry. If another language could need two words for them, give one a
context: `trc("verb", "Pin")`. In a constant that's `msgc("verb", "Pin")`.

## Check your work

```
node scripts/lang.mjs unwrapped crates/gryt-desktop/src/readme.rs     what's left in a file, line by line
node scripts/lang.mjs --check                                         broken gaps and counts
```

`--check` also says the template is out of date. That's expected in your branch.

- What has to stay English goes in `scripts/lang-allow.txt`: a name, a key, an error only a developer sees.
- `unwrapped` guesses. It misses a lowercase word on its own, and lists a few things nobody sees.
- Tests run in English, so they don't change. Don't call `lang::set` in a unit test, since the language belongs to the whole
  process. `crates/gryt-core/tests/lang.rs` is the place for that.
- Run `node scripts/lang.mjs`, build, and pick Pretend under Language. It's in debug builds only. Everything should be
  `[!!Šééååŕçĥ!!]`. Plain English on screen isn't wrapped, and a cut-off end is a layout that's too tight. Don't commit the
  language files afterwards.

## Things to watch

- **main.rs has mixed line endings.** Keep each line's own, and look at `git diff --stat` before you commit.
- **Text that's made once:** the Mac menu bar, the tray, a toast already up, events a phone already has. They change next time they're
  made. The menu bar and the tray have to be made again in `language::set`, which is part of the "Hotkeys, tray and system" area.
- **Android's notification code** can run without the app open. It has to call `Lang.set` first, which is part of "Notifications on phones". The iPhone's
  notification and share extensions need the choice in the app group too.
- **`settings_index_data.rs` is generated.** Change `scripts/settings-index.ts` to write `msg(...)`, not the file. The search
  should match the translation and the English.
- **The text macOS and iOS ask for the microphone with** isn't in here. It's in `Info.plist` and needs its own files.
- **Text the server writes** arrives in English. Put `lang::server(text)` around it where it's shown. The script collects those
  sentences from `gryt-server` with the context `server`, and an unknown one shows as it came.

## The areas

Counted on 2026-12-28 with `unwrapped`: 7,332 strings, about 4,700 different ones. Each file is in one area, so all of them can go at
the same time. Numbers are strings left. Files with none aren't listed.

"Desktop" is `crates/gryt-desktop/src`, "core" is `crates/gryt-core/src`, "ffi" is `crates/gryt-ffi/src`, "session" is
`crates/gryt-session/src`, "iPhone" is `apple/App/Gryt` and "Android" is `android/app/src/main/kotlin/chat/gryt/app`.

| Area | Strings | Files |
|---|---|---|
| Settings search and layout | 222 | core settings_index_data |
| Settings pages | 289 | core user_settings, profile_settings; desktop user_settings, settings_drawer, profile, display |
| Theme editor | 383 | core theme/document, theme/editor, theme/fonts, theme/library, theme/oklch, theme/presets, theme/saved, theme/share, tile_tint; desktop theme_editor, theme_import, theme_card, theme, theme_pictures, appearance; iPhone Themes, ThemeEditor, ThemeMaker, Theme; Android Themes, ThemeEditor, ThemeMaker; ffi theme |
| Conversation themes | 111 | core dm_theme, server_theme; desktop dm_theme_custom, dm_theme_sheet, server_theme_ui, dm_space; iPhone DmTheme; Android DmTheme; ffi dm_theme |
| Card editor and owls | 289 | core card_builtins, card_colour, card_editor, card_icons, card_pattern, card_presets, card_style, card_vars, owl, owl_data, owl_designer, picture_crop, planets; desktop card_page, owl_designer, picture_crop, avatar_change, tile_picker; iPhone GrytCards; Android GrytCards; ffi cards, picture |
| Permissions and roles | 257 | core permission_labels, scope, role_grid, role_order, role_settings, server_roles, templates; desktop role_editor, scope_picker, server_roles; iPhone ChannelPermissions; Android ChannelPermissions; ffi scope, definitions |
| Server settings | 213 | core server_overview, server_settings, server_home, server_plugins, server_confirm, server_order; desktop server_overview, server_details, server_settings, server_home, server_plugins, server_menu; ffi admin |
| Server settings on phones | 128 | iPhone Admin; Android Admin |
| Channels, folders and storage | 206 | core channel_kind, sidebar, storage, webhooks; desktop sidebar_edit, sidebar_menu, create_channel, storage_files; iPhone ChannelEditor; Android ChannelEditor; ffi channels |
| Bots, emoji and addons | 124 | core bots, addons, emoji_files, emote_import; desktop addons_page, addons, emoji_list, emoji_upload, emote_import; ffi custom_emoji |
| Moderation and members | 214 | core moderation, member_facts, member_groups, actor, user_menu, user_replace, report_user, name_tags; desktop member_card, user_menu, user_replace, report_user, reports, connected_user; iPhone Moderation, MemberCard, Members; Android Moderation, MemberCard, Members |
| Linking and pairing 1 | 166 | core pairing, pairing_steps, pairing_new_device; desktop pairing, pairing_run, linking; ffi pairing, scan |
| Linking and pairing 2 | 147 | core pairing_crypto, key_wording, own_devices, passkeys, key_book, device_name; desktop compare_codes, passkeys, device_switch; iPhone Scanner; Android Scanner |
| Identity on phones | 161 | iPhone Identity, AuthServer; Android Identity, AuthServer |
| Account and keys | 216 | core identity_backup, identity_prompts, server_pins, peer_pins, claim_outcome, confirm_phrase, security_notices; desktop account, account_key, account_menu, accounts, accounts_menu, identity_prompts, recovery_key, seed_store, secret_service, dpapi; ffi account; session account, storage |
| Encryption notices | 143 | core mls_notice, dm_binding, binding_pop, reencrypt, sealed_message, sealed_attachment; desktop mls_desktop, not_encrypted, sealed_files, dms_later; ffi sealed; session mls_dm |
| Hosting your own server | 172 | core hosted_servers, plan_mode, cloud; desktop my_servers, embedded_server, create_server, plan_mode, cloud_away, panels, banner |
| Adding a server and invites | 187 | core add_server, invite_dialog, invite_scenes, invites, first_run, connection, challenge_host, deep_link, rail_card; desktop add_server, invite_accept, invite_card, first_run, discovery, welcome, rail_hover, rail_menu, plus_menu, links; session dns_sd, lan_scan |
| Discord bridge and import | 151 | core discord_bridge; desktop discord_bridge, discord_setup, discord_link, discord_members |
| Discord import | 169 | core discord_import, discord_import_job; desktop discord_import, discord_job; iPhone DiscordImport; Android DiscordImport; ffi discord |
| Sound and microphone | 169 | core sound, audio_levels, mic_silence, push_to_talk, smileys; desktop audio_settings, sound_settings, sounds_windows; iPhone MicTest; Android MicTest |
| Calls | 146 | core call_bubbles, call_clock, call_controls, call_devices, call_timeline, voice_afk, voice_call, voice_grip, voice_lifecycle, voice_note, stream_quality; desktop call_capsule, call_popout, incoming_call, voice_view, video_popout, latency_panel, video_presenter_linux, video_presenter_mac, video_send_linux, video_send_mac, video_send_off; ffi voice |
| Calls on phones | 102 | iPhone Voice, CameraSender, Broadcast/SampleHandler; Android Voice, CameraSender, Calls, ScreenService |
| Camera and screen share | 137 | desktop camera_linux, camera_mac, camera_settings, camera_synth, camera_ui, camera_win, screen_share_settings, share_ui, capture_sources, capture_sources_linux, capture_sources_mac, x11_share_linux, face_win, amf, mf_player, global_hotkeys, global_hotkeys_linux |
| Hotkeys, tray and system | 158 | core hotkeys, hotkey_match, tray, app_icon, gallery; desktop app_menu, tray, tray_linux, app_icon, icon_builder, os_notify, os_notify_windows, os_online, native_crash, crash, confirm_dialog, toasts |
| Notifications and privacy | 73 | core notification_prefs, text_mute, contact_filter, contact_prefs, unread; desktop notify_prefs, filtered_contacts, notices; ffi notify |
| Notifications on phones | 82 | iPhone Notifications, Inbox; Android Notifications, Inbox, Push |
| Activity and rich presence | 95 | core activity, rich_presence, rich_presence_page, watched_programs, game_detect, now_playing; desktop rich_presence, rich_presence_page, now_playing |
| Friends and new messages | 132 | core friend_button, friend_list, new_message, group_dialog, group_face, messages_home, hidden; desktop friends, friend_menu, new_message, group_dialog, group_dm; ffi contacts |
| Friends and new messages on phones | 122 | iPhone Friends, Groups, NewMessage; Android Friends, Groups, NewMessage |
| DM list and info | 174 | core dm, dm_call, dm_info, dm_privacy, dm_rows; desktop dm_info, dm_menu, list_menu; iPhone DmList, DmInfo; Android DmList, DmInfo; ffi dm |
| DM chat on phones | 119 | iPhone DmView, DmActions; Android DmView, DmActions |
| Chat on the desktop | 201 | core chat_view, chat_error, attach_files, format_bar, message_style, mention_bar, server_error, session; desktop chat, chat/bubbles, chat/imessage, composer, attach_upload; ffi attach, editor, suggestions |
| Chat on phones | 151 | iPhone ChannelScreen, ComposerField, MessageStyle, MessageView; Android Chat, MessageStyle, MessageView, ChannelDraft, DraftStore, EditorTools, Staging, TypingLine, VoiceNotes, GrytEmoji |
| Messages, sheets and search on phones | 125 | iPhone Messages, ChannelSheet, Attachments, VoiceNotes, Replies, Staging, EmojiPicker, GrytEmoji; Android Messages, ChannelSearch, Attachments, Replies |
| Threads, forum and polls | 184 | core forum, polls; desktop thread_panel, forum, forum_tags, poll_dialog; iPhone Threads, Forum, Poll, PollSheet; Android Threads, Forum, Poll; ffi forum, poll |
| Pins, search and links | 147 | core links, embeds; desktop search_panel, embeds, media_player, images, webview; iPhone Pins, LinkCards, LinkPlayer, TwitchCard; Android Pins, LinkCards, LinkPlayer, TwitchCard |
| Readme pages | 130 | core readme; desktop readme, readme_collab; iPhone Readme; Android Readme; ffi readme |
| Reports, updates and doctor | 249 | core bug_report, reports, doctor, service_status, whats_new, update_feed, update_toast; desktop bug_report, whats_new, updater, updates_page, doctor, service_banner |
| Tour, terms and server notices | 155 | core tour, phone_tour, terms, server_notice, channel_poster, qr, transport; desktop server_notice, channel_look, states; iPhone TourOverlay, Terms, Share, TwoPane, ChannelLook; Android Tour, Share, TwoPane, ChannelLook |
| main.rs, state and ffi | 157 | desktop main; ffi lib; session state |
| You and Servers on iPhone | 117 | iPhone You, Servers, GrytApp |
| You and Servers on Android | 125 | Android You, Servers, MainActivity |
| Server screen and sheets on phones | 134 | iPhone ServerScreen, Sheets; Android ServerScreen, Sheets |

Areas over 250 are fine for two: split core from the rest, and the core half goes in first.
