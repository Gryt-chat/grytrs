# The user replace tab

`ServerUserReplaceTab.tsx`, ported as `user_replace.rs` in Core and in the
client. It hands an existing membership to a different account, keeping its
server user id, messages and roles. It needs `replace_identity`, which the
permission catalogue calls "the most dangerous thing here".

## Picking a member in the second field sends the wrong kind of id

Both fields are the same `MemberCombobox`, and picking a row calls:

```tsx
onSelect(member.serverUserId);
```

In the first field that's right: the target is a server user id. The second
field is labelled "New Gryt User ID", and its hint suggests picking a member:

> The Keycloak subject ID from the new account, or select an existing member.

Picking one fills it with that member's server user id. `MemberInfo`
carries no Gryt user id at all, so the client couldn't send the right one
even if it tried.

The server checks very little about it. From `server:user:replace` in
`admin.ts` and `replaceUserIdentity` in `db/sqlite/users.ts`:

- the new id has to be a non-empty string;
- it can't be the target's current Gryt id;
- no user on this server can already have it as their Gryt id.

Nothing checks its shape. A server user id isn't anybody's Gryt id, so it
passes all three. Going by that code, the target's `gryt_user_id` becomes the
other member's server user id, a string no account holds. The server revokes
their refresh tokens and tells their sockets the membership "now belongs to
another identity". If the target owns the server, `setServerOwner` moves
ownership to that same string, and nobody can sign in as the owner.

The hint's other half can't work either. If the client did send a member's
real Gryt id, the third check refuses it: "New identity already belongs to
another user on this server." Picking an existing member is either refused
or, as the code stands, destructive.

This comes from reading the code on `origin/main`. The permission check here
blocked running it against the dev server, so it hasn't been run.

## Ownership moves with the identity

`replaceUserIdentity` compares the target's old Gryt id with the server
owner's and moves ownership across when they match. The success toast says
so:

> Replaced identity for u-kari. Server ownership was transferred.

The toast names the server user id rather than the member's name.

## The copy names Keycloak

The intro and the confirmation both say "Keycloak", and the hint asks for
"the Keycloak subject ID". A server set up with its own identity service
signs people in some other way, and the copy still says Keycloak.

## Any server error ends the wait

```ts
socket.once("server:error", () => {
  setSubmitting(false);
  cleanup();
});
```

The button reads "Replacing…" until the success event, a 10 second timeout,
or the next `server:error` of any kind, whether or not it was about the
replace.

## The member list refresh is redundant

On success the tab calls `requestMemberList`. The handler already calls
`broadcastMemberList` after a replace, so the list arrives either way. The
port doesn't ask.

## The two fields

A field holding a picked member shows that member's name, and focusing it
empties it so the dropdown shows everyone again. With nothing typed the
dropdown lists the first twelve members, otherwise the first twelve whose
name or server user id contains the text. Each row has a 24px avatar, the
name, and "Joined" with the date, or "Joined Unknown" from a server too old
to send one.

The dropdown sits under the first field and overlaps the second. In GPUI the
second field is a later sibling and paints over it, so the list is
`deferred`.

## What the port changed

The confirmation's sentence has the member's name in bold in the middle.
That used to need a run per style, which wraps badly. `StyledText` takes a
highlight and a font override for a range inside one run. `ui::with_bold` does
that now, and the name sits inside the sentence.

## What the port left out

The fields draw their text rather than taking the caret, so the debug
socket types into them.
