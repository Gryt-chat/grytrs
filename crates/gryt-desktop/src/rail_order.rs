//! `serverOrder`: the rail's order as you dragged it, a list of normalised hosts
//! in one JSON file, which `order_server_hosts` puts back at launch.

use gpui::{div, prelude::*, px, Context, Window};
use crate::theme::{rgb};

use crate::theme as t;
use gryt_core::spring::{Preset, Spring};

fn path() -> Option<std::path::PathBuf> {
    let base = crate::local_store::config_base()?;
    Some(std::path::PathBuf::from(base).join("gryt-rs").join("server-order.json"))
}

pub fn read() -> Vec<String> {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
        .unwrap_or_default()
}

/// A full or blocked disk puts the rail back in join order next launch, and nothing else.
pub fn write(hosts: &[String]) {
    if let (Some(p), Ok(text)) = (path(), serde_json::to_string(hosts)) {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, text);
    }
}

/// What a rail icon carries while it's dragged.
#[derive(Clone)]
pub struct RailDrag {
    pub host: String,
}

/// The icon under the pointer, lifted as `whileDrag` does: up to 1.1 on a 400/30 spring with
/// `0 4px 12px rgba(0,0,0,0.3)` under it, drawn bigger round its centre since a div can't scale.
pub struct RailGhost {
    pub image: std::sync::Arc<gpui::Image>,
    pub since: i64,
}

pub const LIFT: Preset = Preset { stiffness: 400.0, damping: 30.0, mass: 1.0 };

impl Render for RailGhost {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut lift = Spring::new(1.0, LIFT);
        lift.set_target(1.1);
        let (scale, v) = lift.at((crate::now_ms() - self.since) as f64 / 1000.0);
        if v != 0.0 {
            window.request_animation_frame();
        }
        let size = t::AVATAR_SM * scale as f32;
        let off = (t::AVATAR_SM - size) / 2.0;
        div().relative().size(px(t::AVATAR_SM)).child(
            div()
                .absolute()
                .top(px(off))
                .left(px(off))
                .size(px(size))
                .rounded(px(t::radius_sm()))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(t::BORDER))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0.0, 0.0, 0.0, 0.3),
                    offset: gpui::point(px(0.0), px(4.0)),
                    blur_radius: px(12.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .child(gpui::img(self.image.clone()).size_full().rounded(px(t::radius_sm()))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lift_reaches_a_tenth_bigger_and_stays() {
        let mut lift = Spring::new(1.0, LIFT);
        lift.set_target(1.1);
        assert!(lift.at(0.1).0 > 1.05, "most of the way in 100ms");
        assert_eq!(lift.at(2.0), (1.1, 0.0));
    }
}
