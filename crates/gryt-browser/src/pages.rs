use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use gryt_core::http::{Body, send};
use gryt_core::tab_book::{self, Book};
use gryt_core::page_list::{self, Item, Page, Step, Update, What, changes};
use serde_json::{Value, json};
use sha2::Digest;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::drive::SITE;
use crate::films;
use crate::fonts::{self, Loaded};
use crate::hover::Sitting;
use crate::translate::{self, Frame, Frames};

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const QUICKEST: Duration = Duration::from_millis(16);
const SLOWEST: Duration = Duration::from_millis(200);
const AGAIN: Duration = Duration::from_millis(300);
const SAY_AGAIN: Duration = Duration::from_secs(30);
const ANSWER: Duration = Duration::from_secs(10);
const MAX_ANSWER: usize = 256 << 20;
const MAX_PICTURE: usize = 16 << 20;
const MAX_FONT: usize = 8 << 20;
const MAX_FONTS: usize = 200;
// Pages from other sites inside one page: a cookie box, a player, and then mostly ads.
const MAX_KIDS: usize = 12;
// A whole page now and then, so someone new doesn't have to follow hundreds of changes.
const WHOLE_EVERY: u32 = 200;

// An icon as the page shows it now: its colours can come from styles far away from it.
const ICON: &str = r#"function(){const k=this.cloneNode(true),of=e=>[e,...e.querySelectorAll('*')],to=of(k);of(this).forEach((e,i)=>{const s=getComputedStyle(e);for(const p of ['fill','stroke','stroke-width','opacity','color','fill-rule','clip-rule','display','stroke-linecap','stroke-linejoin'])to[i].style.setProperty(p,s.getPropertyValue(p))});
k.querySelectorAll('use').forEach(u=>{const h=u.getAttribute('href')||u.getAttribute('xlink:href'),t=h&&h[0]==='#'&&this.ownerDocument.querySelector(h);if(t)u.replaceWith(...t.cloneNode(true).childNodes)});
const r=this.getBoundingClientRect();k.setAttribute('xmlns','http://www.w3.org/2000/svg');k.setAttribute('width',r.width);k.setAttribute('height',r.height);k.style.cssText+=';margin:0;position:static;transform:none';return new XMLSerializer().serializeToString(k)}"#;

// Read right after the page has drawn it, as a 3D one is empty later on. Told only when it isn't as last time.
const CANVAS: &str = r#"async function(last,most){const r=this.getBoundingClientRect(),w=this.width,h=this.height;if(!(w&&h&&r.width>1&&r.height>1))return null;
const k=Math.min(1,most/Math.max(w,h),2*Math.max(r.width/w,r.height/h)),W=Math.max(1,Math.round(w*k)),H=Math.max(1,Math.round(h*k)),o=new OffscreenCanvas(W,H),c=o.getContext('2d',{willReadFrequently:true}),take=()=>{try{c.drawImage(this,0,0,W,H)}catch{}};
await new Promise(d=>{const t=setTimeout(()=>{take();d()},120);requestAnimationFrame(()=>{clearTimeout(t);take();d()})});
let p;try{p=new Uint32Array(c.getImageData(0,0,W,H).data.buffer)}catch{return null}let f=2166136261;for(let i=0;i<p.length;i++)f=Math.imul(f^p[i],16777619);f>>>=0;if(f===last)return{hash:f};
const b=await o.convertToBlob({type:'image/webp',quality:.95}),a=new Uint8Array(await b.arrayBuffer());let s='';for(let i=0;i<a.length;i+=32768)s+=String.fromCharCode(...a.subarray(i,i+32768));return{hash:f,data:btoa(s)}}"#;
const MAX_CANVASES: usize = 6;
const CANVAS_SIDE: u32 = 2048;
// Reads in a row that find it changed, before it counts as moving all the time.
const BUSY: u32 = 4;
// An app with a slow line can still be asking for one of the last few.
const KEPT_FRAMES: usize = 8;

