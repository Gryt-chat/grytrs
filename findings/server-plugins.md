# Server plugins and plugin panels

`ServerPluginsModal.tsx` with `pluginCapabilityWording.ts`, the
announced-plugin parsing in `registerServerSocketEvents.ts`, and
`PluginPanels.tsx` with `pluginPanels.ts` and `readPanel`. Ported as
`server_plugins.rs` in Core and in the desktop crate.

## What a server runs

`server:details` carries `server_info.plugins`: id, name, author,
description, homepage and capabilities for every plugin, with no version.
The dev server sends an empty list from `announcedPlugins()`, and the dialog
says "This server has not named any plugins." The same line covers a server
too old to send the field, so it never claims there are none.

The client reads the list carefully. An entry with no id is skipped, a
missing name falls back to the id, and a homepage that isn't http or https
is dropped. A test feeds it `javascript:alert(1)`, and that plugin ends up
with no link.

Each capability is said in words about the person reading, like "Can kick
you, ban you, and delete your messages". One this build doesn't know is
shown with its raw name and "this Gryt is too old to say what that means",
so a newer, scarier capability still shows up.

A plugin with `messaging` talks to a copy of itself in the app. When that
copy isn't installed, the dialog says so at the top and marks the plugin
"not installed here". The port runs no client plugins, so every messaging
plugin reads as missing.

## The title is the address

The dialog is titled "What 127.0.0.1:5099 runs". It uses the host, while the
header above it shows the server's name. On a public server that's a domain
and reads fine. On a home server it's an IP and a port.

## Plugin panels

A client plugin can put a panel under the member list: a title and up to 20
rows of label and value, nothing else. `readPanel` strips control
characters, bidi overrides included, so one row can't render as another.
Titles and labels are cut at 48 UTF-16 units and values at 64. The addon's
name is always drawn under the title, and panels are ordered by addon id.

## What the port left out

- Nothing in the app opens the dialog yet. Gryt opens it from Plugins in the
  server header's menu, which the port doesn't have.
  `node scripts/gq.mjs plugins open` does it here.
- The list is read once, when the server first answers. Gryt replaces it on
  every `server:details`, so a plugin removed while you're connected drops
  off in Gryt and stays listed in the port.
- The port has no plugin host, so only `plugins panel <id> <json>` fills the
  panels. The panel heading doesn't stick to the top while scrolling, since
  GPUI has no sticky positioning.
