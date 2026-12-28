use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::addons as ad;
use gryt_core::profile_settings::ACTIVITY_MAX;
use gryt_core::server_plugins::{Panel, read_panel};
use serde_json::{Value, json};
use wasmi::{Caller, Engine, Error, Extern, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TrapCode, TypedFunc, TypedResumableCall, WasmParams, WasmResults};

pub const FUEL_PER_CALL: u64 = 400_000_000;
pub const MEMORY_BYTES: usize = 64 << 20;
pub const TABLE_ELEMENTS: usize = 10_000;
pub const MODULE_BYTES: u64 = 32 << 20;
pub const REQUEST_BYTES: u32 = 1 << 20;
pub const MIN_TIMER_MS: u64 = 1_000;
pub const MAX_TIMERS: usize = 16;
pub const MAX_SUBS: usize = 256;
pub const MAX_EFFECTS: usize = 32;
pub const SEND_BYTES: usize = 8 << 10;
pub const HOST_CALL_FUEL: u64 = 40_000;
pub const CALL_MS: u64 = 2_000;
// wasmi has no clock, so a call gets its fuel in slices with a look at the time between them.
const FUEL_SLICE: u64 = 10_000_000;
pub const ERROR_BYTES: usize = 1 << 20;
pub const CPU_WINDOW: Duration = Duration::from_secs(10);
pub const CPU_SHARE: Duration = Duration::from_secs(2);
pub const STATUS_GAP: Duration = Duration::from_secs(5);
const CARD_TEXT: usize = 256;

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

#[derive(Debug, Default, Clone)]
pub struct World {
    pub version: String,
    pub theme: Value,
    pub servers: BTreeMap<String, Vec<String>>,
    pub running: Vec<String>,
    pub media: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Status(String),
    Panel(String, Panel),
    ClearPanel,
    Send { topic: String, data: Value, host: Option<String> },
    Card(Option<Value>),
    Media(bool),
    Stopped(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sub {
    Event(&'static str),
    Topic(String),
    Processes,
    Media,
    Timer,
}

pub type Grants = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub struct Ctx {
    id: String,
    name: String,
    declared: Vec<&'static str>,
    grants: Grants,
    grant: String,
    world: Arc<Mutex<World>>,
    pub subs: BTreeMap<usize, Sub>,
    next_handler: usize,
    pub effects: Vec<Effect>,
    pub timers: Vec<(Instant, usize)>,
    limits: StoreLimits,
    pub reserve: u64,
    answer: Vec<u8>,
    panic: Option<String>,
}

fn topic(id: &str, v: Option<&Value>) -> Result<String, String> {
    let t = v.and_then(Value::as_str).unwrap_or_default();
    let ok = t.len() <= 64 && t.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b));
    if ok {
        Ok(t.to_string())
    } else {
        Err(format!("[gryt] \"{id}\" used an invalid topic. A topic is up to 64 letters, digits, dot, dash, colon or underscore, starting with a letter or digit."))
    }
}

fn listen(ctx: &mut Ctx, sub: Sub) -> Result<usize, String> {
    if ctx.subs.len() >= MAX_SUBS {
        return Err(format!("\"{}\" has {MAX_SUBS} handlers already.", ctx.id));
    }
    let n = ctx.next_handler;
    ctx.next_handler += 1;
    ctx.subs.insert(n, sub);
    Ok(n)
}

fn needs(sub: &Sub) -> Option<&'static str> {
    match sub {
        Sub::Topic(_) => Some("messaging"),
        Sub::Processes => Some("processes"),
        Sub::Media => Some("media"),
        Sub::Event(_) | Sub::Timer => None,
    }
}

// Taking a permission away also ends what the add-on subscribed to while it had it.
fn drop_revoked(ctx: &mut Ctx) {
    let granted = (ctx.grants)(&ctx.grant);
    let declared = ctx.declared.clone();
    ctx.subs.retain(|_, s| needs(s).map_or(true, |n| ad::addon_may(granted.as_deref(), n, &declared)));
}

