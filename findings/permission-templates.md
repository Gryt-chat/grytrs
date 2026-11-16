# The permission templates tab

`ServerPermissionTemplatesTab.tsx`, ported as `templates.rs` in Core and in
the client. The matrix inside it is `ChannelPermissionMatrix`, already ported
in `scope_picker.rs`, so the tab reuses it rather than drawing its own.

## Deleting a template opens its channels to everyone

The bin deletes on the first click, with no confirmation. On the server:

```ts
// Channels and folders on it go to Everyone, which can only widen access.
// No eviction needed: nobody loses a channel by this.
await deletePermissionTemplate(payload.templateId);
```

That holds for voice, since nobody gets put out of a room. A template like
"Staff only" exists to keep channels closed. One click puts every channel
on it back to Everyone, and then everyone on the server can read them.

The tab already knows how many channels that is, because it's on the row:
"Used by 3 channels". It says nothing about it at the bin.

The save does warn, before rather than after:

> Saving changes 3 channels. Anyone who loses access to one will be removed
> from its voice room.

## A fresh list replaces what you were editing

```ts
// Somebody else saving while this is open replaces what is here rather than
// merging: merging two matrices produces a policy neither person chose.
```

When `server:permissions:templates` arrives, the server's copy overwrites
the open template's name and rules. That's on purpose. It also means
unsaved edits go when somebody else saves any template, because the list
comes back whole. A fresh list leaves a template being written from
scratch alone. An open one that's been deleted closes the editor.

## The id is left out for a new one

```ts
// Absent for a new one, so the server mints the id. Sending NEW_TEMPLATE
// would create a template literally called __new__ and reuse it.
templateId: isNew ? undefined : selectedId,
```

The rules go whole every time. A cell put back to inherit is a rule missing
from the list, and the server deletes anything it isn't sent.

## Two requests, one permission

Opening the tab asks for the templates and the role definitions, because
each matrix column needs the role's rank and what it already holds. Both
need `manage_roles`. On the dev server this account doesn't have it, so the
server refused the list and the tab showed "No templates yet". The refusal toast
was the only sign it hadn't loaded.

A missing token also reads "Not connected to the server yet." here, where
the other tabs say "Join the server first."

After a save or a delete the tab asks for the list again 400 ms later
rather than waiting for an answer to the write.

## How it's drawn

A template is built in when `isSystem` is set, and it has no bin. The open
one gets `ring-1` with no colour, which Tailwind draws in the text colour,
so the ring is light rather than accent.

## What the port changed

`scope_picker::matrix` takes a `Target` now, so a cell click goes to the
sidebar dialog's rules or to the template being edited. The ids differ by
target as well, in case both are on screen.

## What the port left out

The name field draws its text rather than taking the caret.
