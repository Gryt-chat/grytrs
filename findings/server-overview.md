# The server overview tab

`ServerOverviewTab.tsx`, ported as `server_overview.rs` in Core and in the
client.

## Three normalisers, and one of them is a security decision

```ts
/**
 * Anything unrecognised reads as `invite`, matching the server's own
 * normaliseJoinPolicy. A newer value must leave a server harder to get into.
 */
function normalizeJoinPolicy(v: unknown): JoinPolicy {
  return v === "open" || v === "request" ? v : "invite";
}
```

`approval` exists on the server as room to grow, so a client that predates
it will meet a value it has never heard of. Falling back to `invite` shows
the server as harder to get into than it is, which costs somebody an invite
they didn't need. Falling back to `open` would tell them the door was
unlocked when it was not.

The other two fall back the same way. An unrecognised spam sensitivity is
`normal`, and an unrecognised profanity mode is `censor`.

## A blank limit means use the default

```ts
const parseMbToBytes = (s: string): number | null => {
  const raw = (s || "").trim();
  if (!raw) return null;
  const n = Number(raw);
  if (!Number.isFinite(n) || n <= 0) return null;
  return Math.floor(n * 1024 * 1024);
};
```

Blank, unparseable, zero and negative all come out as `null`. A zero would
be a limit of nothing, which would stop every upload on the server. So every
path that could produce one produces "use the default" instead.

## Saving on blur, only where it changed

```ts
const saveIfChanged = (patch) => {
  const last = lastSettingsRef.current;
  if (last) {
    const changed = entries.some(([k, v]) => last[k] !== v);
    if (!changed) return true;
  }
  return emitSettingsUpdate(patch);
};
```

There's no Save button. Every field sends on blur and every switch on
change. The comparison against what the server last said is what stops a tab
visit from writing the same values straight back.

A switch also flips itself back when the send fails:

```ts
if (!saveIfChanged({ spamFilter: v })) setSpamFilter(!v);
```

So the switch always shows what the server has.

## Two sections are absent rather than empty

```ts
/** Absent on a server from before the setting, which then shows no switch. */
externalEmojis?: boolean;
/** What this host can do with uploads; an older server sends nothing. */
media?: { checked?: boolean; video?: boolean };
```

An older server sends neither, and the sections they belong to do not
render. A switch drawn off for a setting the server has never heard of would
be a lie.

Inside Uploads there's a second state. The video switch is
`media.video && videoProfiles`, so a host that can't do video shows it off
and locked whatever the stored setting says. Its own line underneath says
why: "Not available here: it needs the same sandbox."

The copy for the sandbox itself names the fix rather than the fault:

> This server can't check uploads in a sandbox, so it shrinks pictures
> itself and can't take videos. Hosting from the Gryt desktop app, or with
> Docker, does both.

## The notes say what a setting costs

Several of these are longer than the setting they explain, and each names a
consequence rather than restating the label. External emoji:

> Each one loads from the server it belongs to, so that server sees who
> reads it, and this server can't check what the picture shows.

Who can join:

> Bans still apply whichever of these you pick, but they hold only as well
> as the identity behind them — somebody without a Gryt account can make a
> new one, so lean on invites if that matters.

And the spam filter spells out the whole ladder: a minute, then ten, then an
hour, then a day, with every timeout in the audit log and the owner,
moderators and approved bots never touched.
