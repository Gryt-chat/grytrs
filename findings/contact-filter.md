# The contact filter

`utils/contactFilter.ts`, `hooks/contactFilterStore.ts` and
`common/hooks/contactPrefs.ts`, ported as `contact_filter.rs` and
`contact_prefs.rs` in Core. GRYT-1470 and GRYT-1471.

## A second check, on top of the server's

The comment at the top says what it's for:

```ts
/**
 * The second check on your contact settings (GRYT-1470). A server can ignore them,
 * so each DM, new conversation and ring is judged here on this device's knowledge.
 */
```

The preferences go to the server on connect and the server is meant to apply
them. This runs anyway, on what this device knows for itself, because a
server that ignores them is the server the check exists for.

`installContactGuard` wraps the socket's own `onevent`, so an event that
fails never reaches a listener. No notification, no badge, no unread mark, no
ring. Nothing goes back to the sender either, so a probe gets the same
silence a delivered message would.

## `dm_` is derived, so a one-to-one can be checked without asking

```ts
export function directConversationId(a: string, b: string): string {
  const pair = [a, b].sort();
  return `dm_${bytesToHex(sha256(utf8ToBytes(pair.join("\0")))).slice(0, 32)}`;
}
```

The same function is in `packages/server/src/db/sqlite/conversations.ts`, and
its comment there says why the `\0` is in it: without a separator that can't
appear in an id, `["ab","c"]` and `["a","bc"]` hash alike. They wrote it as an escape
rather than a raw byte because raw made git treat the file as binary.

Deriving it is what lets `judgeOpened` return `mismatch`. A server that sends
a `dm:opened` whose id doesn't derive from the two of you is claiming a
conversation that isn't the one it says, and the client can tell on its own.

One difference the port can't avoid. JavaScript sorts by UTF-16 code unit and
Rust by UTF-8 byte, so the two disagree above U+FFFF. Server user ids are
`user_<uuid>`, all ASCII, so it can't bite here. It would if an id ever
carried anything else. The test pins both halves against values taken from
the server's own code through node.

## Friends, before you have any

```ts
function isFriendOf(sender: string, k: ContactKnowledge, f: FriendGate): boolean {
  return f.isFriend(sender) || (!f.hasAny() && k.wroteTo.has(sender));
}
```

A default of `friends` on a fresh account would lock everything out, so until
you have one friend on a server, people you've written to count. The moment
you have a real friend there, writing to somebody stops being enough. That
rule is the server's. The client copies it so both sides agree.

## The flood cap counts conversations, not messages

Five new conversations in ten minutes. The comment says why those two
numbers:

```ts
/**
 * New conversations one server may open with you in a window. Five in ten minutes
 * is more than a busy day of real people and still cuts a scripted flood off early.
 */
```

A conversation already let through doesn't count, which is what `known` is
for. So the cap bites on new ones only, and somebody you talk to every day
never touches it.

## The first list is a baseline, later ones are not

```ts
/* The first list this device sees is where it starts, one-to-ones counting
   as written to. Later lists name conversations but don't vouch for them. */
```

Without that, turning the setting on for the first time would hold back every
conversation you already had. With it, a server can't bring one back by
re-listing: a second `dm:list` goes through the same check each item would
get on its own.

## What it keeps, and how it reads

One row per conversation and kind, counted. A call gets its own row beside
the messages, so somebody who both wrote and rang shows as two lines you can
tell apart.

One wrinkle in the counting:

```ts
// The conversation arriving adds no message to the count; its first message does.
```

So a held-back conversation reads "Started a conversation" at one, and its
first message turns the row into "Sent a message" at one rather than two.

The strip itself is quiet on purpose: no badge, closed until opened, and
gone once nothing is in it, so an account that never gets held-back mail
never shows it at all.

## Opening one re-asks for the list

```ts
/* A filtered conversation may not be in the list yet, since its arrival was
   dropped. Ask that server for its list again and open it when it lands. */
```

The thing the guard dropped is the `dm:opened` that would have put the row
in the directory, so admitting it has to ask again rather than look for
something that was never there. Without this the strip opens nothing.
