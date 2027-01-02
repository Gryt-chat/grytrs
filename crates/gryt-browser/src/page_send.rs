use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use gryt_core::http::get_with;
use gryt_core::page_tree::{Change, Id, Lost};
use gryt_core::tab_book::TREE;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::page_feed::{self, Ask, CHOSEN, Feed, RULES, Told};
use crate::page_moves::{self, MOVES, Moves};
use crate::pages::{Devtools, MAX_PICTURE, Socket, connect, give, packed};

// At most one step in this time. The first one doesn't wait, so an answer to a click is on its way at once.
const TOGETHER: Duration = Duration::from_millis(16);
const PARTS: Duration = Duration::from_millis(1);
// The server takes 400 after a whole one.
const WHOLE_EVERY: u32 = 390;
const AGAIN: Duration = Duration::from_secs(1);
// How often the fields are asked what they say, and how many times less often when that hasn't changed for a while.
const BEAT: Duration = Duration::from_millis(50);
const LAZY: u32 = 8;
// Between two tries for a sheet that couldn't be had.
const SLOW: u32 = 20;
const LIVELY: Duration = Duration::from_secs(3);
const MAX_FIELDS: usize = 300;

// What's in each field: if it's ticked, which one is chosen, or the words with where the cursor is and how far they've scrolled. Secret words leave the page as dots.
const FIELDS: &str = r#"function(...all){const long=t=>[...t].length,say=e=>{try{if(e.tagName==='SELECT')return{chosen:String(e.selectedIndex)};const t=e.tagName==='INPUT'?e.type:'textarea';
if(t==='checkbox'||t==='radio')return{checked:e.indeterminate&&t==='checkbox'?'mixed':e.checked?'1':'0'};if(['hidden','file','image','submit','reset','button'].includes(t))return{};
const dots=t==='password'||getComputedStyle(e).webkitTextSecurity!=='none',v=dots?'•'.repeat(long(e.value)):e.value.slice(0,20000),out={value:v};
if(e.getRootNode().activeElement===e){let a=null,b=null;try{a=e.selectionStart;b=e.selectionEnd}catch{}out.caret=a===null?'':long(e.value.slice(0,a))+' '+long(e.value.slice(0,b))}
if(e.scrollLeft||e.scrollTop)out.gone=e.scrollLeft+' '+e.scrollTop;return out}catch{return{}}};return JSON.stringify(all.map(say))}"#;
// Our own names for it. No site can have one with a space in it.
pub const SAID: [&str; 5] = [" value", " checked", " chosen", " caret", " gone"];

// One that's asked for again after this isn't on the server any more.
const GIVEN: Duration = Duration::from_secs(10);
const MAX_WISHES: usize = 1 << 20;

// What the apps want that's only sent when it's asked for.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct Wishes {
    n: u64,
    trees: Vec<u32>,
    files: Vec<String>,
}

// What an answer from Chromium is for.
#[derive(Debug, PartialEq)]
enum For {
    Whole,
    Attrs(Id),
    Css(String),
    // First the node is found, and then something is run on it.
    Find(Box<For>),
    Rules(String, i32),
    Chosen(Id),
    Moves(Id),
    // The elements that moved before anybody listened.
    Moving,
    // A field as Chromium's own code knows it, and then what they all say.
    Field(Id),
    Fields(Vec<Id>),
}

// Everything that's asked of Chromium about one page, and what came of it.
#[derive(Default)]
struct Talk {
    feed: Feed,
    ready: bool,
    id: u64,
    asked: HashMap<u64, For>,
    // The apps know elements by the same lasting numbers that the rest of the page is told by. Chromium's own are only for this connection.
    lasting: HashMap<Id, Id>,
    own: HashMap<Id, Id>,
    fields: HashMap<Id, String>,
    asking: bool,
    moves: Moves,
    // To send to Chromium, in this order.
    say: Vec<Value>,
}

