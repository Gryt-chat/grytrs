use std::collections::BTreeSet;
use std::time::Duration;

use gryt_handover_e2e::{eventually, Cut, Moved, Profile, World, FIRST};
use serde_json::{json, Value};

fn lines(seen: &[Value], t: &str) -> Vec<Value> {
    seen.iter().filter(|v| v["t"] == t).cloned().collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_stand_in_electron_has_a_dm_on_every_server() {
    let w = World::new("world", 2).await;
    for (n, c) in w.electron.clients.iter().enumerate() {
        assert!(c.scope.starts_with("srv:"), "the scope comes from the server's pinned key: {}", c.scope);
        assert_eq!(w.servers[n].devices(&c.me), BTreeSet::from([c.device_id.clone()]));
        assert_eq!(c.records.lock().unwrap().len(), 2);
    }
    let envelope = w.electron.envelope();
    assert_eq!(envelope["servers"].as_array().unwrap().len(), 2);
    let global = w.electron.global_for_grytrs();
    assert!(global.contains_key("serverIdentityPins") && !global.keys().any(|k| k.contains("Token")));
}

async fn check_moved(w: &World, p: &Profile, account: &str, g: &gryt_handover_e2e::GrytRs) {
    let e = &w.electron;
    let devices: Vec<(String, String)> = lines(&g.seen, "device").iter().map(|d| (d["host"].as_str().unwrap().to_string(), d["deviceId"].as_str().unwrap().to_string())).collect();
    assert_eq!(devices.len(), w.servers.len(), "a device on every server: {:?}", g.seen);
    for (n, s) in w.servers.iter().enumerate() {
        let c = &e.clients[n];
        let (_, grytrs) = devices.iter().find(|(h, _)| *h == s.host).unwrap();
        assert_eq!(s.owner_of(grytrs).as_deref(), Some(c.me.as_str()), "GrytRS is the same person on {}", s.host);
        assert_eq!(s.members(), 2, "nobody new joined {}", s.host);
        assert!(s.removed(&c.me).contains(&c.device_id), "Electron's device is retired on {}", s.host);
        assert!(s.devices(&c.me).contains(grytrs));
    }
    let status = p.status();
    assert_eq!((status["hasIdentity"].clone(), status["personKeyFingerprint"].clone()), (json!(true), json!(e.fingerprint())));
    assert_eq!(p.servers(account), e.hosts().into_iter().collect::<BTreeSet<_>>());
    let local = p.local_storage(account);
    assert_eq!(local["theme.accent"], "violet");
    assert!(local["serverIdentityPins"].is_null());
    let text = local.to_string() + &p.user_store(account).to_string();
    assert!(!text.contains("electron-access") && !text.contains("electron-refresh") && !text.contains("chromium-"), "no tokens or device ids: {text}");
    assert_eq!(p.user_store(account)["micVolume"], 70);
    for (n, c) in e.clients.iter().enumerate() {
        let archived = eventually("the history in GrytRS's archive", Duration::from_secs(60), || {
            let a = p.archived(account, &e.seed, &c.scope, &w.dms[n]);
            (a.len() >= 2).then_some(a)
        })
        .await;
        for r in c.records.lock().unwrap().iter() {
            assert!(archived.iter().any(|(id, _)| *id == r.message_id), "{} came over", r.message_id);
        }
        let after = format!("after the move on {n}");
        w.friends[n].send(&w.dms[n], &c.me, &after).await;
        eventually("GrytRS to read a DM sent after the move", Duration::from_secs(90), || p.archived(account, &e.seed, &c.scope, &w.dms[n]).iter().any(|(_, t)| *t == after).then_some(())).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "runs the real gryt-desktop: GRYT_DESKTOP_EXE, in CI"]
async fn a_fresh_grytrs_takes_everything_and_electron_retires_after_confirmed() {
    let w = World::new("fresh", 2).await;
    let p = w.profile("grytrs");
    let (moved, g) = w.electron.hand_over(&p, false, |_| Cut::Go).await;
    let g = g.unwrap();
    assert_eq!(moved, Moved::Moved, "{}\n{:?}", p.log(), g.seen);
    assert!(g.junk.is_empty(), "stdout carries only handover lines: {:?}", g.junk);
    let order: Vec<&str> = g.seen.iter().filter_map(|v| v["t"].as_str()).collect();
    assert_eq!(order.first(), Some(&"hello"));
    assert_eq!(lines(&g.seen, "saved")[0]["case"], "fresh");
    let confirmed = &lines(&g.seen, "confirmed")[0];
    assert_eq!(confirmed["history"], json!(w.electron.records().len()));
    check_moved(&w, &p, FIRST, &g).await;
}