fn queue(ctx: &mut Ctx, effect: Effect) -> Result<(), String> {
    if matches!(effect, Effect::Card(_)) {
        ctx.effects.retain(|e| !matches!(e, Effect::Card(_)));
    }
    if ctx.effects.len() >= MAX_EFFECTS {
        return Err(format!("\"{}\" has {MAX_EFFECTS} requests waiting already.", ctx.id));
    }
    ctx.effects.push(effect);
    Ok(())
}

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
            let message: String = str_of("message").unwrap_or_default().chars().map(|c| if c.is_control() { ' ' } else { c }).take(500).collect();
            let line = format!("[addon:{id}] {message}");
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
            listen(ctx, Sub::Event(event))?;
            return Ok(Value::Null);
        }
        "timer" => {
            if ctx.timers.len() >= MAX_TIMERS {
                return Err(format!("\"{id}\" has {MAX_TIMERS} timers waiting already."));
            }
            let ms = req.get("ms").and_then(Value::as_u64).unwrap_or(0).max(MIN_TIMER_MS);
            let n = listen(ctx, Sub::Timer)?;
            ctx.timers.push((Instant::now() + Duration::from_millis(ms), n));
            return Ok(Value::Null);
        }
        _ => {}
    }
    let Some(&(_, needs)) = METHODS.iter().find(|(m, _)| *m == method) else {
        return Err(format!("\"{id}\" called {method}, which Gryt does not have."));
    };
    if !ad::addon_may((ctx.grants)(&ctx.grant).as_deref(), needs, &ctx.declared) {
        return Err(format!(
            "\"{id}\" has no permission for {method}. Add \"capabilities\": [\"{needs}\"] to its manifest, then allow it in Settings, Addons."
        ));
    }
    let w = ctx.world.clone();
    let world = || w.lock().expect("addon world").clone();
    match method {
        "setActivity" => queue(ctx, Effect::Status(str_of("activity").unwrap_or_default().chars().take(ACTIVITY_MAX).collect()))?,
        "messaging.send" => {
            let topic = topic(&id, req.get("topic"))?;
            let host = str_of("host").map(str::to_string);
            let data = req.get("data").cloned().unwrap_or(Value::Null);
            if data.to_string().len() > SEND_BYTES {
                return Err(format!("\"{id}\" sent a message over {SEND_BYTES} bytes."));
            }
            queue(ctx, Effect::Send { topic, data, host })?;
        }
        "messaging.subscribe" => {
            let topic = topic(&id, req.get("topic"))?;
            listen(ctx, Sub::Topic(topic))?;
        }
        "messaging.servers" => return Ok(json!(world().servers.iter().filter(|(_, ids)| ids.contains(&id)).map(|(h, _)| h).collect::<Vec<_>>())),
        "ui.panel" => {
            let panel = read_panel(req.get("panel").unwrap_or(&Value::Null)).map_err(|r| format!("\"{id}\" sent something that is not a panel: {r}"))?;
            let name = ctx.name.clone();
            queue(ctx, Effect::Panel(name, panel))?;
        }
        "ui.clear" => queue(ctx, Effect::ClearPanel)?,
        "processes.running" => return Ok(json!(world().running)),
        "processes.subscribe" => drop(listen(ctx, Sub::Processes)?),
        "media.current" => return Ok(world().media),
        "media.subscribe" => drop(listen(ctx, Sub::Media)?),
        "activity.set" => queue(ctx, Effect::Card(req.get("card").filter(|c| !c.is_null()).map(card)))?,
        _ => queue(ctx, Effect::Card(None))?,
    }
    Ok(Value::Null)
}

fn card(raw: &Value) -> Value {
    let cut = |k: &str| raw.get(k).and_then(Value::as_str).map(|t| t.chars().take(CARD_TEXT).collect::<String>());
    json!({ "type": cut("type"), "name": cut("name"), "details": cut("details"), "state": cut("state"), "startedAt": raw.get("startedAt").and_then(Value::as_f64) })
}

fn memory(caller: &mut Caller<'_, Ctx>) -> Result<Memory, Error> {
    match caller.get_export("memory") {
        Some(Extern::Memory(m)) => Ok(m),
        _ => Err(Error::new(format!("\"{}\" exports no memory", caller.data().id))),
    }
}

