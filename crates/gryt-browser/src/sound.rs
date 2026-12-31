use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use base64::Engine as _;
use gryt_core::browser_icons::MAX_ICON;
use gryt_core::channel_browser::TRACK;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;

const LOADED_ID: u64 = 6;
const READY_ID: u64 = 10;
const LOADED: &str = "location.protocol === 'chrome-extension:' && document.readyState === 'complete'";
// Now and then Chromium never loads the page. Waiting longer doesn't help, but another page does.
const TRIES: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(5), Duration::from_secs(8)];

// Each tab's sound is taken inside the browser and mixed here. An extension takes it, because Chromium puts a bar over every page for a site that does.
const LISTEN: &str = r#"(() => {
  const context = new AudioContext({ sampleRate: 48000, latencyHint: 'interactive', sinkId: { type: 'none' } });
  const mix = context.createMediaStreamDestination();
  const gains = new Map();
  const muted = new Set();
  window.grytMute = (target, on) => {
    if (on) muted.add(target);
    else muted.delete(target);
    gains.get(target)?.gain.setTargetAtTime(on ? 0 : 1, context.currentTime, 0.01);
  };
  window.grytAdd = async (target) => {
    const tab = (await chrome.debugger.getTargets()).find((t) => t.id === target)?.tabId;
    if (!tab) throw new Error('the tab is gone');
    const chromeMediaSourceId = await chrome.tabCapture.getMediaStreamId({ targetTabId: tab });
    const stream = await navigator.mediaDevices.getUserMedia({ audio: { mandatory: { chromeMediaSource: 'tab', chromeMediaSourceId } } });
    await context.resume();
    const source = context.createMediaStreamSource(stream);
    const gain = new GainNode(context, { gain: muted.has(target) ? 0 : 1 });
    source.connect(gain).connect(mix);
    gains.set(target, gain);
    if (wanted.has(target)) window.grytOwn(target, wanted.get(target));
    stream.getAudioTracks()[0].onended = () => (source.disconnect(), gain.disconnect());
  };
  // Sends a stream on for as long as it lasts, each packet with a mark in front that says whose it is.
  const send = async (stream, mark) => {
    const encoder = new AudioEncoder({
      output: (packet) => {
        const bytes = new Uint8Array(packet.byteLength);
        packet.copyTo(bytes);
        grytSound(mark + btoa(String.fromCharCode(...bytes)));
      },
      error: (e) => grytSound('! ' + e),
    });
    // A second of sound. The default is a tenth, and past that a busy page drops it.
    const reader = new MediaStreamTrackProcessor({ track: stream.getAudioTracks()[0], maxBufferSize: 100 }).readable.getReader();
    let shape = '';
    let quiet = 0;
    const heard = new Float32Array(48000);
    for (;;) {
      const { value: data, done } = await reader.read();
      if (done) return;
      if (mark) {
        // Most tabs make no sound, and nothing is sent for those.
        const part = heard.subarray(0, Math.min(heard.length, data.numberOfFrames));
        data.copyTo(part, { planeIndex: 0, frameCount: part.length, format: 'f32-planar' });
        quiet = part.some((v) => v !== 0) ? 0 : quiet + 1;
        if (quiet > 50) {
          data.close();
          continue;
        }
      }
      const { sampleRate, numberOfChannels } = data;
      if (shape !== (shape = sampleRate + '/' + numberOfChannels)) {
        encoder.configure({ codec: 'opus', sampleRate, numberOfChannels, bitrate: 256000, opus: { frameDuration: 2500, application: 'lowdelay', complexity: 5 } });
      }
      encoder.encode(data);
      data.close();
    }
  };
  const wanted = new Map();
  const own = new Map();
  // A tab's sound by itself, on this track, or no longer for 0.
  window.grytOwn = (target, track) => {
    const old = own.get(target);
    if (old) {
      own.delete(target);
      gains.get(target)?.disconnect(old);
      old.stream.getAudioTracks()[0].stop();
    }
    if (!track) return void wanted.delete(target);
    wanted.set(target, track);
    const gain = gains.get(target);
    if (!gain) return;
    const alone = context.createMediaStreamDestination();
    gain.connect(alone);
    own.set(target, alone);
    send(alone.stream, track + ':').catch(() => {});
  };
  const icons = new Map();
  const icon = async (url) => {
    const answer = await fetch(chrome.runtime.getURL('/_favicon/?size=32&pageUrl=' + encodeURIComponent(url)));
    return btoa(String.fromCharCode(...new Uint8Array(await answer.arrayBuffer())));
  };
  const none = icon('https://nothing.invalid/');
  let told = '';
  setInterval(async () => {
    const [tabs, targets] = [await chrome.tabs.query({}), await chrome.debugger.getTargets()];
    const looks = [];
    for (const { id, tabId, type } of targets) {
      const tab = tabs.find((t) => t.id === tabId);
      if (type !== 'page' || !tab?.url) continue;
      const from = tab.favIconUrl ? new URL(tab.url).origin + ' ' + tab.favIconUrl : '';
      if (icons.get(id)?.from !== from) {
        const png = from ? await icon(tab.url) : '';
        icons.set(id, png === await none ? { png: '' } : { from, png });
      }
      looks.push({ target: id, playing: !!tab.audible, icon: icons.get(id).png });
    }
    if (told !== (told = JSON.stringify(looks))) grytTabs(told);
  }, 500);
  send(mix.stream, '').then(() => grytSound('! the sound ended'), (e) => grytSound('! ' + e));
})()"#;

