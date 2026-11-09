# The bots tab

`ServerBotsTab.tsx`, ported as `bots.rs` in Core and in the client.

## You are agreeing to a list, and the list is the bot's

```ts
/**
 * Bots, and what they have been allowed to do. **You are agreeing to a list, and
 * the list is the bot's** — there is no way to add to it from this side.
 */
```

The operator can untick what a bot asked for. There's no control for
adding anything it didn't ask for. So the approve payload is a subset of
`requested`, never a superset, and the tab says so where the ticks are:

> Untick anything you would rather it did not have — you cannot add to this
> list.

Every tick starts on, so taking one away is the only work:

```ts
// Everything a pending bot asked for starts ticked. The operator takes things
// away, which makes the shorter grant the easy one.
```

## Seeded once, or a refresh undoes the operator

```ts
if (b.status === "pending" && !next[b.registrationId]) {
  next[b.registrationId] = new Set(b.requested);
}
```

`server:bots` arrives again after every emit. Without the
`!next[b.registrationId]` guard, each arrival would put back every tick
that had been taken off.

## Asking for more keeps what it already has

```ts
permissions: [...bot.granted, ...more.filter((p) => chosen.has(p))],
rank: bot.rank,
```

A bot that's already in and asks for more sends its granted set plus the
ticked half of the new ask. Sending only the new half would take away
everything it holds as the price of answering.

A first answer sends `[...chosen]` and no rank at all, so the server picks
one. The rank only goes with the second kind of answer, where it's the rank
the bot already has.

This is GRYT-2006:

```ts
/** Asked for since it was let in (GRYT-2006). An older server sends none. */
more?: string[];
```

The design around it is in the intro copy: a bot keeps what it has, the new
ask waits, so a bot that has been tampered with can ask but can't take.

## A bot asking for more is drawn twice

`wantsMore` is `status === "approved" && more.length > 0`, and `settled` is
`status !== "pending"`. Both are true for the same bot, so it has a card at
the top asking, and a row further down saying what it holds.

## Two keys for the same bot

`server:bots:decide` is keyed by `botId`. `server:bots:revoke` is keyed by
`registrationId`. A registration made in advance has no `botId` until a
bot claims the token. So revoke has to work from the registration, or
there'd be no way to take back a token nobody used.

The tick map is keyed by `registrationId` for the same reason.

## The token is shown once

```ts
// Shown once and never again — the server does not include it in the
// list, so there is nowhere to go back and read it.
```

It arrives on `server:bot:registered` rather than in the list, and the card
is the only place it exists. The copy says what to do with it:

> Put it in the container's environment as `GRYT_BOT_TOKEN`. The first bot
> to use it becomes this registration; after that it stops working.

## The register form takes a name and nothing else

```ts
/**
 * Naming a bot that does not exist yet. Created with no permissions on purpose: a
 * half-filled form leaves a bot that can do nothing.
 */
```

`onCreate` emits `permissions: []`. A bot set up in advance starts able to
do nothing, and you decide what it may do when it asks.

## The policy switch only reads one word

```ts
setPolicy(payload?.policy === "request" ? "request" : "disabled");
```

Anything that isn't exactly `request` leaves the door shut, so a server
that answers with something unexpected doesn't read as open.

## What the port left out

The copy button writes nothing to the clipboard here. The name field draws
its text rather than taking the caret, so the debug socket types into it.

## One thing the port changed

`permission_labels.rs` is generated from the client's `lib/permissions.ts`
and only carried the label. The bots tab draws the sentence under each one,
so `scripts/permissions.mjs` now takes the description as well and `describe`
returns both. An id this build has no word for is still its own label with
nothing under it, so a permission newer than the client draws rather than
disappearing.
