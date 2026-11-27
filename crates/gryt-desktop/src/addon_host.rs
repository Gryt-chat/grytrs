//! `pluginHost.ts` in wasmtime: client addons on one thread of their own, and the window told what they
//! asked for as messages. ADDONS.md has the ABI and the limits.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::addons as ad;
use gryt_core::server_plugins::{Panel, read_panel};
use serde_json::{Value, json};
use wasmtime::{Caller, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, bail};

pub const FUEL_PER_CALL: u64 = 100_000_000;
pub const MEMORY_BYTES: usize = 64 << 20;
pub const TABLE_ELEMENTS: usize = 10_000;
pub const MODULE_BYTES: u64 = 32 << 20;
pub const REQUEST_BYTES: u32 = 1 << 20;
pub const MIN_TIMER_MS: u64 = 1_000;
pub const MAX_TIMERS: usize = 16;

/// `METHOD_CAPABILITY`, word for word.
const METHODS: [(&str, &str); 12] = [
    ("setActivity", "status"),
    ("messaging.send", "messaging"),
    ("messaging.subscribe", "messaging"),
    ("messaging.servers", "messaging"),
    ("ui.panel", "display"),
    ("ui.clear", "display"),
    ("processes.running", "processes"),
    ("processes.subscribe", "processes"),
    ("media.current", "media"),
    ("media.subscribe", "media"),
    ("activity.set", "activity"),
    ("activity.clear", "activity"),
];

/// What the window knows that an addon may ask for. The window keeps it current.
#[derive(Debug, Default, Clone)]
pub struct World {
    pub version: String,
    pub theme: Value,
    /// Host to the ids of the plugins it announced.
    pub servers: BTreeMap<String, Vec<String>>,
    pub running: Vec<String>,
    pub media: Value,
}

