# Friends are this device's, not the account's

`utils/friendList.ts` and `FriendsPanel.tsx`, ported as `friend_list.rs` in
Core and `friends.rs` in the client. GRYT-1471, and the other half of the
pair with `contactFilter.ts`.

## The server can't add a friend you never agreed to

```ts
/**
 * Your friends on one server, as this device knows them (GRYT-1471). Only here,
 * never on an account. The server's word adds nobody you didn't say yes to.
 */
```

`reconcile` is where that lives, and it's asymmetric on purpose:

```ts
/**
 * The server's list against the book. A removal is always believed, since it only
 * makes things stricter. A friendship is added only for somebody this device asked.
 */
```

A removal goes straight in because it can only narrow who can reach you. An
addition needs an entry in `asked`, which only this device writes, on
`friend:request` or `friend:accept` going out.

The contact rule `friends` is what most people run on, so a server that
could write itself into your friend list could write itself past your
message and call settings too.

## A friendship it won't take becomes a row you answer

A friendship the server lists and the book doesn't have becomes a row you
answer by hand, with a line that says what the gap means:

> The server says you're friends. Until you add them here, they can't call
> you on this device.

You may well have added them from your phone. The book is per device, so
another device's yes isn't this one's, and the client asks instead of
guessing.

## The thirty-second grace

```ts
/** A list already on its way when you asked can't take the ask back. */
const ASK_GRACE_MS = 30_000;
```

The book drops an ask once the server stops showing it as pending and
never pairs it. Without the grace, a `friend:list` that was already in flight when
you clicked Add would clear the ask you just made, and your own request would
quietly do nothing.

## The server may rename a friend and nothing else

```ts
const known = book.friends.get(id);
if (!known || !p.nickname || known.nickname === p.nickname) continue;
book.friends.set(id, { ...known, nickname: p.nickname });
```

`{ ...known, nickname }` keeps `since`. So the day you became friends is
yours, and the only field the server can write over is the display name. A
list that carries no nickname at all isn't a rename, which is what the
`!p.nickname` is doing.

## A request notice goes through the contact settings too

```ts
if (event === "friend:request:incoming") {
  if (deps.prefs().messages === "nobody") return false;
  return limiter.admit(now());
}
```

The same `createFloodLimiter` the contact guard uses, so somebody who can't
message you can't get a notification in by asking to be friends instead. Both
halves of GRYT-1470 and GRYT-1471 share the window rather than having one
each.

## The panel names the server on every row

Each friendship is one server's, so a row carries the host, and `clashes` is
worked out over the friends only — the same rule the conversation list
follows (GRYT-1134). The status line folds it in:

```ts
const where = clashes.has(r.name) ? ` · ${serverName(r.host)}` : "";
if (!m) return `Not on ${serverName(r.host)} right now`;
if (m.status !== "offline" && m.richActivity?.name) return `Playing ${m.richActivity.name}`;
return `${statusConfig[m.status].label}${where}`;
```

Somebody the member list isn't carrying gets the server named whether or not
anything clashes, since that line is about the server rather than about them.
And a game only shows while they're not offline, since a game on somebody
who isn't there is a stale record rather than what they are up to.
