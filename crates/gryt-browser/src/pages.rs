use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::time::{Duration, Instant};

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use gryt_core::http::{Body, send};
use gryt_core::tab_book::{self, Book};
use gryt_core::page_list::{self, Item, Page, Rect, Step, Update, What, changes, written_out};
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

pub(crate) type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const QUICKEST: Duration = Duration::from_millis(16);
const SLOWEST: Duration = Duration::from_millis(200);
const AGAIN: Duration = Duration::from_millis(300);
const SAY_AGAIN: Duration = Duration::from_secs(30);
const ANSWER: Duration = Duration::from_secs(10);
const MAX_ANSWER: usize = 256 << 20;
pub(crate) const MAX_PICTURE: usize = 16 << 20;
const MAX_FONT: usize = 8 << 20;
const MAX_FONTS: usize = 200;
// Pages from other sites inside one page: a cookie box, a player, and then mostly ads.
const MAX_KIDS: usize = 12;
// A whole page now and then, so someone new doesn't have to follow hundreds of changes.
const WHOLE_EVERY: u32 = 200;

// An icon as the page shows it now: its colours can come from styles far away from it.
const ICON: &str = r#"function(want){const own=getComputedStyle(this).color,k=this.cloneNode(true),of=e=>[e,...e.querySelectorAll('*')],to=of(k);of(this).forEach((e,i)=>{const s=getComputedStyle(e);for(const p of ['fill','stroke','stroke-width','opacity','color','fill-rule','clip-rule','display','stroke-linecap','stroke-linejoin']){const v=s.getPropertyValue(p);to[i].style.setProperty(p,want&&v===own?want:v)}});
k.querySelectorAll('use').forEach(u=>{const h=u.getAttribute('href')||u.getAttribute('xlink:href'),t=h&&h[0]==='#'&&this.ownerDocument.querySelector(h);if(t)u.replaceWith(...t.cloneNode(true).childNodes)});
const r=this.getBoundingClientRect();k.setAttribute('xmlns','http://www.w3.org/2000/svg');k.setAttribute('width',r.width);k.setAttribute('height',r.height);k.style.cssText+=';margin:0;position:static;transform:none';return new XMLSerializer().serializeToString(k)}"#;

// Read right after the page has drawn it, as a 3D one is empty later on. Told only when it isn't as last time.
const CANVAS: &str = r#"async function(last,most){const r=this.getBoundingClientRect(),w=this.width,h=this.height;if(!(w&&h&&r.width>1&&r.height>1))return null;
const k=Math.min(1,most/Math.max(w,h),2*Math.max(r.width/w,r.height/h)),W=Math.max(1,Math.round(w*k)),H=Math.max(1,Math.round(h*k)),o=new OffscreenCanvas(W,H),c=o.getContext('2d',{willReadFrequently:true}),take=()=>{try{c.drawImage(this,0,0,W,H)}catch{}};
await new Promise(d=>{const t=setTimeout(()=>{take();d()},120);requestAnimationFrame(()=>{clearTimeout(t);take();d()})});
let p;try{p=new Uint32Array(c.getImageData(0,0,W,H).data.buffer)}catch{return{locked:true,glow:r.width>w*6}}let f=2166136261;for(let i=0;i<p.length;i++)f=Math.imul(f^p[i],16777619);f>>>=0;if(f===last)return{hash:f};
const b=await o.convertToBlob({type:'image/webp',quality:.95}),a=new Uint8Array(await b.arrayBuffer());let s='';for(let i=0;i<a.length;i+=32768)s+=String.fromCharCode(...a.subarray(i,i+32768));return{hash:f,data:btoa(s)}}"#;
// Whatever Stir misses, a page that seems still is read this often anyway.
const STILL_FOR: Duration = Duration::from_secs(1);
// After somebody did something in it, a page is read every time.
const LIVELY: Duration = Duration::from_millis(1500);