pub fn engine() -> (Engine, Linker<Ctx>) {
    let mut config = wasmi::Config::default();
    config.consume_fuel(true).set_max_recursion_depth(10_000);
    let engine = Engine::new(&config);
    let mut linker = Linker::new(&engine);
    linker
        .func_wrap("gryt", "call", |mut caller: Caller<'_, Ctx>, ptr: u32, len: u32| -> Result<u32, Error> {
            if len > REQUEST_BYTES {
                return Err(Error::new(format!("\"{}\" sent a request over {REQUEST_BYTES} bytes", caller.data().id)));
            }
            let fuel = caller.get_fuel()?;
            let cost = HOST_CALL_FUEL + u64::from(len);
            let borrowed = cost.saturating_sub(fuel);
            if borrowed > caller.data().reserve {
                return Err(TrapCode::OutOfFuel.into());
            }
            caller.data_mut().reserve -= borrowed;
            caller.set_fuel(fuel + borrowed - cost)?;
            let mut buf = vec![0; len as usize];
            memory(&mut caller)?.read(&caller, ptr as usize, &mut buf)?;
            let Ok(req) = serde_json::from_slice::<Value>(&buf) else {
                return Err(Error::new(format!("\"{}\" sent a request that is not JSON", caller.data().id)));
            };
            let answer = match serve(caller.data_mut(), &req) {
                Ok(value) => json!({ "ok": true, "value": value }),
                Err(error) => json!({ "ok": false, "error": error }),
            };
            let answer = serde_json::to_vec(&answer).expect("addon answer");
            let n = answer.len() as u32;
            caller.data_mut().answer = answer;
            Ok(n)
        })
        .and_then(|l| {
            l.func_wrap("gryt", "take", |mut caller: Caller<'_, Ctx>, ptr: u32| -> Result<(), Error> {
                let answer = std::mem::take(&mut caller.data_mut().answer);
                memory(&mut caller)?.write(&mut caller, ptr as usize, &answer)?;
                Ok(())
            })
        })
        .expect("addon imports");
    (engine, linker)
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Ok,
    Failed(String),
    Trapped(String),
    OverBudget(String),
}

pub struct Addon {
    pub store: Store<Ctx>,
    instance: Instance,
    fanout: Duration,
    share: Duration,
    spent: VecDeque<(Instant, Duration)>,
}

pub(crate) fn entry(dir: &Path, main: &str) -> Result<PathBuf, String> {
    let root = dir.canonicalize().map_err(|e| format!("{} could not be read: {e}", dir.display()))?;
    let path = root.join(main).canonicalize().map_err(|e| format!("{main} could not be read: {e}"))?;
    if path.starts_with(&root) { Ok(path) } else { Err(format!("{main} is outside the addon's folder")) }
}

