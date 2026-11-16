# The Discord import

`DiscordImportDialog.tsx`, `DiscordImportCard.tsx`, `DiscordImportReceipt.tsx`
and `utils/discordImport.ts`. Ported as `discord_import.rs` in Core and in
the desktop crate: the three steps, the card's five states and the receipt.
Reading the package and running the import aren't ported.

## How it works in Gryt

Gryt never logs in to Discord. You ask Discord for your data, it emails a
.zip a few days later, and you drop it on the dialog. The dialog lists the
DMs in it, the most-used first, and you pick the one that matches the Gryt
DM you're in. Only your side is in your package, so the other person adds
theirs from their own.

Files go in two passes. They download to this computer first, a few at a
time, because Discord's file links stop working soon after the email. Then
they go up to the server encrypted. The links' deadline comes from the `ex`
in them. Once it's passed, the confirm step shows it in red and the button
says "Import messages".

The import runs as `runDiscordImport` in `@gryt/core` and sends each message
through the DM's MLS group.

## Start import can do nothing at all

`useDiscordImport.start` returns straight away when there's no MLS source:

```ts
if (!host || !conversationId || !peer || !source) return;
```

`source` is `useMlsSource(viewingHost)`, which is null for a server that
hasn't set up MLS for this device yet. The dialog's Start button calls
`onStart(plan)` and then closes. So on such a server you read three steps,
press Start, the dialog goes away and no card appears. The "Import from
Discord" row in the DM panel is always enabled, so nothing warns you
beforehand either. From reading the code, not from a run.

## The receipt talks about browsers in the desktop app

The card explains missing files with `whyMissing`, which checks
`isElectron()`. The desktop app says "Discord didn't hand them over", and
only a browser gets the line about PDFs and zips needing the desktop app.

The receipt's "Couldn't be downloaded" section doesn't check:

> Discord didn't hand these over. In a browser, PDFs, zips and similar need
> the Gryt desktop app. Otherwise, a newer package from Discord can have
> working links.

The desktop app shows that line as it is.

## What the port left out

- Reading the package. It's a zip, and the files in it need deflate. That's
  a new dependency or a decoder of our own, so it's waiting on a decision.
  The drop zone says the reader isn't ported.
- The import itself, which sends into the DM's MLS group. The DM section is
  blocked on MLS, so Start says it isn't ported.
- The search field filters, but the DMs come from a debug verb:
  `node scripts/gq.mjs discord dms|next|job <state>|receipt`.
- Dates are in UTC and in en-US words. Gryt uses the system locale and
  timezone, and the port has neither yet.
- The bar's shine animation while it runs.
