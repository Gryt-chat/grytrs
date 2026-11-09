# Groups, and what a DM protects you from

`GroupDialog.tsx`, `DirectMessagePrivacyNotice.tsx` and
`dmKeyWarningToast.tsx`, ported as `group_dialog.rs` and `dm_privacy.rs` in
Core and in the client.

## A group has no owner, and the description says so

```ts
/**
 * A group's settings. There is no owner: anybody in it can rename it, add somebody
 * or leave, and nobody can remove anybody else. Starting one is `NewMessageDialog`.
 */
```

That shows up in the copy twice. The description changes with `create_groups`
("Anybody here can rename it or add people" against "Anybody here can rename
it"), but both end on "Nobody can remove anybody else." — the half that never
depends on a permission.

## Adding somebody is one way

```ts
// Adding is one-way once picked: there is no Save to cancel out of, so a
// click here goes straight to the server (GRYT-1350).
```

The dialog has no Save, so there is no moment where a tick could be taken
back. A ticked row is locked, and so is one ticked earlier in the same
session.

## Somebody already in stays listed whatever their contact rule says

```ts
.filter((m) => !reachable || reachable.has(m.serverUserId) || existing?.members.some((x) => x.server_user_id === m.serverUserId))
```

GRYT-1815. The third clause keeps a member listed whatever `reachable` says,
so a contact rule turned on after joining can't drop somebody out of their
own group's member list.

## An emptied name unnames the group

```ts
onUpdate(existing.conversation_id, { name: trimmed || null });
```

`null` means go back to naming the group after whoever is in it, which is
what the hint under the field says. That's a different thing from sending
nothing at all. The change only goes out when it differs from what the server
has, so closing a dialog nobody typed in sends nothing.

## Unknown reads as unencrypted

```ts
/*
 * Unknown reads as unencrypted on purpose. Of the two ways to be wrong while
 * the keys are fetched, understating the protection costs nothing.
 */
```

Overstating it for the second it takes to fetch keys would be a claim the
client can't back. So the notice starts at the strict end and loosens when
the keys arrive.

The link follows the same rule:

```ts
/* The plaintext anchor names a section that contradicts the sealed sentence,
   so that case links to the guide root. */
```

A one-way conversation gets the plaintext link too, even though it is sealed
from your side. Sealed-and-one-way is not the sealed case.

## One-way is its own sentence

> You are encrypting, Kari isn't. Whoever runs this server can't read what
> you send, and can read what they send.

Their app has decided it cannot seal to us, and nothing else in the client
says so. "This conversation isn't encrypted" would be wrong about your half,
which is why the sentence names them instead.

## The reasons are about people, not keys

```ts
if (reasons.has("changed")) return "Somebody here changed their key.";
if (reasons.has("unusable")) return "Somebody here has a key this app can't use.";
if (reasons.has("no-key")) return "Somebody here hasn't set up a key yet.";
```

Three sentences, all starting "Somebody here". The order is a priority, so
a changed key is named ahead of a missing one when both apply. The doc
comment says why they read this way — what matters to the reader is whether
this will sort itself out.

## The key warning counts servers and pluralises

```ts
/** "Gryt Chat has", "Gryt Chat and Home have", "Gryt Chat, Home and 2 more servers have". */
```

Three names gives "and 1 more server", singular, because `names.length > 3`
is what adds the s. One toast for every server with the mismatch rather than
one each, and it never expires: `duration: Infinity`.

`ACTION` is a map from fix to a button label where both entries are `null`,
so no third button is drawn. The `set-up` case has a repair to offer and no
screen to send you to, and the map is where that button will go.
