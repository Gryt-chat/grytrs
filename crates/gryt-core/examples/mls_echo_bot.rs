use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gryt_core::dm_archive::{self, Content};
use gryt_core::identity::Identity;
use gryt_core::member_keys::{self, PinnedPeople};
use gryt_core::mls_driver::{Decrypted, Driver, Flight, LogEntry, MlsEvents, WelcomeDelivery, Wire};
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport::{self, MlsChannels};
use tokio::sync::mpsc;

struct Inbox(mpsc::UnboundedSender<Decrypted>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        let _ = self.0.send(m);
    }
}

async fn retry(driver: &mut Driver, held: &mut Vec<WelcomeDelivery>, people: &PinnedPeople) {
    let known = |w: &WelcomeDelivery| w.conversation_id.as_ref().is_some_and(|c| people.members.lock().unwrap().contains_key(c));
    let (ready, waiting): (Vec<_>, Vec<_>) = std::mem::take(held).into_iter().partition(known);
    *held = waiting;
    for w in ready {
        if let Err(e) = driver.handle_welcome(w).await {
            println!("error    held welcome: {e}");
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let host = std::env::args().nth(1).expect("host:port");
    // ECHO_ASK sends its words to every member once, or to ECHO_TO. ECHO_ACCEPT takes messages from friends only and says yes to requests after that many seconds.
    let (name, ask) = (std::env::var("ECHO_NAME").unwrap_or("Echo".into()), std::env::var("ECHO_ASK").ok());
    let only = std::env::var("ECHO_TO").ok();
    let accept: Option<u64> = std::env::var("ECHO_ACCEPT").ok().and_then(|s| s.parse().ok());
    // ECHO_STATE keeps the account and ECHO_MLS the device and its groups between runs; ECHO_HELLO sends once into each DM.
    let (identity, seed) = match std::env::var("ECHO_STATE").ok().and_then(|p| std::fs::read(p).ok().filter(|b| b.len() == 64)) {
        Some(b) => (Identity::from_secret(&b[..32], gryt_core::identity::SELF_ISSUER).unwrap(), <[u8; 32]>::try_from(&b[32..]).unwrap()),
        None => {
            let (i, s) = (Identity::generate(), gryt_core::seed::generate_seed());
            if let Ok(p) = std::env::var("ECHO_STATE") {
                std::fs::write(p, [i.secret_bytes(), s].concat()).unwrap();
            }
            (i, s)
        }
    };
    let server_pins = Arc::new(Mutex::new(gryt_core::server_pins::Pins::default()));
    let mut session = Session::new(identity, name.as_str(), host.clone()).with_seed(seed).with_pins(server_pins);
    let everyone = gryt_core::contact_prefs::Prefs { messages: gryt_core::contact_prefs::Rule::Everyone, calls: gryt_core::contact_prefs::Rule::Everyone };
    if accept.is_none() {
        let _ = session.apply(Command::SetContactPrefs(everyone));
    }
    let (commands_tx, mut commands) = mpsc::unbounded_channel();
    let (requests_tx, mut requests) = mpsc::unbounded_channel();
    let (pushes, mut pushed) = mpsc::unbounded_channel::<transport::Push>();
    let (events_tx, mut events) = mpsc::unbounded_channel::<(Event, Option<(String, String)>)>();
    let wire = Wire::new(requests_tx);

    let bot = tokio::spawn(async move {
        let (scope, me) = loop {
            if let Some((_, Some(who))) = events.recv().await {
                break who;
            }
        };
        println!("echo     {me}  (scope {scope})");
        let identity = gryt_core::seed::local_identity(&seed, &scope).unwrap();
        member_keys::publish(&wire, &identity, &seed, &scope, &member_keys::OwnMemberId { id: me.clone(), prev: None }, "Echo bot", 1_790_000_000).await.unwrap();
        let pins = Arc::new(Mutex::new(gryt_core::peer_pins::Pins::new()));
        let people = Arc::new(PinnedPeople {
            pins: pins.clone(),
            scope: scope.clone(),
            me: me.clone(),
            own_person_key: gryt_core::person_key::derive(&seed, &scope).unwrap().public_key,
            require_proof: false,
            members: Mutex::new(HashMap::new()),
            seen: Mutex::new(Default::default()),
            save_seen: None,
        });
        let (inbox_tx, mut inbox) = mpsc::unbounded_channel();
        let mls_file = std::env::var("ECHO_MLS").ok();
        let sealed = mls_file.as_ref().and_then(|p| std::fs::read(p).ok());
        let save_to = mls_file.clone();
        let save = move |b: Vec<u8>| {
            if let Some(p) = &save_to {
                let _ = std::fs::write(p, b);
            }
        };
        let mut driver = Driver::open(sealed.as_deref(), seed, &scope, "Echo bot", &me, wire, people.clone(), Box::new(Inbox(inbox_tx)), Box::new(save)).unwrap();
        let (mut hello, adds) = (std::env::var("ECHO_HELLO").is_ok(), std::env::var("ECHO_ADDS").is_ok());
        // Back from ECHO_MLS, the pins come before the catch-up, or a device that joined meanwhile isn't trusted.
        let (mut restored, mut members_seen) = (sealed.is_some(), false);
        if restored {
            let _ = commands_tx.send(Command::FetchMembers);
        }
        driver.start().await.unwrap();
        let _ = commands_tx.send(Command::ListDirectMessages);
        let mut held: Vec<WelcomeDelivery> = Vec::new();
        let mut asked = std::collections::HashSet::new();
        loop {
            tokio::select! {
                Some((e, _)) = events.recv() => match e {
                    Event::Members(list) => {
                        member_keys::evaluate(&mut pins.lock().unwrap(), &scope, None, None, &list, Some(&me), 1);
                        for m in list.iter().filter(|m| ask.is_some() && m.server_user_id != me && only.as_ref().is_none_or(|o| *o == m.nickname)) {
                            if asked.insert(m.server_user_id.clone()) {
                                let _ = commands_tx.send(Command::OpenDirectMessage { target_server_user_id: m.server_user_id.clone() });
                            }
                        }
                        if restored && !members_seen {
                            members_seen = true;
                            let _ = commands_tx.send(Command::ListDirectMessages);
                        }
                    }
                    Event::DirectMessages { conversations, .. } => {
                        for c in &conversations {
                            people.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
                        }
                        retry(&mut driver, &mut held, &people).await;
                        if restored && members_seen {
                            restored = false;
                            match driver.start().await {
                                Ok(()) => println!("caught up"),
                                Err(e) => println!("error    catch-up: {}", e.message),
                            }
                        }
                        if hello && !conversations.is_empty() {
                            hello = false;
                            for c in conversations {
                                let Some(peer) = c.members.iter().map(|m| m.server_user_id.clone()).find(|u| u != &me) else { continue };
                                let content = Content::Message { id: format!("hello-{}", c.conversation_id), text: "hallo fra ny enhet".into(), reply_to: None, attachments: None };
                                let mut f = Flight::for_content(&c.conversation_id, &peer, &content, Some("Echo"), &[]);
                                match driver.fly(&mut f).await {
                                    Ok(seq) => println!("hello    seq {seq}"),
                                    Err(e) => println!("error    hello: {}", e.message),
                                }
                            }
                        }
                    }
                    Event::MessageRequests(list) => {
                        for c in list {
                            println!("request  from {}", gryt_core::dm::conversation_title(&c));
                            people.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
                            let (commands, wait) = (commands_tx.clone(), std::time::Duration::from_secs(accept.unwrap_or(0)));
                            tokio::spawn(async move {
                                tokio::time::sleep(wait).await;
                                let _ = commands.send(Command::AnswerMessageRequest { conversation_id: c.conversation_id, accept: true });
                            });
                        }
                        retry(&mut driver, &mut held, &people).await;
                    }
                    Event::DirectOpened(c) => {
                        people.members.lock().unwrap().insert(c.conversation_id.clone(), c.members.iter().map(|m| m.server_user_id.clone()).collect());
                        if let (Some(text), Some("first"), Some(to)) = (&ask, c.request.as_deref(), &c.other) {
                            let content = Content::Message { id: format!("ask-{}", c.conversation_id), text: text.clone(), reply_to: None, attachments: None };
                            let sent = driver.fly(&mut Flight::for_content(&c.conversation_id, &to.server_user_id, &content, Some(&name), &[])).await;
                            println!("asked    {}: {:?}", to.nickname, sent.map_err(|e| e.message));
                        }
                        // The server lists a DM to the other side only once it has a message.
                        retry(&mut driver, &mut held, &people).await;
                    }
                    _ => {}
                },
                Some(p) = pushed.recv() => {
                    let v = p.data.first().cloned().unwrap_or_default();
                    let r = match p.name.as_str() {
                        "mls:welcome" => {
                            let w = WelcomeDelivery::read(&v, &p.binary).unwrap();
                            if w.conversation_id.as_ref().is_some_and(|c| !people.members.lock().unwrap().contains_key(c)) {
                                held.push(w);
                                let _ = commands_tx.send(Command::ListDirectMessages);
                                Ok(())
                            } else {
                                driver.handle_welcome(w).await.map_err(|e| e.to_string())
                            }
                        }
                        "mls:message" => driver.handle_message(LogEntry::read(&v, &p.binary).unwrap()).await.map_err(|e| e.to_string()),
                        "mls:devices:changed" => driver.handle_devices_changed(v["serverUserId"].as_str().unwrap_or_default()).await.map_err(|e| e.message),
                        // ECHO_ADDS answers a device that asks to be let in, as the desktop app does.
                        "mls:add:requested" if adds => {
                            let s = |k: &str| v[k].as_str().unwrap_or_default();
                            driver.handle_add_request(s("conversationId"), s("serverUserId"), s("deviceId")).await.map_err(|e| e.message)
                        }
                        _ => Ok(()),
                    };
                    if let Err(e) = r { println!("error    {}: {e}", p.name); }
                }
                _ = tokio::time::sleep_until(driver.next_due().map_or_else(|| tokio::time::Instant::now() + std::time::Duration::from_secs(3600), Into::into)) => {
                    driver.run_due().await;
                }
                Some(m) = inbox.recv() => {
                    let dm_archive::Read::Content(Content::Message { id, text, .. }) = dm_archive::read(&m.plaintext) else { continue };
                    println!("got      {text:?} from {}", m.sender_server_user_id);
                    // An answer would accept the request by itself.
                    if accept.is_some() {
                        continue;
                    }
                    let liked = Content::Reaction { id: id.clone(), emoji: "👍".into(), add: true };
                    let reply = Content::Message { id: format!("echo-{}", m.seq), text: format!("echo: {text}"), reply_to: Some(id), attachments: None };
                    for content in [liked, reply] {
                        let mut f = Flight::for_content(&m.conversation_id, &m.sender_server_user_id, &content, Some("Echo"), &[]);
                        match driver.fly(&mut f).await {
                            Ok(seq) => println!("sent     {} seq {seq}", content.id()),
                            Err(e) => println!("error    send: {}", e.message),
                        }
                    }
                }
            }
        }
    });

    let _ = transport::run_with_mls(&host, false, &mut session, &mut commands, Some(MlsChannels { requests: &mut requests, pushes }), |s, e| {
        let who = (e == Event::Ready).then(|| (s.identity_scope(), s.server_user_id().unwrap_or_default()));
        let _ = events_tx.send((e, who));
        !bot.is_finished()
    })
    .await;
}
