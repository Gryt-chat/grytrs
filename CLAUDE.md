# client-rs

No code comments, doc comments included. Name things well instead.

The one exception is a one-line note on a trap: something that looks wrong and isn't, or a constraint from outside. Never history, narration or "as the TS version does". Explanations go in the PR body or the task.

`node scripts/check-comments.mjs` fails on doc comments and multi-line comments. Run it before you commit.

`crates/gryt-bot/src` is the public bot SDK, so its public items get a one-line `///` doc. Still one line, and still no narration.

What goes in `gryt-core`, `gryt-session` and an app crate is in docs/CORE.md. `scripts/check-core-deps.sh` fails if core, session or ffi pull in a UI crate.

## This repo is public

Code, commit messages, PR titles and bodies, and branch names are all public.

- Commit as `Sivert <316918682+grytchat@users.noreply.github.com>`. Check `git config user.email` before your first commit in a new clone or worktree.
- No machine paths, hostnames, IPs, LAN or Tailscale addresses, and nothing about where Gryt runs. Scripts read env vars or paths next to this checkout, like `../gryt`.
- No real people's names, accounts or numbers from production. Sample users get made-up names.
- No employer or client names.
- Keep the `Co-Authored-By` trailer on every commit.
