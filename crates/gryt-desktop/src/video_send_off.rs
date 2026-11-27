//! `video_send` where there's no screen capture yet.

pub const SCREEN_TRACK: u8 = 1;

pub fn keyframe_wanted_on(_: u8) {}

pub fn demanded(_: u8, _: u8, _: &gryt_core::video_wire::Demand) {}

pub fn verb(_: &str) -> serde_json::Value {
    serde_json::json!({ "error": "sharing is not available on this platform yet" })
}