// None while something moves by itself. Counted as a page can scroll a box in it without laying anything out again.
const STIR: &str = r#"(()=>{const k=Symbol.for('gryt.scrolls');if(!(k in window)){Object.defineProperty(window,k,{value:0,writable:true});addEventListener('scroll',()=>window[k]++,{capture:true,passive:true})}
const moves=(w,deep)=>{try{if(w.document.getAnimations().some(a=>a.playState==='running'))return true;for(let i=0;deep<4&&i<Math.min(w.length,20);i++)if(moves(w[i],deep+1))return true}catch{}return false};
return moves(window,0)?null:[window[k],scrollX,scrollY,innerWidth,innerHeight].join()})()"#;
const MAX_CANVASES: usize = 6;
const MAX_RULES: usize = 1500;
const CANVAS_SIDE: u32 = 2048;
const CUT_EVERY: Duration = Duration::from_millis(700);
// Reads in a row that find it changed, before it counts as moving all the time.
const BUSY: u32 = 4;
// One that takes no more than this each time is cheaper as pictures than as video, like the glow behind a film.
const LIGHT: usize = 6 * 1024;
// An app with a slow line can still be asking for one of the last few.
const KEPT_FRAMES: usize = 8;

#[derive(Default)]
struct Canvas {
    hash: Option<u32>,
    // What the server has of it, the newest last.
    names: VecDeque<String>,
    changes: u32,
    heavy: bool,
    // When it was last cut out of the whole window, for one the page itself isn't let read.
    cut: Option<Instant>,
}

enum Read {
    Same,
    New(u32, Vec<u8>),
    // Another site's picture is in it.
    Locked,
    // Locked, and a tiny picture blown up: a tint behind something, that nobody misses.
    Glow,
}

// What's selected, and where the text cursor stands. Chromium's picture of the page doesn't tell.
const MARKED: &str = r#"(()=>{const X=scrollX,Y=scrollY,out={rows:[],caret:null,field:null,dark:matchMedia('(prefers-color-scheme:dark)').matches};
const cut=(r,c)=>{if(!c)return null;const l=Math.max(r[0],c[0]),t=Math.max(r[1],c[1]),R=Math.min(r[2],c[2]),B=Math.min(r[3],c[3]);return R>l&&B>t?[l,t,R,B]:null};
const mark=(l,t,R,B,c)=>{const q=out.rows.length<400&&cut([l,t,R,B],c);if(!q)return;const x=q[0]+X,y=q[1]+Y,w=q[2]-q[0],h=q[3]-q[1],o=out.rows.find(o=>Math.abs(o[1]-y)<o[3]/2&&x<=o[0]+o[2]+1&&x+w>=o[0]-1);
if(o){const l=Math.min(o[0],x),t=Math.min(o[1],y);o[2]=Math.max(o[0]+o[2],x+w)-l;o[3]=Math.max(o[1]+o[3],y+h)-t;o[0]=l;o[1]=t}else out.rows.push([x,y,w,h])};
const look=(w,ox,oy,all,deep)=>{const d=w.document,s=w.getSelection(),e=d.activeElement,known=new Map();
const room=(n,c)=>{const b=n.getBoundingClientRect(),l=b.x+ox+n.clientLeft,t=b.y+oy+n.clientTop;return cut([l,t,l+n.clientWidth,t+n.clientHeight],c)};
const clip=n=>{if(!n||n===d.documentElement||n===d.body)return all;if(known.has(n))return known.get(n);let c=clip(n.parentElement||n.getRootNode().host);const v=w.getComputedStyle(n);if(v.display!=='inline'&&/auto|scroll|hidden|clip/.test(v.overflowX+v.overflowY))c=room(n,c);known.set(n,c);return c};
if(s&&s.rangeCount&&!s.isCollapsed){const g=s.getRangeAt(0),a=g.startContainer,walk=d.createTreeWalker(g.commonAncestorContainer,5);let n=a.nodeType===1&&a.childNodes[g.startOffset]||a;walk.currentNode=n;
for(let i=0;n&&i<5000;i++,n=walk.nextNode()){if(!g.intersectsNode(n)){if(g.comparePoint(n,0)>0)break;continue}
if(n.nodeType===3){const r=d.createRange();r.selectNodeContents(n);if(n===a)r.setStart(n,g.startOffset);if(n===g.endContainer)r.setEnd(n,g.endOffset);for(const b of r.getClientRects())mark(b.x+ox,b.y+oy,b.right+ox,b.bottom+oy,clip(n.parentElement))}
else if(/^(img|svg|video|canvas)$/i.test(n.tagName)){const b=n.getBoundingClientRect();mark(b.x+ox,b.y+oy,b.right+ox,b.bottom+oy,clip(n.parentElement))}}}
const stand=(x,y,h,c,color)=>{if(cut([x,y,x+1,y+h],c))out.caret=[x+X,y+Y,h,color]};
if(e&&(e.tagName==='INPUT'||e.tagName==='TEXTAREA')){let from=null,to=null;try{from=e.selectionStart;to=e.selectionEnd}catch{}
if(from!==null){const c=w.getComputedStyle(e),b=e.getBoundingClientRect(),n=parseFloat,g=d.createElement('canvas').getContext('2d');g.font=`${c.fontStyle} ${c.fontWeight} ${c.fontSize} ${c.fontFamily}`;
const v=e.type==='password'?'•'.repeat(e.value.length):e.value,before=v.slice(0,from),line=before.lastIndexOf('\n')+1,row=before.split('\n').length-1,wide=t=>g.measureText(t).width,h=n(c.fontSize)*1.2,inside=room(e,clip(e.parentElement));
const x=ox+b.x+n(c.borderLeftWidth)+n(c.paddingLeft)-e.scrollLeft+wide(v.slice(line,from)),y=oy+(e.tagName==='INPUT'?b.y+(b.height-h)/2:b.y+n(c.borderTopWidth)+n(c.paddingTop)-e.scrollTop+row*h);
if(!deep&&!v.includes('\n')){const long=t=>[...t].length;out.field={at:[b.x+X,b.y+Y,b.width,b.height],text:v,from:long(before),to:long(v.slice(0,to)),ink:c.caretColor,secret:e.type==='password',scrolled:e.scrollLeft>0||h>0&&e.tagName==='TEXTAREA'&&e.scrollHeight>e.clientHeight+2}}
if(to>from)mark(x,y,x+wide(v.slice(from,to)),y+h,inside);else stand(x,y,h,inside,c.caretColor)}}
else if(s&&s.rangeCount&&s.isCollapsed&&e&&e.isContentEditable){const r=s.getRangeAt(0).getClientRects()[0];if(r)stand(r.x+ox,r.y+oy,r.height,clip(e),w.getComputedStyle(e).caretColor)}
else if(e&&e.tagName==='IFRAME'&&deep<4){let i=null;try{i=e.contentWindow;i.document.body||(i=null)}catch{i=null}const c=i&&room(e,clip(e.parentElement)),v=c&&w.getComputedStyle(e),b=c&&e.getBoundingClientRect();if(c)look(i,ox+b.x+e.clientLeft+parseFloat(v.paddingLeft),oy+b.y+e.clientTop+parseFloat(v.paddingTop),c,deep+1)}};
look(window,0,0,[-1e6,-innerHeight,1e6,innerHeight*2],0);return out})()"#;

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
    // The page's stylesheets, and what each changes when it's pointed at. None until it's been read.
    sheets: HashMap<String, Option<BTreeSet<String>>>,
    // An empty page nobody sees, for files that the page's own rules only let itself have: its session and its frame.
    beside: Option<(String, String)>,
}