impl Addon {
    pub fn load(engine: &Engine, linker: &Linker<Ctx>, id: &str, dir: &Path, manifest: &Value, grants: Grants, world: Arc<Mutex<World>>) -> Result<Addon, String> {
        let main = manifest.get("main").and_then(Value::as_str).unwrap_or_default();
        let path = entry(dir, main)?;
        let size = std::fs::metadata(&path).map_err(|e| format!("{main} could not be read: {e}"))?.len();
        if size > MODULE_BYTES {
            return Err(format!("{main} is larger than {MODULE_BYTES} bytes"));
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{main} could not be read: {e}"))?;
        let module = Module::new(engine, &bytes[..]).map_err(|e| format!("{main} is not a wasm module: {e}"))?;
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY_BYTES).memories(1).tables(1).table_elements(TABLE_ELEMENTS).instances(1).build();
        let ctx = Ctx {
            id: id.to_string(),
            name: manifest.get("name").and_then(Value::as_str).unwrap_or(id).to_string(),
            declared: ad::declared_capabilities(manifest.get("capabilities").unwrap_or(&Value::Null)),
            grants,
            grant: ad::pinned_grant_key(id, &ad::fingerprint(manifest, &bytes)),
            world,
            subs: BTreeMap::new(),
            next_handler: 0,
            effects: vec![],
            timers: vec![],
            limits,
            reserve: 0,
            answer: vec![],
            panic: None,
        };
        let mut store = Store::new(engine, ctx);
        store.limiter(|c| &mut c.limits);
        store.set_fuel(FUEL_PER_CALL).map_err(|e| e.to_string())?;
        let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| text(&e))?;
        Ok(Addon { store, instance, fanout: Duration::from_millis(CALL_MS), share: CPU_SHARE, spent: VecDeque::new() })
    }

    pub fn activate(&mut self) -> Outcome {
        let Some(f) = self.instance.get_func(&self.store, "gryt_activate") else { return Outcome::Ok };
        let started = Instant::now();
        let end = started + self.fanout;
        let r = f.typed::<(), u64>(&self.store).and_then(|f| {
            arm(&mut self.store)?;
            call(&mut self.store, &f, (), end)
        });
        let o = self.finish(r);
        self.charge(started, o)
    }

    pub fn deliver(&mut self, event: &str, payload: &Value, want: impl Fn(&Sub) -> bool) -> Outcome {
        drop_revoked(self.store.data_mut());
        let handlers: Vec<usize> = self.store.data().subs.iter().filter(|(_, s)| want(s)).map(|(n, _)| *n).collect();
        self.fan_out(event, payload, handlers)
    }

    pub fn fire_timers(&mut self, now: Instant) -> Outcome {
        let (due, waiting) = std::mem::take(&mut self.store.data_mut().timers).into_iter().partition::<Vec<_>, _>(|(at, _)| *at <= now);
        let ctx = self.store.data_mut();
        ctx.timers = waiting;
        for (_, n) in &due {
            ctx.subs.remove(n);
        }
        self.fan_out("timer", &Value::Null, due.into_iter().map(|(_, n)| n).collect())
    }

    fn fan_out(&mut self, event: &str, payload: &Value, handlers: Vec<usize>) -> Outcome {
        let end = Instant::now() + self.fanout;
        for n in handlers {
            if Instant::now() >= end {
                return Outcome::OverBudget(format!("its {event} handlers ran for over {} ms", self.fanout.as_millis()));
            }
            match self.deliver_to(n, event, payload, end) {
                Outcome::Ok => {}
                Outcome::Failed(e) => eprintln!("[addon:{}] threw handling {event}: {e}", self.store.data().id),
                stop => return stop,
            }
        }
        Outcome::Ok
    }

    fn charge(&mut self, started: Instant, o: Outcome) -> Outcome {
        let now = Instant::now();
        self.spent.push_back((now, now - started));
        while self.spent.front().is_some_and(|(at, _)| now.duration_since(*at) > CPU_WINDOW) {
            self.spent.pop_front();
        }
        let used: Duration = self.spent.iter().map(|(_, d)| *d).sum();
        match o {
            Outcome::Ok | Outcome::Failed(_) if used > self.share => Outcome::OverBudget(format!("it ran for {} ms in {} s", used.as_millis(), CPU_WINDOW.as_secs())),
            o => o,
        }
    }

    fn deliver_to(&mut self, n: usize, event: &str, payload: &Value, end: Instant) -> Outcome {
        let started = Instant::now();
        let bytes = serde_json::to_vec(&json!({ "handler": n, "event": event, "payload": payload })).expect("delivery");
        let r = (|| {
            let alloc = self.instance.get_typed_func::<u32, u32>(&self.store, "gryt_alloc")?;
            let deliver = self.instance.get_typed_func::<(u32, u32), u64>(&self.store, "gryt_deliver")?;
            arm(&mut self.store)?;
            let len = bytes.len() as u32;
            let ptr = call(&mut self.store, &alloc, len, end)?;
            let mem = self.instance.get_memory(&self.store, "memory").ok_or_else(|| Error::new("the addon exports no memory"))?;
            mem.write(&mut self.store, ptr as usize, &bytes)?;
            call(&mut self.store, &deliver, (ptr, len), end)
        })();
        let o = self.finish(r);
        self.charge(started, o)
    }

    fn finish(&mut self, r: Result<u64, Error>) -> Outcome {
        let panic = self.store.data_mut().panic.take();
        match r {
            Ok(0) => Outcome::Ok,
            Ok(packed) => {
                let Some(mem) = self.instance.get_memory(&self.store, "memory") else { return Outcome::Trapped("the addon failed and exports no memory".into()) };
                let (ptr, len) = ((packed >> 32) as usize, (packed & 0xffff_ffff) as usize);
                match mem.data(&self.store).get(ptr..ptr.saturating_add(len)) {
                    Some(error) => Outcome::Failed(String::from_utf8_lossy(&error[..len.min(ERROR_BYTES)]).into_owned()),
                    None => Outcome::Trapped("the addon failed with an error outside its memory".into()),
                }
            }
            Err(e) if e.downcast_ref::<Late>().is_some() => Outcome::OverBudget(text(&e)),
            Err(e) => Outcome::Trapped(panic.unwrap_or_else(|| text(&e))),
        }
    }
}

#[derive(Debug)]
struct Late;

impl std::fmt::Display for Late {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("it ran out of time")
    }
}

impl wasmi::errors::HostError for Late {}

fn arm(store: &mut Store<Ctx>) -> Result<(), Error> {
    store.data_mut().reserve = FUEL_PER_CALL - FUEL_SLICE;
    store.set_fuel(FUEL_SLICE)
}

