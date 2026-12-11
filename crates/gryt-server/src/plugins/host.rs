use serde_json::{Value, json};
use wasmtime::{Caller, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, bail};

use super::manifest::{Found, Manifest};

pub const FUEL_PER_CALL: u64 = 100_000_000;
pub const MEMORY_BYTES: usize = 64 << 20;
pub const TABLE_ELEMENTS: usize = 10_000;
pub const MODULE_BYTES: u64 = 32 << 20;
pub const REQUEST_BYTES: u32 = 1 << 20;
pub const ERROR_BYTES: usize = 1 << 20;
pub const MAX_SUBS: usize = 256;
pub const HOST_CALL_FUEL: u64 = 10_000;
pub const CALL_MS: u64 = 2_000;
const TICK_MS: u64 = 100;

pub const EVENTS: [(&str, &str); 3] = [("message:created", "messages:read"), ("member:joined", "members:read"), ("member:left", "members:read")];

#[derive(Debug, Clone, PartialEq)]
pub enum Sub {
    Event(&'static str),
    Topic(String),
}

pub struct Ctx {
    pub manifest: Manifest,
    pub state: std::sync::Weak<crate::http::State>,
    pub subs: Vec<Sub>,
    limits: StoreLimits,
    answer: Vec<u8>,
    panic: Option<String>,
}

fn capability_error(id: &str, what: &str, capability: &str) -> wasmtime::Error {
    let verb = if what == capability { "reached for" } else { "subscribed to" };
    wasmtime::format_err!("plugin {id} {verb} {what} without declaring {capability} in its manifest")
}

pub fn needs(m: &Manifest, what: &str, capability: &str) -> wasmtime::Result<()> {
    if m.capabilities.contains(&capability) { Ok(()) } else { Err(capability_error(&m.id, what, capability)) }
}

fn listen(ctx: &mut Ctx, sub: Sub) -> wasmtime::Result<()> {
    if ctx.subs.len() >= MAX_SUBS {
        bail!("plugin {} has {MAX_SUBS} handlers already", ctx.manifest.id);
    }
    ctx.subs.push(sub);
    Ok(())
}

fn op(ctx: &mut Ctx, req: &Value) -> wasmtime::Result<Value> {
    let m = &ctx.manifest;
    let str_of = |k: &str| req.get(k).and_then(Value::as_str);
    match str_of("op").unwrap_or_default() {
        "info" => Ok(json!({ "id": m.id, "capabilities": m.capabilities })),
        "log" => {
            let line = format!("[{}] {}", m.id, str_of("message").unwrap_or_default());
            match str_of("level") {
                Some("info") => println!("{line}"),
                Some("warn" | "error") => eprintln!("{line}"),
                _ => bail!("plugin {} logged at a level this server does not have", m.id),
            }
            Ok(json!({}))
        }
        "panic" => {
            ctx.panic = str_of("message").map(str::to_string);
            Ok(json!({}))
        }
        "on" => {
            let event = str_of("event").unwrap_or_default();
            let Some(&(name, capability)) = EVENTS.iter().find(|(e, _)| *e == event) else {
                return Err(capability_error(&m.id, event, "an event this server does not have"));
            };
            needs(m, name, capability)?;
            listen(ctx, Sub::Event(name))?;
            Ok(json!({}))
        }
        "messaging.on" => {
            needs(m, "messaging", "messaging")?;
            let topic = super::messaging::read_topic(req.get("topic")).map_err(|r| wasmtime::format_err!("plugin {} subscribed to an invalid topic: {r}", m.id))?;
            listen(ctx, Sub::Topic(topic))?;
            Ok(json!({}))
        }
        "messaging.send" => {
            needs(m, "messaging", "messaging")?;
            Ok(json!({ "ok": super::messaging::send(&ctx.state, &m.id, req) }))
        }
        "moderation.kick" | "moderation.ban" | "moderation.deleteMessage" => {
            needs(m, "moderation", "moderation")?;
            let action = &str_of("op").unwrap_or_default()["moderation.".len()..];
            Ok(super::actions::run(&ctx.state, &m.id, action, req))
        }
        other => bail!("plugin {} asked for {other:?}, which this server does not have", m.id),
    }
}

fn memory(caller: &mut Caller<'_, Ctx>) -> wasmtime::Result<Memory> {
    match caller.get_export("memory") {
        Some(wasmtime::Extern::Memory(m)) => Ok(m),
        _ => bail!("plugin {} exports no memory", caller.data().manifest.id),
    }
}

pub fn engine() -> (Engine, Linker<Ctx>) {
    let mut config = wasmtime::Config::new();
    config.consume_fuel(true).epoch_interruption(true);
    let engine = Engine::new(&config).expect("wasmtime engine");
    let clock = engine.weak();
    std::thread::Builder::new()
        .name("plugin-clock".into())
        .spawn(move || {
            while let Some(engine) = clock.upgrade() {
                engine.increment_epoch();
                drop(engine);
                std::thread::sleep(std::time::Duration::from_millis(TICK_MS));
            }
        })
        .expect("plugin clock");
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("gryt", "call", |mut caller: Caller<'_, Ctx>, ptr: u32, len: u32| -> wasmtime::Result<u32> {
            if len > REQUEST_BYTES {
                bail!("plugin {} sent a request over {REQUEST_BYTES} bytes", caller.data().manifest.id);
            }
            let fuel = caller.get_fuel()?;
            let cost = HOST_CALL_FUEL + u64::from(len);
            if fuel < cost {
                return Err(wasmtime::Trap::OutOfFuel.into());
            }
            caller.set_fuel(fuel - cost)?;
            let mut buf = vec![0; len as usize];
            memory(&mut caller)?.read(&caller, ptr as usize, &mut buf)?;
            let Ok(req) = serde_json::from_slice::<Value>(&buf) else {
                bail!("plugin {} sent a request that is not JSON", caller.data().manifest.id);
            };
            let answer = serde_json::to_vec(&op(caller.data_mut(), &req)?)?;
            let n = answer.len() as u32;
            caller.data_mut().answer = answer;
            Ok(n)
        })
        .and_then(|l| {
            l.func_wrap("gryt", "take", |mut caller: Caller<'_, Ctx>, ptr: u32| -> wasmtime::Result<()> {
                let answer = std::mem::take(&mut caller.data_mut().answer);
                memory(&mut caller)?.write(&mut caller, ptr as usize, &answer)?;
                Ok(())
            })
        })
        .expect("plugin imports");
    (engine, linker)
}

