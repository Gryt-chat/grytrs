# `@gryt/core`'s source is not in a fresh worktree

Found 2026-11-09, porting `links/preview.ts` and `links/providers.ts`.

## What happens

`packages/core` is a submodule of the superproject, and in a worktree made with
`git worktree add` it is an empty directory. `git -C packages/core ls-tree
origin/main` answers from the **superproject's** git, so it prints `./` and
exits 0. Nothing says the submodule is missing.

```
$ cd .claude/worktrees/<task>/packages/core
$ git ls-tree -r --name-only origin/main
./
$ git remote -v
origin  https://github.com/Gryt-chat/gryt.git   (fetch)
```

That remote is the superproject's. The directory looks like a checkout and
answers like one.

## Why it matters more than it looks

`@gryt/core` is where the logic the client and the phone share lives, which is
exactly the code worth porting rather than re-deriving. In one afternoon it
held the link card rule, the seventy-six providers, the preview shape and the
failure wording. A port written without it would have guessed all four.

The shared checkout at `Desktop/gryt/packages` has no `core` directory at all,
so the usual fallback of reading from there does not help either.

## What to do

Either initialise it in the worktree:

```bash
git submodule update --init packages/core
```

or clone it somewhere read-only, which is what this port did:

```bash
git clone --depth 1 https://github.com/Gryt-chat/core.git <scratch>/core-src
```

`scripts/providers.mjs` takes `CORE=<that checkout>` for exactly this reason.
It is a generator rather than a copy so the brand colours cannot drift; it
needs the source present to run.

SSH over `git@github-gryt:` was refused here and HTTPS worked, so the clone
line above uses HTTPS.