fn call<P: WasmParams, R: WasmResults>(store: &mut Store<Ctx>, f: &TypedFunc<P, R>, params: P, end: Instant) -> Result<R, Error> {
    let mut at = f.call_resumable(&mut *store, params)?;
    loop {
        at = match at {
            TypedResumableCall::Finished(value) => return Ok(value),
            TypedResumableCall::HostTrap(trap) => return Err(Error::new(text(trap.host_error()))),
            TypedResumableCall::OutOfFuel(paused) => {
                if Instant::now() >= end {
                    return Err(Error::host(Late));
                }
                let (left, reserve) = (store.get_fuel()?, store.data().reserve);
                if reserve == 0 || paused.required_fuel() > left + reserve {
                    return Err(TrapCode::OutOfFuel.into());
                }
                let more = FUEL_SLICE.max(paused.required_fuel().saturating_sub(left)).min(reserve);
                store.data_mut().reserve -= more;
                store.set_fuel(left + more)?;
                paused.resume(&mut *store)?
            }
        };
    }
}

fn text(e: &Error) -> String {
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => format!("it used all {FUEL_PER_CALL} units of fuel"),
        _ => e.to_string(),
    }
}

pub enum Command {
    Start { id: String, dir: PathBuf, manifest: Value },
    Stop(String),
    Theme(Value),
    Processes(Vec<String>),
    Media(Value),
    Message { id: String, host: String, topic: String, data: Value },
}

pub fn spawn(world: Arc<Mutex<World>>, grants: Grants, effects: Sender<(String, Effect)>, wake: fn()) -> Sender<Command> {
    let (tx, rx) = channel();
    std::thread::Builder::new().name("addons".into()).spawn(move || run(rx, world, grants, effects, wake)).expect("addon thread");
    tx
}

struct Outbox {
    tx: Sender<(String, Effect)>,
    held: BTreeMap<String, (Instant, Option<String>)>,
}

impl Outbox {
    fn send(&mut self, id: &str, effect: Effect, now: Instant) {
        let Effect::Status(line) = effect else {
            let _ = self.tx.send((id.to_string(), effect));
            return;
        };
        match self.held.get_mut(id) {
            Some((last, pending)) if now.duration_since(*last) < STATUS_GAP => *pending = Some(line),
            _ => {
                self.held.insert(id.to_string(), (now, None));
                let _ = self.tx.send((id.to_string(), Effect::Status(line)));
            }
        }
    }

    fn due(&self) -> Option<Instant> {
        self.held.values().filter(|(_, p)| p.is_some()).map(|(last, _)| *last + STATUS_GAP).min()
    }

    fn flush(&mut self, now: Instant) {
        for (id, (last, pending)) in self.held.iter_mut() {
            if now.duration_since(*last) >= STATUS_GAP
                && let Some(line) = pending.take()
            {
                *last = now;
                let _ = self.tx.send((id.clone(), Effect::Status(line)));
            }
        }
    }

    fn drain(&mut self, id: &str, a: &mut Addon) {
        let now = Instant::now();
        for e in a.store.data_mut().effects.drain(..) {
            self.send(id, e, now);
        }
    }

    fn stopped(&mut self, id: &str) {
        if let Some((_, Some(line))) = self.held.remove(id) {
            let _ = self.tx.send((id.to_string(), Effect::Status(line)));
        }
        let _ = self.tx.send((id.to_string(), Effect::ClearPanel));
        let _ = self.tx.send((id.to_string(), Effect::Card(None)));
    }
}

