use std::collections::BTreeMap;

use gryt_bot::{CommandOptions, Event, GrytBot, GrytBotOptions};

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.is_empty())
}

fn faq_reply(faq: &BTreeMap<String, String>, args: &[String]) -> String {
    let Some(topic) = args.first().map(|t| t.to_lowercase()) else {
        let known: Vec<String> = faq.keys().map(|t| format!("`{t}`")).collect();
        return format!("I know about: {}.\nAsk me with `!faq voice`.", known.join(", "));
    };
    match faq.get(&topic) {
        Some(answer) => answer.clone(),
        None => format!("I have nothing on `{topic}`. I do know about: {}.", faq.keys().cloned().collect::<Vec<_>>().join(", ")),
    }
}

fn is_arrival(text: Option<&str>) -> bool {
    text.is_some_and(|t| t.to_lowercase().contains("joined the server"))
}

async fn shutdown() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() {
    let faq: BTreeMap<String, String> = serde_json::from_str(include_str!("faq.json")).expect("faq.json maps a topic to an answer");

    let bot = GrytBot::new(GrytBotOptions {
        host: env("GRYT_HOST").unwrap_or_else(|| "localhost:5001".into()),
        nickname: Some(env("GRYT_NICKNAME").unwrap_or_else(|| "Support".into())),
        description: Some("Answers common questions and welcomes new members".into()),
        wants: vec!["read_messages".into(), "send_messages".into(), "add_reactions".into()],
        bot_token: env("GRYT_BOT_TOKEN"),
        expected_host: env("GRYT_EXPECTED_HOST"),
        identity_path: Some(env("GRYT_IDENTITY_PATH").unwrap_or_else(|| "./gryt-bot-identity.json".into()).into()),
        ..Default::default()
    });

    let needs_send = |d: &str| CommandOptions { description: Some(d.into()), requires: vec!["send_messages".into()] };
    let topics = faq.keys().map(|t| format!("`!faq {t}`")).collect::<Vec<_>>().join("\n");
    bot.command(
        "faq",
        move |ctx| {
            let reply = faq_reply(&faq, &ctx.args);
            async move { ctx.reply(&reply).await }
        },
        needs_send("Answer a common question"),
    );
    bot.command(
        "topics",
        move |ctx| {
            let topics = topics.clone();
            async move { ctx.reply(&topics).await }
        },
        needs_send("List what I know about"),
    );

    let mut events = bot.events();
    let me = bot.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            match event {
                Event::Message(m) if m.is_system && is_arrival(m.text.as_deref()) && me.can("add_reactions") => {
                    if let Err(err) = me.react(&m.conversation_id, &m.message_id, "👋") {
                        eprintln!("[gryt] {err}");
                    }
                }
                Event::Waiting(message) => {
                    println!("[gryt] {message}");
                    println!("[gryt] An admin can let me in: Server settings → Bots.");
                }
                Event::Ready(info) => {
                    println!("[gryt] Joined {}.", info.name);
                    let held = info.permissions.join(", ");
                    println!("[gryt] I may: {}.", if held.is_empty() { "nothing at all" } else { &held });
                    if !me.can("send_messages") {
                        eprintln!("[gryt] I cannot post here, so !faq will not answer anybody.");
                    }
                }
                Event::Error(err) => eprintln!("[gryt] {err}"),
                Event::Disconnected(why) => eprintln!("[gryt] disconnected: {why}"),
                _ => {}
            }
        }
    });

    let starting = bot.clone();
    tokio::spawn(async move {
        let _ = starting.start().await;
    });
    shutdown().await;
    bot.stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faq() -> BTreeMap<String, String> {
        serde_json::from_str(include_str!("faq.json")).unwrap()
    }

    #[test]
    fn every_topic_in_faq_json_has_an_answer() {
        assert!(faq().values().all(|a| !a.is_empty()));
    }

    #[test]
    fn faq_with_no_topic_lists_what_it_knows() {
        assert!(faq_reply(&faq(), &[]).starts_with("I know about: `backup`, `guest`"));
    }

    #[test]
    fn faq_answers_a_topic_in_any_case() {
        assert_eq!(faq_reply(&faq(), &["VOICE".into()]), faq()["voice"]);
    }

    #[test]
    fn faq_on_an_unknown_topic_says_what_it_does_know() {
        assert!(faq_reply(&faq(), &["pizza".into()]).starts_with("I have nothing on `pizza`. I do know about: backup, guest"));
    }

    #[test]
    fn only_a_join_message_counts_as_an_arrival() {
        assert!(is_arrival(Some("Robin Joined the server")));
        assert!(!is_arrival(Some("Robin left")));
        assert!(!is_arrival(None));
    }
}
