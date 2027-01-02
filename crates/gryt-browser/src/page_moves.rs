use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use gryt_core::page_tree::Id;
use serde_json::{Value, json};

// The name it's told under, next to what fields say. First what goes with the element's own style, and on the next line the steps.
pub const NAME: &str = " moves";

// Run on an element, for what the site's code moves on it now. What styles move, the apps work out themselves.
pub const MOVES: &str = r#"function(){const out=[],name=n=>n==='cssFloat'?'float':n==='cssOffset'?'offset':n.startsWith('--')?n:n.replace(/^webkit|[A-Z]/g,c=>'-'+c.toLowerCase());
const other={normal:'reverse',reverse:'normal',alternate:'alternate-reverse','alternate-reverse':'alternate'};
for(const a of this.getAnimations()){if(out.length>=20||a instanceof CSSAnimation||a instanceof CSSTransition||!a.effect||a.effect.pseudoElement||!(a.timeline instanceof DocumentTimeline)||!a.playbackRate)continue;
const t=a.effect.getComputedTiming(),k=a.effect.getKeyframes(),rate=Math.abs(a.playbackRate),back=a.playbackRate<0,gone=back?t.endTime-(a.currentTime??0):a.currentTime??0,still=a.playState==='paused';
const steps=k.map(f=>f.computedOffset*100+'%{'+Object.entries(f).filter(([n])=>!['offset','computedOffset','easing','composite'].includes(n)).map(([n,v])=>name(n)+':'+v+';').join('')+'animation-timing-function:'+(k.length===2&&f.easing==='linear'?t.easing:f.easing)+'}').join('');
out.push({steps,start:still?'at '+a.currentTime:''+a.startTime,time:t.duration/rate+'ms linear '+(t.delay-gone)/rate+'ms '+(t.iterations===Infinity?'infinite':t.iterations)+' '+(back?other[t.direction]:t.direction)+' '+(t.fill==='auto'?'none':t.fill)+' '+(still?'paused':'running')})}
return JSON.stringify(out)}"#;

// Which elements the site's code moved before anybody listened. The answer has Chromium's lasting numbers in it.
pub fn now() -> (&'static str, Value) {
    let all = "[...new Set(document.getAnimations().filter(a=>!(a instanceof CSSAnimation||a instanceof CSSTransition)&&a.effect?.target).map(a=>a.effect.target))].slice(0,200)";
    ("Runtime.evaluate", json!({ "expression": all, "serializationOptions": { "serialization": "deep", "maxDepth": 1 } }))
}

pub fn elements(answer: &Value) -> Vec<Id> {
    let all = answer["result"]["deepSerializedValue"]["value"].as_array();
    all.into_iter().flatten().filter_map(|n| n["value"]["backendNodeId"].as_i64()).collect()
}

const MANY: usize = 2000;

#[derive(Default)]
pub struct Moves {
    // The element of each movement, as Chromium only says which one it was when one is called off.
    of: HashMap<String, Id>,
    told: HashMap<Id, u64>,
}

impl Moves {
    // The element to look at again because of this.
    pub fn hear(&mut self, method: &str, p: &Value) -> Option<Id> {
        let a = &p["animation"];
        if method == "Animation.animationCanceled" {
            return self.of.remove(p["id"].as_str()?);
        }
        let id = a["source"]["backendNodeId"].as_i64().filter(|_| a["type"] == "WebAnimation")?;
        if self.of.len() >= MANY {
            self.of.clear();
        }
        self.of.insert(a["id"].as_str()?.into(), id);
        Some(id)
    }

    // What to tell about the element after MOVES. None when it's what was told before, as only the time is another.
    pub fn say(&mut self, id: Id, answer: Option<&str>) -> Option<Option<String>> {
        let all: Vec<Value> = answer.and_then(|a| serde_json::from_str(a).ok()).unwrap_or_default();
        let text = |v: &Value| v.as_str().unwrap_or_default().replace('\n', " ");
        let names: Vec<String> = all.iter().map(|m| format!("gryt-{:x}", hash(&[text(&m["steps"]), text(&m["start"])]))).collect();
        let key = hash(&names);
        if names.is_empty() {
            return self.told.remove(&id).map(|_| None);
        }
        if self.told.len() >= MANY {
            self.told.clear();
        }
        if self.told.insert(id, key) == Some(key) {
            return None;
        }
        let list: Vec<String> = names.iter().zip(&all).map(|(n, m)| format!("{n} {}", text(&m["time"]))).collect();
        let steps: String = names.iter().zip(&all).map(|(n, m)| format!("@keyframes {n}{{{}}}", text(&m["steps"]))).collect();
        Some(Some(format!("animation:{}\n{steps}", list.join(","))))
    }
}

fn hash(all: &[String]) -> u64 {
    let mut h = DefaultHasher::new();
    all.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_code_moves_is_told_once_until_it_starts_again() {
        let mut m = Moves::default();
        let event = |kind: &str| json!({ "animation": { "id": "7", "type": kind, "source": { "backendNodeId": 12 } } });
        assert_eq!(m.hear("Animation.animationStarted", &event("CSSAnimation")), None);
        assert_eq!(m.hear("Animation.animationStarted", &event("WebAnimation")), Some(12));
        let at = |start: &str, gone: i32| json!([{ "steps": "0%{opacity:0;}", "start": start, "time": format!("200ms linear -{gone}ms 1 normal none running") }]).to_string();
        let first = m.say(12, Some(&at("5", 0))).unwrap().unwrap();
        let (style, steps) = first.split_once('\n').unwrap();
        let name = style.strip_prefix("animation:").unwrap().split(' ').next().unwrap();
        assert_eq!((style.contains("200ms linear -0ms"), steps), (true, &*format!("@keyframes {name}{{0%{{opacity:0;}}}}")));
        assert_eq!(m.say(12, Some(&at("5", 90))), None, "the same one, a bit later");
        assert!(m.say(12, Some(&at("300", 0))).is_some(), "it started over");
        assert_eq!(m.hear("Animation.animationCanceled", &json!({ "id": "7" })), Some(12));
        assert_eq!((m.say(12, Some("[]")), m.say(12, Some("[]"))), (Some(None), None));
    }
}
