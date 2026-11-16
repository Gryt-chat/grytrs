# Creating a channel

Found while porting `CreateChannelDialog`.

## It is two writes, and both carry the folder

`createChannel` emits `server:channels:upsert` and then
`server:sidebar:item:upsert`. The channel gets `parentItemId` as well as the
row, and the comment in `useSidebarEditor.ts` says why: so a channel made in
a folder is never drawn outside it first.

There is no "create channel" event. Both are upserts, which is also how the
sidebar editor saves an edit — the same two events do a create and a change.

## The ids are made by the client

`chan_${uuidv4().slice(0, 10)}` and `sb_${uuidv4().slice(0, 10)}`. Ten
characters of a v4 uuid, so each is eight hex digits, a dash and one more:
`chan_bb94ef7c-0`. The server takes what it is given rather than minting one.

That means two clients creating a channel at the same moment could collide,
at roughly 2^36 apart. Not a thing that happens, but the ids are shorter than
they look — the dash eats one of the ten.

## A voice channel gets its text half automatically

`textInVoice: opts.type === "voice"` is set by the caller, not chosen in the
dialog. So every voice channel Gryt creates has a text side, and the dialog
never asks.

## The dialog creates nothing until Create

Its own line says so: "Set it up here — the channel is created only when you
hit Create." Everything else in the sidebar editor saves as you go, so this
one is the exception and says so out loud.

## An automated channel starts quiet

`defaultLevelForKind` returns `none` for `automated` and `all` for the other
three. The dialog holds the level at null until somebody picks one by hand,
so changing the kind keeps moving the default — pick `automated` and the
notification select follows to Nothing, pick it by hand and it stops
following.

## `Select` gets a `color`-shaped prop that works

Unlike `Chip`, the notification `Select` is driven by `value` and
`onValueChange`, which are real props. Nothing silently does nothing here.
The option labels are the same three words as the member's own menu —
Everything, Only mentions, Nothing — and `channelKind.ts` says why: so the
two read alike.
