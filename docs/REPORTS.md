# The reports service in Rust

`crates/gryt-reports`, a library and a `gryt-reports` binary, ported from `packages/reports`
(TypeScript, about 5,000 lines without tests) slice by slice, like the SFU in `SFU.md`.

## What it does

It's the inbox for bug reports and feedback sent from inside the apps. `POST /v1/reports` takes
a JSON report from anyone on the internet, so it's review-required: it parses whatever strangers
send and stores their IP addresses. A report is checked in this order: the browser `Origin`,
the body size, the app id and key (`X-Gryt-App`, `X-Gryt-App-Key`), an optional identity
assertion (`X-Gryt-Identity`, an ES256 JWT with the key in its header, bound to the body), the
JSON, then the report's own fields. Then come bans (by IP, install id, identity thumbprint or
app) and rate limits (a minimum gap, and per-minute, per-hour and per-day counters), all kept
in SQLite so a restart clears nothing. Bad fields are cut down or dropped rather than refused.

Everything lives in `reports.db` in `DATA_DIR`: reports, bans, rate events, seen assertion ids,
deletions, admins, the waitlist, unknown app ids and digest runs. There are no attachments and
nothing else on disk.

Around that sit the admin inbox (a token or OIDC sign-in, a JSON API, a dashboard and plain
HTML pages, bans and people), triage by a model (Anthropic or Ollama) that can auto-ban noise
and file Vikunja tasks, notifications to Discord or a Gryt webhook, a weekly digest by mail,
the Gryt Cloud waitlist, unknown app ids for the game list, TestFlight feedback polling, and an
MCP server (`mcp/reports-mcp.ts`) that reads the admin API.

## What has to stay the same

- **The answers.** Status, body and headers for every request, good or hostile.
- **The database.** The schema text is the TS service's byte for byte (`schema.sql`,
  `migrate.sql`), and the same requests write the same rows with the same storage types, so
  either service can run on a database the other made.
- **JavaScript's rules wherever they change the result.** Strings are UTF-16 (lengths, cuts and
  lone surrogates), numbers are doubles printed the JS way, object keys keep V8's order, and
  request headers are read as Node hands them over: latin1, with duplicates joined by `, `
  except the ones Node keeps first. The assertion is checked the way jose's `jwtVerify` with
  `EmbeddedJWK` checks it under Node's WebCrypto, down to Node's loose reading of JWK
  coordinates.
- **The TS bugs.** Copied, filed and named in a comment where the code is.

## How it's checked

`scripts/reports-parity/run.sh` starts the TS service and the Rust one on fresh data dirs,
seeds the same bans in both, and sends both the same 100-odd raw HTTP requests from
`drive.mjs`: valid and full reports, broken and deep JSON, invalid UTF-8, wrong content types,
gzip, bodies over the limit, bad and duplicated app headers, origins, bad hosts, forwarded
headers that spoof the address, rate limits, bans, and identity assertions that are valid,
replayed, expired, signed over another body, high-S, or carry odd keys. It compares status,
headers and body (report ids and times masked), then every row of every table with its storage
type. Two things aren't compared: `date`, `connection` and `keep-alive`, which are transport,
and the `content-length: 0` hyper adds to its own 400 for a request it can't parse.

## Slices

1. The public POST path: `/v1/reports`, `/` and `/healthz`, `OPTIONS` and CORS, 404 and 500,
   the database schema and migrations, the hourly prune of rate events and the scrub of old
   identifiers. **Done**, 0 diffs.
2. `/v1/unknown-apps` (POST from the desktop app, GET with its own token). **Done**, 0 diffs.
3. The admin JSON API under `/admin/api` with the admin token, and bans. This is what the
   reports MCP reads. **Done**, 0 diffs. The pages, task filing and the digest still answer 404.
4. Admin sign-in through OIDC (**done**, 0 diffs against a fake realm; the id token check covers
   the RSA algorithms only, so a realm signing with ES256 or EdDSA still needs TS), the plain
   HTML pages (**done**, byte for byte, 0 diffs) and the dashboard's static files (**done**, 0
   diffs).
5. Notifications (Discord and Gryt webhooks), triage (Anthropic and Ollama over plain HTTPS
   through gryt_core's client, with the noise auto-ban), task drafting and filing on Vikunja.
   **Done**, 0 diffs against fakes for each service.
6. TestFlight feedback polling (an ES256 token on ring). **Done**, 0 diffs against a fake App
   Store Connect. `REPORTS_ASC_API_URL` is the one setting TS doesn't have: it points a test at
   the fake, and the TS side is pointed there by a preload.
7. The weekly digest and the waitlist, with their mail. Mail goes through `lettre` (SMTP, rustls,
   no native-tls). **Done**, 0 diffs against an SMTP sink, comparing the AUTH login, the
   envelope and the decoded messages. Not covered: STARTTLS and implicit TLS (the sink offers
   neither), and addresses lettre refuses (a non-ASCII local part, an empty domain label), which
   join the waitlist but get no welcome mail where nodemailer would send one.

`scripts/reports-parity/run-services.sh <mode> <reports checkout> <binary> <scratch> <base port>`
runs slices 5 to 7: modes `notify`, `triage`, `triage-ollama`, `triage-ollama-think`, `task`,
`task-ollama`, `task-noboard`, `testflight`, `digest` and `waitlist`. Each side gets its own
`fake-services.mjs` (Discord, Gryt, Anthropic, Ollama, Vikunja, App Store Connect and an SMTP
sink), and `drive-services.mjs` diffs the requests the fakes saw, the mail, the answers and the
rows.

The reports MCP server (`mcp/reports-mcp.ts`) stays Node: it only reads the admin API.
