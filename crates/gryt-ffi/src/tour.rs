use gryt_core::guide_owl::{scene, Pose};
use gryt_core::phone_tour::{place, Rect};
use serde_json::{json, Value};

pub fn owl(command: &Value) -> Value {
    let pose: Pose = serde_json::from_value(command["pose"].clone()).unwrap_or_default();
    json!({ "type": "guide_owl", "shapes": scene(&pose) })
}

pub fn placed(command: &Value) -> Value {
    let rect = |k: &str| serde_json::from_value::<Rect>(command[k].clone()).ok();
    let n = |k: &str| command[k].as_f64().unwrap_or(0.0);
    let p = place(rect("target"), n("width"), n("height"), rect("fold"), command["column_height"].as_f64().unwrap_or(140.0));
    json!({ "type": "tour_place", "place": p })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_and_a_place_come_back_as_events() {
        assert!(owl(&json!({ "pose": { "paws": 1, "arm": 1, "mood": "wink" } }))["shapes"].as_array().unwrap().len() > 10);
        let p = placed(&json!({ "target": { "x": 0, "y": 100, "width": 400, "height": 60 }, "width": 400, "height": 800 }));
        assert_eq!(p["place"]["stack"], "below");
        assert_eq!(placed(&json!({ "width": 400, "height": 800 }))["place"]["x"], 200.0);
    }
}
