# The three short moderation tabs

`ServerBansTab.tsx`, `ServerAuditTab.tsx` and `ServerJoinRequestsTab.tsx`,
with `actorName.ts`, ported as `moderation.rs` and `actor.rs` in Core.

## An empty actor is the server

```ts
/**
 * Who did this, in words. The server writes `plugin:<id>` when no member acted;
 * left alone the "by …" clause goes missing, which reads as nobody (GRYT-938).
 */
```

Three kinds: a member named by nickname or by id, a plugin named as
`the automod plugin`, and nothing at all, which is the server acting on
its own and reads as `the server`.

A bare `plugin:` falls back to the server rather than reading as a
plugin:

```ts
/* A bare `plugin:` is not a plugin anybody can name. Reading it as one
   would print "the  plugin", which looks like a rendering bug. */
```

The prefix is checked before the nickname, so a resolved name can't turn a
plugin row into a member row.

## The same person reads two ways across the two tabs

The bans tab passes the nickname the server resolved:

```tsx
describeActor(ban.banned_by_server_user_id, ban.banned_by_nickname).label
```

The audit tab passes only the id:

```tsx
{fmt(it.createdAt)} · by {describeActor(it.actorServerUserId).label}
```

So the same moderator is `by Sivert` on the bans tab and `by u-sivert` two
clicks away. `server:audit` carries no nickname field, so that's how the
server sends it rather than a slip in the component.

## Three wire shapes from one server

`server:bans` is snake_case (`gryt_user_id`, `banned_by_server_user_id`,
`created_at`). `server:audit` and `server:joinRequests` are camelCase
(`actorServerUserId`, `grytUserId`, `createdAt`). The three tabs sit next to
each other in the same modal and read three shapes.

Each struct carries both spellings as a serde alias, so a server that
settles on one later keeps working.

## A date that won't parse is shown as it came

```ts
function fmt(v: string | Date): string {
  const d = v instanceof Date ? v : new Date(v);
  return Number.isFinite(d.getTime()) ? d.toLocaleString() : String(v || "");
}
```

All three tabs carry this. `toLocaleString` on an invalid date gives
"Invalid Date", so the raw value goes on screen instead. An empty
value stays empty.

## Both tabs ask for the list again rather than patching it

```ts
// Unbanning is answered by server:unban:success, not by a fresh list, so ask
// for one rather than removing the row locally and hoping.
```

```ts
// The decision is answered on its own, and two moderators can be looking at the
// same queue — so ask for the list again rather than dropping the row.
```

`server:unban:success` and `server:joinRequest:decided` both carry the
outcome and nothing else. Dropping the row locally would show one moderator
a queue that doesn't match the other's.

Only the row being decided goes dead, by id.

## Approving somebody doesn't let them in

```ts
/**
 * People waiting to be let in. Approving does not admit anybody on its own: the
 * server records the decision and they get in the next time they try.
 */
```

The tab says so in its own copy, because an emptying queue looks like
somebody was let in:

> Only fills up while **Who can join** is set to asking first. Approving
> somebody does not pull them in — they get in the next time they try.

## A permanent ban is drawn in danger

```tsx
{ban.expires_at ? (
  <Chip tone="warning">until {fmt(ban.expires_at)}</Chip>
) : (
  <Chip tone="danger" label="permanent" />
)}
```

Null `expires_at` is permanent, and it's drawn in danger rather than in
the warning a dated ban gets.

## The audit log has no paging

```ts
socket.emit("server:audit:list", { accessToken, limit: 100 });
```

The limit is in the emit and there's no cursor anywhere, so the tab is the
last hundred entries rather than the log. `meta` comes back as a string on
some rows and an object on others. An object is pretty-printed at two
spaces, with `whiteSpace: pre-wrap` so the newlines survive.

## What the port left out

The note's **Who can join** is bold in the TSX. A GPUI text run is styled
whole, so the line draws unbolded rather than splitting into three runs.

Unban has no command here. `onUnban` is a prop the settings shell fills in,
and this POC has no emit behind it, so the button says so.