// What a tab shows besides its page: its site's icon as a PNG, and whether it makes a sound.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub target: String,
    pub icon: Vec<u8>,
    pub playing: bool,
}

pub type Looks = std::sync::Arc<std::sync::Mutex<Vec<Look>>>;

pub enum Ask {
    Add { target: String, done: tokio::sync::oneshot::Sender<Result<(), String>> },
    Mute { target: String, on: bool },
    // On a track of its own as well, or no longer.
    Own { target: String, track: Option<u8> },
}

// Follows from the key in its manifest. The flags below keep every other extension out.
pub const EXTENSION: &str = "mbbklkngbikglajkgkmccfapbeoajgdo";

pub fn page() -> String {
    format!("chrome-extension://{EXTENSION}/sound.html")
}

pub fn install(dir: &Path) -> Result<Vec<String>, String> {
    let put = |name: &str, text: &str| std::fs::write(dir.join(name), text);
    std::fs::create_dir_all(dir).and_then(|()| put("manifest.json", include_str!("extension/manifest.json"))).and_then(|()| put("sound.html", "<!doctype html><title>Sound</title>")).map_err(|e| format!("the browser's sound: {e}"))?;
    let dir = dir.display();
    Ok(vec![format!("--load-extension={dir}"), format!("--disable-extensions-except={dir}"), format!("--allowlisted-extension-id={EXTENSION}")])
}

pub fn start(browser: String, looks: Looks, mut packet: impl FnMut(u8, u16, Vec<u8>) + Send + 'static) -> Result<UnboundedSender<Ask>, String> {
    let (ready_in, ready) = channel();
    let (add, adds) = unbounded_channel();
    std::thread::Builder::new()
        .name("browser-sound".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            if let Err(e) = rt.block_on(listen(&browser, &ready_in, adds, &looks, &mut packet)) {
                eprintln!("browser  sound: {e}");
                let _ = ready_in.send(Err(e));
            }
        })
        .map_err(|e| e.to_string())?;
    ready.recv_timeout(TRIES.iter().sum::<Duration>() + Duration::from_secs(1)).unwrap_or_else(|_| Err("the browser never handed over its sound".into())).map(|()| add)
}

#[derive(Debug, PartialEq)]
enum Heard {
    Answer(u64, Result<(), String>),
    // The track, and the sound itself.
    Packet(u8, Vec<u8>),
    Tabs(Vec<Look>),
    Failed(String),
}

fn hear(v: &Value) -> Option<Heard> {
    if let Some(id) = v["id"].as_u64() {
        let failed = v["error"]["message"].as_str().or_else(|| v["result"]["exceptionDetails"].is_object().then(|| v["result"]["result"]["description"].as_str().unwrap_or("the sound page failed")));
        return Some(Heard::Answer(id, failed.map_or(Ok(()), |e| Err(e.lines().next().unwrap_or_default().into()))));
    }
    let payload = v["params"]["payload"].as_str().filter(|_| v["method"] == "Runtime.bindingCalled")?;
    if v["params"]["name"] == "grytTabs" {
        return looks_in(payload).map(Heard::Tabs);
    }
    if v["params"]["name"] != "grytSound" {
        return None;
    }
    match payload.strip_prefix("! ") {
        Some(e) => Some(Heard::Failed(e.into())),
        None => {
            let (track, sound) = match payload.split_once(':') {
                Some((track, sound)) => (track.parse().ok()?, sound),
                None => (TRACK, payload),
            };
            base64::engine::general_purpose::STANDARD.decode(sound).ok().map(|b| Heard::Packet(track, b))
        }
    }
}

