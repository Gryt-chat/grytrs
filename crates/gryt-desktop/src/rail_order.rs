//! `serverOrder`: the rail's order as you dragged it, a list of normalised hosts
//! in one JSON file, which `order_server_hosts` puts back at launch.

use gpui::{div, prelude::*, px, Context, Window};
use crate::theme::{rgb};

use crate::theme as t;

fn path() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME"))?;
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

/// The icon under the pointer, a little see-through, as `Reorder.Item` lifts it.
pub struct RailGhost {
    pub image: std::sync::Arc<gpui::Image>,
}

impl Render for RailGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size(px(t::AVATAR_SM))
            .rounded(px(t::radius_md()))
            .overflow_hidden()
            .border_1()
            .border_color(rgb(t::BORDER))
            .opacity(0.85)
            .child(gpui::img(self.image.clone()).size_full().rounded(px(t::radius_md())))
    }
}