pub struct Plugin {
    pub store: Store<Ctx>,
    instance: Instance,
}

impl Plugin {
    pub fn load(engine: &Engine, linker: &Linker<Ctx>, found: &Found, state: std::sync::Weak<crate::http::State>) -> Result<Plugin, String> {
        let main = &found.manifest.main;
        let size = std::fs::metadata(&found.entry).map_err(|e| format!("{main} could not be read: {e}"))?.len();
        if size > MODULE_BYTES {
            return Err(format!("{main} is larger than {MODULE_BYTES} bytes"));
        }
        let bytes = std::fs::read(&found.entry).map_err(|e| format!("{main} could not be read: {e}"))?;
        let module = Module::new(engine, &bytes).map_err(|e| format!("{main} is not a wasm module: {e}"))?;
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_BYTES).memories(1).tables(1).table_elements(TABLE_ELEMENTS).instances(1).build();
        let ctx = Ctx { manifest: found.manifest.clone(), state, subs: vec![], limits, answer: vec![], panic: None };
        let mut store = Store::new(engine, ctx);
        store.limiter(|c| &mut c.limits);
        arm(&mut store).map_err(|e| e.to_string())?;
        let instance = linker.instantiate(&mut store, &module).map_err(|e| text(&e))?;
        Ok(Plugin { store, instance })
    }

    pub fn activate(&mut self) -> Result<(), String> {
        let Some(f) = self.instance.get_func(&mut self.store, "gryt_activate") else { return Ok(()) };
        let f = f.typed::<(), u64>(&self.store).map_err(|e| text(&e))?;
        arm(&mut self.store).map_err(|e| e.to_string())?;
        let r = f.call(&mut self.store, ());
        self.finish(r)
    }

    pub fn deliver(&mut self, delivery: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(delivery).map_err(|e| e.to_string())?;
        let alloc = self.instance.get_typed_func::<u32, u32>(&mut self.store, "gryt_alloc").map_err(|e| text(&e))?;
        let deliver = self.instance.get_typed_func::<(u32, u32), u64>(&mut self.store, "gryt_deliver").map_err(|e| text(&e))?;
        arm(&mut self.store).map_err(|e| e.to_string())?;
        let len = bytes.len() as u32;
        let r = alloc.call(&mut self.store, len).and_then(|ptr| {
            let mem = self.instance.get_memory(&mut self.store, "memory").ok_or_else(|| wasmtime::format_err!("plugin exports no memory"))?;
            mem.write(&mut self.store, ptr as usize, &bytes)?;
            deliver.call(&mut self.store, (ptr, len))
        });
        self.finish(r)
    }

    fn finish(&mut self, r: wasmtime::Result<u64>) -> Result<(), String> {
        let panic = self.store.data_mut().panic.take();
        match r {
            Ok(0) => Ok(()),
            Ok(packed) => {
                let mem = self.instance.get_memory(&mut self.store, "memory").ok_or("the plugin failed and exports no memory")?;
                let (ptr, len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
                let error = mem.data(&self.store).get(ptr..ptr.saturating_add(len)).ok_or("the plugin failed with an error outside its memory")?;
                Err(String::from_utf8_lossy(&error[..len.min(ERROR_BYTES)]).into_owned())
            }
            Err(e) => Err(panic.unwrap_or_else(|| text(&e))),
        }
    }
}