struct Kid {
    session: String,
    parent: String,
    frame: String,
    // The element it's in, once that's known.
    node: Option<i64>,
    ready: bool,
}

pub(crate) async fn connect(socket: &str) -> Result<Socket, String> {
    let limits = WebSocketConfig::default().max_message_size(Some(MAX_ANSWER)).max_frame_size(Some(MAX_ANSWER));
    tokio_tungstenite::connect_async_with_config(socket, Some(limits), false).await.map(|(ws, _)| ws).map_err(|e| e.to_string())
}

impl Devtools {
    pub(crate) async fn open(socket: &str, target: &str) -> Result<Devtools, String> {
        let ws = connect(socket).await?;
        let mut d = Devtools { ws, id: 0, session: String::new(), fonts: vec![], kids: vec![], sheets: HashMap::new(), beside: None };
        let made = d.ask("Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
        d.session = made["sessionId"].as_str().ok_or("no session")?.into();
        for method in ["Page.enable", "DOM.enable", "DOMSnapshot.enable", "CSS.enable", "Performance.enable"] {
            d.ask(method, json!({})).await?;
        }
        d.ask("Target.setAutoAttach", others()).await?;
        Ok(d)
    }

    pub async fn ask(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.ask_in(&self.session.clone(), method, params).await
    }

    // What the page's styles say looks different when it's pointed at.
    pub async fn hover_rules(&mut self) -> Vec<String> {
        let new: Vec<String> = self.sheets.iter().filter(|(_, r)| r.is_none()).map(|(id, _)| id.clone()).take(40).collect();
        for id in new {
            let css = self.ask("CSS.getStyleSheetText", json!({ "styleSheetId": id })).await.unwrap_or_default();
            self.sheets.insert(id, Some(crate::looks::hover_heads(css["text"].as_str().unwrap_or_default())));
        }
        let all: BTreeSet<&String> = self.sheets.values().flatten().flatten().collect();
        all.into_iter().take(MAX_RULES).cloned().collect()
    }

    // One that isn't there any more has nowhere to go.
    async fn scroll_box(&mut self, id: i64, [x, y]: [f32; 2]) {
        let Ok(o) = self.ask("DOM.resolveNode", json!({ "backendNodeId": id })).await else { return };
        let object = o["object"]["objectId"].clone();
        let _ = self.ask("Runtime.callFunctionOn", json!({ "objectId": object, "functionDeclaration": "function(x,y){this.scrollTo({left:x,top:y,behavior:'instant'})}", "arguments": [{ "value": x }, { "value": y }] })).await;
        let _ = self.ask("Runtime.releaseObject", json!({ "objectId": object })).await;
    }

    // The page as Chromium has it now, and each page from another site inside it.
    async fn shots(&mut self) -> Result<(Value, Frames), String> {
        for i in 0..self.kids.len() {
            let Some((session, parent, frame)) = self.kids.get(i).filter(|k| !k.ready).map(|k| (k.session.clone(), k.parent.clone(), k.frame.clone())) else { continue };
            for method in ["Page.enable", "DOM.enable", "DOMSnapshot.enable", "CSS.enable", "Performance.enable"] {
                let _ = self.ask_in(&session, method, json!({})).await;
            }
            let _ = self.ask_in(&session, "Target.setAutoAttach", others()).await;
            let node = self.ask_in(&parent, "DOM.getFrameOwner", json!({ "frameId": frame })).await.ok().and_then(|o| o["backendNodeId"].as_i64());
            if let Some(k) = self.kids.iter_mut().find(|k| k.session == session) {
                (k.ready, k.node) = (true, node);
            }
        }
        let whole = self.shot(&self.session.clone()).await?;
        let mut all = vec![];
        for (session, parent, node) in self.kids.iter().filter_map(|k| Some((k.session.clone(), k.parent.clone(), k.node?))).take(MAX_KIDS).collect::<Vec<_>>() {
            // One that just went away is only left out.
            if let Ok(shot) = self.shot(&session).await {
                all.push((session, parent, node, shot));
            }
        }
        Ok((whole, within(&self.session, &mut all)))
    }

    // The same twice means nothing was laid out, restyled or scrolled in between. None when that can't be told.
    async fn stir(&mut self) -> Option<Vec<String>> {
        let sessions: Vec<String> = std::iter::once(self.session.clone()).chain(self.kids.iter().map(|k| k.session.clone())).collect();
        let mut out = sessions.clone();
        for session in sessions {
            let moved = self.ask_in(&session, "Runtime.evaluate", json!({ "expression": STIR, "returnByValue": true })).await.ok()?;
            out.push(moved["result"]["value"].as_str()?.into());
            out.push(counted(&self.ask_in(&session, "Performance.getMetrics", json!({})).await.ok()?)?);
        }
        Some(out)
    }

    async fn shot(&mut self, session: &str) -> Result<Value, String> {
        let mut shot = self.ask_in(session, "DOMSnapshot.captureSnapshot", translate::ask()).await?;
        if let Ok(mut marked) = self.ask_in(session, "Runtime.evaluate", json!({ "expression": MARKED, "returnByValue": true })).await {
            shot["marked"] = marked["result"]["value"].take();
        }
        Ok(shot)
    }

    // The same for many things at once, without waiting for each answer. One that's refused is left out.
    pub async fn all(&mut self, method: &str, params: Vec<Value>) -> Result<(), String> {
        let last = params.len().saturating_sub(1);
        for (i, params) in params.into_iter().enumerate() {
            if i == last {
                let _ = self.ask(method, params).await;
                break;
            }
            self.id += 1;
            let v = json!({ "id": self.id, "method": method, "params": params, "sessionId": self.session });
            self.ws.feed(Message::Text(v.to_string().into())).await.map_err(|e| e.to_string())?;
        }
        Ok(())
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
                if v["sessionId"] == self.session.as_str() && let Some(id) = v["params"]["header"]["styleSheetId"].as_str().filter(|_| v["method"] == "CSS.styleSheetAdded") {
                    self.sheets.insert(id.into(), None);
                } else if let Some(id) = v["params"]["styleSheetId"].as_str() {
                    match v["method"].as_str() {
                        Some("CSS.styleSheetRemoved") => drop(self.sheets.remove(id)),
                        Some("CSS.styleSheetChanged") => drop(self.sheets.insert(id.into(), None)),
                        _ => {}
                    }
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
        if let Some(b) = self.load(&self.session.clone(), frame, url).await {
            return Some(b);
        }
        if self.beside.is_none() {
            self.beside = self.open_beside().await;
        }
        let (session, frame) = self.beside.clone()?;
        self.load(&session, &frame, url).await
    }

    // Chromium closes it when this connection ends, and never counts it as a tab.
    async fn open_beside(&mut self) -> Option<(String, String)> {
        let own = self.ask("Target.getTargetInfo", json!({})).await.ok()?["targetInfo"]["browserContextId"].clone();
        let made = self.ask_in("", "Target.createTarget", json!({ "url": "about:blank", "hidden": true, "browserContextId": own })).await.ok()?;
        let session = self.ask_in("", "Target.attachToTarget", json!({ "targetId": made["targetId"], "flatten": true })).await.ok()?["sessionId"].as_str()?.to_string();
        let frame = self.ask_in(&session, "Page.getFrameTree", json!({})).await.ok()?["frameTree"]["frame"]["id"].as_str()?.to_string();
        Some((session, frame))
    }

    async fn load(&mut self, session: &str, frame: &str, url: &str) -> Option<Vec<u8>> {
        let got = self.ask_in(session, "Network.loadNetworkResource", json!({ "frameId": frame, "url": url, "options": { "disableCache": false, "includeCredentials": false } })).await.ok()?;
        let handle = got["resource"]["stream"].as_str()?.to_string();
        let mut out = vec![];
        while out.len() < MAX_FONT {
            let part = self.ask_in(session, "IO.read", json!({ "handle": handle, "size": 1 << 20 })).await.ok()?;
            let text = part["data"].as_str().unwrap_or_default();
            if part["base64Encoded"] == true { out.extend(base64::engine::general_purpose::STANDARD.decode(text).ok()?) } else { out.extend_from_slice(text.as_bytes()) }
            if part["eof"] == true {
                break;
            }
        }
        let _ = self.ask_in(session, "IO.close", json!({ "handle": handle })).await;
        Some(out).filter(|b| b.len() < MAX_FONT)
    }

    // A canvas as it is now, unless it's as last time.
    async fn canvas(&mut self, name: &str, last: Option<u32>) -> Option<Read> {
        let (whose, name) = translate::owner(name);
        let session = whose.map_or(self.session.clone(), String::from);
        let node: i64 = name.strip_prefix(translate::CANVAS)?.parse().ok()?;
        let object = self.ask_in(&session, "DOM.resolveNode", json!({ "backendNodeId": node })).await.ok()?;
        let id = object["object"]["objectId"].as_str()?;
        let got = self.ask_in(&session, "Runtime.callFunctionOn", json!({ "objectId": id, "functionDeclaration": CANVAS, "arguments": [{ "value": last }, { "value": CANVAS_SIDE }], "awaitPromise": true, "returnByValue": true })).await;
        let _ = self.ask_in(&session, "Runtime.releaseObject", json!({ "objectId": id })).await;
        let v = &got.ok()?["result"]["value"];
        if v["locked"] == true {
            return Some(if v["glow"] == true { Read::Glow } else { Read::Locked });
        }
        let data = v["data"].as_str().and_then(|d| base64::engine::general_purpose::STANDARD.decode(d).ok()).filter(|b| b.len() <= MAX_PICTURE);
        let hash = v["hash"].as_u64()? as u32;
        Some(data.map_or(Read::Same, |d| Read::New(hash, d)))
    }

    // This part of the window as Chromium draws it, in a tab behind another one too. Asking for only the part would move the page while it's taken.
    async fn window(&mut self, view: [f32; 2], at: Rect) -> Option<(u32, Vec<u8>)> {
        let shot = self.ask("Page.captureScreenshot", json!({ "format": "png", "optimizeForSpeed": true })).await.ok()?;
        let bytes = base64::engine::general_purpose::STANDARD.decode(shot["data"].as_str()?).ok()?;
        tokio::task::spawn_blocking(move || cut_out(&bytes, view, at)).await.ok()?
    }

    // A file of the page's, from what Chromium has or else from the site.
    pub(crate) async fn any(&mut self, url: &str) -> Option<Vec<u8>> {
        let frame = self.ask("Page.getFrameTree", json!({})).await.ok()?["frameTree"]["frame"]["id"].as_str()?.to_string();
        match self.picture(&frame, url).await {
            Some(b) if !b.is_empty() => Some(b),
            _ => self.file(&frame, url).await,
        }
    }

    async fn picture(&mut self, frame: &str, name: &str) -> Option<Vec<u8>> {
        let (whose, name) = translate::owner(name);
        let kid = whose.and_then(|s| self.kids.iter().find(|k| k.session == s)).map(|k| (k.session.clone(), k.frame.clone()));
        if whose.is_some() && kid.is_none() {
            return None;
        }
        let (session, frame) = kid.unwrap_or_else(|| (self.session.clone(), frame.into()));
        if let Some((node, look)) = name.strip_prefix(translate::ICON).and_then(|n| n.split_once(':')) {
            // It can be asked for in the colour it only has when it's hovered.
            let color = look.split('#').next();
            let object = self.ask_in(&session, "DOM.resolveNode", json!({ "backendNodeId": node.parse::<i64>().ok()? })).await.ok()?;
            let id = object["object"]["objectId"].as_str()?;
            let drawn = self.ask_in(&session, "Runtime.callFunctionOn", json!({ "objectId": id, "functionDeclaration": ICON, "arguments": [{ "value": color }], "returnByValue": true })).await.ok()?;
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

fn counted(metrics: &Value) -> Option<String> {
    let of = |name: &str| metrics["metrics"].as_array()?.iter().find(|m| m["name"] == name)?["value"].as_f64();
    Some(format!("{} {} {}", of("LayoutCount")?, of("RecalcStyleCount")?, of("Nodes")?))
}

// None when it isn't all there.
fn cut_out(window: &[u8], view: [f32; 2], at: Rect) -> Option<(u32, Vec<u8>)> {
    if at[0] < -0.5 || at[1] < -0.5 || at[0] + at[2] > view[0] + 0.5 || at[1] + at[3] > view[1] + 0.5 {
        return None;
    }
    let whole = image::load_from_memory(window).ok()?;
    let k = whole.width() as f32 / view[0];
    let [x, y, w, h] = at.map(|n| (n * k).round().max(0.0) as u32);
    let part = whole.crop_imm(x, y, w, h).into_rgb8();
    if part.is_empty() {
        return None;
    }
    let hash = part.as_raw().iter().fold(2166136261u32, |f, b| (f ^ *b as u32).wrapping_mul(16777619));
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92).encode_image(&part).ok()?;
    Some((hash, out))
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

// The apps never learn a picture's address, as it can say who the browser is signed in as.
pub(crate) fn name_of(tab: &str, name: &str) -> String {
    let own = if name.starts_with(translate::ICON) || name.starts_with(translate::CANVAS) { tab } else { "" };
    sha2::Sha256::digest(format!("{own} {name}")).iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn packed(update: &impl serde::Serialize) -> Vec<u8> {
    let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
    let _ = z.write_all(&serde_json::to_vec(update).unwrap_or_default());
    z.finish().unwrap_or_default()
}

pub(crate) async fn give(path: &str, body: &[u8]) -> Result<bool, String> {
    let (server, token) = SITE.lock().unwrap().clone().ok_or("not signed in yet")?;
    let r = send("POST", &format!("http://{server}/api/browser/page{path}"), 64 * 1024, Some(&token), Some(&Body { content_type: "application/octet-stream", bytes: body })).await.map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_slice(&r.body).unwrap_or_default();
    if r.status == 200 { Ok(v["took"] == true) } else { Err(format!("the server answered {}", r.status)) }
}

// Everything about the tabs, whole each time. Said again now and then, for a server that started over.
async fn tell(mut book: watch::Receiver<Book>, room: String) {
    loop {
        let all = book.borrow_and_update().clone();
        let mut took = Ok(true);
        for (tab, now) in [(tab_book::PAGE_WITH_PAST, all.clone()), (tab_book::PAGE, Book { past: vec![], ..all })] {
            let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
            let _ = z.write_all(&serde_json::to_vec(&now).unwrap_or_default());
            took = took.and(give(&format!("?room={room}&tab={tab}&whole=1"), &z.finish().unwrap_or_default()).await);
        }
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
        let (open, tabs) = watch::channel(BTreeMap::new());
        tokio::spawn(crate::page_send::Sender { socket: self.socket.clone(), room: self.room.clone() }.run(tabs));
        let mut reading: BTreeMap<u32, (String, tokio::task::JoinHandle<()>)> = BTreeMap::new();
        loop {
            let wanted = self.tabs.borrow_and_update().clone();
            let _ = open.send(wanted.iter().map(|(tab, (target, _))| (*tab, target.clone())).collect());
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
        let (mut hover, mut shot) = (crate::hover::Hover::default(), None::<(Value, Frames)>);
        let (mut stirred, mut read, mut touched, mut poked) = (None, Instant::now(), Instant::now(), true);
        let mut looks = crate::looks::Looks::default();
        loop {
            let started = Instant::now();
            let gone = std::mem::take(&mut self.here.people.lock().unwrap().boxes);
            for (id, to) in gone {
                d.scroll_box(id, to).await;
            }
            hover.hold(&mut d, &self.here.people, shot.as_ref().map(|(s, _)| s)).await?;
            let asked = Instant::now();
            if std::mem::take(&mut self.here.people.lock().unwrap().acted) {
                touched = asked;
            }
            let stir = d.stir().await;
            let still = stir.is_some() && stir == stirred && read.elapsed() < STILL_FOR && touched.elapsed() > LIVELY;
            stirred = stir;
            let plain = canvases.is_empty() && last.as_ref().is_some_and(|l| l.films.is_empty());
            if still && plain && !std::mem::take(&mut poked) {
                wait = (wait * 3 / 2).min(SLOWEST);
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = self.here.poked.notified() => (wait, poked) = (QUICKEST, true),
                }
                continue;
            }
            let before = self.here.people.lock().unwrap().keys.clone();
            let (now, frames) = match shot.take().filter(|_| still) {
                Some(same) => same,
                None => {
                    read = asked;
                    d.shots().await?
                }
            };
            let busy = self.here.people.lock().unwrap().busy(&now, asked);
            let (mut page, mut whose) = translate::page_of(&now, &frames, looks.ghosts(), &looks.cards);
            page.places = self.here.people.lock().unwrap().places.iter().map(|(who, at)| (*who, *at)).collect();
            looks.settle(&mut page, &whose, &busy, asked);
            let mut heard: Vec<(u32, u32, u32)> = self.here.people.lock().unwrap().keys.iter().map(|(who, (_, given))| (*who, before.get(who).map_or(0, |k| k.0), *given)).collect();
            heard.sort_unstable();
            if looks.learn(&mut d, &mut hover, &now, &page, &busy, asked).await? {
                // Written again, as there's more in it now.
                (page, whose) = translate::page_of(&now, &frames, looks.ghosts(), &looks.cards);
                looks.settle(&mut page, &whose, &busy, asked);
            }
            (page.reacts, page.heard) = (Some(looks.reacts()), heard);
            shot = Some((now, frames));
            self.here.people.lock().unwrap().meet(&mut page, asked);
            let (places, view) = (page.places.clone(), page.view);
            let boxes = Page { boxes: page.boxes.clone(), ..Default::default() };
            let real = |i: &Item| boxes.laid(i.at, i.clip, [i.inner, i.sticky], boxes.scroll[1], |s| s.by).0;
            let seen = |i: &Item| { let at = real(i); i.fixed || places.iter().any(|(_, [x, y])| at[0] < x + view[0] && at[0] + at[2] > *x && at[1] < y + view[1] && at[1] + at[3] > *y) };
            let mut left = MAX_CANVASES;
            let mut there: HashSet<String> = HashSet::new();
            let mut glows: HashSet<String> = HashSet::new();
            for item in &mut page.items {
                let (look, place) = (left > 0 && seen(item), real(item));
                let What::Canvas { id, picture, busy } = &mut item.what else { continue };
                let name = std::mem::take(id);
                *id = name_of(target, &name);
                there.insert(id.clone());
                let c = canvases.entry(id.clone()).or_default();
                if look {
                    left -= 1;
                    let mut read = d.canvas(&name, c.hash).await;
                    if let Some(Read::Locked) = read {
                        let fresh = c.cut.is_some_and(|t| t.elapsed() < CUT_EVERY);
                        let from = if item.fixed { [0.0; 2] } else { page.scroll };
                        let at = [place[0] - from[0], place[1] - from[1], place[2], place[3]];
                        let got = if !fresh { d.window(view, at).await } else { None };
                        if got.is_some() {
                            c.cut = Some(Instant::now());
                        }
                        read = got.filter(|(hash, _)| c.hash != Some(*hash)).map_or(Some(Read::Same), |(hash, bytes)| Some(Read::New(hash, bytes)));
                        if fresh {
                            (*picture, *busy) = (c.names.back().cloned(), c.heavy && c.changes >= BUSY);
                            continue;
                        }
                    }
                    match read {
                        Some(Read::New(hash, bytes)) => {
                            let known = name_of(target, &format!("{name}:{hash}"));
                            c.names.retain(|n| *n != known);
                            c.names.push_back(known.clone());
                            if c.names.len() > KEPT_FRAMES {
                                c.names.pop_front();
                            }
                            (c.hash, c.changes, c.heavy) = (Some(hash), c.changes + 1, bytes.len() > LIGHT);
                            give(&format!("/{known}?room={}", self.room), &bytes).await?;
                            lent.insert(known);
                        }
                        Some(Read::Glow) => drop(glows.insert(id.clone())),
                        Some(Read::Same | Read::Locked) => c.changes = 0,
                        None => *c = Canvas::default(),
                    }
                }
                (*picture, *busy) = (c.names.back().cloned(), c.heavy && c.changes >= BUSY);
            }
            page.items.retain(|i| !matches!(&i.what, What::Canvas { id, .. } if glows.contains(id)));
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
            let looks = page.reacts.iter_mut().flatten().flat_map(|r| &mut r.parts).flat_map(|c| [&mut c.rest, &mut c.over, &mut c.down].into_iter().chain(c.near.as_mut().map(|n| &mut n.1)));
            for item in page.items.iter_mut().chain(looks) {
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
                if !whole && last.as_ref().is_some_and(|l| l.reacts == page.reacts) {
                    head.reacts = None;
                }
                if !whole && last.as_ref().is_some_and(|l| l.zones == page.zones) {
                    head.zones = None;
                }
                let update = Update { head, steps: if whole { vec![Step::New(page.items.clone())] } else { changes(old, &page.items) } };
                let took = give(&format!("?room={}&tab={}&whole={}", self.room, self.tab, u8::from(whole)), &packed(&update)).await?;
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
                    if let Some((cut, src)) = fonts::parts(&name) {
                        let (file, called) = (d.file(&frame, src).await.unwrap_or_default(), page_list::font_name(&known));
                        let made = tokio::task::spawn_blocking(move || fonts::plain(&file, cut, &called)).await.ok().flatten().unwrap_or_default();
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
                () = self.here.poked.notified() => (wait, poked) = (QUICKEST, true),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_lays_out_again_counts_as_changed() {
        let m = |n: u32| json!({ "metrics": [{ "name": "Nodes", "value": 7 }, { "name": "LayoutCount", "value": n }, { "name": "RecalcStyleCount", "value": 3 }] });
        assert_eq!(counted(&m(1)), counted(&m(1)));
        assert_ne!(counted(&m(1)), counted(&m(2)));
        assert_eq!(counted(&json!({ "metrics": [] })), None);
    }

    #[test]
    fn pictures_written_into_the_page_are_read() {
        assert_eq!(written_out("image/svg+xml,%3Csvg/%3E").unwrap(), b"<svg/>");
        assert_eq!(written_out("image/png;base64,aGk=").unwrap(), b"hi");
        assert_eq!(written_out("image/png;base64,aGk%3D").unwrap(), b"hi");
        assert_eq!((written_out("image/png"), written_out("x,%4")), (None, None));
    }

    #[test]
    fn a_locked_canvas_is_cut_out_of_the_window() {
        let window = image::RgbImage::from_fn(200, 100, |x, _| image::Rgb(if x < 100 { [255, 0, 0] } else { [0, 0, 255] }));
        let mut png = std::io::Cursor::new(vec![]);
        window.write_to(&mut png, image::ImageFormat::Png).unwrap();
        // The window is drawn twice as fine as the page counts.
        let cut = |at| cut_out(png.get_ref(), [100.0, 50.0], at);
        let part = image::load_from_memory(&cut([50.0, 10.0, 20.0, 30.0]).unwrap().1).unwrap().into_rgb8();
        assert!(part.dimensions() == (40, 60) && part.get_pixel(9, 9)[2] > 240);
        assert!(cut([90.0, 0.0, 20.0, 20.0]).is_none(), "half of it is outside");
        assert_ne!(cut([0.0, 0.0, 9.0, 9.0]).unwrap().0, cut([60.0, 0.0, 9.0, 9.0]).unwrap().0);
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
