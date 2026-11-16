# The server settings modal

`ServerSettingsModal.tsx`, ported as `server_settings.rs` in Core and in the
client. The tabs inside it are their own rows.

## The gate is the union of what the tabs ask for

```ts
// Every tab needs one permission, and the modal opens if any of them do. The
// old "owner or admin" gate kept a purpose-built role off the screen it lives on.
```

Fourteen permissions in the list, and holding any one opens the modal. The
comment names the bug behind that. Somebody given a role built for moderating
reports couldn't reach the screen reports live on, because the gate asked
whether they were an owner instead of whether they could do the job.

Each tab then filters itself:

```ts
const TAB_CONFIG = ALL_TABS.filter(
  (t) => !permissionKnown || !t.needs || t.needs.some((p) => hasPermission(p)),
);
```

Any one of a tab's permissions is enough. Bans asks for `view_bans` or
`ban_members`, so somebody who can look without acting still gets the tab.

## An empty list and no list are different answers

```ts
const list = info?.permissions;
const known = Array.isArray(list);
```

A server that predates permissions sends no list at all, and nothing is
filtered against it. A server that sends `[]` is saying you have nothing, and
everything is filtered.

This one bit me. `#[serde(default)]` on a `Vec<String>` turns both into the
same empty vector. So a modern server telling a guest "you have nothing"
read as "this server is too old to say", and every tab showed. The field has
to be an `Option` for the distinction to survive the wire.

## The tab filter uses `has`, the controls use `can`

```ts
const can = (permission: string) =>
  !known || permissions.has(permission) || !serverKnows.has(permission);
```

`can` lets a permission through when the server's own catalogue has never
heard of it. So a feature an older server lacks isn't blocked by a permission
that server has never known about.

The tab filter uses `has` instead, whose own comment says what it is for:

```ts
/** False unless the server actually said so. For "is this a guest". */
```

So the rail only shows a tab the server would honour.

## The tab you ask for is a request

```ts
/**
 * `tab` is a request, not an instruction. Which tabs exist depends on
 * permissions, so an unknown value drops back to overview.
 */
```

The modal is opened by an event carrying a tab name, from anywhere in the
app. Permissions arrive with the server details, so the first render can be
missing them, and a tab that was valid a moment ago can stop being valid.
The fallback is keyed on the tab values rather than the array, because the
array is rebuilt every render.

## The size is the widest page's, not the first one's

```ts
/* 1040x700 was chosen for a column of fields and then inherited by the role
   editor, which is a table of every role against every permission. Measured on
   a 1600x1000 screen: 2222px of content in a 618px window, with 280px of
   desktop going spare on either side. The widest thing in here decides the
   size, so these are its numbers now. */
```

1320×860, with a measurement attached. Both dimensions give way to the
viewport before they clip, so those numbers are a ceiling.

## The media worker line is absent, not dashed

```ts
/* Absent, not dashed, when there is no worker to ask.
   A server without one is a normal deployment, and a
   permanent "—" would read as something being broken. */
```

The SFU line does show a dash when its version is unknown, because every
Gryt server has an SFU. A media worker is optional, so a row for one that
doesn't exist would be a permanent complaint about a working install.