#[derive(Default)]
struct Canvas {
    hash: Option<u32>,
    // What the server has of it, the newest last.
    names: VecDeque<String>,
    changes: u32,
}

// What's selected, and where the text cursor stands. Chromium's picture of the page doesn't tell.
const MARKED: &str = r#"(()=>{const X=scrollX,Y=scrollY,s=getSelection(),e=document.activeElement,out={rows:[],caret:null};
if(s&&s.rangeCount&&!s.isCollapsed){for(const r of s.getRangeAt(0).getClientRects()){if(out.rows.length>400)break;if(!(r.width>0&&r.bottom>-innerHeight&&r.top<innerHeight*2))continue;const x=r.x+X,y=r.y+Y,o=out.rows.find(o=>Math.abs(o[1]-y)<o[3]/2&&x<=o[0]+o[2]+1&&x+r.width>=o[0]-1);if(o){const l=Math.min(o[0],x),t=Math.min(o[1],y);o[2]=Math.max(o[0]+o[2],x+r.width)-l;o[3]=Math.max(o[1]+o[3],y+r.height)-t;o[0]=l;o[1]=t}else out.rows.push([x,y,r.width,r.height])}}
if(e&&(e.tagName==='INPUT'||e.tagName==='TEXTAREA')){let from=null,to=null;try{from=e.selectionStart;to=e.selectionEnd}catch{}
if(from!==null){const c=getComputedStyle(e),b=e.getBoundingClientRect(),n=parseFloat,g=document.createElement('canvas').getContext('2d');g.font=`${c.fontStyle} ${c.fontWeight} ${c.fontSize} ${c.fontFamily}`;
const v=e.type==='password'?'•'.repeat(e.value.length):e.value,before=v.slice(0,from),line=before.lastIndexOf('\n')+1,row=before.split('\n').length-1,wide=t=>g.measureText(t).width,h=n(c.fontSize)*1.2;
const x=b.x+n(c.borderLeftWidth)+n(c.paddingLeft)-e.scrollLeft+wide(v.slice(line,from)),y=e.tagName==='INPUT'?b.y+(b.height-h)/2:b.y+n(c.borderTopWidth)+n(c.paddingTop)-e.scrollTop+row*h;
if(to>from)out.rows.push([x+X,y+Y,wide(v.slice(from,to)),h]);else if(x>=b.x&&x<=b.right)out.caret=[x+X,y+Y,h,c.caretColor]}}
else if(s&&s.rangeCount&&s.isCollapsed&&e&&e.isContentEditable){const r=s.getRangeAt(0).getClientRects()[0];if(r)out.caret=[r.x+X,r.y+Y,r.height,getComputedStyle(e).caretColor]}
return out})()"#;
const SELECTED: u32 = 0x3b82_f659;

// Reads every tab somebody looks at and gives the server what changed.
pub struct Source {
    pub socket: String,
    // Whose browser this is, as the server names it.
    pub room: String,
    // The tabs to read, and Chromium's name for each.
    pub tabs: watch::Receiver<BTreeMap<u32, (String, Sitting)>>,
    pub films: films::Shared,
    pub book: watch::Receiver<Book>,
}

struct Reader {
    socket: String,
    room: String,
    tab: u32,
    target: String,
    here: Sitting,
    films: films::Shared,
}

pub struct Devtools {
    ws: Socket,
    id: u64,
    session: String,
    // The site's own fonts, the newest first.
    fonts: Vec<Loaded>,
    // Pages from other sites inside this one.
    kids: Vec<Kid>,
}

struct Kid {
    session: String,
    parent: String,
    frame: String,
    // The element it's in, once that's known.
    node: Option<i64>,
    ready: bool,
}

