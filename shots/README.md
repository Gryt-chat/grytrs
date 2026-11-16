# Shots

Captured with `scripts/shot.ps1`, which reads the gryt-desktop window's own
pixels through `PrintWindow` and touches nothing else on the desktop.

| | |
|---|---|
| `01-chat.png` | A channel: the rail, the Surface header over pill channel rows, a message row at MessageRow.tsx's sizes, and the composer. |
| `02-pins.png` | The pins list, which is PinsButton's popover rows in a panel. |
| `03-search.png` | SearchPanel: the 380px card, the accent-bordered field, and a hit with its match marked in accent-5. |
| `04-settings.png` | The voice engine's own controls. No counterpart in Gryt, whose settings is a modal. |
| `05-member-card.png` | MemberIdentityCard, floating over the layout, with the fingerprint in groups of four. |
| `06-voice.png` | A voice channel: the tile grid from voiceLayout.ts, and MiniControls on the rail. |
| `07-welcome.png` | An empty channel: WelcomeMessage, down to its copy. |
| `08-toolbar.png` | MessageHoverToolbar held open: quick reactions, the divider, reply and the rest. |
| `09-markdown.png` | The Markdown subset: bold, italic, strikethrough, inline code, a quote, a bullet, a heading and a link. |
| `10-emoji-picker.png` | EmojiPicker, with the whole gemoji catalogue behind it. |
| `11-shortcodes.png` | EmojiText: `:tada:` comes out as a glyph through gemoji's own alias map. |
| `12-attachments.png` | AttachmentGrid, the 480px single picture, and FileCard with its icon by media type. |
| `13-fold.png` | CollapsibleText: twenty lines, then the toggle saying how many are hidden. |
| `14-lightbox.png` | ImageLightbox over the whole window, with save and close. |
| `15-mentions.png` | MentionView's pills, a channel nobody here can see, and the reply preview under it. |
| `16-profanity.png` | ProfanityBlur: a flagged word covered in its own background. |
| `16-profanity-revealed.png` | The same word clicked open, in danger-11 under a rule. |
| `17-name-tags.png` | NameTag: two people called Sivert, told apart by join order. |
| `18-unread-scroller.png` | UnreadScroller: the pill under the channel list when an unread channel is out of view. |
| `19-emoji-autocomplete.png` | EmojiAutocomplete: `:par` over the composer, with the first hit highlighted. |
| `20-picker-search.png` | The picker's own search box, live, with the grid collapsed to one "Search results" group. |
| `21-context-menu.png` | MediaContextMenu: the quick reactions, the media half, and the message actions under it. |
| `22-link-cards.png` | LinkPreviewCard: a large card with its OpenGraph picture, and a bare one, each in its site's brand colour. |
| `23-webhook-card.png` | MessageCards: a build bot's card, with its colour dot, field chips and footer. |
| `24-poll-card.png` | PollCard after a vote: the accent bar, the check, the percent and the count column. |
| `25-poll-dialog.png` | PollDialog filled in, with the empty row still waiting and Post poll lit. |
| `26-rich-presence.png` | The Rich Presence band on a member card: verb, clock, party pips and a button. |
| `27-format-bar.png` | ComposerFormatBar over a selection, with bold and italic both on. |
| `28-mention-list.png` | MentionAutocomplete on a bare `@`: members with their tags, then @everyone. |
| `29-security-notice.png` | SecurityNoticeBanner, off the real changelog feed, above the channel header. |
| `30-unreachable.png` | UnreachableServer: a dead port, with Try now and the dimmed doctor button. |
| `31-refused.png` | ServerLoadingStates: a real invite_required refusal from the server. |
| `32-doctor.png` | ServerDoctor: four checks run against real addresses, two skipped with the reason. |
| `33-skeleton.png` | ServerDetailsSkeleton, held open by a server that accepts the socket and says nothing. |

To retake them, run `scripts/restart.sh`, drive the window with
`scripts/gq.mjs`, and capture.
