//! Where named elements were drawn, for comparing the port's layout with
//! Gryt's DOM rects. A probe goes inside a `relative` element, draws nothing,
//! and records that element's bounds each frame. `gq.mjs bounds` reads them.

use std::collections::HashMap;
use std::sync::Mutex;

use gpui::{prelude::*, AnyElement, Bounds, Pixels};

static DRAWN: Mutex<Option<HashMap<String, (Bounds<Pixels>, i64)>>> = Mutex::new(None);

pub fn probe(name: impl Into<String>) -> AnyElement {
    let name = name.into();
    gpui::canvas(
        move |bounds, _, _| {
            DRAWN.lock().expect("probes").get_or_insert_with(HashMap::new).insert(name.clone(), (bounds, crate::now_ms()));
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Where `name` was last drawn, for placing a popover against it.
pub fn bounds(name: &str) -> Option<Bounds<Pixels>> {
    DRAWN.lock().expect("probes").as_ref()?.get(name).map(|(b, _)| *b)
}

/// Everything drawn in the latest frame whose name starts with `prefix`, as
/// window pixels: x, y, width, height. GPUI only redraws on change, so the
/// latest frame is the newest probe, not now.
pub fn dump(prefix: &str) -> serde_json::Value {
    let held = DRAWN.lock().expect("probes");
    let latest = held.iter().flat_map(|m| m.values()).map(|(_, at)| *at).max().unwrap_or(0);
    let mut out: Vec<(String, [f32; 4])> = held
        .iter()
        .flat_map(|m| m.iter())
        .filter(|(name, (_, at))| name.starts_with(prefix) && latest - at < 200)
        .map(|(name, (b, _))| (name.clone(), [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)]))
        .collect();
    out.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(a.0.cmp(&b.0)));
    serde_json::Value::Array(out.into_iter().map(|(n, r)| serde_json::json!([n, r[0], r[1], r[2], r[3]])).collect())
}