impl Devtools {
    async fn open(socket: &str, target: &str) -> Result<Devtools, String> {
        let limits = WebSocketConfig::default().max_message_size(Some(MAX_ANSWER)).max_frame_size(Some(MAX_ANSWER));
        let (ws, _) = tokio_tungstenite::connect_async_with_config(socket, Some(limits), false).await.map_err(|e| e.to_string())?;
        let mut d = Devtools { ws, id: 0, session: String::new(), fonts: vec![], kids: vec![] };
        let made = d.ask("Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
        d.session = made["sessionId"].as_str().ok_or("no session")?.into();
        for method in ["Page.enable", "DOM.enable", "DOMSnapshot.enable", "CSS.enable"] {
            d.ask(method, json!({})).await?;
        }
        d.ask("Target.setAutoAttach", others()).await?;
        Ok(d)
    }

    pub async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.ask_in(&self.session.clone(), method, params).await
    }

    // The page as Chromium has it now, and each page from another site inside it.
    async fn shots(&mut self) -> Result<(Value, Frames), String> {
        for i in 0..self.kids.len() {
            let Some((session, parent, frame)) = self.kids.get(i).filter(|k| !k.ready).map(|k| (k.session.clone(), k.parent.clone(), k.frame.clone())) else { continue };
            for method in ["Page.enable", "DOM.enable", "DOMSnapshot.enable", "CSS.enable"] {
                let _ = self.ask_in(&session, method, json!({})).await;
            }
            let _ = self.ask_in(&session, "Target.setAutoAttach", others()).await;
            let node = self.ask_in(&parent, "DOM.getFrameOwner", json!({ "frameId": frame })).await.ok().and_then(|o| o["backendNodeId"].as_i64());
            if let Some(k) = self.kids.iter_mut().find(|k| k.session == session) {
                (k.ready, k.node) = (true, node);
            }
        }
        let whole = self.ask("DOMSnapshot.captureSnapshot", translate::ask()).await?;
        let mut all = vec![];
        for (session, parent, node) in self.kids.iter().filter_map(|k| Some((k.session.clone(), k.parent.clone(), k.node?))).take(MAX_KIDS).collect::<Vec<_>>() {
            // One that just went away is only left out.
            if let Ok(shot) = self.ask_in(&session, "DOMSnapshot.captureSnapshot", translate::ask()).await {
                all.push((session, parent, node, shot));
            }
        }
        Ok((whole, within(&self.session, &mut all)))
    }

    async fn ask_in(&mut self, session: &str, method: &str, params: Value) -> Result<Value, String> {
        self.id += 1;
        let mut v = json!({ "id": self.id, "method": method, "params": params });
        if !session.is_empty() {
            v["sessionId"] = session.into();
        }
        self.ws.send(Message::Text(v.to_string().into())).await.map_err(|e| e.to_string())?;
        let heard = async {
            while let Some(m) = self.ws.next().await {
                let Ok(Message::Text(t)) = m else { continue };
                let Ok(mut v) = serde_json::from_str::<Value>(&t) else { continue };
                if v["method"] == "CSS.fontsUpdated"
                    && let Some(font) = Loaded::read(&v["params"]["font"])
                {
                    self.fonts.retain(|f| *f != font);
                    self.fonts.insert(0, font);
                    self.fonts.truncate(MAX_FONTS);
                }
                let (p, inside) = (&v["params"], v["params"]["targetInfo"]["type"] == "iframe");
                if v["method"] == "Target.attachedToTarget"
                    && inside
                    && let (Some(session), Some(frame)) = (p["sessionId"].as_str(), p["targetInfo"]["targetId"].as_str())
                {
                    self.kids.push(Kid { session: session.into(), parent: v["sessionId"].as_str().unwrap_or_default().into(), frame: frame.into(), node: None, ready: false });
                } else if v["method"] == "Target.detachedFromTarget" {
                    self.kids.retain(|k| p["sessionId"] != k.session.as_str());
                }
                if v["id"] == self.id {
                    return if v["error"].is_object() { Err(format!("{method}: {}", v["error"]["message"])) } else { Ok(v["result"].take()) };
                }
            }
            Err("the browser closed".to_string())
        };
        tokio::time::timeout(ANSWER, heard).await.map_err(|_| format!("{method}: no answer"))?
    }

