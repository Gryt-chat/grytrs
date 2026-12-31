# gryt-bot

Write a bot for a [Gryt](https://gryt.chat) server in Rust.

A bot joins a server the way a person's app does. It shows up in the member list, and
an admin decides what its role lets it do. There's no bot account type and nothing that
gets around roles. This crate handles the sign-in, the commands, and the calls a bot
makes once it's in.

It has the same calls as the TypeScript SDK, `@gryt/bot`, under Rust names: `startThread`
is `start_thread`, `serverInfo` is `server_info()`, and so on. The full guide is at
[docs.gryt.chat/docs/build/bots](https://docs.gryt.chat/docs/build/bots).

## Add it

The crate isn't on crates.io yet. Add it from git, along with tokio:

```toml
[dependencies]
gryt-bot = { git = "https://github.com/Gryt-chat/grytrs" }
tokio = { version = "1", features = ["macros", "rt-multi-thread", "signal"] }
```

Pin a `rev` if you don't want every `cargo update` to pull the newest commit.

## A bot

```rust,no_run
use gryt_bot::{CommandOptions, Event, GrytBot, GrytBotOptions};

#[tokio::main]
async fn main() {
    let bot = GrytBot::new(GrytBotOptions {
        host: "chat.example.com".into(),
        nickname: Some("Pingbot".into()),
        wants: vec!["read_messages".into(), "send_messages".into()],
        description: Some("Answers !ping".into()),
        ..Default::default()
    });

    bot.command(
        "ping",
        |ctx| async move { ctx.reply("pong").await },
        CommandOptions { description: Some("Check I'm alive".into()), requires: vec!["send_messages".into()] },
    );

    let mut events = bot.events();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Waiting(message) => println!("{message}"),
                Event::Ready(info) => println!("Joined {}", info.name),
                Event::Error(err) => eprintln!("{err}"),
                _ => {}
            }
        }
    });

    let starting = bot.clone();
    tokio::spawn(async move { let _ = starting.start().await; });
    let _ = tokio::signal::ctrl_c().await;
    bot.stop();
}
```

The first time it runs, the bot waits at the door. An admin lets it in under
**Server settings → Bots** and the bot carries on without a restart. `start()` returns
once the server says the bot is in, so on a first run it can wait a long time. That's
why it's spawned above rather than awaited.

`wants` is what the admin sees in that request. Ask for what the bot uses and nothing
more. The admin can untick any of it, and what the first run asked for is fixed from
then on.

## Commands

`bot.command(name, handler, options)` registers a command. Names aren't case-sensitive
and the default prefix is `!`. Set `prefix: Some(String::new())` to turn the router off.

The handler gets a `CommandContext` with the `message`, the text after the command word
in `rest`, and `rest` split on whitespace in `args`. `ctx.reply(text)` answers in the
same channel and `ctx.react(emoji)` reacts to the message.

`requires` lists the permissions the bot needs for the command. A command the bot can't
run isn't listed by the built-in `!help`. Set `help_command: false` to drop `!help`.

## Permissions

`bot.can("add_reactions")` says whether the bot holds a permission here. It's false
until the bot is in. `bot.permissions()` lists everything it holds.

Calls that need a permission check it before they send anything. If the bot doesn't
hold it, you get an `Error` that names the permission and what the bot does hold.
Refusals from the server come back as `Error` too, with the server's code in `code`.

## Events

`bot.events()` hands you a channel of `Event`s: `Ready`, `Message`, `Members`,
`Channels`, `Error`, `Waiting` and `Disconnected`. Each call to `events()` gets its own
channel, so you can have more than one listener. The bot's own messages don't come
through as `Message`, and commands never fire for them.

## Identity

The server works out the bot's id from its key. Keep the key file and the bot keeps its
id, role and history. Lose it and the server sees a stranger.

By default the key is written to `./gryt-bot-identity.json` on the first run. Set
`identity_path` to put it somewhere else, like a volume in a container. On Unix only the
file's owner can read it. `load_identity` and `create_identity` are there
if you'd rather keep the key yourself and pass it in as `identity`.

## When the host differs

The bot only signs in to a server whose sign-in challenge names the host it dialled.
If a proxy in between makes the server name a different host, set `expected_host` to
that name.

## History

`bot.history(channel_id, Page::default())` returns the newest page of a channel, oldest
message first. To go further back, pass the oldest message's `created_at` as `before`
and its `message_id` as `before_message_id`, and keep going while `has_more` is true.
`bot.thread(channel_id, thread_id, page)` pages through a thread the same way, and
`bot.search(...)` searches the channels the bot can read.

## Anything else

`bot.raw_events()` gives you every socket event as a name and JSON, and
`bot.emit_raw(event, payload)` sends one. Fields this crate doesn't name aren't promised
to stay.

## Licence

PolyForm Noncommercial 1.0.0, like the rest of this repository. See `LICENSE` at the
repository root.
