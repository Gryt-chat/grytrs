# The role permission grid

`RolePermissionGrid.tsx`, with `permissionGridLayout.ts` and
`groupPermissions` from `permissions.ts`, ported as `role_grid.rs` in Core and
in the client. It sits in its own Surface under the role editor, titled "What
each role may do".

## Two layouts, picked by the container

```ts
const needed =
  PERMISSION_COLUMN + Math.min(roleCount, MIN_ROLE_COLUMNS) * ROLE_COLUMN + GUTTER;
```

The matrix is roles across and permissions down. It draws when the
container fits the 220px name column plus three 76px role columns plus a
16px gutter, so 464px, however many roles there are. Past three, the grid
scrolls sideways. With fewer than three roles it never draws, because a
two-column grid is a list with extra chrome.

Otherwise it's the ladder: one role at a time, low rank first, each showing
what it adds to the rank below. The first rung is labelled "The floor.
Somebody with no role at all." That's only true when the lowest role is the
one everybody gets.

It's measured off the container, not the window, because it lives inside a
dialog.

## The comparison starts on the two closest ranks

"Only where X differs from Y" defaults to the two editable roles with the
smallest gap in rank, which are the two somebody is most likely deciding
between. With Member at 40 and Trusted at 45, it opens on those two and
shows the two permissions where they differ. Picking either side turns the
comparison on.

## The filter reads the description too

It matches the label, the id or the description, as plain substrings. So
"ban" also finds "Upload a banner image".

## Five rows are drawn as dangerous

```ts
const DESTRUCTIVE = new Set([
  "replace_identity", "manage_roles", "manage_server", "ban_members", "manage_bots",
]);
```

Those rows get a red stripe down the left and a danger-toned checkbox, and
their chips in the ladder are red. The comment says it's presentation only,
because the server has one flat list. `kick_members` isn't on it.

## One tick saves the whole role

A checkbox sends `server:roles:definitions:save` with the role's name, colour, rank, the
auto-grant pair, `grantableByInvite`, `mentionable` and the full new
permission list. Leave a field out and the server could read it as off. So
the port builds the save from the role definition, and a test checks that
a tick keeps every other field.

Saves can overlap. The tab counts the ones still out, and doesn't reset its
drafts from a fresh list while any are. That list wouldn't know about the
later tick, and would untick it.

## A fallback that never runs, except in one race

```ts
const current = permDrafts[roleId] ?? role?.permissions ?? [];
// ...
setPermDrafts((drafts) => {
  const current = drafts[roleId] ?? [];
```

The save starts from the role's permissions when there's no draft. The
draft update starts from an empty list. In normal use there's always a
draft, because every fresh list with no save out re-seeds one per role. The
gap only opens if another admin adds a role while a save of yours is out,
and you then tick that new role twice before the next refresh. The grid
would then show that role holding one permission, and the second tick would
save it with two.

## The grid reads role definitions

The grid draws from `server:roles:definitions`, which needs `manage_roles`
and carries the permission catalogue. The role list beside it comes from
the server's handshake. On the dev server this account doesn't have
`manage_roles`, so the server refused the request, and the grid shows "Loading
roles…" until it's filled by hand.

## What the port changed

`scripts/permissions.mjs` now emits the permission groups as well, with
their titles, sentences and order. `group_permissions` puts anything
this build has no word for in a last "Newer than this client" group rather
than dropping it.

## What the port left out

The filter draws its text rather than taking the caret. The two role
pickers draw their current option, with the menus their own row. The info
mark beside each permission has no tooltip, because GPUI here has none.
