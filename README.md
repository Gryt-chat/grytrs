# client-rs

> [!CAUTION]
> **This is not a safe release.** Don't use it for anything you need to keep private or working.
>
> Claude wrote all of it. Sivert decided what to build and tested it by hand, but nobody has read the code line by line. Most of it was written with Claude Opus 5.5 on Extra effort. Some commits used Opus 5 (109 commits) and Sonnet 5.5 (76 commits). Every commit names its model in the `Co-Authored-By` line, so `git log` shows which wrote what.
>
> The port took 33 days, from 8 November to 11 December 2026. That's about 1,800 commits and 252,000 lines of Rust.
>
> - Nobody has done a security review. That includes the code that makes and stores your keys, signs you in and encrypts your messages. We don't know how much of it is insecure, so assume some of it is.
> - There are 2,147 automated tests, and most of them cover the shared core. The desktop app is 103,000 lines with 257 tests, so most of the UI has only been tried by hand. The add-on and plugin crates have no tests at all.
> - This repo also has Rust ports of the server, the SFU, push, reports and the image worker. Gryt doesn't run any of them. Don't put them on the internet.
>
> The TypeScript client is still the one Gryt ships. If you try this one anyway, please report what breaks. There's more in Gryt's [AI policy](https://docs.gryt.chat/docs/about/ai).

Planning and prototype for a native Rust Gryt client: GPUI on desktop, a shared Rust core, native UI on phones.

## Comments

No code comments by default, doc comments included. A one-line trap note, `// SAFETY:` and licence notices stay.
`node scripts/check-comments.mjs` fails on anything else; run it before committing (there is no CI).
