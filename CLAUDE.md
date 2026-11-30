# client-rs

No code comments, doc comments included. Name things well instead.

The one exception is a one-line note on a trap: something that looks wrong and isn't, or a constraint from outside. Never history, narration or "as the TS version does". Explanations go in the PR body or the task.

`node scripts/check-comments.mjs` fails on doc comments and multi-line comments. Run it before you commit.

What goes in `gryt-core`, `gryt-session` and an app crate is in CORE.md. `scripts/check-core-deps.sh` fails if core, session or ffi pull in a UI crate.
