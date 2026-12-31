# Support bot

A Gryt bot you can copy, change and run. It answers questions from `faq.json` and
waves at people when they join.

It doesn't do much on purpose. It's here to show what to ask for, what to do when an
admin says no, and where to keep the key.

## Run it

```bash
cp .env.example .env      # set GRYT_HOST
docker compose up -d
docker compose logs -f
```

The first launch prints this and waits:

```text
[gryt] This bot is waiting to be approved by a server admin.
[gryt] An admin can let me in: Server settings → Bots.
```

**Leave it running.** An admin opens **Server settings → Bots** and sees it asking for
*read messages*, *send messages* and *add reactions*. They untick anything they'd
rather it didn't have and let it in. The bot picks up the approval without a restart.

Then say `!faq` in a channel.

### Without Docker

From the repository root:

```bash
GRYT_HOST=chat.example.com cargo run -p gryt-bot --example support-bot
```

## Make it yours

| Change | Where |
|---|---|
| The answers | `faq.json`, then rebuild. It's compiled in. |
| The commands | `bot.command(...)` in `main.rs` |
| What it asks for | `wants` in `main.rs` |
| What it's called | `GRYT_NICKNAME`, until an admin renames it |

To move it out of this repository, make a new crate with `gryt-bot` as a git
dependency (see the crate's README), copy `main.rs` and `faq.json` into its `src/`,
and add `serde_json` and tokio with the `macros`, `rt-multi-thread` and `signal`
features.

## Two things to get right

**Keep the identity file.** The server works out the bot's id from the key in
`gryt-bot-identity.json`. The compose file puts it on a volume. Without one, every
restart is a stranger knocking again, with none of the permissions the last one got.

**Ask for the least that works.** `wants` is the list an admin sees, and they have to
decide on every permission in it. They can untick any of them, and you find out at
runtime. So check `bot.can()` before doing anything that needs a permission, the way
the wave does.

## What it can't do

It can't ask for more later. The server records what a bot asks for the first time it
turns up and never rewrites it. A later run asking for more gets the answer to the
first request, and it can't change its own name either. That protects the server if
somebody takes over the bot's image. If a bot really needs more, an admin makes a new
registration.
