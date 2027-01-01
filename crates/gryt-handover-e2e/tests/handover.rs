use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use gryt_handover_e2e::{eventually, Client, Cut, GrytRs, Line, Moved, Profile, Side, Way, World, FIRST, SERVER_DEVICE_CAP};
use serde_json::{json, Value};

const MINUTE: Duration = Duration::from_secs(60);

async fn within(limit: Duration, test: impl Future<Output = ()>) {
    tokio::time::timeout(limit, test).await.unwrap_or_else(|_| panic!("the test took longer than {limit:?}"));
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

fn why(p: &Profile, g: Option<&GrytRs>) -> String {
    format!("lines {:?}\n--- GrytRS log ---\n{}", g.map(|g| g.all_seen()), p.log_tail())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_stand_in_electron_has_a_dm_on_every_server() {
    within(3 * MINUTE, async {
        let w = World::new("world", 2).await;
        for (n, c) in w.electron.clients.iter().enumerate() {
            assert!(c.scope.starts_with("srv:"), "the scope comes from the server's pinned key: {}", c.scope);
            assert_eq!(w.servers[n].devices(&c.me), BTreeSet::from([c.device_id.clone()]));
            assert_eq!(c.decrypted.lock().unwrap().len(), 3);
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the client's code under node: GRYT_CLIENT_DIR, in CI"]
async fn the_clients_own_code_reads_the_stand_in_electron() {
    within(3 * MINUTE, async {
        let w = World::new("side", 2).await;
        let side = w.electron.side();
        assert_eq!(side.envelope["servers"].as_array().unwrap().len(), 2);
        assert_eq!(side.records().len(), 6);
        assert!(side.global["serverIdentityPins"].is_string() && !side.global.to_string().contains("electron-access"));
        assert!(side.user.get("micVolume").is_some() && side.user.get("servers").is_none());
    })
    .await;
}

// Everything the person had, asked of the servers where it lives there and of GrytRS's files where it doesn't.
async fn proves_itself(w: &World, p: &Profile, g: &GrytRs, account: &str, side: &Side, when: &str) {
    let e = &w.electron;
    let status = p.status();
    assert_eq!(status["hasIdentity"], json!(true), "{when}");
    if account == FIRST {
        assert_eq!(status["personKeyFingerprint"], json!(e.fingerprint()), "{when}");
    }
    let names: Vec<(String, String)> = side.envelope["servers"].as_array().unwrap().iter().map(|s| (s["host"].as_str().unwrap().into(), s["name"].as_str().unwrap().into())).collect();
    let mut on_disk = p.servers(account);
    on_disk.sort();
    let mut wanted = names.clone();
    wanted.sort();
    assert_eq!(on_disk, wanted, "{when}: the servers and their names");
    let local = p.local_storage(account);
    assert_eq!(local["theme.accent"], "violet", "{when}");
    let text = local.to_string() + &p.user_store(account).to_string();
    assert!(!text.contains("electron-access") && !text.contains("electron-refresh") && !text.contains("chromium-"), "{when}: no tokens or Chromium device ids");
    assert_eq!(p.user_store(account)["micVolume"], 70, "{when}");

    for (n, s) in w.servers.iter().enumerate() {
        let c = &e.clients[n];
        let friend = &w.friends[n];
        assert_eq!(s.users(), BTreeSet::from([c.me.clone(), friend.me.clone()]), "{when}: nobody new joined {}", s.host);
        let mut wren = None;
        for _ in 0..60 {
            wren = friend.members().await.into_iter().find(|m| m.server_user_id == c.me && m.status == "online");
            if wren.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let wren = wren.unwrap_or_else(|| panic!("{when}: the server lists Wren online on {}", s.host));
        assert_eq!(wren.role, w.roles[n], "{when}: the same role on {}", s.host);
        let mine = s.devices(&c.me);
        assert!(!mine.contains(&c.device_id), "{when}: Electron's device is retired on {}", s.host);
        assert_eq!(mine.len(), 1, "{when}: one GrytRS device on {}: {mine:?}", s.host);

        let scope = &c.scope;
        let archive = eventually(&format!("{when}: GrytRS's archive for {}", s.host), MINUTE, || p.archive(account, &e.seed, scope)).await;
        for r in side.records().iter().filter(|r| r["scope"] == json!(scope)) {
            let id = r["messageId"].as_str().unwrap();
            let found: Vec<(&String, &gryt_core::dm_archive::Archived)> = archive.conversations.iter().flat_map(|(c, ms)| ms.iter().map(move |m| (c, m))).filter(|(_, m)| m.message_id == id).collect();
            assert_eq!(found.len(), 1, "{when}: {id} is in GrytRS once");
            let (conversation, m) = found[0];
            assert_eq!((conversation.as_str(), m.sender_id.as_str(), m.text.as_str()), (r["conversationId"].as_str().unwrap(), r["message"]["senderId"].as_str().unwrap(), r["message"]["text"].as_str().unwrap()), "{when}: {id}");
        }

        let to_grytrs = format!("{when}: Kari to GrytRS on {n}");
        friend.send(&w.dms[n], &c.me, &to_grytrs).await;
        eventually(&format!("GrytRS to read '{to_grytrs}'"), Duration::from_secs(90), || {
            let a = p.archive(account, &e.seed, scope)?;
            a.conversations.get(&w.dms[n])?.iter().any(|m| m.text == to_grytrs && m.sender_id == friend.me).then_some(())
        })
        .await;

        let from_grytrs = format!("{when}: GrytRS to Kari on {n}");
        open_dm_in_grytrs(g, p, &s.host, &w.dms[n], w.servers.len(), when).await;
        let answer = g.debug(p, &format!("send {from_grytrs}")).await;
        println!("{when}: send on {} answered {answer:?}", s.host);
        let mut got = None;
        for _ in 0..90 {
            got = friend.heard(&from_grytrs);
            if got.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let Some(got) = got else {
            panic!("{when}: Kari never read '{from_grytrs}'\nGrytRS: {}\nKari heard: {:?}\n--- GrytRS log ---\n{}", dm_state(g, p).await, friend.got.lock().unwrap(), p.log_tail());
        };
        assert_eq!((got.conversation_id.as_str(), got.sender.as_str()), (w.dms[n].as_str(), c.me.as_str()), "{when}");
    }
}

async fn dm_state(g: &GrytRs, p: &Profile) -> Value {
    let st = g.debug(p, "state").await.unwrap_or_default();
    json!({ "host": st["host"], "panel": st["panel"], "dmOpen": st["dmOpen"], "mls": st["mls"], "dms": st["dms"], "dmMessages": st["dmMessages"] })
}

// The debug socket's send goes to the open DM only while the Messages panel is up.
async fn open_dm_in_grytrs(g: &GrytRs, p: &Profile, host: &str, conversation: &str, servers: usize, when: &str) {
    let on = |st: &Value| st["host"] == json!(host) && st["dmOpen"] == json!(conversation) && st["panel"] == json!("Messages");
    for round in 0..20 {
        if round > 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        let st = dm_state(g, p).await;
        if on(&st) {
            return;
        }
        if st["host"] != json!(host) {
            for ix in 0..servers {
                g.debug(p, &format!("server {ix}")).await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                if dm_state(g, p).await["host"] == json!(host) {
                    break;
                }
            }
        }
        g.debug(p, &format!("dm select {conversation}")).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        if dm_state(g, p).await["panel"] != json!("Messages") {
            g.debug(p, "panel messages").await;
        }
    }
    panic!("{when}: GrytRS never showed the DM {conversation} on {host}: {}", dm_state(g, p).await);
}

// Right after the move, after a restart, and after another.
async fn three_times(w: &World, p: &Profile, g: Arc<GrytRs>, account: &str, side: &Side) {
    proves_itself(w, p, &g, account, side, "right after the move").await;
    drop(g);
    let g = Arc::new(p.run(free_port()));
    proves_itself(w, p, &g, account, side, "after a restart").await;
    drop(g);
    let g = Arc::new(p.run(free_port()));
    proves_itself(w, p, &g, account, side, "after a second restart").await;
}

async fn moves(w: &World, p: &Profile) -> (Arc<GrytRs>, Side) {
    let side = w.electron.side();
    let (moved, g) = w.electron.hand_over(p, false, free_port(), |_, _| Cut::Go).await;
    let g = g.unwrap();
    assert_eq!(moved, Moved::Moved, "{}", why(p, Some(&g)));
    assert!(g.junk.lock().unwrap().is_empty(), "stdout carries only handover lines: {:?}", g.junk.lock().unwrap());
    (g, side)
}

async fn electron_still_works(w: &World, when: &str) {
    for (n, c) in w.electron.clients.iter().enumerate() {
        let s = &w.servers[n];
        assert!(s.removed(&c.me).is_empty(), "{when}: nothing retired on {}", s.host);
        assert!(s.devices(&c.me).contains(&c.device_id), "{when}: Electron's device is still on {}", s.host);
        let text = format!("{when}: Kari to Electron on {n}");
        w.friends[n].send(&w.dms[n], &c.me, &text).await;
        eventually(&format!("Electron to read '{text}'"), MINUTE, || c.heard(&text)).await;
    }
}

async fn electron_stays_installed(p: &Profile, g: Option<&GrytRs>, when: &str) {
    let until = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        assert!(p.cleanup_note().is_none(), "{when}: GrytRS set Electron's folder up for the sweep\n{}", p.log_tail());
        assert!(p.electron_folder().join("gryt-global.json").is_file(), "{when}: Electron's data is still there");
        assert!(p.electron_app_in_place() && !p.electron_app_trashed(), "{when}: Electron's app is still installed");
        let Some(g) = g else { return };
        assert!(g.running(), "{when}: GrytRS carries on after Electron stopped the move\n{}", p.log_tail());
        if tokio::time::Instant::now() > until {
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn drain(g: &GrytRs) {
    while let Line::Message(_) = g.next(Duration::from_secs(5)).await {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn a_fresh_grytrs_takes_everything_and_keeps_it_across_restarts() {
    within(6 * MINUTE, async {
        let w = World::new("fresh", 2).await;
        let p = w.profile("grytrs");
        p.put_electron_folder();
        let (g, side) = moves(&w, &p).await;
        assert_eq!(g.seen("saved")[0]["case"], "fresh");
        assert_eq!(g.seen("confirmed")[0]["history"], json!(side.records().len()));
        eventually("the note that sweeps Electron's folder a week later", MINUTE, || p.cleanup_note()).await;
        if cfg!(target_os = "macos") {
            eventually("Electron's app to go to the Trash", MINUTE, || p.electron_app_trashed().then_some(())).await;
            assert!(!p.electron_app().exists(), "Electron's app left Applications");
        }
        assert!(p.electron_folder().join("gryt-global.json").is_file(), "Electron's data stays until the sweep a week later");
        three_times(&w, &p, g, FIRST, &side).await;
        assert!(p.electron_folder().join("gryt-global.json").is_file());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn a_stream_cut_at_any_step_leaves_both_apps_working_and_a_second_run_finishes() {
    within(20 * MINUTE, async {
        for (step, kill) in [("hello", true), ("hello", false), ("saved", true), ("device", true), ("confirmed", true), ("saved", false), ("device", false), ("confirmed", false)] {
            let when = format!("{} at {step}", if kill { "GrytRS killed" } else { "Electron gone" });
            let w = World::new(&format!("cut-{step}-{kill}"), 2).await;
            let p = w.profile("grytrs");
            p.put_electron_folder();
            let (moved, g) = w
                .electron
                .hand_over(&p, false, free_port(), move |way, m| match way == Way::FromGrytRs && m["t"] == step {
                    true if kill => Cut::KillGrytRs,
                    true => Cut::CloseStream,
                    false => Cut::Go,
                })
                .await;
            let g = g.unwrap();
            if kill {
                let reason = if step == "hello" { "no_hello" } else { "closed" };
                assert_eq!(moved, Moved::Failed(reason.into()), "{when}: {}", why(&p, Some(&g)));
                electron_stays_installed(&p, None, &when).await;
            } else if step == "hello" {
                drain(&g).await;
                assert_eq!(g.seen("failed").first().map(|f| f["reason"].clone()), Some(json!("closed")), "{when}: {}", why(&p, Some(&g)));
                eventually(&format!("{when}: GrytRS to exit"), MINUTE, || (!g.running()).then_some(())).await;
                assert_eq!(p.status()["hasIdentity"], json!(false), "{when}: nothing was written");
                electron_stays_installed(&p, None, &when).await;
            } else {
                drain(&g).await;
                assert!(g.seen("failed").is_empty(), "{when}: {}", why(&p, Some(&g)));
                eventually(&format!("{when}: GrytRS to see Electron leave"), MINUTE, || p.log().contains("left before it was done").then_some(())).await;
                electron_stays_installed(&p, Some(&g), &when).await;
            }
            drop(g);
            electron_still_works(&w, &when).await;
            let (g, side) = moves(&w, &p).await;
            three_times(&w, &p, g, FIRST, &side).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn grytrs_gone_after_electron_retired_keeps_its_devices_and_a_second_run_finishes() {
    within(10 * MINUTE, async {
        for (line, retired) in [("retired", 1), ("done", 2)] {
            let when = format!("GrytRS killed at Electron's {line}");
            let w = World::new(&format!("retired-{line}"), 2).await;
            let p = w.profile("grytrs");
            p.put_electron_folder();
            let (moved, g) = w.electron.hand_over(&p, false, free_port(), move |way, m| if way == Way::FromElectron && m["t"] == line { Cut::KillGrytRs } else { Cut::Go }).await;
            let g = g.unwrap();
            let gone = w.electron.hosts()[..retired].to_vec();
            assert_eq!(moved, Moved::RetiredWithoutGrytRs(gone.clone()), "{when}: {}", why(&p, Some(&g)));
            let grytrs: BTreeMap<String, String> = g.seen("device").iter().map(|d| (d["host"].as_str().unwrap().to_string(), d["deviceId"].as_str().unwrap().to_string())).collect();
            for (n, s) in w.servers.iter().enumerate() {
                let c = &w.electron.clients[n];
                let on = s.devices(&c.me);
                assert!(grytrs.get(&s.host).is_some_and(|d| on.contains(d)), "{when}: GrytRS's device stays on {}: {on:?}", s.host);
                assert_eq!(on.contains(&c.device_id), n >= retired, "{when}: Electron's device on {}: {on:?}", s.host);
            }
            drop(g);
            electron_stays_installed(&p, None, &when).await;
            let expected: BTreeMap<String, String> = gone.iter().map(|h| (h.clone(), grytrs[h].clone())).collect();
            assert_eq!(w.electron.retired_before().await, expected, "{when}: the second run knows where Electron retired");
            let (g, side) = moves(&w, &p).await;
            for d in g.seen("device") {
                assert_eq!(d["deviceId"].as_str(), grytrs.get(d["host"].as_str().unwrap()).map(String::as_str), "{when}: the second run keeps GrytRS's device");
            }
            three_times(&w, &p, g, FIRST, &side).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn moving_again_after_going_back_to_electron_changes_nothing() {
    within(6 * MINUTE, async {
        let mut w = World::new("twice", 2).await;
        let p = w.profile("grytrs");
        let (g, side) = moves(&w, &p).await;
        drop(g);
        let kept: Vec<Value> = w.electron.clients.iter().flat_map(|c| c.decrypted.lock().unwrap().clone()).collect();
        let mut back = Vec::new();
        for s in &w.servers {
            back.push(Client::join(&s.host, w.electron.seed, "Wren", None, "Gryt desktop app").await);
        }
        back[0].decrypted.lock().unwrap().extend(kept);
        w.electron.clients = back;
        let before: Vec<BTreeSet<String>> = w.servers.iter().zip(&w.electron.clients).map(|(s, c)| &s.devices(&c.me) - &BTreeSet::from([c.device_id.clone()])).collect();
        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::Moved, "{}", why(&p, Some(&g)));
        assert_eq!(g.seen("saved")[0]["case"], "same");
        for ((s, c), grytrs) in w.servers.iter().zip(&w.electron.clients).zip(before) {
            assert_eq!(s.devices(&c.me), grytrs, "no second GrytRS device on {}", s.host);
        }
        three_times(&w, &p, g, FIRST, &side).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn a_server_at_its_device_cap_keeps_electron_and_a_retry_moves_once_there_is_room() {
    within(10 * MINUTE, async {
        let w = World::new("full", 2).await;
        let p = w.profile("grytrs");
        p.put_electron_folder();
        let (c, s) = (&w.electron.clients[1], &w.servers[1]);
        s.fill_devices(&c.me, SERVER_DEVICE_CAP);
        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::NotJoined { full: vec![s.host.clone()], missing: vec![] }, "{}", why(&p, Some(&g)));
        assert_eq!(g.seen("full").len(), 1);
        let confirmed = g.seen("confirmed");
        let full = confirmed[0]["servers"].as_array().unwrap().iter().find(|v| v["host"] == json!(s.host)).cloned();
        assert_eq!(full.map(|v| v["signedIn"].clone()), Some(json!(false)), "a full server isn't signed in: {confirmed:?}");
        electron_stays_installed(&p, Some(&g), "at the device cap").await;
        drop(g);
        electron_still_works(&w, "at the device cap").await;
        s.drop_fillers();
        let (g, side) = moves(&w, &p).await;
        three_times(&w, &p, g, FIRST, &side).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn a_dm_add_that_fails_on_one_server_keeps_electron_and_a_retry_moves() {
    within(6 * MINUTE, async {
        let mut w = World::new("add-fails", 2).await;
        let p = w.profile("grytrs");
        p.put_electron_folder();
        let host = w.servers[1].host.clone();
        w.electron.failing_adds.insert(host.clone());
        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::NotInDms(vec![host]), "{}", why(&p, Some(&g)));
        electron_stays_installed(&p, Some(&g), "a failed DM add").await;
        drop(g);
        electron_still_works(&w, "a failed DM add").await;
        w.electron.failing_adds.clear();
        let (g, side) = moves(&w, &p).await;
        three_times(&w, &p, g, FIRST, &side).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn a_server_grytrs_cannot_reach_keeps_electron_until_it_is_back() {
    within(10 * MINUTE, async {
        let w = World::new("down", 2).await;
        let p = w.profile("grytrs");
        p.put_electron_folder();
        w.servers[1].gate.close();
        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::NotJoined { full: vec![], missing: vec![w.servers[1].host.clone()] }, "{}", why(&p, Some(&g)));
        electron_stays_installed(&p, Some(&g), "one server down").await;
        drop(g);
        electron_still_works(&w, "one server down").await;
        w.servers[1].gate.open();
        let (g, side) = moves(&w, &p).await;
        three_times(&w, &p, g, FIRST, &side).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn with_no_network_nothing_moves_and_a_later_run_does() {
    within(10 * MINUTE, async {
        let w = World::new("offline", 2).await;
        let p = w.profile("grytrs");
        p.put_electron_folder();
        w.servers.iter().for_each(|s| s.gate.close());
        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::NotJoined { full: vec![], missing: w.electron.hosts() }, "{}", why(&p, Some(&g)));
        electron_stays_installed(&p, Some(&g), "no network").await;
        drop(g);
        w.servers.iter().for_each(|s| s.gate.open());
        electron_still_works(&w, "no network").await;
        let (g, side) = moves(&w, &p).await;
        three_times(&w, &p, g, FIRST, &side).await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE and GRYT_CLIENT_DIR, in CI"]
async fn another_identity_stays_put_unless_the_person_adds_a_second_account() {
    within(6 * MINUTE, async {
        let w = World::new("other", 2).await;
        let p = w.profile("grytrs");
        let theirs = gryt_core::seed::generate_seed();
        p.put_seed(&theirs);
        p.put_servers(&["127.0.0.1:9".to_string()]);
        let before = p.status();
        assert_eq!(before["hasIdentity"], json!(true));

        let (moved, g) = w.electron.hand_over(&p, false, free_port(), |_, _| Cut::Go).await;
        assert_eq!(moved, Moved::NeedsSecondAccount);
        assert!(g.is_none());
        assert_eq!(p.status(), before, "declined: GrytRS is as it was");

        let g = p.import(free_port());
        let side = w.electron.side();
        g.next(MINUTE).await;
        g.send(&json!({ "t": "hello", "protocol": 1, "app": "1.17.0", "pid": std::process::id() }));
        g.send(&json!({ "t": "envelope", "envelope": side.envelope, "global": side.global, "user": side.user }));
        g.next(MINUTE).await;
        assert_eq!(g.seen("failed").first().map(|f| f["reason"].clone()), Some(json!("other_identity")), "{}", why(&p, Some(&g)));
        drop(g);
        assert_eq!(p.status(), before, "an Electron that didn't ask changes nothing");

        let (moved, g) = w.electron.hand_over(&p, true, free_port(), |_, _| Cut::Go).await;
        let g = g.unwrap();
        assert_eq!(moved, Moved::Moved, "{}", why(&p, Some(&g)));
        assert_eq!(g.seen("saved")[0]["case"], "added");
        let added: Vec<String> = p.account_ids().into_iter().filter(|id| id != FIRST).collect();
        assert_eq!(added.len(), 1, "{:?}", p.accounts());
        let status = p.status();
        assert!(status["otherAccounts"].as_array().unwrap().contains(&json!(gryt_core::handover::fingerprint(&theirs).unwrap())), "{status}");
        assert_eq!(std::fs::read_to_string(p.seed_file(FIRST)).unwrap(), theirs.iter().map(|b| format!("{b:02x}")).collect::<String>(), "the first account keeps its seed");
        three_times(&w, &p, g, &added[0], &side).await;
    })
    .await;
}
