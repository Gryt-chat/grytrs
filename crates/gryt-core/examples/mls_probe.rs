//! Joins a server as a throwaway guest and makes real `mls:*` calls through the
//! transport, bytes included: `cargo run -p gryt-core --example mls_probe -- 127.0.0.1:5013`

use gryt_core::identity::Identity;
use gryt_core::mls::{Mls, MlsDevice};
use gryt_core::session::{Event, Session};
use gryt_core::socketio::{bytes_of, placeholder};
use gryt_core::transport::{self, MlsChannels, Reply, Request};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

async fn call(tx: &mpsc::UnboundedSender<Request>, name: &str, payload: Value, attachments: Vec<Vec<u8>>) -> Reply {
    let (reply, rx) = oneshot::channel();
    tx.send(Request { name: name.into(), payload, attachments, reply }).unwrap();
    rx.await.expect("an ack")
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let host = std::env::args().nth(1).expect("host:port");
    let seed = gryt_core::seed::generate_seed();
    let mut session = Session::new(Identity::generate(), "mls-probe", host.clone()).with_seed(seed);
    let (_commands_tx, mut commands) = mpsc::unbounded_channel();
    let (requests_tx, mut requests) = mpsc::unbounded_channel();
    let (pushes, mut pushed) = mpsc::unbounded_channel();
    let (ready_tx, ready) = oneshot::channel::<String>();
    let mut ready_tx = Some(ready_tx);

    let probe = tokio::spawn(async move {
        let scope = ready.await.unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
        let mls = Mls::new(MlsDevice::create(&seed, &scope, "probe", now).unwrap(), &scope, |_| true);
        let device = mls.device.device_id.clone();
        let r = call(&requests_tx, "mls:sync", json!({ "deviceId": device }), vec![]).await;
        println!("sync     {}", r.data[0]);
        let kps: Vec<Vec<u8>> = (0..3).map(|_| mls.key_package(now).unwrap().0).collect();
        let payload = json!({ "deviceId": device, "keyPackages": [placeholder(0), placeholder(1)], "lastResort": placeholder(2) });
        let r = call(&requests_tx, "mls:keypackages:publish", payload, kps).await;
        println!("publish  {}", r.data[0]);
        let r = call(&requests_tx, "mls:sync", json!({ "deviceId": device }), vec![]).await;
        println!("sync     {}", r.data[0]["keyPackages"]);
        let r = call(&requests_tx, "mls:devices", json!({}), vec![]).await;
        let own = &r.data[0]["devices"][0];
        let last = own.get("lastResortKeyPackage").and_then(|v| bytes_of(v, &r.binary));
        let read = last.map(|b| mls.read_key_package(b, now).map(|k| k.certificate.device_name));
        println!("devices  {} listed, last resort back as bytes: {read:?}", r.data[0]["devices"].as_array().map_or(0, Vec::len));
    });

    let _ = transport::run_with_mls(
        &host,
        false,
        &mut session,
        &mut commands,
        Some(MlsChannels { requests: &mut requests, pushes }),
        |s, event| {
            match event {
                Event::Ready => {
                    if let Some(tx) = ready_tx.take() {
                        let _ = tx.send(s.identity_scope());
                    }
                }
                Event::Undecodable(e) => println!("undecodable {e}"),
                _ => {}
            }
            !probe.is_finished()
        },
    )
    .await;
    while let Ok(p) = pushed.try_recv() {
        println!("push     {} {}", p.name, p.data.first().unwrap_or(&Value::Null));
    }
}