fn arm(store: &mut Store<Ctx>) -> wasmtime::Result<()> {
    store.set_epoch_deadline(CALL_MS / TICK_MS);
    store.set_fuel(FUEL_PER_CALL)
}

fn text(e: &wasmtime::Error) -> String {
    match e.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::OutOfFuel) => format!("it used all {FUEL_PER_CALL} units of fuel"),
        Some(wasmtime::Trap::Interrupt) => format!("it ran for over {CALL_MS} ms"),
        Some(t) => t.to_string(),
        None => e.root_cause().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(capabilities: &[&'static str], wat: &str) -> Result<Plugin, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("gryt-plugin-host-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("p.wasm"), wat).unwrap();
        let manifest = Manifest { id: "p".into(), name: "P".into(), version: "1".into(), main: "p.wasm".into(), description: None, author: None, homepage: None, capabilities: capabilities.to_vec() };
        let (engine, linker) = engine();
        let p = Plugin::load(&engine, &linker, &Found { manifest, entry: dir.join("p.wasm") }, std::sync::Weak::new());
        std::fs::remove_dir_all(&dir).unwrap();
        p
    }

    fn requests(reqs: &[&str]) -> String {
        let mut data = String::new();
        let mut body = String::new();
        let mut at = 0;
        for r in reqs {
            data.push_str(&format!("(data (i32.const {at}) {:?})", r));
            body.push_str(&format!("(drop (call $call (i32.const {at}) (i32.const {})))", r.len()));
            at += r.len() + 8;
        }
        format!(r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (memory (export "memory") 1) {data}
            (func (export "gryt_activate") (result i64) {body} (i64.const 0)))"#)
    }

    #[test]
    fn subscribing_needs_the_capability() {
        let mut p = plugin(&["members:read"], &requests(&[r#"{"op":"on","event":"member:left"}"#, r#"{"op":"on","event":"member:joined"}"#])).unwrap();
        assert_eq!(p.activate(), Ok(()));
        assert_eq!(p.store.data().subs, [Sub::Event("member:left"), Sub::Event("member:joined")]);

        let mut p = plugin(&["members:read"], &requests(&[r#"{"op":"on","event":"message:created"}"#])).unwrap();
        assert_eq!(p.activate(), Err("plugin p subscribed to message:created without declaring messages:read in its manifest".into()));

        let mut p = plugin(&super::super::manifest::CAPABILITIES, &requests(&[r#"{"op":"on","event":"message:deleted"}"#])).unwrap();
        assert_eq!(p.activate(), Err("plugin p subscribed to message:deleted without declaring an event this server does not have in its manifest".into()));
    }

    #[test]
    fn a_plugin_error_and_a_reported_panic_are_the_reason() {
        let err = r#"(module (memory (export "memory") 1) (data (i32.const 16) "nope")
            (func (export "gryt_activate") (result i64) (i64.const 0x1000000004)))"#;
        assert_eq!(plugin(&[], err).unwrap().activate(), Err("nope".into()));
        let outside = r#"(module (memory (export "memory") 1) (func (export "gryt_activate") (result i64) (i64.const 0x10ffffffff)))"#;
        assert_eq!(plugin(&[], outside).unwrap().activate(), Err("the plugin failed with an error outside its memory".into()));
        let long = r#"(module (memory (export "memory") 32) (func (export "gryt_activate") (result i64) (i64.const 0x1000180000)))"#;
        assert_eq!(plugin(&[], long).unwrap().activate().unwrap_err().len(), ERROR_BYTES);
        let panic = requests(&[r#"{"op":"panic","message":"boom at lib.rs:3"}"#]).replace("(i64.const 0)", "unreachable");
        assert_eq!(plugin(&[], &panic).unwrap().activate(), Err("boom at lib.rs:3".into()));
    }

    #[test]
    fn moderation_needs_the_capability_and_a_server() {
        let kick = r#"{"op":"moderation.kick","userId":"u1"}"#;
        assert_eq!(plugin(&["members:read"], &requests(&[kick])).unwrap().activate(), Err("plugin p reached for moderation without declaring moderation in its manifest".into()));
        assert_eq!(answer(&["moderation"], kick), r#"{"ok":false,"reason":"the server is not accepting connections yet"}"#);
    }

    #[test]
    fn topics_need_messaging_and_a_valid_name() {
        let on = |t: &str| requests(&[&format!(r#"{{"op":"messaging.on","topic":"{t}"}}"#)]);
        assert_eq!(plugin(&["members:read"], &on("roster")).unwrap().activate(), Err("plugin p reached for messaging without declaring messaging in its manifest".into()));
        let mut p = plugin(&["messaging"], &on(" roster ")).unwrap();
        assert_eq!(p.activate(), Ok(()));
        assert_eq!(p.store.data().subs, [Sub::Topic("roster".into())]);
        assert_eq!(plugin(&["messaging"], &on("-x")).unwrap().activate(), Err("plugin p subscribed to an invalid topic: a topic may contain letters, digits, dot, dash, colon and underscore, starting with a letter or digit".into()));
        assert_eq!(answer(&["messaging"], r#"{"op":"messaging.send","topic":"roster","data":[]}"#), r#"{"ok":false}"#);
    }

    #[test]
    fn a_delivery_is_written_where_the_plugin_asked() {
        let echo = r#"(module (memory (export "memory") 1)
            (func (export "gryt_alloc") (param i32) (result i32) (i32.const 1024))
            (func (export "gryt_deliver") (param i32 i32) (result i64)
              (i64.or (i64.shl (i64.extend_i32_u (local.get 0)) (i64.const 32)) (i64.extend_i32_u (local.get 1)))))"#;
        let d = json!({ "handler": 0, "event": "member:left", "payload": { "userId": "u1" } });
        assert_eq!(plugin(&[], echo).unwrap().deliver(&d), Err(d.to_string()));
        assert!(plugin(&[], "(module)").unwrap().deliver(&d).unwrap_err().contains("gryt_alloc"));
    }

    #[test]
    fn a_loop_runs_out_of_fuel() {
        let spin = r#"(module (func (export "gryt_activate") (result i64) (loop (br 0)) (i64.const 0)))"#;
        assert_eq!(plugin(&[], spin).unwrap().activate(), Err(format!("it used all {FUEL_PER_CALL} units of fuel")));
        let start = r#"(module (func $s (loop (br 0))) (start $s))"#;
        assert_eq!(plugin(&[], start).err(), Some(format!("it used all {FUEL_PER_CALL} units of fuel")));
    }

    #[test]
    fn handlers_have_a_cap_and_a_host_call_costs_fuel() {
        let on = r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (memory (export "memory") 1)
            (data (i32.const 0) "{\"op\":\"on\",\"event\":\"member:left\"}") (func (export "gryt_activate") (result i64) (local $i i32)
            (loop (drop (call $call (i32.const 0) (i32.const 33))) (local.set $i (i32.add (local.get $i) (i32.const 1))) (br_if 0 (i32.lt_u (local.get $i) (i32.const 300))))
            (i64.const 0)))"#;
        let mut p = plugin(&["members:read"], on).unwrap();
        assert_eq!(p.activate(), Err(format!("plugin p has {MAX_SUBS} handlers already")));
        assert_eq!(p.store.data().subs.len(), MAX_SUBS);
        assert!(p.store.get_fuel().unwrap() < FUEL_PER_CALL - MAX_SUBS as u64 * HOST_CALL_FUEL);
    }

    #[test]
    fn bulk_memory_ops_use_fuel() {
        let fill = r#"(module (memory (export "memory") 1024) (func (export "gryt_activate") (result i64)
            (loop (memory.fill (i32.const 0) (i32.const 1) (i32.const 0x4000000)) (br 0)) (i64.const 0)))"#;
        let started = std::time::Instant::now();
        assert_eq!(plugin(&[], fill).unwrap().activate(), Err(format!("it used all {FUEL_PER_CALL} units of fuel")));
        assert!(started.elapsed() < std::time::Duration::from_millis(CALL_MS));
    }

    #[test]
    fn a_call_stops_at_the_deadline() {
        let spin = r#"(module (func (export "gryt_activate") (result i64) (loop (br 0)) (i64.const 0)))"#;
        let mut p = plugin(&[], spin).unwrap();
        let engine = p.store.engine().clone();
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = done.clone();
        let ticker = std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                engine.increment_epoch();
                std::thread::yield_now();
            }
        });
        let outcome = p.activate();
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        ticker.join().unwrap();
        assert_eq!(outcome, Err(format!("it ran for over {CALL_MS} ms")));
    }

    #[test]
    fn memory_stops_at_the_cap() {
        let pages = MEMORY_BYTES / 65536;
        let grow = format!(r#"(module (memory (export "memory") 1)
            (func (export "gryt_activate") (result i64)
              (if (i32.ne (memory.grow (i32.const {})) (i32.const 1)) (then unreachable))
              (if (i32.ne (memory.grow (i32.const 1)) (i32.const -1)) (then unreachable))
              (i64.const 0)))"#, pages - 1);
        assert_eq!(plugin(&[], &grow).unwrap().activate(), Ok(()));
        let big = format!(r#"(module (memory {}))"#, pages + 1);
        assert!(plugin(&[], &big).is_err());
    }

    #[test]
    fn only_the_two_imports_exist() {
        let wasi = r#"(module (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))))"#;
        assert!(plugin(&[], wasi).err().unwrap().contains("fd_write"));
        let mut p = plugin(&[], &requests(&[r#"{"op":"fs.read"}"#])).unwrap();
        assert_eq!(p.activate(), Err(r#"plugin p asked for "fs.read", which this server does not have"#.into()));
    }

    fn answer(capabilities: &[&'static str], req: &str) -> String {
        let wat = format!(r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (import "gryt" "take" (func $take (param i32)))
            (memory (export "memory") 1) (data (i32.const 0) {req:?})
            (func (export "gryt_activate") (result i64) (local $n i32)
              (local.set $n (call $call (i32.const 0) (i32.const {})))
              (call $take (i32.const 4096))
              (i64.or (i64.const 0x100000000000) (i64.extend_i32_u (local.get $n)))))"#, req.len());
        plugin(capabilities, &wat).unwrap().activate().unwrap_err()
    }

    #[test]
    fn info_answers_through_take() {
        assert_eq!(answer(&["moderation"], r#"{"op":"info"}"#), r#"{"id":"p","capabilities":["moderation"]}"#);
    }
}
