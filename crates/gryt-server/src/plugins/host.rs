//! One plugin module in wasmtime, and the two imports it may call. PLUGINS.md has the ABI and the limits.

use serde_json::{Value, json};
use wasmtime::{Caller, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, bail};

use super::manifest::{Found, Manifest};

pub const FUEL_PER_CALL: u64 = 100_000_000;
pub const MEMORY_BYTES: usize = 64 << 20;
pub const TABLE_ELEMENTS: usize = 10_000;
pub const MODULE_BYTES: u64 = 32 << 20;
pub const REQUEST_BYTES: u32 = 1 << 20;

/// `EVENT_CAPABILITY`: every event and the capability that hears it.
pub const EVENTS: [(&str, &str); 3] = [("message:created", "messages:read"), ("member:joined", "members:read"), ("member:left", "members:read")];

#[derive(Debug, Clone, PartialEq)]
pub enum Sub {
    Event(&'static str),
    Topic(String),
}

pub struct Ctx {
    pub manifest: Manifest,
    /// Dangling until the server is up, and in tests, which is TS's "not accepting connections yet".
    pub state: std::sync::Weak<crate::http::State>,
    /// In the order the plugin subscribed: a delivery names its handler by position here.
    pub subs: Vec<Sub>,
    limits: StoreLimits,
    answer: Vec<u8>,
    panic: Option<String>,
}

/// `CapabilityError`, word for word.
fn capability_error(id: &str, what: &str, capability: &str) -> wasmtime::Error {
    let verb = if what == capability { "reached for" } else { "subscribed to" };
    wasmtime::format_err!("plugin {id} {verb} {what} without declaring {capability} in its manifest")
}

pub fn needs(m: &Manifest, what: &str, capability: &str) -> wasmtime::Result<()> {
    if m.capabilities.contains(&capability) { Ok(()) } else { Err(capability_error(&m.id, what, capability)) }
}

/// One request from the plugin. An `Err` traps it, which is where TS throws.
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
            ctx.subs.push(Sub::Event(name));
            Ok(json!({}))
        }
        "messaging.on" => {
            needs(m, "messaging", "messaging")?;
            let topic = super::messaging::read_topic(req.get("topic")).map_err(|r| wasmtime::format_err!("plugin {} subscribed to an invalid topic: {r}", m.id))?;
            ctx.subs.push(Sub::Topic(topic));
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

/// Shared by every plugin: the engine with fuel on, and the only two imports a module may have.
pub fn engine() -> (Engine, Linker<Ctx>) {
    let mut config = wasmtime::Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).expect("wasmtime engine");
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("gryt", "call", |mut caller: Caller<'_, Ctx>, ptr: u32, len: u32| -> wasmtime::Result<u32> {
            if len > REQUEST_BYTES {
                bail!("plugin {} sent a request over {REQUEST_BYTES} bytes", caller.data().manifest.id);
            }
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
    /// Compiled and instantiated with the limits on. Anything wrong is the reason it was skipped.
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
        store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let instance = linker.instantiate(&mut store, &module).map_err(|e| text(&e))?;
        Ok(Plugin { store, instance })
    }

    /// `activate`. Exporting none is allowed, as in TS.
    pub fn activate(&mut self) -> Result<(), String> {
        let Some(f) = self.instance.get_func(&mut self.store, "gryt_activate") else { return Ok(()) };
        let f = f.typed::<(), u64>(&self.store).map_err(|e| text(&e))?;
        self.store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let r = f.call(&mut self.store, ());
        self.finish(r)
    }

    /// One delivery to handler `n`, written into memory the plugin allocates for it.
    pub fn deliver(&mut self, delivery: &Value) -> Result<(), String> {
        let bytes = serde_json::to_vec(delivery).map_err(|e| e.to_string())?;
        let alloc = self.instance.get_typed_func::<u32, u32>(&mut self.store, "gryt_alloc").map_err(|e| text(&e))?;
        let deliver = self.instance.get_typed_func::<(u32, u32), u64>(&mut self.store, "gryt_deliver").map_err(|e| text(&e))?;
        self.store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let len = bytes.len() as u32;
        let r = alloc.call(&mut self.store, len).and_then(|ptr| {
            let mem = self.instance.get_memory(&mut self.store, "memory").ok_or_else(|| wasmtime::format_err!("plugin exports no memory"))?;
            mem.write(&mut self.store, ptr as usize, &bytes)?;
            deliver.call(&mut self.store, (ptr, len))
        });
        self.finish(r)
    }

    /// A packed `ptr << 32 | len` is the plugin's own error; a trap is a panic it reported, or the trap.
    fn finish(&mut self, r: wasmtime::Result<u64>) -> Result<(), String> {
        let panic = self.store.data_mut().panic.take();
        match r {
            Ok(0) => Ok(()),
            Ok(packed) => {
                let mut buf = vec![0; (packed & 0xffff_ffff) as usize];
                let mem = self.instance.get_memory(&mut self.store, "memory").ok_or("the plugin failed and exports no memory")?;
                mem.read(&self.store, (packed >> 32) as usize, &mut buf).map_err(|e| e.to_string())?;
                Err(String::from_utf8_lossy(&buf).into_owned())
            }
            Err(e) => Err(panic.unwrap_or_else(|| text(&e))),
        }
    }
}

/// The cause rather than wasmtime's wrapper around it, so the log names what went wrong.
fn text(e: &wasmtime::Error) -> String {
    match e.downcast_ref::<wasmtime::Trap>() {
        Some(wasmtime::Trap::OutOfFuel) => format!("it used all {FUEL_PER_CALL} units of fuel"),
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
        // Text is fine: the `wat` feature is on for tests.
        std::fs::write(dir.join("p.wasm"), wat).unwrap();
        let manifest = Manifest { id: "p".into(), name: "P".into(), version: "1".into(), main: "p.wasm".into(), description: None, author: None, homepage: None, capabilities: capabilities.to_vec() };
        let (engine, linker) = engine();
        let p = Plugin::load(&engine, &linker, &Found { manifest, entry: dir.join("p.wasm") }, std::sync::Weak::new());
        std::fs::remove_dir_all(&dir).unwrap();
        p
    }

    /// A module whose `gryt_activate` sends each request in turn and traps on the first refusal.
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

    /// The answer to one request, which the module hands back as its error so the test can read it.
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
