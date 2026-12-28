use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gryt_core::identity::Identity;
use gryt_core::mls::{Mls, MlsDevice};
use gryt_core::mls_driver::{Decrypted, Driver, LogEntry, MlsEvents, MlsPins, WelcomeDelivery, Wire};
use gryt_core::session::{Command, Event, Session};
use gryt_core::socketio::placeholder;
use gryt_core::transport::{self, MlsChannels, Push};
use serde_json::json;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

struct Client {
    commands: UnboundedSender<Command>,
    wire: Wire,
    pushes: UnboundedReceiver<Push>,
    events: UnboundedReceiver<Event>,
    me: String,
    scope: String,
}

async fn connect(seed: [u8; 32], name: &str) -> Client {
    connect_as(Identity::generate(), seed, name).await
}

async fn connect_as(identity: Identity, seed: [u8; 32], name: &str) -> Client {
    let host = std::env::var("GRYT_TEST_SERVER").expect("GRYT_TEST_SERVER=host:port");
    let (commands, mut commands_rx) = mpsc::unbounded_channel();
    let (requests, mut requests_rx) = mpsc::unbounded_channel();
    let (push_tx, pushes) = mpsc::unbounded_channel();
    let (event_tx, mut events) = mpsc::unbounded_channel();
    let (who_tx, mut who) = mpsc::unbounded_channel();
    let nickname = name.to_string();
    tokio::spawn(async move {
        let mut session = Session::new(identity, nickname, host.clone()).with_seed(seed).with_pins(Default::default());
        let _ = transport::run_with_mls(&host, false, &mut session, &mut commands_rx, Some(MlsChannels { requests: &mut requests_rx, pushes: push_tx }), |s, e| {
            match &e {
                Event::Ready => drop(who_tx.send(Ok((s.server_user_id().unwrap_or_default(), s.identity_scope())))),
                Event::Refused(why, _) => drop(who_tx.send(Err(why.clone()))),
                _ => {}
            }
            let _ = event_tx.send(e);
            true
        })
        .await;
    });
    let (me, scope) = who.recv().await.unwrap().unwrap_or_else(|why| panic!("{name} wasn't let in: {why}"));
    while events.try_recv().is_ok() {}
    Client { commands, wire: Wire::new(requests), pushes, events, me, scope }
}

#[derive(Default)]
struct Pins(Mutex<HashMap<[u8; 32], String>>);

impl MlsPins for Pins {
    fn person_of(&self, _: &str, key: &[u8; 32]) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn seen_on_mls(&self, _: &str) -> bool {
        false
    }
    fn mark_seen_on_mls(&self, _: &str) {}
}

#[derive(Clone, Default)]
struct Inbox(Arc<Mutex<Vec<Decrypted>>>);

