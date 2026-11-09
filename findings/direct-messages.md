# The direct messages directory

Found while porting `dmDirectory.ts` and wiring `dm:list`.

## A fresh server has no direct messages, and that is the design

`DEFAULT_CONTACT_PREFS` is `{ messages: "friends", calls: "friends" }`, with
its own note: "Sivert's defaults, messages tightened to friends 2026-10-19
(GRYT-1814). No row reads as these."

So on a server where nobody is anybody's friend, every `dm:open` comes back
`contact_refused`. That is not a bug to work around — it is the preference
doing its job, and `contactGate.ts` says nobody bypasses it, "owner included
(decision 8)".

`isFriendOf` has one grace rule for the upgrade: until somebody has a friend
*on this server*, people they have written to one-to-one still count, so
calls did not stop for everyone the day the rule landed (GRYT-1471).

`mayMessage` returns false when there is no user row at all, so it fails
closed.

## The directory is rebuilt on write, never on read

```ts
/* Rebuilt on write rather than on read: `useSyncExternalStore` compares the
   snapshot by identity, and a fresh array every read is an infinite loop. */
```

That is React's constraint, not Gryt's, but the shape it forces — a flat list
kept beside the by-host map — is worth keeping in a port that has no such
rule, because the sort is over every server at once and doing it per read is
the same work for no reason.

## Two conversations are "the same" only if the row would look the same

`sameList` compares id, last activity and a `face` fingerprint of the name,
the icon and every member. The comment says why each is there: the hook hands
back a new array on every socket event, and a group renamed, repictured or
joined arrives with its id and activity unchanged — so id and stamp alone
left the old name on the row.

## An empty conversation is listed only while you are in it

`listedConversations` splits the entries in two. Anything with a message, or
any group, is listed. A one-to-one with nothing said is listed only when it is
the open one, and then on top, "since that is where you are".

A group is listed from the start because hidden, nobody could open it to write
the first message. A one-to-one does not need that: whoever opened it is
looking at it.

## `dm:error` is a report, not a dead connection

The port's `Event::Refused` set `failed` on the whole server, which made one
contact preference turning down one DM read as "Can't reach it" in the
sidebar. `chat:error` had the same problem and nobody had noticed.

The session already knows the difference — `server:error` is "fatal before the
tokens arrive, a report afterwards" — so the client asks whether the session
actually gave up, and a refusal after the handshake is a toast instead.

## A name on two rows names its server, and only a person's does

`clashes` counts titles across every list, and the row shows `· {server}` for
the ones that appear twice. The comment ties it back to GRYT-1134: the client
cannot tell whether two people with one name are one person.

Only `kind === "dm"` is counted. Two groups may share a name and neither is a
person, so a clash between them says nothing worth saying.

## The preview says who spoke, except where that is obvious

`previewLine` puts "You: " on yours, "Name: " in a group, and nothing at all
in front of the other person's line in a one-to-one — because in a
one-to-one there is only one other person, and the row already says who.

A group's "added" line is rewritten as words rather than mention markup, so
board 7 reads "Al added you" rather than the raw `[Al](mention:…)` text.

An attachment with no words reads "Sent a file", and a message with neither
is left blank rather than drawing an empty quote.

## A pin is keyed by the account, not just the server

`pinFor` carries `host`, `serverUserId` and `conversationId`. Two people
sharing a device do not share a pinned list — the same reason
`hiddenConversations` keys its storage by both.

`reorderPins` takes only one account's order and keeps every other account's
pins behind it, so a drag in one account cannot reshuffle another's.

## Pinning something already pinned moves it rather than adding a second

`setPinned` filters the pin out first and then appends, so "pin" on an
already-pinned row sends it to the bottom of the pinned group — which is
where a drag can then move it. A naive `push` would have left two.

## The Hidden group is absent, not empty

```tsx
{matching.shownHidden.length > 0 && ( … )}
```

With its own reason: an empty group would be a permanent reminder of a
feature most people never use. The same instinct is in `dmDirectory` listing
an empty one-to-one only while it is open.

## Search runs before the pinned split, so pinning does not pin a row out of a search

`matching.shown` is filtered first, and `pinned`/`unpinned` are derived from
it. Typing a name that the pinned row does not match makes the Pinned group
disappear entirely rather than showing a pinned row the search excluded.

