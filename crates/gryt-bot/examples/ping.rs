//! The smallest useful bot, as `@gryt/bot`'s examples/ping.ts. The first run knocks and waits
//! for an admin, and writes `gryt-bot-identity.json`: that file is the bot.

use gryt_bot::{CommandOptions, Event, GrytBot, GrytBotOptions};

#[tokio::main]
async fn main() {
    let env = |k: &str| std::env::var(k).ok();
    let bot = GrytBot::new(GrytBotOptions {
        host: env("GRYT_HOST").unwrap_or_else(|| "localhost:5001".into()),
        nickname: Some(env("GRYT_NICKNAME").unwrap_or_else(|| "Pingbot".into())),
        // Ask for the least that works.
        wants: vec!["read_messages".into(), "send_messages".into()],
        description: Some("Answers !ping. Not much else.".into()),
        // Set when an admin made a registration in advance; unset for knocking.
        bot_token: env("GRYT_BOT_TOKEN"),
        ..Default::default()
    });

    let needs_send = |d: &str| CommandOptions { description: Some(d.into()), requires: vec!["send_messages".into()] };
    bot.command("ping", |ctx| async move { ctx.reply("pong").await }, needs_send("Check I am alive"));
    let me = bot.clone();
    bot.command(
        "whoami",
        move |ctx| {
            let me = me.clone();
            async move {
                let role = me.server_info().map(|i| i.role).unwrap_or_default();
                let held = me.permissions().join(", ");
                let held = if held.is_empty() { "nothing".into() } else { held };
                ctx.reply(&format!("You are `{}`. I am a `{role}` and I hold: {held}.", ctx.message.sender_server_user_id)).await
            }
        },
        needs_send("What I know about you and about me"),
    );

    let mut events = bot.events();
    tokio::spawn(async move {
        while let Some(e) = events.recv().await {
            match e {
                // Every refusal arrives here, including the ones the SDK makes on the server's behalf.
                Event::Error(err) => eprintln!("[gryt] {err}"),
                Event::Waiting(message) => println!("[gryt] {message}"),
                Event::Disconnected(reason) => eprintln!("[gryt] disconnected: {reason}"),
                Event::Ready(info) => {
                    let held = info.permissions.join(", ");
                    let held = if held.is_empty() { "nothing — an admin ticked none of what I asked for".into() } else { held };
                    println!("Joined {}. I may: {held}.", info.name);
                }
                _ => {}
            }
        }
    });

    // On a first run this waits at the door, knocking every 15 seconds until an admin approves it.
    let starting = bot.clone();
    tokio::spawn(async move { let _ = starting.start().await; });
    let _ = tokio::signal::ctrl_c().await;
    bot.stop();
}