impl MlsEvents for Inbox {
    fn on_message(&mut self, m: Decrypted) {
        self.0.lock().unwrap().push(m);
    }
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

async fn feed(driver: &mut Driver, client: &mut Client) {
    while let Ok(p) = tokio::time::timeout(std::time::Duration::from_millis(400), client.pushes.recv()).await {
        let Some(p) = p else { return };
        let v = p.data.first().cloned().unwrap_or_default();
        match p.name.as_str() {
            "mls:welcome" => driver.handle_welcome(WelcomeDelivery::read(&v, &p.binary).unwrap()).await.unwrap(),
            "mls:message" => driver.handle_message(LogEntry::read(&v, &p.binary).unwrap()).await.unwrap(),
            "mls:devices:changed" => driver.handle_devices_changed(v["serverUserId"].as_str().unwrap()).await.unwrap(),
            _ => {}
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn a_driver_joins_from_a_welcome_reads_messages_and_catches_up_after_a_restart() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let mut a = connect(seed_a, "Raw").await;
    let mut b = connect(seed_b, "Driver").await;
    let pins = Arc::new(Pins::default());
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key, c.me.clone());
    }

    let saved = Arc::new(Mutex::new(Vec::new()));
    let inbox = Inbox::default();
    let save = { let s = saved.clone(); Box::new(move |b: Vec<u8>| *s.lock().unwrap() = b) };
    let mut driver = Driver::open(None, seed_b, &b.scope, "Driver", &b.me, b.wire.clone(), pins.clone(), Box::new(inbox.clone()), save).unwrap();
    driver.start().await.unwrap();

    let raw = Mls::new(MlsDevice::create(&seed_a, &a.scope, "Raw", now()).unwrap(), &a.scope, |_| true);
    let device = raw.device.device_id.clone();
    let (kp, _) = raw.key_package(now()).unwrap();
    a.wire.call("mls:keypackages:publish", json!({ "deviceId": device, "keyPackages": [placeholder(0)] }), vec![kp]).await.unwrap();
    let conversation = dm(&mut a, &b).await;
    let mut group = raw.create_group(None).unwrap();
    a.wire.call("mls:group:create", json!({ "conversationId": conversation, "groupId": hex(group.group_id().as_slice()) }), vec![]).await.unwrap();
    let claim = a.wire.call("mls:keypackages:claim", json!({ "conversationId": conversation, "deviceId": device }), vec![]).await.unwrap();
    let theirs = gryt_core::socketio::bytes_of(&claim.body["keyPackages"][0]["keyPackage"], &claim.binary).unwrap().to_vec();
    let added = raw.add(&mut group, &[theirs], now()).unwrap();
    let commit = json!({ "conversationId": conversation, "deviceId": device, "commit": placeholder(0), "welcome": placeholder(1) });
    a.wire.call("mls:commit", commit, vec![added.commit, added.welcome.unwrap()]).await.unwrap();
    raw.merge(&mut group).unwrap();
    let send = |m: Vec<u8>| (json!({ "conversationId": conversation, "deviceId": device, "message": placeholder(0) }), vec![m]);
    let (p, m) = send(raw.encrypt(&mut group, b"hei fra openmls").unwrap());
    a.wire.call("mls:send", p, m).await.unwrap();

    feed(&mut driver, &mut b).await;
    assert_eq!(inbox.0.lock().unwrap().iter().map(|m| m.plaintext.clone()).collect::<Vec<_>>(), vec![b"hei fra openmls".to_vec()]);

    drop(driver);
    let (p, m) = send(raw.encrypt(&mut group, b"while you were away").unwrap());
    a.wire.call("mls:send", p, m).await.unwrap();
    while b.pushes.try_recv().is_ok() {}
    let sealed = saved.lock().unwrap().clone();
    let save = { let s = saved.clone(); Box::new(move |b: Vec<u8>| *s.lock().unwrap() = b) };
    let mut driver = Driver::open(Some(&sealed), seed_b, &b.scope, "Driver", &b.me, b.wire.clone(), pins.clone(), Box::new(inbox.clone()), save).unwrap();
    driver.start().await.unwrap();
    let got: Vec<_> = inbox.0.lock().unwrap().iter().map(|m| (m.seq, m.plaintext.clone(), m.sender_server_user_id.clone())).collect();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[1].1, b"while you were away");
    assert_eq!(got[1].2, a.me);
    assert!(got[1].0 > got[0].0);
}

