# The new-message dialog

`lib/newMessage.ts`, `hooks/newMessageDialog.ts` and `NewMessageDialog.tsx`,
ported as `new_message.rs` in Core and in the client.

## The server never answers the asker

```ts
/* The answer is the conversation turning up in the directory: neither `dm:open` nor
   `dm:group:create` replies to the one who asked with anything else. */
```

There's no request id and no acknowledgement. The dialog asks, then watches
the directory and works out which arrival was its own.

For a one-to-one that's easy, since the pair derives the id. For a group it
takes a before-and-after:

```ts
/**
 * The group a create made. The server answers with `dm:opened` and no request id, so
 * it's the one on that host that wasn't there before, with exactly the people picked.
 */
```

"Wasn't there before" rules out a group you were already in with the same
people. "Exactly the people picked" rules out somebody else's group arriving
at the same moment.

Ten seconds is the only way out if nothing comes:

```ts
/** Long enough for a slow server, short enough that a dead one doesn't look like a hang. */
const ANSWER_MS = 10_000;
```

## Cancelling has to drop the answer

```ts
/* Cancelling while a server is still answering drops the answer, or the
   conversation would open by itself after the dialog had gone. */
```

Leave it out and the symptom is a conversation opening itself a few seconds
after you closed the dialog. That is a long way from the line that caused
it.

## Why the open flag is a store

```ts
/**
 * Whether the new-message dialog is up. A store, so the dialog can sit above the
 * server view: a group made on another server moves that view, and the step after it has to survive.
 */
```

Making a group on a server you're not looking at moves the view to that
server. If the dialog lived inside the view it would unmount mid-flow and the
name-and-picture step would never appear.

## Who gets offered, and the four ways the list can be empty

`candidatesFor` drops bots, drops you, drops a server that won't take a DM,
drops every server without `create_groups` in group mode, and filters against
`contact:reachable` when the server has answered. The last of those is
asymmetric:

```ts
/** Who'd take a new DM from you there (`contact:reachable`). Unset until it answers, which offers everybody. */
```

Unset means the server hasn't said. Treating it as an empty set would show a
blank list on every server that's slow to answer.

The empty line is four different sentences, and `noOneText` picks between
them in order: no server lets you message, no server lets you group, nobody
is there at all, or nothing matched what you typed. Each one points at a
different thing to do about it.

## A group is one server's

The first person picked fixes the server, and everybody on another one greys
to 45% with a line saying why:

```ts
// In a group, somebody on another server can't join this one, so say why they're greyed.
if (mode === "group" && groupHost && candidate.host !== groupHost) return `${where} · not on ${serverName(groupHost)}`;
```

And picking one person isn't a group:

> Pick one more. With only two of you, it's a direct message.

## The name is sent on leaving the field

```ts
/* Sent when the field is left, and on the way out, so closing never loses a name. */
```

The group already exists by then, so the name is a `dm:group:update` rather
than part of the create. Sending on blur and again on close means a name
typed and then closed with the X still lands.