fn looks_in(text: &str) -> Option<Vec<Look>> {
    let all: Vec<Value> = serde_json::from_str(text).ok()?;
    let icon = |v: &Value| base64::engine::general_purpose::STANDARD.decode(v.as_str().unwrap_or_default()).ok().filter(|i| i.len() <= MAX_ICON).unwrap_or_default();
    Some(all.iter().map(|v| Look { target: v["target"].as_str().unwrap_or_default().into(), icon: icon(&v["icon"]), playing: v["playing"] == true }).collect())
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn tell(ws: &mut Socket, id: u64, session: Option<&str>, method: &str, params: Value) -> Result<(), String> {
    let mut v = json!({ "id": id, "method": method, "params": params });
    if let Some(s) = session {
        v["sessionId"] = s.into();
    }
    ws.send(Message::Text(v.to_string().into())).await.map_err(|e| e.to_string())
}

async fn until(ws: &mut Socket, wanted: impl Fn(&Value) -> bool) -> Result<Value, String> {
    loop {
        let Some(Ok(m)) = ws.next().await else { return Err("the browser closed".into()) };
        let Message::Text(t) = m else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        if v["error"].is_object() {
            return Err(v["error"]["message"].to_string());
        }
        if wanted(&v) {
            return Ok(v);
        }
    }
}

async fn open_page(ws: &mut Socket, made: &mut Option<Value>) -> Result<String, String> {
    tell(ws, 1, None, "Target.createTarget", json!({ "url": page(), "background": true })).await?;
    let target = until(ws, |v| v["id"] == 1).await?["result"]["targetId"].clone();
    *made = Some(target.clone());
    tell(ws, 2, None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
    let session = until(ws, |v| v["id"] == 2).await?["result"]["sessionId"].as_str().ok_or("the sound page can't be reached")?.to_string();
    Ok(session)
}

fn evaluate(script: &str) -> Value {
    json!({ "expression": script, "awaitPromise": true, "userGesture": true })
}

// A connection of its own for each try, so a late answer to the last one is never taken for this one's.
async fn begin(socket: &str, made: &mut Option<Value>) -> Result<(Socket, String), String> {
    let (mut ws, _) = tokio_tungstenite::connect_async(socket).await.map_err(|e| e.to_string())?;
    if let Some(stuck) = made.take() {
        tell(&mut ws, 100, None, "Target.closeTarget", json!({ "targetId": stuck })).await?;
    }
    let session = open_page(&mut ws, made).await?;
    // Until the page is there, scripts run in an empty one that has none of what they need.
    while tell(&mut ws, LOADED_ID, Some(&session), "Runtime.evaluate", evaluate(LOADED)).await.is_ok() {
        if until(&mut ws, |v| v["id"] == LOADED_ID).await.is_ok_and(|v| v["result"]["result"]["value"] == true) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    for (id, method, params) in [
        (7, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true })),
        (8, "Runtime.enable", json!({})),
        (9, "Runtime.addBinding", json!({ "name": "grytSound" })),
        (11, "Runtime.addBinding", json!({ "name": "grytTabs" })),
        (READY_ID, "Runtime.evaluate", evaluate(LISTEN)),
    ] {
        tell(&mut ws, id, Some(&session), method, params).await?;
    }
    match hear(&until(&mut ws, |v| v["id"] == READY_ID).await?) {
        Some(Heard::Answer(_, r)) => r.map(|()| (ws, session)),
        _ => Err("the sound page said nothing".into()),
    }
}

async fn listen(socket: &str, ready: &Sender<Result<(), String>>, mut adds: UnboundedReceiver<Ask>, looks: &Looks, packet: &mut impl FnMut(u8, u16, Vec<u8>)) -> Result<(), String> {
    let (mut made, mut begun) = (None, None);
    for within in TRIES {
        match tokio::time::timeout(within, begin(socket, &mut made)).await {
            Ok(Ok(b)) => {
                begun = Some(b);
                break;
            }
            Ok(Err(e)) => eprintln!("browser  the sound page failed, trying another: {e}"),
            Err(_) => eprintln!("browser  the sound page didn't load in {} s, trying another", within.as_secs()),
        }
    }
    let (mut ws, session) = begun.ok_or("the browser never handed over its sound")?;
    println!("browser  sound goes to the call only");
    let _ = ready.send(Ok(()));
    let (mut seqs, mut id, mut waiting) = (HashMap::<u8, u16>::new(), READY_ID + 1, HashMap::new());
    loop {
        let m = tokio::select! {
            Some(asked) = adds.recv() => {
                id += 1;
                let call = match asked {
                    Ask::Add { target, done } => {
                        waiting.insert(id, done);
                        format!("grytAdd({})", json!(target))
                    }
                    Ask::Mute { target, on } => format!("grytMute({}, {on})", json!(target)),
                    Ask::Own { target, track } => format!("grytOwn({}, {})", json!(target), track.unwrap_or(0)),
                };
                tell(&mut ws, id, Some(&session), "Runtime.evaluate", evaluate(&call)).await?;
                continue;
            }
            m = ws.next() => m,
        };
        let Some(Ok(m)) = m else { return Err("the sound page closed".into()) };
        let Message::Text(t) = m else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        match hear(&v) {
            Some(Heard::Answer(id, r)) => {
                if let Some(w) = waiting.remove(&id) {
                    let _ = w.send(r);
                }
            }
            Some(Heard::Packet(track, opus)) => {
                let seq = seqs.entry(track).or_default();
                packet(track, *seq, opus);
                *seq = seq.wrapping_add(1);
            }
            Some(Heard::Tabs(now)) => *looks.lock().unwrap() = now,
            Some(Heard::Failed(e)) => return Err(e),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_and_failures_are_told_apart() {
        let called = |name: &str, payload: &str| hear(&json!({ "method": "Runtime.bindingCalled", "params": { "name": name, "payload": payload } }));
        assert_eq!(called("grytSound", "/AEC"), Some(Heard::Packet(TRACK, vec![0xfc, 1, 2])));
        assert_eq!((called("grytSound", "7:/AEC"), called("grytSound", "x:/AEC")), (Some(Heard::Packet(7, vec![0xfc, 1, 2])), None));
        assert_eq!(called("grytSound", "! the sound ended"), Some(Heard::Failed("the sound ended".into())));
        assert_eq!((called("other", "/AEC"), called("grytSound", "%")), (None, None));
        let look = |icon: &[u8], playing| Look { target: "t".into(), icon: icon.into(), playing };
        assert_eq!(called("grytTabs", r#"[{"target":"t","icon":"/AEC","playing":true}]"#), Some(Heard::Tabs(vec![look(&[0xfc, 1, 2], true)])));
        let big = base64::engine::general_purpose::STANDARD.encode(vec![1; MAX_ICON + 1]);
        assert_eq!(called("grytTabs", &json!([{ "target": "t", "icon": big }]).to_string()), Some(Heard::Tabs(vec![look(&[], false)])));
    }

    #[test]
    fn a_refused_capture_is_a_failure() {
        let thrown = json!({ "id": 4, "result": { "result": { "description": "NotAllowedError: no\n    at x" }, "exceptionDetails": {} } });
        assert_eq!(hear(&thrown), Some(Heard::Answer(4, Err("NotAllowedError: no".into()))));
        assert_eq!(hear(&json!({ "id": 4, "error": { "message": "gone" } })), Some(Heard::Answer(4, Err("gone".into()))));
        assert_eq!(hear(&json!({ "id": 5, "result": { "result": { "type": "undefined" } } })), Some(Heard::Answer(5, Ok(()))));
    }

    #[test]
    fn the_id_follows_from_the_key_and_the_image_does_not_block_it() {
        use sha2::Digest;
        let manifest: Value = serde_json::from_str(include_str!("extension/manifest.json")).unwrap();
        let key = base64::engine::general_purpose::STANDARD.decode(manifest["key"].as_str().unwrap()).unwrap();
        let id: String = sha2::Sha256::digest(key).iter().take(16).flat_map(|b| [b >> 4, b & 15]).map(|n| (b'a' + n) as char).collect();
        assert_eq!(id, EXTENSION);
        let policy: Value = serde_json::from_str(include_str!("../../gryt-server/docker/browser/policy.json")).unwrap();
        // Chromium loads nothing from a folder while every extension is blocked, not even one on the allowlist.
        assert!(policy["ExtensionInstallBlocklist"].is_null() && policy["ExtensionSettings"]["*"].is_null());
    }
}
