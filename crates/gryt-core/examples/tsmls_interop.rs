// Usage: tsmls_interop <made.json> <out.json>. Part of scripts/tsmls-interop/run.sh.
use gryt_core::mls::{Mls, MlsDevice};
use serde_json::{json, Value};

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(v: &Value) -> Vec<u8> {
    let s = v.as_str().unwrap_or_else(|| panic!("hex expected, got {v}"));
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let [_, made, out] = args.as_slice() else { return Err("usage: tsmls_interop <made.json> <out.json>".into()) };
    let f: Value = serde_json::from_str(&std::fs::read_to_string(made).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let scope = f["scope"].as_str().ok_or("no scope")?;
    let now = f["now"].as_u64().ok_or("no now")?;
    let mut phone = Mls::new(MlsDevice::create(&unhex(&f["phoneSeed"]), scope, "New phone", now)?, scope, |_| true);
    phone.set_predecessors(&[unhex(&f["phoneSignKey"]).try_into().map_err(|_| "phoneSignKey isn't 32 bytes")?]);
    let (mut group, external_commit) = phone.join_external(&unhex(&f["groupInfo"]))?;
    let (hello_text, second_text) = ("written in Rust after the join", "written in Rust after the add");
    let hello = phone.encrypt(&mut group, hello_text.as_bytes())?;
    let add = phone.add(&mut group, &[unhex(&f["friend2KeyPackage"])], now)?;
    phone.merge(&mut group)?;
    let second = phone.encrypt(&mut group, second_text.as_bytes())?;
    let written = json!({
        "externalCommit": hex(&external_commit),
        "hello": hex(&hello),
        "helloText": hello_text,
        "addCommit": hex(&add.commit),
        "welcome": hex(&add.welcome.ok_or("no Welcome")?),
        "second": hex(&second),
        "secondText": second_text,
        "epoch": group.epoch().as_u64().to_string(),
    });
    std::fs::write(out, written.to_string()).map_err(|e| e.to_string())
}