async fn dm(a: &mut Client, b: &Client) -> String {
    let everyone = gryt_core::contact_prefs::Prefs { messages: gryt_core::contact_prefs::Rule::Everyone, calls: gryt_core::contact_prefs::Rule::Everyone };
    b.commands.send(Command::SetContactPrefs(everyone)).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    a.commands.send(Command::OpenDirectMessage { target_server_user_id: b.me.clone() }).unwrap();
    loop {
        if let Some(Event::DirectOpened(c)) = a.events.recv().await {
            return c.conversation_id;
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn two_drivers_open_a_dm_and_talk_both_ways() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let mut a = connect(seed_a, "Ada").await;
    let mut b = connect(seed_b, "Bo").await;
    let mut people = Vec::new();
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        let identity = gryt_core::seed::local_identity(seed, &c.scope).unwrap();
        gryt_core::member_keys::publish(&c.wire, &identity, seed, &c.scope, &gryt_core::member_keys::OwnMemberId { id: c.me.clone(), prev: None }, "Mac", 1_790_000_000).await.unwrap();
    }
    let (a_me, b_me) = (a.me.clone(), b.me.clone());
    for (seed, c, peer) in [(&seed_a, &mut a, &b_me), (&seed_b, &mut b, &a_me)] {
        let pins = Arc::new(Mutex::new(gryt_core::peer_pins::Pins::new()));
        let others_pinned = loop {
            if let Some(Event::Members(list)) = c.events.recv().await {
                gryt_core::member_keys::evaluate(&mut pins.lock().unwrap(), &c.scope, None, None, &list, Some(&c.me), 1);
                if gryt_core::peer_pins::get(&pins.lock().unwrap(), &c.scope, peer).is_some_and(|p| p.person_public_key.is_some()) {
                    break pins;
                }
            }
        };
        people.push(Arc::new(gryt_core::member_keys::PinnedPeople {
            pins: others_pinned,
            scope: c.scope.clone(),
            me: c.me.clone(),
            own_person_key: gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key,
            require_proof: false,
            members: Mutex::new(HashMap::new()),
            seen: Mutex::new(Default::default()),
            save_seen: None,
        }));
    }
    let conversation = dm(&mut a, &b).await;
    for p in &people {
        p.members.lock().unwrap().insert(conversation.clone(), vec![a.me.clone(), b.me.clone()]);
    }
    let (inbox_a, inbox_b) = (Inbox::default(), Inbox::default());
    let mut da = Driver::open(None, seed_a, &a.scope, "Ada's Mac", &a.me, a.wire.clone(), people[0].clone(), Box::new(inbox_a.clone()), Box::new(|_| {})).unwrap();
    let mut db = Driver::open(None, seed_b, &b.scope, "Bo's Mac", &b.me, b.wire.clone(), people[1].clone(), Box::new(inbox_b.clone()), Box::new(|_| {})).unwrap();
    da.start().await.unwrap();
    db.start().await.unwrap();

    da.send(&conversation, &b.me, b"hei Bo", &[]).await.unwrap();
    feed(&mut db, &mut b).await;
    assert_eq!(inbox_b.0.lock().unwrap().last().map(|m| m.plaintext.clone()), Some(b"hei Bo".to_vec()));

    db.send(&conversation, &a.me, b"hei Ada", &[]).await.unwrap();
    feed(&mut da, &mut a).await;
    assert_eq!(inbox_a.0.lock().unwrap().last().map(|m| (m.plaintext.clone(), m.sender_server_user_id.clone())), Some((b"hei Ada".to_vec(), b.me.clone())));
    assert_eq!(da.mode_for(&conversation, &b.me, true).await.unwrap(), gryt_core::mls_driver::SealingMode::Mls);
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn a_request_carries_one_sealed_message_and_costs_no_key_packages() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let mut a = connect(seed_a, "Ada").await;
    let mut b = connect(seed_b, "Bo").await;
    let pins = Arc::new(Pins::default());
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key, c.me.clone());
    }
    let inbox = Inbox::default();
    let mut da = Driver::open(None, seed_a, &a.scope, "Ada's Mac", &a.me, a.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    let mut db = Driver::open(None, seed_b, &b.scope, "Bo's Mac", &b.me, b.wire.clone(), pins.clone(), Box::new(inbox.clone()), Box::new(|_| {})).unwrap();
    da.start().await.unwrap();
    db.start().await.unwrap();
    a.commands.send(Command::OpenDirectMessage { target_server_user_id: b.me.clone() }).unwrap();
    let opened = loop {
        if let Some(Event::DirectOpened(c)) = a.events.recv().await {
            break c;
        }
    };
    let id = opened.conversation_id.clone();
    assert_eq!(opened.request.as_deref(), Some("first"));
    let refused = da.send(&id, &b.me, &[b'x'; 9_000], &[]).await.unwrap_err();
    assert_eq!(refused.code, "request_too_long");
    da.send(&id, &b.me, b"hei Bo", &[]).await.unwrap();
    assert_eq!(da.send(&id, &b.me, b"er du der?", &[]).await.unwrap_err().code, "request_waiting");
    feed(&mut db, &mut b).await;
    assert_eq!(inbox.0.lock().unwrap().iter().map(|m| m.plaintext.clone()).collect::<Vec<_>>(), vec![b"hei Bo".to_vec()]);
    let counts = b.wire.call("mls:sync", json!({ "deviceId": db.device_id() }), vec![]).await.unwrap().body["keyPackages"].clone();
    assert_eq!((&counts["unclaimed"], &counts["lastResort"]), (&counts["target"], &json!(true)));
    b.commands.send(Command::AnswerMessageRequest { conversation_id: id.clone(), accept: true }).unwrap();
    while !matches!(b.events.recv().await, Some(Event::DirectOpened(_))) {}
    da.send(&id, &b.me, b"er du der?", &[]).await.unwrap();
    feed(&mut db, &mut b).await;
    assert_eq!(inbox.0.lock().unwrap().last().unwrap().plaintext, b"er du der?");
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn a_device_that_reads_a_message_for_a_group_it_isnt_in_asks_to_be_added() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let mut a = connect(seed_a, "Raw").await;
    let mut b = connect(seed_b, "Late").await;
    let pins = Arc::new(Pins::default());
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key, c.me.clone());
    }
    let mut driver = Driver::open(None, seed_b, &b.scope, "Late", &b.me, b.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    driver.start().await.unwrap();

    let raw = Mls::new(MlsDevice::create(&seed_a, &a.scope, "Raw", now()).unwrap(), &a.scope, |_| true);
    let device = raw.device.device_id.clone();
    let (kp, _) = raw.key_package(now()).unwrap();
    a.wire.call("mls:keypackages:publish", json!({ "deviceId": device, "keyPackages": [placeholder(0)] }), vec![kp]).await.unwrap();
    let conversation = dm(&mut a, &b).await;
    let mut group = raw.create_group(None).unwrap();
    a.wire.call("mls:group:create", json!({ "conversationId": conversation, "groupId": hex(group.group_id().as_slice()) }), vec![]).await.unwrap();
    let m = raw.encrypt(&mut group, b"you're not in here yet").unwrap();
    a.wire.call("mls:send", json!({ "conversationId": conversation, "deviceId": device, "message": placeholder(0) }), vec![m]).await.unwrap();

    feed(&mut driver, &mut b).await;
    assert!(driver.next_due().is_some());
    tokio::time::sleep_until(driver.next_due().unwrap().into()).await;
    driver.run_due().await;
    let asked = loop {
        let p = tokio::time::timeout(std::time::Duration::from_secs(5), a.pushes.recv()).await.expect("no add request").unwrap();
        if p.name == "mls:add:requested" {
            break p.data[0].clone();
        }
    };
    assert_eq!(asked["conversationId"], conversation.as_str());
    assert_eq!(asked["deviceId"], driver.device_id());
    assert!(driver.next_due().is_none());
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn a_new_own_device_is_added_to_each_dm_and_reads_what_comes_next() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let mut b = connect(seed_b, "Bo").await;
    let mut a = connect_as(gryt_core::seed::local_identity(&seed_a, &b.scope).unwrap(), seed_a, "Ada").await;
    let mut a2 = connect_as(gryt_core::seed::local_identity(&seed_a, &b.scope).unwrap(), seed_a, "Ada").await;
    assert_eq!(a.me, a2.me);
    let pins = Arc::new(Pins::default());
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key, c.me.clone());
    }
    let conversation = dm(&mut a, &b).await;
    let (inbox_b, inbox_a2) = (Inbox::default(), Inbox::default());
    let mut da = Driver::open(None, seed_a, &a.scope, "Ada's Mac", &a.me, a.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    let mut db = Driver::open(None, seed_b, &b.scope, "Bo's Mac", &b.me, b.wire.clone(), pins.clone(), Box::new(inbox_b.clone()), Box::new(|_| {})).unwrap();
    da.start().await.unwrap();
    db.start().await.unwrap();
    da.send(&conversation, &b.me, b"hei Bo", &[]).await.unwrap();
    feed(&mut db, &mut b).await;
    assert_eq!(inbox_b.0.lock().unwrap().len(), 1);

    let mut da2 = Driver::open(None, seed_a, &a2.scope, "Ada's phone", &a2.me, a2.wire.clone(), pins.clone(), Box::new(inbox_a2.clone()), Box::new(|_| {})).unwrap();
    da2.start().await.unwrap();
    let mut progress = Vec::new();
    let adds = da.add_own_device(da2.device_id(), &[conversation.clone()], |done, total| progress.push((done, total))).await.unwrap();
    assert_eq!(progress, vec![(1, 1)]);
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0].outcome, gryt_core::mls_driver::OwnDeviceOutcome::Added, "{adds:?}");
    assert!(adds[0].add.is_some());

    feed(&mut da2, &mut a2).await;
    feed(&mut db, &mut b).await;
    db.send(&conversation, &a.me, b"hei begge", &[]).await.unwrap();
    feed(&mut da2, &mut a2).await;
    assert_eq!(inbox_a2.0.lock().unwrap().last().map(|m| m.plaintext.clone()), Some(b"hei begge".to_vec()));
}

