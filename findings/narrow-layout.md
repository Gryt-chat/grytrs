# What a narrow window still holds

Found while porting `narrowLayout.ts`, `MobileSheet` and `VoiceSheetButton`.

## "Tiny" is a narrow desktop window, not a phone

```ts
export function isTinyWindow({ windowWidth, pointerFine }) {
  return pointerFine && windowWidth <= TINY_MAX_WIDTH;
}
```

The guard reads backwards from the name. A coarse pointer at 400px is *not*
tiny; a mouse at 400px is. The comment says why: a phone that lost its channel
list has no way back, so the one-channel-and-nothing-else mode is for somebody
who can drag the window wider again.

So `TINY_MAX_WIDTH` is a desktop step, and a phone takes `MobileServerView`
instead.

## Every number is a measurement, and the file says so

> The measurements are constants: a self-measuring layout oscillates.

`SIDEBAR_WIDTH`, `RAIL_WIDTH`, `GAP` and the rest are copied into
`narrowLayout.ts` rather than read from the components, so the file needs no
React and no DOM. That is also what lets `check-narrow-layout.mjs` assert the
whole thing without a browser.

A layout that measured itself would fold the member list, which widens the
row, which un-folds it.

## The member list has three states, and the middle one only exists beside a call

`memberListMode` returns `full`, `avatars` or `none`. The `avatars` step —
a 40px strip of faces — is only reachable when a call is on screen and the
thread panel is not:

```ts
if (voicePanelWidth <= 0 || threadPanelWidth > 0) {
  return hasRoomForMemberList(...) ? "full" : "none";
}
```

With no call the list is full or gone, nothing between. The strip exists
because a call plus a chat plus 200px of members does not fit, and losing the
faces entirely loses who is in the room.

## A closed member panel still costs 8px

`MEMBER_STRIP = 8`, with its own note: it collapses to a hover strip, and the
row keeps a 24px gap. Leaving it out put the chat 11px under.

So "the member list is closed" is not "the member list is gone" as far as the
arithmetic goes, and `hasRoomForThreadBeside` and `hasRoomForVoicePanel` both
carry it.

## A thread beside the chat asks for a readable chat, not a minimum one

`hasRoomForMemberList` uses `MIN_CHAT_BESIDE_THREAD` (440) when a thread is
drawn beside the conversation, against `MIN_CHAT_WIDTH` (200) otherwise.
A 1100px window with no thread has room for the member list; the same window
with one does not, and the only thing that changed is 200 against 440.

## The sheet shows the call you are in, not the channel you are looking at

`VoiceSheetButton` passes `currentChannelId` — the call's — into `VoiceView`,
not whatever is selected. That is the whole point of it: you press it from
somewhere else in the server.

Porting it caught a shortcut in this client's own panel, which keyed on the
open channel and so drew an empty sheet from any other channel. The panel
takes its channel as an argument now.
