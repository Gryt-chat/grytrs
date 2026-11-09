# Editing the sidebar

Found while porting `NewFolderDialog` and `SidebarEditDialog`.

## A channel save sends every field, every time

`saveSelectedSidebarItem` has the reason in a comment next to `description`:
"Sent every time: the server writes whatever comes, so leaving it out cleared
it." The upsert is a replace, not a patch.

One field is the other way round, and the comment says so too: `viewMinRank`
is left out on purpose, because the server treats an *absent* one as "leave it
alone". So the same event has both behaviours depending on the key, and which
is which is only written down in that comment.

## The empty case is what tells a folder from a separator

Both are renamed through one field. A separator with no label is a plain
rule, which is reasonable to want. A folder with no name draws as "Folder",
which is a row nobody can tell from the next one. So `saveSelectedSidebarItem`
falls back to the folder's own label or "New folder", and `NewFolderDialog`
exists at all to stop one being made blank.

## eSports Mode is three settings in a switch

Turning it on sets Push to Talk and Disable Noise Reduction, and the noise
switch then goes disabled. The save does it again anyway:
`disableRnnoise: sheetEsportsMode || sheetDisableRnnoise`. So the state and
the wire each enforce it, which is the right way round — a stale toggle
cannot leak through.

Its own line says what it buys: "Lowest latency: PTT, no RNNoise, 128 kbps
bitrate, 10ms Opus". The bitrate and the frame size are not set by the
switch; they are what the voice engine does when it sees the flag.

## Two saves, two events, one dialog

The fields go to `server:channels:upsert` and the scope goes to
`server:channels:scope:set`. Its comment says why they are apart: "a rename
must never be able to change who can see anything."

Both are debounced at 600ms, and the scope one threads its rules through the
timer rather than reading state at the end. The comment is worth keeping:
"600ms being long enough for a render is timing, not a guarantee."

The scope save only flushes if one is still waiting. Saving on every close
made a channel that follows its folder its own, and reset one to Everyone if
the dialog closed before the scope had loaded.

## Max Bitrate lost its separator for a library reason

The comment says the rule under "Default" is gone because `Select` takes a
flat list of options, and Default reads as the first of them well enough
without one. A UI detail dropped to fit a component, written down rather than
left to look like an oversight.