    // The way Chromium's own tools fetch a file for a page, without saying who's signed in.
    async fn file(&mut self, frame: &str, url: &str) -> Option<Vec<u8>> {
        if let Some(data) = url.strip_prefix("data:") {
            return written_out(data);
        }
        let got = self.ask("Network.loadNetworkResource", json!({ "frameId": frame, "url": url, "options": { "disableCache": false, "includeCredentials": false } })).await.ok()?;
        let handle = got["resource"]["stream"].as_str()?.to_string();
        let mut out = vec![];
        while out.len() < MAX_FONT {
            let part = self.ask("IO.read", json!({ "handle": handle, "size": 1 << 20 })).await.ok()?;
            let text = part["data"].as_str().unwrap_or_default();
            if part["base64Encoded"] == true { out.extend(base64::engine::general_purpose::STANDARD.decode(text).ok()?) } else { out.extend_from_slice(text.as_bytes()) }
            if part["eof"] == true {
                break;
            }
        }
        let _ = self.ask("IO.close", json!({ "handle": handle })).await;
        Some(out).filter(|b| b.len() < MAX_FONT)
    }

    // A canvas as it is now, unless it's as last time.
    async fn canvas(&mut self, name: &str, last: Option<u32>) -> Option<(u32, Option<Vec<u8>>)> {
        let (whose, name) = translate::owner(name);
        let session = whose.map_or(self.session.clone(), String::from);
        let node: i64 = name.strip_prefix(translate::CANVAS)?.parse().ok()?;
        let object = self.ask_in(&session, "DOM.resolveNode", json!({ "backendNodeId": node })).await.ok()?;
        let id = object["object"]["objectId"].as_str()?;
        let got = self.ask_in(&session, "Runtime.callFunctionOn", json!({ "objectId": id, "functionDeclaration": CANVAS, "arguments": [{ "value": last }, { "value": CANVAS_SIDE }], "awaitPromise": true, "returnByValue": true })).await;
        let _ = self.ask_in(&session, "Runtime.releaseObject", json!({ "objectId": id })).await;
        let v = &got.ok()?["result"]["value"];
        let data = v["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).filter(|b| b.len() <= MAX_PICTURE);
        Some((v["hash"].as_u64()? as u32, data))
    }

    async fn picture(&mut self, frame: &str, name: &str) -> Option<Vec<u8>> {
        let (whose, name) = translate::owner(name);
        let kid = whose.and_then(|s| self.kids.iter().find(|k| k.session == s)).map(|k| (k.session.clone(), k.frame.clone()));
        if whose.is_some() && kid.is_none() {
            return None;
        }
        let (session, frame) = kid.unwrap_or_else(|| (self.session.clone(), frame.into()));
        if let Some(node) = name.strip_prefix(translate::ICON).and_then(|n| n.split(':').next()) {
            let object = self.ask_in(&session, "DOM.resolveNode", json!({ "backendNodeId": node.parse::<i64>().ok()? })).await.ok()?;
            let id = object["object"]["objectId"].as_str()?;
            let drawn = self.ask_in(&session, "Runtime.callFunctionOn", json!({ "objectId": id, "functionDeclaration": ICON, "returnByValue": true })).await.ok()?;
            let _ = self.ask_in(&session, "Runtime.releaseObject", json!({ "objectId": id })).await;
            return drawn["result"]["value"].as_str().map(|s| s.as_bytes().to_vec());
        }
        if let Some(data) = name.strip_prefix("data:") {
            return written_out(data);
        }
        let got = self.ask_in(&session, "Page.getResourceContent", json!({ "frameId": frame, "url": name })).await.ok()?;
        let text = got["content"].as_str()?;
        if got["base64Encoded"] == true { base64::engine::general_purpose::STANDARD.decode(text).ok() } else { Some(text.as_bytes().to_vec()) }
    }
}

fn others() -> Value {
    json!({ "autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true })
}

// Those that are right inside this one, each with those inside it.
fn within(session: &str, all: &mut Vec<(String, String, i64, Value)>) -> Frames {
    let (mine, rest) = std::mem::take(all).into_iter().partition(|(_, parent, ..)| parent == session);
    *all = rest;
    let mine: Vec<(String, String, i64, Value)> = mine;
    mine.into_iter().map(|(own, _, node, shot)| (node, Frame { frames: within(&own, all), session: own, shot })).collect()
}

fn marks(v: &Value, width: f32, height: f32) -> Vec<Item> {
    let n = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    let item = |at: [f32; 4], fill: u32| Item { at, clip: [0.0, 0.0, width, height], fade: 1.0, fixed: false, sticky: None, turn: None, what: What::Box { round: [0.0; 4], fill } };
    let mut out: Vec<Item> = v["rows"].as_array().into_iter().flatten().map(|r| item([0, 1, 2, 3].map(|i| n(&r[i])), SELECTED)).collect();
    if let Some(c) = v["caret"].as_array() {
        out.push(item([n(&c[0]), n(&c[1]), 1.5, n(&c[2])], translate::color(c[3].as_str().unwrap_or_default()).unwrap_or(0xff)));
    }
    out
}

// A picture written into the page itself, after its "data:".
fn written_out(data: &str) -> Option<Vec<u8>> {
    let (head, body) = data.split_once(',')?;
    let mut out = vec![];
    let mut b = body.bytes();
    while let Some(c) = b.next() {
        let hex = |c: Option<u8>| char::from(c?).to_digit(16);
        out.push(if c == b'%' { (hex(b.next())? << 4 | hex(b.next())?) as u8 } else { c });
    }
    if head.ends_with(";base64") { base64::engine::general_purpose::STANDARD.decode(out).ok() } else { Some(out) }
}

// The apps never learn a picture's address, as it can say who the browser is signed in as.
fn name_of(tab: &str, name: &str) -> String {
    let own = if name.starts_with(translate::ICON) || name.starts_with(translate::CANVAS) { tab } else { "" };
    sha2::Sha256::digest(format!("{own} {name}")).iter().map(|b| format!("{b:02x}")).collect()
}

fn pack(update: &Update) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    let _ = z.write_all(&serde_json::to_vec(update).unwrap_or_default());
    z.finish().unwrap_or_default()
}

async fn give(path: &str, body: &[u8]) -> Result<bool, String> {
    let (server, token) = SITE.lock().unwrap().clone().ok_or("not signed in yet")?;
    let r = send("POST", &format!("http://{server}/api/browser/page{path}"), 64 * 1024, Some(&token), Some(&Body { content_type: "application/octet-stream", bytes: body })).await.map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if r.status == 200 { Ok(v["took"] == true) } else { Err(format!("the server answered {}", r.status)) }
}

// Everything about the tabs, whole each time. Said again now and then, for a server that started over.
async fn tell(mut book: watch::Receiver<Book>, room: String) {
    loop {
        let now = book.borrow_and_update().clone();
        let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
        let _ = z.write_all(&serde_json::to_vec(&now).unwrap_or_default());
        let took = give(&format!("?room={room}&tab={}&whole=1", tab_book::PAGE), &z.finish().unwrap_or_default()).await;
        let again = if took == Ok(true) { SAY_AGAIN } else { AGAIN };
        if let Ok(Err(_)) = tokio::time::timeout(again, book.changed()).await {
            return;
        }
        tokio::time::sleep(QUICKEST).await;
    }
}

impl Source {
    pub async fn run(mut self) {
        tokio::spawn(tell(self.book.clone(), self.room.clone()));
        let mut reading: BTreeMap<u32, (String, tokio::task::JoinHandle<()>)> = BTreeMap::new();
        loop {
            let wanted = self.tabs.borrow_and_update().clone();
            reading.retain(|tab, (target, job)| {
                let keep = wanted.get(tab).is_some_and(|(t, _)| t == target);
                if !keep {
                    job.abort();
                }
                keep
            });
            for (tab, (target, here)) in wanted {
                reading.entry(tab).or_insert_with(|| {
                    let r = Reader { socket: self.socket.clone(), room: self.room.clone(), tab, target: target.clone(), here, films: self.films.clone() };
                    (target, tokio::spawn(r.run()))
                });
            }
            if self.tabs.changed().await.is_err() {
                return;
            }
        }
    }
}

impl Reader {
    async fn run(self) {
        loop {
            if let Err(e) = self.show().await {
                eprintln!("browser  the page couldn't be read: {e}");
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    async fn show(&self) -> Result<(), String> {
        let target = &self.target;
        let mut d = Devtools::open(&self.socket, target).await?;
        let (mut last, mut steps, mut wait) = (None::<Page>, WHOLE_EVERY, QUICKEST);
        let mut sent: HashSet<String> = HashSet::new();
        // The pieces of films the server has now. They're big, so they're taken back when they've been shown.
        let mut lent: HashSet<String> = HashSet::new();
        let mut canvases: HashMap<String, Canvas> = HashMap::new();
        let (mut hover, mut shot) = (crate::hover::Hover::default(), None::<Value>);
        loop {
            let started = Instant::now();
            hover.hold(&mut d, &self.here.people, shot.as_ref()).await?;
            let asked = Instant::now();
            let (now, frames) = d.shots().await?;
            let mut page = translate::page(&now, &frames);
            shot = Some(now);
            self.here.people.lock().unwrap().meet(&mut page, asked);
            if let Ok(marked) = d.ask("Runtime.evaluate", json!({ "expression": MARKED, "returnByValue": true })).await {
                page.items.extend(marks(&marked["result"]["value"], page.width, page.height));
            }
            let (places, view) = (page.places.clone(), page.view);
            let seen = |i: &Item| i.fixed || places.iter().any(|(_, [x, y])| i.at[0] < x + view[0] && i.at[0] + i.at[2] > *x && i.at[1] < y + view[1] && i.at[1] + i.at[3] > *y);
            let mut left = MAX_CANVASES;
            let mut there: HashSet<String> = HashSet::new();
            for item in &mut page.items {
                let look = left > 0 && seen(item);
                let What::Canvas { id, picture, busy } = &mut item.what else { continue };
                let name = std::mem::take(id);
                *id = name_of(target, &name);
                there.insert(id.clone());
                let c = canvases.entry(id.clone()).or_default();
                if look {
                    left -= 1;
                    match d.canvas(&name, c.hash).await {
                        Some((hash, Some(bytes))) => {
                            let known = name_of(target, &format!("{name}:{hash}"));
                            c.names.retain(|n| *n != known);
                            c.names.push_back(known.clone());
                            if c.names.len() > KEPT_FRAMES {
                                c.names.pop_front();
                            }
                            (c.hash, c.changes) = (Some(hash), c.changes + 1);
                            give(&format!("/{known}?room={}", self.room), &bytes).await?;
                            lent.insert(known);
                        }
                        Some(_) => c.changes = 0,
                        None => *c = Canvas::default(),
                    }
                }
                (*picture, *busy) = (c.names.back().cloned(), c.changes >= BUSY);
            }
            canvases.retain(|id, _| there.contains(id));
            let mut missing = vec![];
            page.films = self.films.lock().unwrap().of(self.tab);
            let mut wanted: HashSet<String> = canvases.values().flat_map(|c| c.names.iter().cloned()).collect();
            for part in page.films.iter_mut().flat_map(|f| f.parts.iter_mut().chain(&mut f.sound)) {
                for name in [&mut part.head, &mut part.name] {
                    let known = name_of(target, name);
                    let name = std::mem::replace(name, known.clone());
                    if !lent.contains(&known) {
                        missing.push((known.clone(), name));
                    }
                    wanted.insert(known);
                }
            }
            page.fonts = fonts::wanted(&page.items, &d.fonts);
            for name in page.fonts.iter_mut().flat_map(|f| &mut f.files) {
                let known = name_of(target, name);
                let name = std::mem::replace(name, known.clone());
                if sent.insert(known.clone()) {
                    missing.push((known, name));
                }
            }
            for item in &mut page.items {
                if let What::Picture { picture, .. } | What::Stencil { picture, .. } = &mut item.what {
                    let known = name_of(target, picture);
                    let name = std::mem::replace(picture, known.clone());
                    if sent.insert(known.clone()) {
                        missing.push((known, name));
                    }
                }
            }
            if last.as_ref() != Some(&page) {
                let whole = steps >= WHOLE_EVERY || last.is_none();
                let old = last.as_ref().filter(|_| !whole).map(|p| p.items.as_slice()).unwrap_or_default();
                let mut head = page.head();
                if !whole && last.as_ref().is_some_and(|l| l.touch == page.touch) {
                    head.touch = None;
                }
                let update = Update { head, steps: if whole { vec![Step::New(page.items.clone())] } else { changes(old, &page.items) } };
                let took = give(&format!("?room={}&tab={}&whole={}", self.room, self.tab, u8::from(whole)), &pack(&update)).await?;
                steps = if !took { WHOLE_EVERY } else if whole { 0 } else { steps + 1 };
                (last, wait) = (Some(page), QUICKEST);
            } else {
                wait = (wait * 3 / 2).min(SLOWEST);
            }
            if !missing.is_empty() {
                let frame = d.ask("Page.getFrameTree", json!({})).await?["frameTree"]["frame"]["id"].as_str().unwrap_or_default().to_string();
                for (known, name) in missing {
                    if name.starts_with("film:") {
                        let bytes = self.films.lock().unwrap().bytes(self.tab, &name);
                        if let Some(b) = bytes.filter(|b| lent.insert(known.clone()) && b.len() <= MAX_PICTURE) {
                            give(&format!("/{known}?room={}", self.room), &b).await?;
                        }
                        continue;
                    }
                    if let Some((weight, src)) = fonts::parts(&name) {
                        let (file, called) = (d.file(&frame, src).await.unwrap_or_default(), page_list::font_name(&known));
                        let made = tokio::task::spawn_blocking(move || fonts::plain(&file, weight, &called)).await.ok().flatten().unwrap_or_default();
                        give(&format!("/{known}?room={}", self.room), &made).await?;
                        continue;
                    }
                    // One that can't be had is told too, or the apps would wait for it.
                    let b = d.picture(&frame, &name).await.filter(|b| b.len() <= MAX_PICTURE).unwrap_or_default();
                    give(&format!("/{known}?room={}", self.room), &b).await?;
                }
            }
            let shown: Vec<String> = lent.difference(&wanted).cloned().collect();
            for known in shown {
                lent.remove(&known);
                give(&format!("/{known}?room={}", self.room), &[]).await?;
            }
            tokio::select! {
                // Half the time at most goes to reading, so the page itself gets to run.
                () = tokio::time::sleep(wait.max(started.elapsed())) => {}
                () = self.here.poked.notified() => wait = QUICKEST,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_written_into_the_page_are_read() {
        assert_eq!(written_out("image/svg+xml,%3Csvg/%3E").unwrap(), b"<svg/>");
        assert_eq!(written_out("image/png;base64,aGk=").unwrap(), b"hi");
        assert_eq!(written_out("image/png;base64,aGk%3D").unwrap(), b"hi");
        assert_eq!((written_out("image/png"), written_out("x,%4")), (None, None));
    }

    #[test]
    fn pages_inside_pages_are_sorted_by_whom_they_are_in() {
        let mut all = vec![("b".to_string(), "a".to_string(), 2, json!(2)), ("a".into(), "top".into(), 1, json!(1)), ("lost".into(), "gone".into(), 3, json!(3))];
        let got = within("top", &mut all);
        assert!(got.len() == 1 && got[&1].shot == 1 && got[&1].frames[&2].shot == 2 && got[&1].frames[&2].session == "b");
    }

    #[test]
    fn a_pictures_address_is_never_told() {
        let known = name_of("t1", "https://example.com/me.png?key=secret");
        assert!(known.len() == 64 && known.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(known, name_of("t2", "https://example.com/me.png?key=secret"));
        assert_ne!(name_of("t1", "icon:5:"), name_of("t2", "icon:5:"), "two tabs can have the same number");
    }
}
