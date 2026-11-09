# The rest of the role editor

The parts of `ServerRoleEditorTab.tsx` the first role-editor row missed:
whether anyone can mention a role, whether an invite may hand it out, when
it's given out automatically, the "Create role" button, and "When somebody
joins". Ported as `role_settings.rs` in Core and in `role_editor.rs`.

## Editing commits as you go

```tsx
{/* Creating keeps a button, and only creating.
    Editing an existing role commits as you go, because every
    field there is a change to something that already exists. */}
```

Each checkbox saves the role straight away, and the two auto-grant fields
save when you leave them. Every save is the whole role, the same save the
permission grid sends. A new role waits for "Create role", because its id
comes from the name and can't change afterwards. If that id is taken, the
tab refuses it: `There is already a role called "Trial Mod".`

## A sentence that can never show

The invite checkbox and its note only render for a role that isn't built in.
The note still has a branch for one that is:

```tsx
{draft.isSystem
  ? "Built-in roles cannot be given out this way."
  : "Admin and owner can never be given out this way, ..."}
```

The checkbox carries `disabled={draft.isSystem}` as well. Neither does
anything, because the whole block is gone for a built-in role.

## Auto-grant needs both numbers

> Fill both in and somebody gets it once they have been here that long *and*
> posted that many messages — both, not either, because time on its own is
> something a patient stranger also has.

A blank field saves as null, so filling in only one of the two sends one
number and one null. The copy says both are needed, and the client doesn't
stop you leaving one empty.

It only ever promotes. Nobody is moved down for going quiet, and somebody
already holding a higher role is left where they are.

## Mention is only drawn when the server sends it

`mentionable` is absent from an older server. Then the checkbox isn't
drawn, and the save leaves the field out rather than sending false.

## Guests, and what the server said about them

"When somebody joins" sets the role a new member starts in, one for an
account and one for a guest. Whether the guest side means anything depends
on `identityTiers`:

- The server said, and `local` isn't in the list: the guest picker is
  disabled and says "No guests are allowed on this server, so this is never
  used."
- The server didn't say: the picker stays live, and a footnote explains that
  guests only get in if `GRYT_IDENTITY_TIERS` allows self-signed identities.

No list is treated as unknown rather than as no. Guessing, the comment
says, would call a live setting dead.

## Where it reads from

Like the permission grid, these sections draw from
`server:roles:definitions`. The defaults and the tiers come in the same
answer. On the dev server this account lacks `manage_roles`, so the shots
use a filled set of definitions.

## What the port left out

Creating a role isn't ported. The New role button says so, and "Create role"
never draws. The auto-grant fields draw their text rather than taking the
caret. The two default pickers draw their current option, with the menus
their own row.