fn run(rx: Receiver<Command>, world: Arc<Mutex<World>>, grants: Grants, effects: Sender<(String, Effect)>, wake: fn()) {
    let (engine, linker) = engine();
    let mut addons: BTreeMap<String, Addon> = BTreeMap::new();
    let mut out = Outbox { tx: effects, held: BTreeMap::new() };
    let mut media_on = false;
    loop {
        let next = addons.values().flat_map(|a| a.store.data().timers.iter().map(|(at, _)| *at)).chain(out.due()).min();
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
                    out.drain(&id, &mut old);
                    out.stopped(&id);
                }
                match Addon::load(&engine, &linker, &id, &dir, &manifest, grants.clone(), world.clone()) {
                    Ok(mut a) => {
                        let o = a.activate();
                        out.drain(&id, &mut a);
                        addons.insert(id.clone(), a);
                        outcomes.push((id, o));
                    }
                    Err(e) => eprintln!("[AddonLoader] \"{id}\" failed to start: {e}"),
                }
            }
            Some(Command::Stop(id)) => {
                if let Some(mut a) = addons.remove(&id) {
                    a.deliver("cleanup", &Value::Null, |s| *s == Sub::Event("cleanup"));
                    out.drain(&id, &mut a);
                    out.stopped(&id);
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
            // Effects go out before a trap's clean-up, so a status an addon cleared on its way down stays cleared.
            out.drain(&id, a);
            let name = a.store.data().name.clone();
            match o {
                Outcome::Ok => continue,
                Outcome::Failed(e) => eprintln!("[AddonLoader] \"{id}\" failed to start: {e}"),
                Outcome::Trapped(e) => eprintln!("[AddonLoader] \"{id}\" crashed: {e}"),
                Outcome::OverBudget(e) => {
                    eprintln!("[AddonLoader] \"{id}\" was stopped: {e}");
                    let _ = out.tx.send((id.clone(), Effect::Stopped(name)));
                }
            }
            addons.remove(&id);
            out.stopped(&id);
        }
        out.flush(Instant::now());
        let want = addons.values().any(|a| a.store.data().subs.values().any(|s| *s == Sub::Media));
        if want != media_on {
            media_on = want;
            let _ = out.tx.send((String::new(), Effect::Media(want)));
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
        std::fs::write(dir.join("a.wasm"), wat::parse_str(wat).unwrap()).unwrap();
        let manifest = json!({ "id": "a", "name": "A", "version": "1", "type": "plugin", "main": "a.wasm", "capabilities": capabilities });
        let stored = ad::grant_value(granted);
        let grants: Grants = Arc::new(move |key| key.starts_with("addons.capabilities.a@").then(|| stored.clone()));
        let mut world = World { version: "1.2.3".into(), ..Default::default() };
        world.servers.insert("h1".into(), vec!["a".into()]);
        world.servers.insert("h2".into(), vec!["b".into()]);
        world.running = vec!["factorio.exe".into()];
        let (engine, linker) = engine();
        let a = Addon::load(&engine, &linker, "a", &dir, &manifest, grants, Arc::new(Mutex::new(world)));
        std::fs::remove_dir_all(&dir).unwrap();
        a
    }

    fn requests(reqs: &[&str]) -> String {
        let mut data = String::new();
        let mut body = String::new();
        let mut at = 0;
        for (i, r) in reqs.iter().enumerate() {
            data.push_str(&format!("(data (i32.const {at}) {:?})", r));
            body.push_str(&format!("(drop (call $call (i32.const {at}) (i32.const {}))) (call $take (i32.const {}))", r.len(), 65536 + i * 1024));
            at += r.len().max(1024);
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
        let mem = a.instance.get_memory(&a.store, "memory").unwrap();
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
        assert_eq!(a.store.data().subs.values().collect::<Vec<_>>(), [&Sub::Topic("roster".into())]);
    }

    #[test]
    fn revoking_a_permission_drops_its_subscriptions() {
        let reqs = [r#"{"op":"messaging.subscribe","topic":"roster"}"#, r#"{"op":"processes.subscribe"}"#, r#"{"op":"on","event":"cleanup"}"#];
        let (_, mut a) = run(&["messaging", "processes"], &["messaging", "processes"], &reqs);
        assert_eq!(a.store.data().subs.len(), 3);
        let only_processes = ad::grant_value(&["processes"]);
        a.store.data_mut().grants = Arc::new(move |_| Some(only_processes.clone()));
        a.deliver("processes", &json!([]), |s| *s == Sub::Processes);
        assert_eq!(a.store.data().subs.values().collect::<Vec<_>>(), [&Sub::Processes, &Sub::Event("cleanup")]);
    }

    #[test]
    fn timers_have_a_floor_and_a_cap() {
        let mut reqs = vec![r#"{"op":"timer","ms":0}"#; MAX_TIMERS + 1];
        reqs.push(r#"{"op":"on","event":"cleanup"}"#);
        let (got, a) = run(&[], &[], &reqs);
        assert_eq!(got[MAX_TIMERS]["error"], format!("\"a\" has {MAX_TIMERS} timers waiting already."));
        let first = a.store.data().timers[0].0;
        assert!(first >= Instant::now() + Duration::from_millis(MIN_TIMER_MS - 100));
        assert_eq!(a.store.data().subs.values().last(), Some(&Sub::Event("cleanup")));
    }

    #[test]
    fn handlers_and_waiting_requests_have_a_cap() {
        let on = r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (memory (export "memory") 1)
            (data (i32.const 0) "{\"op\":\"on\",\"event\":\"cleanup\"}") (func (export "gryt_activate") (result i64) (local $i i32)
            (loop (drop (call $call (i32.const 0) (i32.const 29))) (local.set $i (i32.add (local.get $i) (i32.const 1))) (br_if 0 (i32.lt_u (local.get $i) (i32.const 300))))
            (i64.const 0)))"#;
        let mut a = addon(&[], &[], on).unwrap();
        assert_eq!(a.activate(), Outcome::Ok);
        assert_eq!(a.store.data().subs.len(), MAX_SUBS);
        assert_eq!(serve(a.store.data_mut(), &json!({ "op": "timer", "ms": 0 })), Err(format!("\"a\" has {MAX_SUBS} handlers already.")));

        let reqs = vec![r#"{"op":"setActivity","activity":"x"}"#; MAX_EFFECTS + 1];
        let (got, a) = run(&["status"], &["status"], &reqs);
        assert_eq!(got[MAX_EFFECTS]["error"], format!("\"a\" has {MAX_EFFECTS} requests waiting already."));
        assert_eq!(a.store.data().effects.len(), MAX_EFFECTS);
    }

    #[test]
    fn a_fired_timer_frees_its_handler() {
        let (_, mut a) = run(&[], &[], &[r#"{"op":"timer","ms":0}"#, r#"{"op":"timer","ms":0}"#]);
        assert_eq!(a.fire_timers(Instant::now() + Duration::from_millis(MIN_TIMER_MS)), Outcome::Ok);
        assert!(a.store.data().subs.is_empty() && a.store.data().timers.is_empty());
        serve(a.store.data_mut(), &json!({ "op": "on", "event": "cleanup" })).unwrap();
        assert_eq!(a.store.data().subs.keys().collect::<Vec<_>>(), [&2]);
    }

    const BURN: &str = r#"(module (memory (export "memory") 1) (func (export "gryt_alloc") (param i32) (result i32) (i32.const 0))
        (func (export "gryt_deliver") (param i32 i32) (result i64) (local $i i32)
          (loop (local.set $i (i32.add (local.get $i) (i32.const 1))) (br_if 0 (i32.lt_u (local.get $i) (i32.const 3000000))))
          (i64.const 0)))"#;

    #[test]
    fn handlers_for_one_event_share_a_time_budget() {
        let mut a = addon(&[], &[], BURN).unwrap();
        a.store.data_mut().subs = BTreeMap::from([(0, Sub::Event("cleanup")), (1, Sub::Event("cleanup")), (2, Sub::Event("cleanup"))]);
        a.fanout = Duration::from_millis(1);
        assert!(matches!(a.deliver("cleanup", &Value::Null, |s| *s == Sub::Event("cleanup")), Outcome::OverBudget(_)));
    }

    #[test]
    fn an_addon_over_its_share_of_time_is_stopped() {
        let mut a = addon(&["processes"], &["processes"], BURN).unwrap();
        a.store.data_mut().subs = BTreeMap::from([(0, Sub::Processes)]);
        assert_eq!(a.deliver("processes", &json!([]), |s| *s == Sub::Processes), Outcome::Ok);
        a.share = Duration::from_micros(1);
        let Outcome::OverBudget(e) = a.deliver("processes", &json!([]), |s| *s == Sub::Processes) else { panic!() };
        assert!(e.ends_with("in 10 s"), "{e}");
    }

    #[test]
    fn a_card_is_cut_and_only_the_latest_waits() {
        let long = format!(r#"{{"op":"activity.set","card":{{"name":"{}","junk":1}}}}"#, "x".repeat(300));
        let (_, a) = run(&["activity"], &["activity"], &[r#"{"op":"activity.set","card":{"name":"first"}}"#, &long]);
        let card = json!({ "type": null, "name": "x".repeat(CARD_TEXT), "details": null, "state": null, "startedAt": null });
        assert_eq!(a.store.data().effects, [Effect::Card(Some(card))]);
    }

    #[test]
    fn statuses_go_out_at_most_once_per_gap_and_the_latest_wins() {
        let (tx, rx) = channel();
        let mut out = Outbox { tx, held: BTreeMap::new() };
        let t = Instant::now();
        for (line, at) in [("1", 0), ("2", 1), ("3", 2)] {
            out.send("a", Effect::Status(line.into()), t + Duration::from_secs(at));
        }
        out.flush(t + Duration::from_secs(4));
        assert_eq!(out.due(), Some(t + STATUS_GAP));
        out.flush(t + STATUS_GAP);
        out.send("a", Effect::Status("4".into()), t + STATUS_GAP);
        out.stopped("a");
        let got: Vec<_> = rx.try_iter().filter_map(|(_, e)| if let Effect::Status(s) = e { Some(s) } else { None }).collect();
        assert_eq!(got, ["1", "3", "4"]);
    }

    #[test]
    fn a_status_is_cut_and_a_large_message_refused() {
        let status = format!(r#"{{"op":"setActivity","activity":"{}"}}"#, "x".repeat(200));
        let send = format!(r#"{{"op":"messaging.send","topic":"t","data":"{}"}}"#, "x".repeat(SEND_BYTES));
        let (got, a) = run(&["status", "messaging"], &["status", "messaging"], &[&status, &send]);
        assert_eq!(got[1]["error"], format!("\"a\" sent a message over {SEND_BYTES} bytes."));
        assert_eq!(a.store.data().effects, [Effect::Status("x".repeat(ACTIVITY_MAX))]);
    }

    #[test]
    fn a_host_call_costs_fuel() {
        let (_, a) = run(&[], &[], &[r#"{"op":"info"}"#]);
        assert!(a.store.get_fuel().unwrap() + a.store.data().reserve < FUEL_PER_CALL - HOST_CALL_FUEL);
    }

    #[test]
    fn a_call_stops_at_the_deadline() {
        let spin = r#"(module (memory (export "memory") 1) (func (export "gryt_activate") (result i64) (loop (br 0)) (i64.const 0)))"#;
        let mut a = addon(&[], &[], spin).unwrap();
        a.fanout = Duration::ZERO;
        assert_eq!(a.activate(), Outcome::OverBudget("it ran out of time".into()));
    }

    #[test]
    fn an_error_is_read_within_memory_and_cut() {
        let wat = |pages: u32, packed: u64| {
            format!(r#"(module (memory (export "memory") {pages}) (func (export "gryt_alloc") (param i32) (result i32) (i32.const 0))
                (func (export "gryt_deliver") (param i32 i32) (result i64) (i64.const {packed})))"#)
        };
        let mut a = addon(&[], &[], &wat(1, 0x10_ffff_ffff)).unwrap();
        assert_eq!(a.deliver_to(0, "x", &Value::Null, Instant::now() + Duration::from_secs(1)), Outcome::Trapped("the addon failed with an error outside its memory".into()));
        let mut a = addon(&[], &[], &wat(32, 0x10_0018_0000)).unwrap();
        let Outcome::Failed(e) = a.deliver_to(0, "x", &Value::Null, Instant::now() + Duration::from_secs(1)) else { panic!() };
        assert_eq!(e.len(), ERROR_BYTES);
    }

    #[test]
    fn running_out_of_fuel_or_memory_traps() {
        let spin = r#"(module (memory (export "memory") 1) (func (export "gryt_activate") (result i64) (loop (br 0)) (i64.const 0)))"#;
        // A slow machine would reach the deadline before the fuel is gone.
        let patient = |wat: &str| {
            let mut a = addon(&[], &[], wat).unwrap();
            a.fanout = Duration::from_secs(60);
            a.activate()
        };
        assert_eq!(patient(spin), Outcome::Trapped(format!("it used all {FUEL_PER_CALL} units of fuel")));

        let asks = |len: u32| {
            format!(r#"(module (import "gryt" "call" (func $call (param i32 i32) (result i32))) (memory (export "memory") 1) (data (i32.const 0) "{{}}")
                (func (export "gryt_activate") (result i64) (loop (drop (call $call (i32.const 0) (i32.const {len}))) (br 0)) (i64.const 0)))"#)
        };
        assert_eq!(patient(&asks(2)), Outcome::Trapped(format!("it used all {FUEL_PER_CALL} units of fuel")));
        assert_eq!(addon(&[], &[], &asks(3)).unwrap().activate(), Outcome::Trapped("\"a\" sent a request that is not JSON".into()));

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
        a.store.data_mut().subs = BTreeMap::from([(0, Sub::Processes), (1, Sub::Media), (2, Sub::Processes)]);
        assert_eq!(a.deliver_to(0, "processes", &json!([]), Instant::now() + Duration::from_secs(1)), Outcome::Failed("nope".into()));
        assert_eq!(a.deliver("processes", &json!([]), |s| *s == Sub::Processes), Outcome::Ok);
    }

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
        assert_eq!(got(4), [Effect::ClearPanel, Effect::Status(String::new()), Effect::ClearPanel, Effect::Card(None)]);
    }
}