#[derive(Default)]
struct Watch {
    armed: std::sync::atomic::AtomicBool,
    claims: std::sync::atomic::AtomicUsize,
    most: std::sync::atomic::AtomicUsize,
    limited: std::sync::atomic::AtomicUsize,
    refuse: Mutex<String>,
}

fn watched(wire: Wire, watch: Arc<Watch>) -> Wire {
    use std::sync::atomic::Ordering::SeqCst;
    let (tx, mut rx) = mpsc::unbounded_channel::<transport::Request>();
    tokio::spawn(async move {
        while let Some(r) = rx.recv().await {
            let (wire, watch) = (wire.clone(), watch.clone());
            tokio::spawn(async move {
                if r.name == "mls:keypackages:claim" && watch.armed.load(SeqCst) {
                    let n = watch.claims.fetch_add(1, SeqCst) + 1;
                    watch.most.fetch_max(n, SeqCst);
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    watch.claims.fetch_sub(1, SeqCst);
                    if r.payload["conversationId"] == watch.refuse.lock().unwrap().as_str() {
                        let refused = json!({ "ok": false, "error": "rate_limited", "message": "Too fast." });
                        let _ = r.reply.send(transport::Reply { data: vec![refused], binary: vec![] });
                        return;
                    }
                }
                let reply = match wire.call(&r.name, r.payload, r.attachments).await {
                    Ok(a) => transport::Reply { data: vec![a.body], binary: a.binary },
                    Err(e) => {
                        if e.error == "rate_limited" {
                            watch.limited.fetch_add(1, SeqCst);
                        }
                        transport::Reply { data: vec![e.body], binary: vec![] }
                    }
                };
                let _ = r.reply.send(reply);
            });
        }
    });
    Wire::new(tx)
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins in GRYT_TEST_SERVER"]
async fn a_new_own_device_goes_into_four_dms_at_once_and_one_refusal_stops_only_that_dm() {
    let seed_a = gryt_core::seed::generate_seed();
    let mut peers = Vec::new();
    for name in ["Bo", "Cy", "Di", "Ed"] {
        let seed = gryt_core::seed::generate_seed();
        peers.push((connect(seed, name).await, seed));
    }
    let scope = peers[0].0.scope.clone();
    let mut a = connect_as(gryt_core::seed::local_identity(&seed_a, &scope).unwrap(), seed_a, "Ada").await;
    let a2 = connect_as(gryt_core::seed::local_identity(&seed_a, &scope).unwrap(), seed_a, "Ada").await;
    let pins = Arc::new(Pins::default());
    pins.0.lock().unwrap().insert(gryt_core::person_key::derive(&seed_a, &scope).unwrap().public_key, a.me.clone());
    let watch = Arc::new(Watch::default());
    let mut da = Driver::open(None, seed_a, &scope, "Ada's Mac", &a.me, watched(a.wire.clone(), watch.clone()), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    da.start().await.unwrap();
    let mut dms = Vec::new();
    for (p, _) in &peers {
        dms.push(dm(&mut a, p).await);
    }
    for ((p, seed), conversation) in peers.iter().zip(&dms) {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &p.scope).unwrap().public_key, p.me.clone());
        let mut dp = Driver::open(None, *seed, &p.scope, "Mac", &p.me, p.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
        dp.start().await.unwrap();
        da.send(conversation, &p.me, b"hei", &[]).await.unwrap();
    }
    let mut da2 = Driver::open(None, seed_a, &scope, "Ada's phone", &a.me, a2.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    da2.start().await.unwrap();

    *watch.refuse.lock().unwrap() = dms[1].clone();
    watch.armed.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut progress = Vec::new();
    let adds = da.add_own_device(da2.device_id(), &dms, |done, total| progress.push((done, total))).await.unwrap();

    assert_eq!(watch.most.load(std::sync::atomic::Ordering::SeqCst), 4, "every DM's claim was out at once");
    assert_eq!(progress, vec![(1, 4), (2, 4), (3, 4), (4, 4)]);
    assert_eq!(adds.iter().map(|x| x.conversation_id.clone()).collect::<Vec<_>>(), dms);
    assert_eq!((adds[1].outcome, adds[1].error), (gryt_core::mls_driver::OwnDeviceOutcome::Failed, Some("refused")));
    for i in [0, 2, 3] {
        assert_eq!(adds[i].outcome, gryt_core::mls_driver::OwnDeviceOutcome::Added, "{adds:?}");
        assert!(adds[i].add.is_some());
    }
}

#[tokio::test]
#[ignore = "needs a throwaway server with open joins and rate limits on in GRYT_TEST_SERVER"]
async fn a_link_waits_out_the_servers_own_device_limit_and_still_adds_the_device() {
    let (seed_a, seed_b) = (gryt_core::seed::generate_seed(), gryt_core::seed::generate_seed());
    let b = connect(seed_b, "Bo").await;
    let mut a = connect_as(gryt_core::seed::local_identity(&seed_a, &b.scope).unwrap(), seed_a, "Ada").await;
    let a2 = connect_as(gryt_core::seed::local_identity(&seed_a, &b.scope).unwrap(), seed_a, "Ada").await;
    let pins = Arc::new(Pins::default());
    for (seed, c) in [(&seed_a, &a), (&seed_b, &b)] {
        pins.0.lock().unwrap().insert(gryt_core::person_key::derive(seed, &c.scope).unwrap().public_key, c.me.clone());
    }
    let conversation = dm(&mut a, &b).await;
    let watch = Arc::new(Watch::default());
    let mut da = Driver::open(None, seed_a, &a.scope, "Ada's Mac", &a.me, watched(a.wire.clone(), watch.clone()), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    let mut db = Driver::open(None, seed_b, &b.scope, "Bo's Mac", &b.me, b.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    da.start().await.unwrap();
    db.start().await.unwrap();
    da.send(&conversation, &b.me, b"hei Bo", &[]).await.unwrap();
    let mut da2 = Driver::open(None, seed_a, &a2.scope, "Ada's phone", &a2.me, a2.wire.clone(), pins.clone(), Box::new(Inbox::default()), Box::new(|_| {})).unwrap();
    da2.start().await.unwrap();

    let nobody = json!({ "conversationId": conversation, "deviceId": da.device_id(), "devices": [{ "serverUserId": a.me, "deviceId": "nobody" }] });
    for _ in 0..60 {
        let _ = a.wire.call("mls:keypackages:claim", nobody.clone(), vec![]).await;
    }
    let adds = da.add_own_device(da2.device_id(), &[conversation.clone()], |_, _| {}).await.unwrap();
    assert!(watch.limited.load(std::sync::atomic::Ordering::SeqCst) > 0, "the server never said rate_limited");
    assert_eq!(adds[0].outcome, gryt_core::mls_driver::OwnDeviceOutcome::Added, "{adds:?}");
}
