# The dev server restarts itself the first time a link preview is fetched

Found 2026-11-09, wiring `GET /api/link-preview` into the Rust client.

## What happens

`yarn dev` runs `node --watch src/index.ts`. The watcher watches everything the
process loads, `node_modules` included. The link-preview route fetches the
page with undici, and undici writes its llhttp WebAssembly out on first use:

```
Change detected in '…/node_modules/undici/lib/llhttp/llhttp_simd-wasm.js'
Restarting 'src/index.ts --dev'
Failed running 'src/index.ts --dev'. Waiting for file changes before restarting...
```

The restart then failed, because the old process still held :5099. The server
stayed down until it was started again by hand, and the request that triggered
it never answered — `curl` reported `HTTP 000`.

## Why it is worth writing down

It only happens once per `node_modules` install, so it looks like a one-off
and gets dismissed. It is not random: the first link preview after `yarn
install` takes the server down, and link previews are exactly what somebody is
testing when they hit it.

It cost about ten minutes here, mostly spent believing the endpoint was broken
rather than the process gone.

## What would fix it

`--watch-path=src` on the dev script, or `--watch-preserve-output` plus an
ignore for `node_modules`. Node's `--watch` watches loaded files by default
and `--watch-path` narrows it to the source tree, which is all the dev loop
wants watched anyway.

Not fixed here: this is `packages/server`'s `package.json`, and this POC does
not change Gryt.
