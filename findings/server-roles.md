# Who holds which role

`ServerRolesTab.tsx` and `lib/memberFacts.ts`, ported as `server_roles.rs`
and `member_facts.rs` in Core.

## Rank and permission are two questions

```ts
// Rank decides who may be acted on, permissions decide what the action is.
// The server enforces it again.
```

`memberFacts.ts` exists because they used to be one question:

```ts
/**
 * Who may act on whom. Rank decides that; permissions decide what the action is.
 * They used to be one question asked of a four-rung ladder.
 */
```

So `canKick` is `mayKick && outranked`, and neither half is enough alone.
Rank comes off the server's own role definitions, falling back to a built-in
ladder for a server that predates editable roles.

## The highest role, not the first

```ts
// The highest they hold, not the first: ranking by whichever the
// server listed first would let a moderator ban an admin.
const theirRank = held.reduce((top, r) => Math.max(top, rankOf(r)), -1);
```

Somebody can hold several roles and the roles add up. Take the first one
the server happened to list, and an admin who also holds `member` becomes
bannable by a moderator whenever the array lands that way round.

`outranked` is a strict `>`, so two moderators cannot act on each other
either.

## Ownership is not a role to hand out

```ts
/** Ownership is the server's, not a role to hand out, so it is never offered. */
const OWNER_ROLE = "owner";
```

It shows up three times: owner is filtered out of what can be given, the
owner's chip has no remove, and an owner gets no role picker at all. All
three are the same rule, and the comment on the chip says where
ownership lives:

```ts
// The owner's chip has no remove: ownership lives in the
// server's configuration rather than in this list.
```

## Having no role means the server's default

```ts
// Not an error. Somebody with no role falls back to what
// the server gives a new arrival, so "none" would be wrong.
<span className="text-sm text-gryt-muted">Same as a new member</span>
```

An empty chip list would read as "this person can do nothing". What actually
happens is the server's default for a new arrival, so the line says that.

## `has` rather than `can`

```ts
/* `has` rather than `can`, which is optimistic about a permission the server
   has not mentioned: a refused request is worse than not asking. */
const maySeeInvites = has("manage_invites");
```

The same distinction the settings rail makes. `can` is lenient about
permissions an older server has never heard of, which is right for a feature
that might be missing and wrong for a request that would come back refused.

## Amber means one thing

```ts
/**
 * Amber marks "no account" and nothing else, so it stays worth noticing. An
 * account and a bot are both ordinary.
 */
```

A bot is not a warning. Reserving the colour for "no account" keeps it
meaning something when you see it.

## Add and remove, never replace

```ts
/*
 * Add and remove rather than replace. `server:roles:set` still replaces the
 * whole set, but sending it here makes every change a chance to drop one.
 */
```

The replacing endpoint exists and works. Using it from a UI that renders one
chip at a time would mean every click sends a whole set computed from what
the screen currently believes, and a stale render drops a role nobody
touched.

There is a matching note about the toast:

```ts
// No success toast. It used to fire before any acknowledgement, so cases
// the server rejects still reported "Role updated".
```
