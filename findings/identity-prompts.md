# Identity prompts

`MainIdentity.tsx` with `lib/mainIdentity.ts`, `identityClaimPrompt.tsx`,
`keyResetDialog.tsx` and `saveWordsDialog.tsx`. Ported as
`identity_prompts.rs` in Core and in the desktop crate.

## MainIdentity draws nothing

It keeps this device's name, picture and frame in step with the first server
in the sidebar, so servers you join next get the same. A video avatar isn't
copied, and a picture is fetched once per `host:fileId`. Ported as
`main_identity_changes` with tests. The port has no stored profile to write
into. The name comes from `--nickname` at launch, so nothing applies it yet.

## The claim question

Asked per server when you're signed in and this device was a guest there
before. Saying yes tells the server the guest was you, so the question stays
on the device until you answer. "Ask me later" holds for this launch only.
The date is written in en-GB on purpose, "6 November", with the year only
when it isn't this one.

## The key-reset dialog

A device asked to replace your key on a server, and this device holds the
current key, so it's the one that can stop it. Two things differ from the
claim prompt next to it:

- It names the server by its address: "On 127.0.0.1:5099, a device asked to
  replace your key." The claim prompt uses the server's name. On a public
  server the address reads fine. On a home server it's an IP and a port,
  and this dialog asks you to stop something on that one server.
- The date is `toLocaleDateString()`, so it follows the system locale. On a
  Norwegian machine the English sentence carries "16.11.2026". The claim
  prompt's comment says it writes dates in English to match the sentence.

Closing the dialog with Escape or the backdrop does what "It was me" does.
It marks this reset as seen for the session, and the reset goes ahead. It
asks again on the next launch, because `seen` isn't stored. From reading the
code.

## The 24 words

On the device that made your key, once you're signed in. The first screen
explains that only your devices can open your DMs and asks you to save the
words. "Remind me tomorrow", Escape and the backdrop all snooze it a day.
The words screen is `RecoveryWordsPanel` from settings.

## What the port left out

The port has no account sign-in, no MLS and no account key. So "Yes" and
"No" on the claim, "It wasn't me, stop it" on the reset, and "Save my 24
words" all say they aren't ported. "It was me", "Ask me later", "Remind me
tomorrow", Copy and Hide work. The words panel's file and scannable code are
the settings row's. Debug: `node scripts/gq.mjs identity claim|reset|words [shown]|off`.