That falls out of the order rather than being decided anywhere, and it is the
right way round: a search is about what you are looking for, not about how the
list is arranged.

## The friends tab wins over every state of the list

`sidebarPanel` checks `friends` first, so an empty conversation list still
shows the friends tab when you are on it. The other three — empty, no-match,
list — are states of the chats tab alone.

## A row on another server moves the view rather than switching to it

```ts
/* Not switchToServer: that is somebody choosing a destination, and it leaves
   the space. This moves the server underneath and stays here. */
```

The Messages column crosses servers, so opening a row on a different one has
to keep you in the column. `requestConversation` plus
`viewServerBehindDmSpace` swaps what is rendered beside it without the rail
treating it as a navigation.

## The directory is one store for the app, not one per server

`DmFeeds` mounts a `HostFeed` per socket and each one writes its host's slice
into a module-level store. That is not a React detail: the Messages column is
the only column in Gryt that crosses servers (GRYT-1134), so the thing it
reads has to span them.

This port had a directory per connection, which looked right and was not. It
only showed the server you happened to be looking at, and switching servers
replaced the list rather than adding to it.

The previews and the server names go with it. A preview keyed by host but
stored per connection leaves every other server's rows blank, and a name
looked up as "the current server, else the host" prints a bare `127.0.0.1:5098`
on the row that needed the name most — the clashing one.

## A `HostFeed` publishes and forgets in one effect, for a reason that is React's

```ts
/* Publish and forget in one effect. Split in two, StrictMode's cleanup ran
   the forget while the publish saw unchanged deps and never re-fired. */
```

Worth reading before copying the shape: that is a StrictMode double-mount
artefact, not a rule about the store. A port with no double-mounting writes
two calls and loses nothing.

## `isConnected` is the status, not the socket

```ts
/* The status, not `socket.connected`: that is read once at render
   and never says so when the socket comes up. */
```

A field read during a render does not re-render when it changes. The same
trap is behind `useSyncExternalStore` being used for every one of these
stores rather than a plain module variable.

## The pinned section is absent rather than empty, and the comment says why

```tsx
/* Nothing to show, and nothing to promise: a message sent over MLS can't be pinned,
   which since 1.12 is every new one in a DM. Older conversations keep theirs. */
if (list.length === 0) return null;
```

So an empty Pinned heading would advertise something the conversation can't
do. Pinning still works on messages written before 1.12, and that's why the
section is still there at all.

That also explains the `usePins` instance: `pins={dmPins}` is a second hook,
not the channel's list. Both panels can be on screen at once, so one list
would clobber the other. In this port `chat:pinned` was only ever written to
`st.pins` behind a guard on the open *channel*, so a DM's answer was dropped
on the floor and nothing said so.

## Shared files never asks the server for a list

`useSharedFiles` pages the local MLS archive, collects every `attachments`
entry, and fetches the bytes only for the newest six that are images. The
count on the heading says "on this device" because that is what it counted.
Another device of the same account holds its own, and the server is not asked.

The catch is what a device with no archive hits:

```ts
.catch(() => {
  // No archive here: the section reads as no files, which is what this device holds.
});
```

A device that has never opened the archive holds no files, and the section
says so. A port with no archive at all lands in the same place without a stub.

Keep `(f.key.mime ?? "").startsWith("image/")` as written. A sealed attachment
from an older client carries no mime, and the `??` is what stops it being
drawn as an image that can't decode.

## The info panel and the member list are the same slot

`sidePanel === "dm-member"`. The panel beside a conversation takes the place
the member list has in a channel, so it's two columns rather than three. It
folds like the channel list does, animating to width 0 with `marginLeft: -16`
so a closed panel leaves no strip behind. A call closes it and puts it back:

```ts
infoBeforeCall.current = dmInfoOpen;
setDmInfoOpen(false);
// …and on leaving the call
setDmInfoOpen(infoBeforeCall.current);
```

It remembers whether it was open, so somebody who had it shut still has it
shut when the call ends.

## `?fakedms` races the server's own empty answer

This one is the port's own, though it reads like a Gryt bug the first time.
The directory drops a host that answers with nothing, which is right. On a fresh
server `dm:list` answers with nothing a second or two after the socket is up,
so `fakedms` typed before that answer lands gets wiped when it does. Run it
twice, or after the server has settled.