/// What an addon asked the window to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Status(String),
    Panel(String, Panel),
    ClearPanel,
    Send { topic: String, data: Value, host: Option<String> },
    Card(Option<Value>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sub {
    Event(&'static str),
    Topic(String),
    Processes,
    Media,
    Timer,
}

/// The stored grant for an addon id, as `addons.capabilities.<id>` holds it.
pub type Grants = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub struct Ctx {
    id: String,
    name: String,
    declared: Vec<&'static str>,
    grants: Grants,
    world: Arc<Mutex<World>>,
    /// In the order the addon subscribed: a delivery names its handler by position here.
    pub subs: Vec<Sub>,
    pub effects: Vec<Effect>,
    pub timers: Vec<(Instant, usize)>,
    limits: StoreLimits,
    answer: Vec<u8>,
    panic: Option<String>,
}

/// `requireTopic`: the listener key joins id and topic with a newline, so a topic can't carry one.
fn topic(id: &str, v: Option<&Value>) -> Result<String, String> {
    let t = v.and_then(Value::as_str).unwrap_or_default();
    let ok = t.len() <= 64 && t.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    if ok {
        Ok(t.to_string())
    } else {
        Err(format!("[gryt] \"{id}\" used an invalid topic. A topic is up to 64 letters, digits, dot, dash, colon or underscore, starting with a letter or digit."))
    }
}

/// `serve`: one call, or the reason it's refused. Declared and granted are both read on every call.
fn serve(ctx: &mut Ctx, req: &Value) -> Result<Value, String> {
    let id = ctx.id.clone();
    let method = req.get("op").and_then(Value::as_str).unwrap_or_default();
    let str_of = |k: &str| req.get(k).and_then(Value::as_str);
    match method {
        "info" => {
            let w = ctx.world.lock().expect("addon world");
            return Ok(json!({ "id": id, "version": w.version, "theme": w.theme }));
        }
        "log" => {
            let line = format!("[addon:{id}] {}", str_of("message").unwrap_or_default());
            match str_of("level") {
                Some("info") => println!("{line}"),
                Some("warn" | "error") => eprintln!("{line}"),
                _ => return Err(format!("\"{id}\" logged at a level Gryt does not have.")),
            }
            return Ok(Value::Null);
        }
        "panic" => {
            ctx.panic = str_of("message").map(str::to_string);
            return Ok(Value::Null);
        }
        "on" => {
            let event = match str_of("event") {
                Some("themeChange") => "themeChange",
                Some("cleanup") => "cleanup",
                other => return Err(format!("\"{id}\" listened for {}, which Gryt does not have.", other.unwrap_or_default())),
            };
            ctx.subs.push(Sub::Event(event));
            return Ok(Value::Null);
        }
        "timer" => {
            if ctx.timers.len() >= MAX_TIMERS {
                return Err(format!("\"{id}\" has {MAX_TIMERS} timers waiting already."));
            }
            let ms = req.get("ms").and_then(Value::as_u64).unwrap_or(0).max(MIN_TIMER_MS);
            ctx.timers.push((Instant::now() + Duration::from_millis(ms), ctx.subs.len()));
            ctx.subs.push(Sub::Timer);
            return Ok(Value::Null);
        }
        _ => {}
    }
    let Some(&(_, needs)) = METHODS.iter().find(|(m, _)| *m == method) else {
        return Err(format!("\"{id}\" called {method}, which Gryt does not have."));
    };
    if !ad::addon_may((ctx.grants)(&id).as_deref(), needs, &ctx.declared) {
        return Err(format!(
            "\"{id}\" has no permission for {method}. Add \"capabilities\": [\"{needs}\"] to its manifest, then allow it in Settings, Addons."
        ));
    }
    let w = ctx.world.clone();
    let world = || w.lock().expect("addon world").clone();
    match method {
        "setActivity" => ctx.effects.push(Effect::Status(str_of("activity").unwrap_or_default().to_string())),
        "messaging.send" => {
            let topic = topic(&id, req.get("topic"))?;
            let host = str_of("host").map(str::to_string);
            ctx.effects.push(Effect::Send { topic, data: req.get("data").cloned().unwrap_or(Value::Null), host });
        }
        "messaging.subscribe" => {
            let topic = topic(&id, req.get("topic"))?;
            ctx.subs.push(Sub::Topic(topic));
        }
        "messaging.servers" => return Ok(json!(world().servers.iter().filter(|(_, ids)| ids.contains(&id)).map(|(h, _)| h).collect::<Vec<_>>())),
        "ui.panel" => {
            // Read here rather than trusted: its rows usually came from other people's clients.
            let panel = read_panel(req.get("panel").unwrap_or(&Value::Null)).map_err(|r| format!("\"{id}\" sent something that is not a panel: {r}"))?;
            ctx.effects.push(Effect::Panel(ctx.name.clone(), panel));
        }
        "ui.clear" => ctx.effects.push(Effect::ClearPanel),
        "processes.running" => return Ok(json!(world().running)),
        "processes.subscribe" => ctx.subs.push(Sub::Processes),
        "media.current" => return Ok(world().media),
        "media.subscribe" => ctx.subs.push(Sub::Media),
        "activity.set" => ctx.effects.push(Effect::Card(req.get("card").cloned().filter(|c| !c.is_null()))),
        _ => ctx.effects.push(Effect::Card(None)),
    }
    Ok(Value::Null)
}

fn memory(caller: &mut Caller<'_, Ctx>) -> wasmtime::Result<Memory> {
    match caller.get_export("memory") {
        Some(wasmtime::Extern::Memory(m)) => Ok(m),
        _ => bail!("\"{}\" exports no memory", caller.data().id),
    }
}

/// Shared by every addon: the engine with fuel on, and the only two imports a module may have.
pub fn engine() -> (Engine, Linker<Ctx>) {
    let mut config = wasmtime::Config::new();
    config.consume_fuel(true);
    let engine = Engine::new(&config).expect("wasmtime engine");
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("gryt", "call", |mut caller: Caller<'_, Ctx>, ptr: u32, len: u32| -> wasmtime::Result<u32> {
            if len > REQUEST_BYTES {
                bail!("\"{}\" sent a request over {REQUEST_BYTES} bytes", caller.data().id);
            }
            let mut buf = vec![0; len as usize];
            memory(&mut caller)?.read(&caller, ptr as usize, &mut buf)?;
            let Ok(req) = serde_json::from_slice::<Value>(&buf) else {
                bail!("\"{}\" sent a request that is not JSON", caller.data().id);
            };
            let answer = match serve(caller.data_mut(), &req) {
                Ok(value) => json!({ "ok": true, "value": value }),
                Err(error) => json!({ "ok": false, "error": error }),
            };
            let answer = serde_json::to_vec(&answer)?;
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
        .expect("addon imports");
    (engine, linker)
}

/// What a call into the addon came to. A trap means the instance can't be trusted again, so it stops.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ok,
    Failed(String),
    Trapped(String),
}

pub struct Addon {
    pub store: Store<Ctx>,
    instance: Instance,
}

/// `main`, only from inside the addon's own folder.
fn entry(dir: &Path, main: &str) -> Result<PathBuf, String> {
    let root = dir.canonicalize().map_err(|e| format!("{} could not be read: {e}", dir.display()))?;
    let path = root.join(main).canonicalize().map_err(|e| format!("{main} could not be read: {e}"))?;
    if path.starts_with(&root) { Ok(path) } else { Err(format!("{main} is outside the addon's folder")) }
}

impl Addon {
    /// Compiled and instantiated with the limits on. Anything wrong is why it didn't start.
    pub fn load(engine: &Engine, linker: &Linker<Ctx>, id: &str, dir: &Path, manifest: &Value, grants: Grants, world: Arc<Mutex<World>>) -> Result<Addon, String> {
        let main = manifest.get("main").and_then(Value::as_str).unwrap_or_default();
        let path = entry(dir, main)?;
        let size = std::fs::metadata(&path).map_err(|e| format!("{main} could not be read: {e}"))?.len();
        if size > MODULE_BYTES {
            return Err(format!("{main} is larger than {MODULE_BYTES} bytes"));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{main} could not be read: {e}"))?;
        let module = Module::new(engine, &bytes).map_err(|e| format!("{main} is not a wasm module: {e}"))?;
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_BYTES).memories(1).tables(1).table_elements(TABLE_ELEMENTS).instances(1).build();
        let ctx = Ctx {
            id: id.to_string(),
            name: manifest.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
            declared: ad::declared_capabilities(manifest.get("capabilities").unwrap_or(&Value::Null)),
            grants,
            world,
            subs: vec![],
            effects: vec![],
            timers: vec![],
            limits,
            answer: vec![],
            panic: None,
        };
        let mut store = Store::new(engine, ctx);
        store.limiter(|c| &mut c.limits);
        store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let instance = linker.instantiate(&mut store, &module).map_err(|e| text(&e))?;
        Ok(Addon { store, instance })
    }

    /// `activate`. Exporting none is allowed.
    pub fn activate(&mut self) -> Outcome {
        let Some(f) = self.instance.get_func(&mut self.store, "gryt_activate") else { return Outcome::Ok };
        let r = f.typed::<(), u64>(&self.store).and_then(|f| {
            self.store.set_fuel(FUEL_PER_CALL)?;
            f.call(&mut self.store, ())
        });
        self.finish(r)
    }

    /// Every handler `want` matches, each called and counted on its own.
    pub fn deliver(&mut self, event: &str, payload: &Value, want: impl Fn(&Sub) -> bool) -> Outcome {
        let handlers: Vec<usize> = self.store.data().subs.iter().enumerate().filter(|(_, s)| want(s)).map(|(i, _)| i).collect();
        for n in handlers {
            match self.deliver_to(n, event, payload) {
                Outcome::Ok => {}
                Outcome::Failed(e) => eprintln!("[addon:{}] threw handling {event}: {e}", self.store.data().id),
                trapped => return trapped,
            }
        }
        Outcome::Ok
    }

    /// The timers that are due, once each.
    pub fn fire_timers(&mut self, now: Instant) -> Outcome {
        let (due, waiting) = std::mem::take(&mut self.store.data_mut().timers).into_iter().partition::<Vec<_>, _>(|(at, _)| *at <= now);
        self.store.data_mut().timers = waiting;
        for (_, n) in due {
            match self.deliver_to(n, "timer", &Value::Null) {
                Outcome::Failed(e) => eprintln!("[addon:{}] threw handling timer: {e}", self.store.data().id),
                Outcome::Ok => {}
                trapped => return trapped,
            }
        }
        Outcome::Ok
    }

    fn deliver_to(&mut self, n: usize, event: &str, payload: &Value) -> Outcome {
        let bytes = serde_json::to_vec(&json!({ "handler": n, "event": event, "payload": payload })).expect("delivery");
        let r = (|| {
            let alloc = self.instance.get_typed_func::<u32, u32>(&mut self.store, "gryt_alloc")?;
            let deliver = self.instance.get_typed_func::<(u32, u32), u64>(&mut self.store, "gryt_deliver")?;
            self.store.set_fuel(FUEL_PER_CALL)?;
            let len = bytes.len() as u32;
            let ptr = alloc.call(&mut self.store, len)?;
            let mem = self.instance.get_memory(&mut self.store, "memory").ok_or_else(|| wasmtime::format_err!("the addon exports no memory"))?;
            mem.write(&mut self.store, ptr as usize, &bytes)?;
            deliver.call(&mut self.store, (ptr, len))
        })();
        self.finish(r)
    }

    /// A packed `ptr << 32 | len` is the addon's own error; a trap is a panic it reported, or the trap.
    fn finish(&mut self, r: wasmtime::Result<u64>) -> Outcome {
        let panic = self.store.data_mut().panic.take();
        match r {
            Ok(0) => Outcome::Ok,
            Ok(packed) => {
                let mut buf = vec![0; (packed & 0xffff_ffff) as usize];
                let Some(mem) = self.instance.get_memory(&mut self.store, "memory") else { return Outcome::Trapped("the addon failed and exports no memory".into()) };
                match mem.read(&self.store, (packed >> 32) as usize, &mut buf) {
                    Ok(()) => Outcome::Failed(String::from_utf8_lossy(&buf).into_owned()),
                    Err(e) => Outcome::Trapped(e.to_string()),
                }
            }
            Err(e) => Outcome::Trapped(panic.unwrap_or_else(|| text(&e))),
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

/// What the window tells the addon thread.
pub enum Command {
    Start { id: String, dir: PathBuf, manifest: Value },
    Stop(String),
    Theme(Value),
    Processes(Vec<String>),
    Media(Value),
    Message { id: String, host: String, topic: String, data: Value },
}

/// The addon thread. What addons ask for comes back on `effects` as `(addon id, effect)`, then `wake`.
pub fn spawn(world: Arc<Mutex<World>>, grants: Grants, effects: Sender<(String, Effect)>, wake: fn()) -> Sender<Command> {
    let (tx, rx) = channel();
    std::thread::Builder::new().name("addons".into()).spawn(move || run(rx, world, grants, effects, wake)).expect("addon thread");
    tx
}

fn run(rx: Receiver<Command>, world: Arc<Mutex<World>>, grants: Grants, effects: Sender<(String, Effect)>, wake: fn()) {
    let (engine, linker) = engine();
    let mut addons: BTreeMap<String, Addon> = BTreeMap::new();
    // Effects go out before a trap's clean-up, so a status an addon cleared on its way down stays cleared.
    let drain = |id: &str, a: &mut Addon| {
        for e in a.store.data_mut().effects.drain(..) {
            let _ = effects.send((id.to_string(), e));
        }
    };
    let stopped = |id: &str| {
        let _ = effects.send((id.to_string(), Effect::ClearPanel));
        let _ = effects.send((id.to_string(), Effect::Card(None)));
    };
    loop {
        let next = addons.values().flat_map(|a| a.store.data().timers.iter().map(|(at, _)| *at)).min();
        let wait = next.map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(Instant::now()));
        let cmd = match rx.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut outcomes: Vec<(String, Outcome)> = Vec::new();
        match cmd {
            Some(Command::Start { id, dir, manifest }) => {
                if let Some(mut old) = addons.remove(&id) {
                    old.deliver("cleanup", &Value::Null, |s| *s == Sub::Event("cleanup"));
                    drain(&id, &mut old);
                    stopped(&id);
                }
                match Addon::load(&engine, &linker, &id, &dir, &manifest, grants.clone(), world.clone()) {
                    Ok(mut a) => {
                        let o = a.activate();
                        drain(&id, &mut a);
                        addons.insert(id.clone(), a);
                        outcomes.push((id, o));
                    }
                    Err(e) => eprintln!("[AddonLoader] \"{id}\" failed to start: {e}"),
                }
            }
            Some(Command::Stop(id)) => {
                if let Some(mut a) = addons.remove(&id) {
                    a.deliver("cleanup", &Value::Null, |s| *s == Sub::Event("cleanup"));
                    drain(&id, &mut a);
                    stopped(&id);
                }
            }
            Some(Command::Theme(theme)) => {
                world.lock().expect("addon world").theme = theme.clone();
                for (id, a) in addons.iter_mut() {
                    outcomes.push((id.clone(), a.deliver("themeChange", &theme, |s| *s == Sub::Event("themeChange"))));
                }
            }
            Some(Command::Processes(running)) => {
                let mut w = world.lock().expect("addon world");
                if w.running == running {
                    continue;
                }
                w.running = running.clone();
                drop(w);
                for (id, a) in addons.iter_mut() {
                    outcomes.push((id.clone(), a.deliver("processes", &json!(running), |s| *s == Sub::Processes)));
                }
            }
            Some(Command::Media(playing)) => {
                let mut w = world.lock().expect("addon world");
                if w.media == playing {
                    continue;
                }
                w.media = playing.clone();
                drop(w);
                for (id, a) in addons.iter_mut() {
                    outcomes.push((id.clone(), a.deliver("media", &playing, |s| *s == Sub::Media)));
                }
            }
            Some(Command::Message { id, host, topic, data }) => {
                if let Some(a) = addons.get_mut(&id) {
                    let event = format!("message:{topic}");
                    outcomes.push((id, a.deliver(&event, &json!({ "host": host, "topic": topic, "data": data }), |s| *s == Sub::Topic(topic.clone()))));
                }
            }
            None => {
                let now = Instant::now();
                for (id, a) in addons.iter_mut() {
                    outcomes.push((id.clone(), a.fire_timers(now)));
                }
            }
        }
        for (id, o) in outcomes {
            let Some(a) = addons.get_mut(&id) else { continue };
            drain(&id, a);
            match o {
                Outcome::Ok => {}
                Outcome::Failed(e) => {
                    eprintln!("[AddonLoader] \"{id}\" failed to start: {e}");
                    addons.remove(&id);
                    stopped(&id);
                }
                Outcome::Trapped(e) => {
                    eprintln!("[AddonLoader] \"{id}\" crashed: {e}");
                    addons.remove(&id);
                    stopped(&id);
                }
            }
        }
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addon(capabilities: &[&str], granted: &[&str], wat: &str) -> Result<Addon, String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("gryt-addon-host-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Text is fine: the `wat` feature is on for tests.
        std::fs::write(dir.join("a.wasm"), wat).unwrap();
        let manifest = json!({ "id": "a", "name": "A", "version": "1", "type": "plugin", "main": "a.wasm", "capabilities": capabilities });
        let stored = ad::grant_value(granted);
        let grants: Grants = Arc::new(move |id| (id == "a").then(|| stored.clone()));
        let mut world = World { version: "1.2.3".into(), ..Default::default() };
        world.servers.insert("h1".into(), vec!["a".into()]);
        world.servers.insert("h2".into(), vec!["b".into()]);
        world.running = vec!["factorio.exe".into()];
        let (engine, linker) = engine();
        let a = Addon::load(&engine, &linker, "a", &dir, &manifest, grants, Arc::new(Mutex::new(world)));
        std::fs::remove_dir_all(&dir).unwrap();
        a
    }

    /// A module whose `gryt_activate` sends each request and keeps every answer, read back with `answers`.
    fn requests(reqs: &[&str]) -> String {
        let mut data = String::new();
        let mut body = String::new();
        let mut at = 0;
        for r in reqs {
            data.push_str(&format!("(data (i32.const {at}) {:?})", r));
            body.push_str(&format!("(drop (call $call (i32.const {at}) (i32.const {}))) (call $take (i32.const {}))", r.len(), 65536 + at));
            at += 1024;
        }
        format!(
            r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (import "gryt" "take" (func $take (param i32)))
            (memory (export "memory") 2) {data}
            (func (export "gryt_alloc") (param i32) (result i32) (i32.const 32768))
            (func (export "gryt_deliver") (param i32 i32) (result i64) (i64.const 0))
            (func (export "gryt_activate") (result i64) {body} (i64.const 0)))"#
        )
    }

    fn answers(a: &mut Addon, n: usize) -> Vec<Value> {
        let mem = a.instance.get_memory(&mut a.store, "memory").unwrap();
        (0..n)
            .map(|i| {
                let mut buf = vec![0; 1024];
                mem.read(&a.store, 65536 + i * 1024, &mut buf).unwrap();
                let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
                serde_json::from_slice(&buf[..end]).unwrap()
            })
            .collect()
    }

    fn run(caps: &[&str], granted: &[&str], reqs: &[&str]) -> (Vec<Value>, Addon) {
        let mut a = addon(caps, granted, &requests(reqs)).unwrap();
        assert_eq!(a.activate(), Outcome::Ok);
        (answers(&mut a, reqs.len()), a)
    }

    #[test]
    fn a_call_needs_the_capability_declared_and_granted() {
        let reqs = [r#"{"op":"setActivity","activity":"x"}"#, r#"{"op":"ui.clear"}"#, r#"{"op":"media.current"}"#, r#"{"op":"nope"}"#];
        let (got, a) = run(&["status", "display"], &["status", "media"], &reqs);
        assert_eq!(got[0], json!({ "ok": true, "value": null }));
        assert_eq!(got[1]["error"], r#""a" has no permission for ui.clear. Add "capabilities": ["display"] to its manifest, then allow it in Settings, Addons."#);
        assert_eq!(got[2]["error"], r#""a" has no permission for media.current. Add "capabilities": ["media"] to its manifest, then allow it in Settings, Addons."#);
        assert_eq!(got[3]["error"], r#""a" called nope, which Gryt does not have."#);
        assert_eq!(a.store.data().effects, [Effect::Status("x".into())]);
    }

    #[test]
    fn answers_come_from_the_world() {
        let reqs = [r#"{"op":"info"}"#, r#"{"op":"messaging.servers"}"#, r#"{"op":"processes.running"}"#];
        let (got, _) = run(&["messaging", "processes"], &["messaging", "processes"], &reqs);
        assert_eq!(got[0]["value"], json!({ "id": "a", "version": "1.2.3", "theme": null }));
        assert_eq!(got[1]["value"], json!(["h1"]));
        assert_eq!(got[2]["value"], json!(["factorio.exe"]));
    }

    #[test]
    fn panels_and_topics_are_read_not_trusted() {
        let reqs = [
            r#"{"op":"ui.panel","panel":{"title":"Playing\u202e now","rows":[{"label":"mira","value":"Factorio"},{"nolabel":1}]}}"#,
            r#"{"op":"ui.panel","panel":{"rows":[]}}"#,
            r#"{"op":"messaging.subscribe","topic":"roster"}"#,
            r#"{"op":"messaging.subscribe","topic":"a\nb"}"#,
            r#"{"op":"messaging.send","topic":"playing","data":{"v":1},"host":"h1"}"#,
        ];
        let (got, a) = run(&["display", "messaging"], &["display", "messaging"], &reqs);
        assert_eq!(got[1]["error"], r#""a" sent something that is not a panel: title has to be a non-empty string"#);
        assert!(got[3]["error"].as_str().unwrap().contains("used an invalid topic"));
        let fx = &a.store.data().effects;
        let Effect::Panel(name, p) = &fx[0] else { panic!("{fx:?}") };
        assert_eq!((name.as_str(), p.title.as_str(), p.rows.len()), ("A", "Playing now", 1));
        assert_eq!(fx[1], Effect::Send { topic: "playing".into(), data: json!({ "v": 1 }), host: Some("h1".into()) });
        assert_eq!(a.store.data().subs, [Sub::Topic("roster".into())]);
    }

    #[test]
    fn timers_have_a_floor_and_a_cap() {
        let mut reqs = vec![r#"{"op":"timer","ms":0}"#; MAX_TIMERS + 1];
        reqs.push(r#"{"op":"on","event":"cleanup"}"#);
        let (got, a) = run(&[], &[], &reqs);
        assert_eq!(got[MAX_TIMERS]["error"], format!("\"a\" has {MAX_TIMERS} timers waiting already."));
        let first = a.store.data().timers[0].0;
        assert!(first >= Instant::now() + Duration::from_millis(MIN_TIMER_MS - 100));
        assert_eq!(a.store.data().subs.last(), Some(&Sub::Event("cleanup")));
    }

    #[test]
    fn running_out_of_fuel_or_memory_traps() {
        let spin = r#"(module (memory (export "memory") 1) (func (export "gryt_activate") (result i64) (loop (br 0)) (i64.const 0)))"#;
        assert_eq!(addon(&[], &[], spin).unwrap().activate(), Outcome::Trapped(format!("it used all {FUEL_PER_CALL} units of fuel")));

        // 2000 pages is past the cap, so the grow answers -1 and the module returns 0.
        let big = r#"(module (memory (export "memory") 1) (func (export "gryt_activate") (result i64)
            (if (i32.eq (memory.grow (i32.const 2000)) (i32.const -1)) (then (return (i64.const 0)))) unreachable))"#;
        assert_eq!(addon(&[], &[], big).unwrap().activate(), Outcome::Ok);
    }

    #[test]
    fn imports_beyond_the_two_and_files_outside_the_folder_are_refused() {
        let wasi = r#"(module (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32))))"#;
        assert!(addon(&[], &[], wasi).err().unwrap().contains("wasi_snapshot_preview1"));
        let dir = std::env::temp_dir().join(format!("gryt-addon-entry-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("out.wasm"), "").unwrap();
        assert_eq!(entry(&dir.join("in"), "../out.wasm"), Err("../out.wasm is outside the addon's folder".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_error_is_logged_and_the_addon_keeps_running() {
        let wat = r#"(module (memory (export "memory") 1) (data (i32.const 16) "nope")
            (func (export "gryt_alloc") (param i32) (result i32) (i32.const 1024))
            (func (export "gryt_deliver") (param i32 i32) (result i64) (i64.const 0x0000001000000004)))"#;
        let mut a = addon(&[], &[], wat).unwrap();
        a.store.data_mut().subs = vec![Sub::Processes, Sub::Media, Sub::Processes];
        assert_eq!(a.deliver_to(0, "processes", &json!([])), Outcome::Failed("nope".into()));
        assert_eq!(a.deliver("processes", &json!([]), |s| *s == Sub::Processes), Outcome::Ok);
    }

    /// The `presence` example over the addon thread. Build it as ADDONS.md says and point `GRYT_PRESENCE_DIR` at its folder.
    #[test]
    #[ignore]
    fn presence_runs() {
        let dir = PathBuf::from(std::env::var("GRYT_PRESENCE_DIR").expect("GRYT_PRESENCE_DIR"));
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
        let mut w = World::default();
        w.servers.insert("h1".into(), vec!["presence".into()]);
        w.running = vec!["Factorio".into()];
        let stored = ad::grant_value(&ad::CAPABILITIES);
        let (etx, erx) = channel();
        let tx = spawn(Arc::new(Mutex::new(w)), Arc::new(move |_| Some(stored.clone())), etx, || {});
        let got = |n: usize| (0..n).map(|_| erx.recv_timeout(Duration::from_secs(5)).unwrap().1).collect::<Vec<_>>();
        tx.send(Command::Start { id: "presence".into(), dir, manifest }).unwrap();
        assert_eq!(got(3), [
            Effect::Status("🎮 Factorio".into()),
            Effect::Send { topic: "hello".into(), data: json!({ "v": 1 }), host: Some("h1".into()) },
            Effect::Send { topic: "playing".into(), data: json!({ "v": 1, "game": "Factorio" }), host: Some("h1".into()) },
        ]);
        tx.send(Command::Message { id: "presence".into(), host: "h1".into(), topic: "roster".into(), data: json!([{ "who": "mira", "game": "Factorio" }, { "who": 1 }]) }).unwrap();
        let Effect::Panel(name, p) = &got(1)[0] else { panic!() };
        assert_eq!((name.as_str(), p.title.as_str(), p.rows.len(), p.rows[0].value.as_deref()), ("Presence", "Playing now", 1, Some("Factorio")));
        tx.send(Command::Stop("presence".into())).unwrap();
        assert_eq!(got(4), [Effect::Status(String::new()), Effect::ClearPanel, Effect::ClearPanel, Effect::Card(None)]);
    }
}