impl Talk {
    fn ask(&mut self, (method, params): (&str, Value), what: Option<For>) {
        self.id += 1;
        self.say.push(json!({ "id": self.id, "method": method, "params": params }));
        what.map(|w| self.asked.insert(self.id, w));
    }

    // Every number in what Chromium said, as a lasting one.
    fn last(&mut self, v: &mut Value) {
        match v {
            Value::Array(all) => all.iter_mut().for_each(|v| self.last(v)),
            Value::Object(o) => {
                if let (Some(own), Some(lasting)) = (o.get("nodeId").and_then(Value::as_i64), o.get("backendNodeId").and_then(Value::as_i64)) {
                    self.lasting.insert(own, lasting);
                    self.own.insert(lasting, own);
                }
                for (k, v) in o.iter_mut() {
                    match (k.as_str(), v.as_i64()) {
                        ("nodeId" | "parentNodeId" | "previousNodeId" | "parentId" | "hostId" | "rootId", Some(n)) => *v = self.lasting.get(&n).copied().unwrap_or(n).into(),
                        ("nodeIds", _) => v.as_array_mut().into_iter().flatten().for_each(|n| *n = n.as_i64().and_then(|n| self.lasting.get(&n)).copied().map_or(n.take(), Value::from)),
                        ("children" | "shadowRoots" | "contentDocument" | "templateContent" | "pseudoElements" | "node" | "nodes" | "root" | "pseudoElement", _) => self.last(v),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        // The styles come after the page, or Chromium says nothing about them.
        for ask in [("Page.enable", json!({})), page_feed::listen(), ("CSS.enable", json!({})), ("Animation.enable", json!({}))] {
            self.ask(ask, None);
        }
        self.ask(page_feed::read(), Some(For::Whole));
    }

    fn told(&mut self, told: Result<Told, Lost>) -> Vec<Change> {
        let Ok(told) = told else {
            (self.ready, self.asking, self.asked) = (false, false, HashMap::new());
            self.ask(page_feed::read(), Some(For::Whole));
            return vec![];
        };
        for a in told.ask {
            let node = |n: Id| ("DOM.resolveNode", json!({ "backendNodeId": n }));
            let own = |n: Id| self.own.get(&n).copied().unwrap_or(n);
            match a {
                Ask::Kids(n) => self.ask(page_feed::kids(own(n)), None),
                Ask::Attrs(n) => self.ask(("DOM.getAttributes", json!({ "nodeId": own(n) })), Some(For::Attrs(n))),
                Ask::Css(s) => self.ask(("CSS.getStyleSheetText", json!({ "styleSheetId": s })), Some(For::Css(s))),
                Ask::Rules { sheet, node: n, at } => self.ask(node(n), Some(For::Find(Box::new(For::Rules(sheet, at))))),
                Ask::Chosen(n) => self.ask(node(n), Some(For::Find(Box::new(For::Chosen(n))))),
            }
        }
        told.changes
    }

    fn look_at_moves(&mut self, id: Id) {
        // One that's being found already is read after this.
        if self.feed.tree.get(id).is_some() && !self.asked.values().any(|f| matches!(f, For::Find(then) if **then == For::Moves(id))) {
            self.ask(("DOM.resolveNode", json!({ "backendNodeId": id })), Some(For::Find(Box::new(For::Moves(id)))));
        }
    }

    fn retry(&mut self) {
        if self.ready {
            let ask = self.feed.failed();
            self.told(Ok(Told { changes: vec![], ask }));
        }
    }

    // Asks the fields what they say. One that's new has to be found first.
    fn beat(&mut self) {
        if !self.ready || self.asking {
            return;
        }
        let all: Vec<Id> = self.feed.tree.tagged(&["input", "select", "textarea"]).take(MAX_FIELDS).collect();
        self.fields.retain(|id, _| all.contains(id));
        let new: Vec<Id> = all.iter().copied().filter(|id| !self.fields.contains_key(id)).collect();
        for id in new {
            self.fields.insert(id, String::new());
            self.ask(("DOM.resolveNode", json!({ "backendNodeId": id, "objectGroup": "gryt fields" })), Some(For::Field(id)));
        }
        let found: Vec<(Id, String)> = self.fields.iter().filter(|(_, o)| !o.is_empty()).map(|(id, o)| (*id, o.clone())).collect();
        let Some((_, first)) = found.first() else { return };
        self.asking = true;
        let with: Vec<Value> = found.iter().map(|(_, o)| json!({ "objectId": o })).collect();
        let call = json!({ "objectId": first, "functionDeclaration": FIELDS, "arguments": with, "returnByValue": true });
        self.ask(("Runtime.callFunctionOn", call), Some(For::Fields(found.into_iter().map(|f| f.0).collect())));
    }

    fn hear_fields(&mut self, ids: &[Id], got: &Value) -> Vec<Change> {
        self.asking = false;
        let Some(said) = got["result"]["value"].as_str().and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok()) else {
            // The page they were in is gone.
            self.fields.clear();
            return vec![];
        };
        let mut out = vec![];
        for (id, said) in ids.iter().zip(&said) {
            for name in SAID {
                if let Ok(told) = self.feed.says(*id, name, said[name.trim()].as_str().map(String::from)) {
                    out.extend(told.changes);
                }
            }
        }
        out
    }

    fn hear(&mut self, mut v: Value) -> Vec<Change> {
        if let Some(method) = v["method"].as_str() {
            // Before the page is read, only what's about its styles counts.
            let early = method.starts_with("CSS.") || method.starts_with("Page.frameNav");
            if !self.ready && !early {
                return vec![];
            }
            let method = method.to_string();
            if method.starts_with("Animation.") {
                if let Some(id) = self.moves.hear(&method, &v["params"]) {
                    self.look_at_moves(id);
                }
                return vec![];
            }
            self.last(&mut v["params"]);
            let told = self.feed.hear(&method, &v["params"]);
            return self.told(told);
        }
        let Some(what) = v["id"].as_u64().and_then(|id| self.asked.remove(&id)) else { return vec![] };
        if what == For::Whole {
            (self.lasting, self.own, self.fields, self.moves) = Default::default();
            self.last(&mut v["result"]);
        }
        let got = &v["result"];
        let told = match what {
            For::Whole => {
                let whole = self.feed.whole(got);
                self.ready = whole.is_some();
                if self.ready {
                    self.ask(page_moves::now(), Some(For::Moving));
                }
                whole.ok_or(Lost(0))
            }
            For::Attrs(n) if self.ready => self.feed.style(n, got),
            For::Attrs(_) => return vec![],
            For::Css(s) => self.feed.sheet(&s, got["text"].as_str()),
            For::Find(then) => match (got["object"]["objectId"].as_str(), *then) {
                (Some(o), then) => {
                    let (run, with) = match then {
                        For::Rules(_, at) => (RULES, vec![json!({ "value": at })]),
                        For::Moves(_) => (MOVES, vec![]),
                        _ => (CHOSEN, vec![]),
                    };
                    self.ask(("Runtime.callFunctionOn", json!({ "objectId": o, "functionDeclaration": run, "arguments": with, "returnByValue": true, "awaitPromise": true })), Some(then));
                    return vec![];
                }
                (None, For::Rules(s, _)) => self.feed.sheet(&s, None),
                _ => return vec![],
            },
            For::Rules(s, _) => self.feed.sheet(&s, got["result"]["value"].as_str()),
            For::Chosen(n) => self.feed.chosen(n, got["result"]["value"].as_str()),
            For::Moves(n) => match self.moves.say(n, got["result"]["value"].as_str()) {
                Some(css) => self.feed.moves(n, css),
                None => return vec![],
            },
            For::Moving => {
                page_moves::elements(got).into_iter().for_each(|id| self.look_at_moves(id));
                return vec![];
            }
            For::Field(n) => {
                // One that can't be found isn't looked for again.
                self.fields.insert(n, got["object"]["objectId"].as_str().unwrap_or_default().into());
                return vec![];
            }
            For::Fields(ids) => return self.hear_fields(&ids, got),
        };
        self.told(told)
    }
}

pub(crate) struct Sender {
    pub socket: String,
    pub room: String,
}

impl Sender {
    // Asks the server what the apps want, and sends that for as long as they do.
    pub async fn run(self, mut tabs: watch::Receiver<BTreeMap<u32, String>>) {
        let (wish, wishes) = watch::channel(Wishes::default());
        let mut sending: BTreeMap<u32, (String, JoinHandle<()>)> = BTreeMap::new();
        loop {
            let known = wish.borrow().n;
            tokio::select! {
                new = self.wishes(known) => match new {
                    Some(new) => drop(wish.send(new)),
                    None => tokio::time::sleep(AGAIN).await,
                },
                open = tabs.changed() => if open.is_err() { return },
            }
            let (now, open) = (wish.borrow().clone(), tabs.borrow_and_update().clone());
            sending.retain(|tab, (target, job)| {
                let keep = now.trees.contains(tab) && open.get(tab) == Some(target) && !job.is_finished();
                if !keep {
                    job.abort();
                }
                keep
            });
            for tab in now.trees {
                let Some(target) = open.get(&tab) else { continue };
                sending.entry(tab).or_insert_with(|| {
                    let one = One { socket: self.socket.clone(), room: self.room.clone(), tab, target: target.clone() };
                    (target.clone(), tokio::spawn(one.run(wishes.clone())))
                });
            }
        }
    }

    async fn wishes(&self, known: u64) -> Option<Wishes> {
        let (server, token) = crate::drive::SITE.lock().unwrap().clone()?;
        let url = format!("http://{server}/api/browser/page?room={}&asked={known}", self.room);
        let r = get_with(&url, MAX_WISHES, Some(&token)).await.ok().filter(|r| r.status == 200)?;
        serde_json::from_slice(&r.body).ok()
    }
}

// One tab's page.
struct One {
    socket: String,
    room: String,
    tab: u32,
    target: String,
}

impl One {
    async fn run(self, wishes: watch::Receiver<Wishes>) {
        loop {
            if let Err(e) = self.send(wishes.clone()).await {
                eprintln!("browser  the tree couldn't be sent: {e}");
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    async fn send(&self, mut wishes: watch::Receiver<Wishes>) -> Result<(), String> {
        let (mut ws, session) = attach(&self.socket, &self.target).await?;
        let (files, wanted) = mpsc::unbounded_channel();
        // It ends when this does, as nobody is left to ask for files.
        let fetching = self.files(wanted);
        tokio::pin!(fetching);
        let mut talk = Talk { id: 1, ..Default::default() };
        let (mut news, mut steps, mut out): (Vec<Change>, u32, _) = (vec![], WHOLE_EVERY, None::<tokio::time::Instant>);
        let mut given: HashMap<String, Instant> = HashMap::new();
        let mut sent: Option<tokio::time::Instant> = None;
        talk.start();
        let (mut beat, mut beats, mut said) = (tokio::time::interval(BEAT), 0u32, Instant::now());
        beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            for mut v in std::mem::take(&mut talk.say) {
                v["sessionId"] = session.as_str().into();
                ws.feed(Message::Text(v.to_string().into())).await.map_err(|e| e.to_string())?;
            }
            ws.flush().await.map_err(|e| e.to_string())?;
            let due = async { match out { Some(t) => tokio::time::sleep_until(t).await, None => std::future::pending().await } };
            tokio::select! {
                m = ws.next() => {
                    let Some(Ok(m)) = m else { return Err("the browser closed".into()) };
                    let Message::Text(t) = m else { continue };
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    if v["method"] == "Target.detachedFromTarget" {
                        return Err("the tab is gone".into());
                    }
                    if v["sessionId"] != session.as_str() {
                        continue;
                    }
                    let more = talk.hear(v);
                    if more.iter().any(|c| matches!(c, Change::Attr { name, .. } if SAID.contains(&name.as_str()))) {
                        said = Instant::now();
                    }
                    news.extend(more);
                    if !news.is_empty() && out.is_none() {
                        // Chromium tells one change in many parts, right after each other.
                        let soon = tokio::time::Instant::now() + PARTS;
                        out = Some(sent.map_or(soon, |t| soon.max(t + TOGETHER)));
                    }
                }
                () = due => {
                    (out, sent) = (None, Some(tokio::time::Instant::now()));
                    if let Some(at) = news.iter().rposition(|c| matches!(c, Change::Whole(_))) {
                        news.drain(..at);
                        steps = WHOLE_EVERY;
                    }
                    let whole = steps >= WHOLE_EVERY;
                    let all = if whole { talk.feed.tree.told() } else { std::mem::take(&mut news) };
                    news.clear();
                    let took = give(&format!("?room={}&tab={}&whole={}", self.room, self.tab | TREE, u8::from(whole)), &packed(&all)).await?;
                    steps = if !took { WHOLE_EVERY } else if whole { 0 } else { steps + 1 };
                    if !took {
                        // It started over, and has to hear everything.
                        out = Some(tokio::time::Instant::now() + AGAIN);
                    }
                }
                _ = beat.tick() => {
                    beats = beats.wrapping_add(1);
                    if beats.is_multiple_of(SLOW) {
                        talk.retry();
                    }
                    if said.elapsed() < LIVELY || beats.is_multiple_of(LAZY) {
                        talk.beat();
                    }
                }
                changed = wishes.changed() => {
                    changed.map_err(|e| e.to_string())?;
                    let now = Instant::now();
                    for name in wishes.borrow_and_update().files.iter() {
                        let Some((plain, _)) = gryt_core::page_list::file_name(name) else { continue };
                        let Some(url) = talk.feed.address(&format!("gryt:{plain}")) else { continue };
                        if given.get(name).is_none_or(|t| now.duration_since(*t) > GIVEN) {
                            given.insert(name.clone(), now);
                            let _ = files.send((name.clone(), url.to_string()));
                        }
                    }
                }
                done = &mut fetching => return done,
            }
        }
    }

    // On a line of its own, as a big file would hold up the page.
    async fn files(&self, mut wanted: mpsc::UnboundedReceiver<(String, String)>) -> Result<(), String> {
        let mut line = None;
        while let Some((name, url)) = wanted.recv().await {
            let d = match &mut line {
                Some(d) => d,
                None => line.insert(Devtools::open(&self.socket, &self.target).await?),
            };
            // One that can't be had is told too, or the apps would wait for it.
            let bytes = d.any(&url).await.filter(|b| b.len() <= MAX_PICTURE).unwrap_or_default();
            let called = gryt_core::page_list::font_name(&name);
            let cut = gryt_core::page_list::file_name(&name).map_or((0, 0), |f| f.1);
            let bytes = tokio::task::spawn_blocking(move || if is_font(&bytes) { crate::fonts::plain(&bytes, cut, &called).unwrap_or_default() } else { bytes }).await.unwrap_or_default();
            give(&format!("/{name}?room={}", self.room), &bytes).await?;
        }
        Ok(())
    }
}

fn is_font(b: &[u8]) -> bool {
    b.get(..4).is_some_and(|b| [&b"wOF2"[..], b"wOFF", b"OTTO", b"true", b"\0\x01\0\0"].contains(&b))
}

async fn attach(socket: &str, target: &str) -> Result<(Socket, String), String> {
    let mut ws = connect(socket).await?;
    let ask = json!({ "id": 1, "method": "Target.attachToTarget", "params": { "targetId": target, "flatten": true } });
    ws.send(Message::Text(ask.to_string().into())).await.map_err(|e| e.to_string())?;
    let heard = async {
        while let Some(Ok(m)) = ws.next().await {
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(&t).unwrap_or_default();
            if v["id"] == 1 {
                return v["result"]["sessionId"].as_str().map(String::from);
            }
        }
        None
    };
    let session = tokio::time::timeout(Duration::from_secs(10), heard).await.ok().flatten().ok_or("no session")?;
    Ok((ws, session))
}

#[cfg(test)]
mod tests {
    use gryt_core::page_tree::{Tree, What};

    use super::*;

    fn said(t: &mut Talk) -> Vec<(u64, String)> {
        std::mem::take(&mut t.say).iter().map(|v| (v["id"].as_u64().unwrap(), v["method"].as_str().unwrap().to_string())).collect()
    }

    fn page(text: &str) -> Value {
        json!({ "root": { "nodeId": 1, "nodeType": 9, "nodeName": "#document", "documentURL": "https://a.test/", "childNodeCount": 1, "children": [
            { "nodeId": 2, "nodeType": 1, "nodeName": "P", "localName": "p", "attributes": [], "childNodeCount": 1, "children": [{ "nodeId": 3, "nodeType": 3, "nodeName": "#text", "nodeValue": text }] }] } })
    }

    fn words(t: &Tree) -> Vec<String> {
        (1..9).filter_map(|i| t.get(i)).filter_map(|n| if let What::Text(t) = &n.what { Some(t.clone()) } else { None }).collect()
    }

    #[test]
    fn a_page_is_read_and_then_followed() {
        let (mut t, mut theirs) = (Talk::default(), Tree::default());
        t.start();
        let asked = said(&mut t);
        assert_eq!(asked.iter().map(|a| a.1.as_str()).collect::<Vec<_>>(), ["Page.enable", "DOM.enable", "CSS.enable", "Animation.enable", "DOM.getDocument"]);
        let change = json!({ "method": "DOM.characterDataModified", "params": { "nodeId": 3, "characterData": "two" } });
        assert!(t.hear(change.clone()).is_empty(), "the page isn't here yet");
        for v in [json!({ "id": asked[4].0, "result": page("one") }), change] {
            t.hear(v).into_iter().for_each(|c| theirs.apply(c).unwrap());
        }
        assert_eq!(words(&theirs), ["two"]);
    }

    #[test]
    fn a_page_that_got_lost_is_read_again() {
        let mut t = Talk::default();
        t.start();
        let first = said(&mut t)[4].0;
        t.hear(json!({ "id": first, "result": page("one") }));
        said(&mut t);
        t.hear(json!({ "method": "DOM.documentUpdated", "params": {} }));
        let again = said(&mut t);
        assert_eq!(again.last().unwrap().1, "DOM.getDocument");
        let news = t.hear(json!({ "id": again.last().unwrap().0, "result": page("new") }));
        assert!(matches!(news[0], Change::Whole(_)));
        assert_eq!(words(&t.feed.tree), ["new"]);
    }

    #[test]
    fn a_sheet_that_code_wrote_is_read_from_the_page_itself() {
        let mut t = Talk::default();
        t.told(Ok(Told { changes: vec![], ask: vec![Ask::Rules { sheet: "s".into(), node: 2, at: -1 }] }));
        let find = said(&mut t);
        assert_eq!(find[0].1, "DOM.resolveNode");
        t.hear(json!({ "id": find[0].0, "result": { "object": { "objectId": "o" } } }));
        assert_eq!(t.say[0]["params"]["arguments"], json!([{ "value": -1 }]));
        assert_eq!(said(&mut t)[0].1, "Runtime.callFunctionOn");
    }

    #[test]
    fn a_font_is_told_from_a_picture() {
        assert!(is_font(b"wOF2....") && is_font(b"\0\x01\0\0..") && !is_font(b"\x89PNG....") && !is_font(b"wO"));
    }

    #[test]
    fn elements_are_told_by_their_lasting_numbers() {
        let mut t = Talk::default();
        t.start();
        let first = said(&mut t)[4].0;
        let words = json!({ "nodeId": 3, "backendNodeId": 103, "nodeType": 3, "nodeName": "#text", "nodeValue": "a" });
        let list = json!({ "nodeId": 2, "backendNodeId": 102, "nodeType": 1, "nodeName": "UL", "localName": "ul", "attributes": [], "childNodeCount": 1, "children": [words] });
        t.hear(json!({ "id": first, "result": { "root": { "nodeId": 1, "backendNodeId": 101, "nodeType": 9, "nodeName": "#document", "childNodeCount": 1, "children": [list] } } }));
        assert_eq!((t.feed.tree.root, t.feed.tree.get(102).unwrap().kids.as_slice()), (Some(101), &[103][..]));
        let late = json!({ "nodeId": 4, "backendNodeId": 104, "nodeType": 1, "nodeName": "LI", "localName": "li", "attributes": [], "childNodeCount": 2 });
        t.hear(json!({ "method": "DOM.childNodeInserted", "params": { "parentNodeId": 2, "previousNodeId": 3, "node": late } }));
        assert_eq!(t.feed.tree.get(102).unwrap().kids, [103, 104]);
        assert_eq!(t.say.last().unwrap()["params"]["nodeId"], 4, "Chromium is asked by its own");
        t.hear(json!({ "method": "DOM.childNodeRemoved", "params": { "parentNodeId": 2, "nodeId": 3 } }));
        assert_eq!(t.feed.tree.get(102).unwrap().kids, [104]);
    }

    #[test]
    fn fields_are_asked_together_and_only_news_is_told() {
        let mut t = Talk::default();
        t.start();
        let first = said(&mut t)[4].0;
        let el = |id: i64, tag: &str| json!({ "nodeId": id, "backendNodeId": id + 100, "nodeType": 1, "nodeName": tag.to_uppercase(), "localName": tag, "attributes": [], "childNodeCount": 0 });
        t.hear(json!({ "id": first, "result": { "root": { "nodeId": 1, "backendNodeId": 101, "nodeType": 9, "nodeName": "#document", "childNodeCount": 2, "children": [el(2, "input"), el(3, "select"), el(4, "p")] } } }));
        said(&mut t);
        t.beat();
        for v in std::mem::take(&mut t.say) {
            assert_eq!(v["method"], "DOM.resolveNode");
            let of = v["params"]["backendNodeId"].as_i64().unwrap();
            t.hear(json!({ "id": v["id"], "result": { "object": { "objectId": format!("o{of}") } } }));
        }
        let mut answer = |t: &mut Talk, words: &str| {
            t.beat();
            let v = std::mem::take(&mut t.say).pop().unwrap();
            let all: Vec<Value> = v["params"]["arguments"].as_array().unwrap().iter().map(|o| if o["objectId"] == "o102" { json!({ "value": words, "caret": "1 1" }) } else { json!({ "chosen": "2" }) }).collect();
            t.hear(json!({ "id": v["id"], "result": { "result": { "value": json!(all).to_string() } } }))
        };
        let mut news: Vec<(Id, String)> = answer(&mut t, "a").into_iter().map(|c| if let Change::Attr { id, name, .. } = c { (id, name) } else { panic!() }).collect();
        news.sort();
        assert_eq!(news, [(102, " caret".into()), (102, " value".into()), (103, " chosen".into())]);
        assert!(answer(&mut t, "a").is_empty());
        assert_eq!(answer(&mut t, "ab"), [Change::Attr { id: 102, name: " value".into(), value: Some("ab".into()) }]);
    }
}
