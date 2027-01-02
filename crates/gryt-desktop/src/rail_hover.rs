use std::sync::atomic::{AtomicI64, Ordering::Relaxed};
use std::sync::Mutex;

use gpui::{div, prelude::*, px, AnimationExt, AnyElement, Window};
use gryt_core::rail_card as rc;

use crate::{probe, theme as t, theme::rgb, Server};

const SIDE_OFFSET: f32 = 8.0;
const COLLISION: f32 = 5.0;
const CARD_PROBE: &str = "rail-hover-card";

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Tip(&'static str),
    Card(String),
    Face { key: String, name: String, status: Option<String> },
}

impl Target {
    fn probe(&self) -> String {
        match self {
            Target::Tip(text) => format!("rail-tip:{text}"),
            Target::Card(host) => format!("rail-item:{host}"),
            Target::Face { key, .. } => format!("rail-face:{key}"),
        }
    }

    fn is_tip(&self) -> bool {
        !matches!(self, Target::Card(_))
    }

    fn delays(&self) -> (i64, i64) {
        if self.is_tip() { (rc::TIP_OPEN_MS, 0) } else { (rc::CARD_OPEN_MS, rc::CARD_CLOSE_MS) }
    }
}

struct Pointed {
    target: Target,
    entered: i64,
    over: bool,
    left: i64,
    open: bool,
    built: bool,
}

static POINTED: Mutex<Option<Pointed>> = Mutex::new(None);
static TIP_CLOSED: AtomicI64 = AtomicI64::new(i64::MIN / 2);

pub fn point(target: Target, over: bool) {
    let now = crate::now_ms();
    let mut p = POINTED.lock().expect("rail hover");
    match p.as_mut() {
        Some(q) if q.target.probe() == target.probe() => {
            if over && !q.over && !q.open {
                q.entered = now;
            }
            q.over = over;
            q.left = now;
            q.target = target;
        }
        _ if over => {
            if p.as_ref().is_some_and(|q| q.open && q.target.is_tip()) {
                TIP_CLOSED.store(now, Relaxed);
            }
            let instant = target.is_tip() && now - TIP_CLOSED.load(Relaxed) < rc::TIP_GROUP_MS;
            *p = Some(Pointed { target, entered: now, over: true, left: now, open: instant, built: true });
        }
        _ => {}
    }
    crate::ANIMATE_UNTIL.fetch_max(now + rc::CARD_OPEN_MS + 50, Relaxed);
}

pub fn over(host: &str) -> bool {
    POINTED.lock().expect("rail hover").as_ref().is_some_and(|p| p.over && matches!(&p.target, Target::Card(h) if h == host))
}

fn settle(q: &mut Pointed, now: i64) -> bool {
    let (open_ms, close_ms) = q.target.delays();
    if q.over && now - q.entered >= open_ms {
        q.open = true;
    }
    if !q.over && now - q.left >= close_ms {
        if q.open && q.target.is_tip() {
            TIP_CLOSED.store(q.left, Relaxed);
        }
        q.open = false;
    }
    q.open
}

// Face anchors must be built on every render, or the tip counts its avatar as gone.
fn still_built(q: &mut Pointed) -> bool {
    !matches!(q.target, Target::Face { .. }) || std::mem::replace(&mut q.built, false)
}

fn shown() -> Option<(Target, i64)> {
    let mut p = POINTED.lock().expect("rail hover");
    let q = p.as_mut()?;
    if !still_built(q) {
        *p = None;
        return None;
    }
    if settle(q, crate::now_ms()) {
        return Some((q.target.clone(), q.entered));
    }
    if !q.over {
        *p = None;
    }
    None
}

pub fn anchor(target: &Target) -> AnyElement {
    if matches!(target, Target::Face { .. }) {
        if let Some(q) = POINTED.lock().expect("rail hover").as_mut().filter(|q| q.target.probe() == target.probe()) {
            q.target = target.clone();
            q.built = true;
        }
    }
    probe::probe(target.probe())
}

fn tip() -> gpui::Div {
    div()
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(t::radius_md()))
        .map(|d| crate::ui::bar_glass_or(d, t::SURFACE_RAISED, t::BORDER))
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .text_color(rgb(t::TEXT))
        .font_family(t::font_body())
        .whitespace_nowrap()
}

fn top_beside(center_y: f32, height: f32, room: f32) -> f32 {
    (center_y - height / 2.0).min(room - COLLISION - height).max(COLLISION)
}

fn beside(target: &Target, at: gpui::Bounds<gpui::Pixels>, top: f32) -> (gpui::Point<gpui::Pixels>, gpui::Anchor) {
    match target {
        Target::Face { .. } => (gpui::point(at.left() - px(SIDE_OFFSET), px(top)), gpui::Anchor::TopRight),
        _ => (gpui::point(at.right() + px(SIDE_OFFSET), px(top)), gpui::Anchor::TopLeft),
    }
}

fn tone(tone: rc::Tone) -> u32 {
    match tone {
        rc::Tone::Accent => t::ACCENT_9,
        rc::Tone::Warning => t::WARNING_9,
        rc::Tone::Muted => t::NEUTRAL_11,
    }
}

fn card(server: &Server, hosts: &[String]) -> gpui::Div {
    let (name, statuses, in_voice) = {
        let st = server.shared.lock().expect("ui state");
        let voice = (st.in_voice.is_some() && st.voice_state != gryt_core::voice_lifecycle::Connection::Failed).then(|| rc::Voice {
            live: st.call_since.is_some(),
            muted: st.muted || st.server_muted,
            reconnecting: st.voice_state == gryt_core::voice_lifecycle::Connection::Reconnecting,
        });
        let starting = crate::embedded_server::starting_at(&server.host);
        (
            if st.server.is_empty() { server.host.clone() } else { st.server.clone() },
            rc::statuses(st.link, starting, st.awaiting_approval, voice),
            rc::voice_nicknames(&st.roster),
        )
    };
    let dups = crate::pins_store::shared().lock().unwrap_or_else(|e| e.into_inner()).duplicates_of(hosts, &server.host).len();
    let line = |d: gpui::Div| d.mt(px(4.0)).text_size(px(t::TEXT_XS)).line_height(px(16.0));
    div()
        .w(px(256.0))
        .p_4()
        .rounded(px(t::radius_popup()))
        .map(crate::ui::glass)
        .text_color(rgb(t::TEXT))
        .font_family(t::font_body())
        .text_size(px(t::TEXT_XS))
        .line_height(px(16.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .child(div().min_w_0().child(name))
                .children(statuses.into_iter().map(|(label, c)| div().ml(px(8.0)).text_color(rgb(tone(c))).child(format!("\u{2022} {label}")))),
        )
        .children((!in_voice.is_empty()).then(|| {
            let (text, at) = gryt_core::spans!("In voice: {names}", names = rc::in_voice_line(&in_voice));
            line(div()).text_color(rgb(t::MUTED)).child(gpui::StyledText::new(text).with_highlights(vec![(at[0].clone(), gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), ..Default::default() })]))
        }))
        .children(rc::duplicate_line(dups).map(|text| line(div()).text_color(rgb(t::WARNING_11)).child(text)))
}

pub fn overlay(servers: &[Server], hidden: bool, card_open: bool, window: &Window) -> Option<AnyElement> {
    let (target, entered) = shown()?;
    if hidden || (card_open && matches!(target, Target::Face { .. })) {
        return None;
    }
    let at = probe::bounds(&target.probe())?;
    let body = match &target {
        Target::Tip(text) => tip().child(*text),
        Target::Face { name, status, .. } => tip()
            .max_w(px(320.0))
            .child(div().overflow_hidden().text_ellipsis().child(name.clone()))
            .children(status.clone().map(|s| div().overflow_hidden().text_ellipsis().text_color(rgb(t::MUTED)).child(s))),
        Target::Card(host) => {
            let hosts: Vec<String> = servers.iter().map(|s| s.host.clone()).collect();
            card(servers.iter().find(|s| &s.host == host)?, &hosts)
        }
    };
    let height = probe::bounds(CARD_PROBE).map_or(0.0, |b| f32::from(b.size.height));
    let room = f32::from(window.viewport_size().height);
    let (position, corner) = beside(&target, at, top_beside(f32::from(at.center().y), height, room));
    let spring = gpui::Animation::new(t::once(std::time::Duration::from_millis(t::DUR_SPRING_MS))).with_easing(t::ease_spring);
    Some(
        gpui::deferred(
            gpui::anchored().position(position).anchor(corner).snap_to_window_with_margin(px(COLLISION)).child(
                div()
                    .relative()
                    .child(body)
                    .child(probe::probe(CARD_PROBE))
                    .with_animation(gpui::ElementId::Name(format!("rail-hover-{}-{entered}", target.probe()).into()), spring, |d, v| d.opacity(v.clamp(0.0, 1.0))),
            ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_waits_then_outlasts_the_pointer_briefly() {
        let mut q = Pointed { target: Target::Card("a".into()), entered: 0, over: true, left: 0, open: false, built: true };
        assert!(!settle(&mut q, 599));
        assert!(settle(&mut q, 600));
        q.over = false;
        q.left = 1000;
        assert!(settle(&mut q, 1299));
        assert!(!settle(&mut q, 1300));
    }

    #[test]
    fn a_tip_closes_at_once() {
        let mut q = Pointed { target: Target::Tip("Add new server"), entered: 0, over: true, left: 0, open: false, built: true };
        assert!(settle(&mut q, 600));
        q.over = false;
        q.left = 700;
        assert!(!settle(&mut q, 700));
    }

    #[test]
    fn a_face_tip_goes_once_its_avatar_is_not_built() {
        let mut q = Pointed { target: Target::Face { key: "u1".into(), name: "Kari".into(), status: None }, entered: 0, over: true, left: 0, open: true, built: true };
        assert!(still_built(&mut q));
        assert!(!still_built(&mut q));
        q.target = Target::Tip("Add new server");
        assert!(still_built(&mut q));
    }

    #[test]
    fn a_face_tip_sits_left_of_the_avatar_and_inside_the_window() {
        let face = Target::Face { key: "u1".into(), name: "Kari".into(), status: None };
        let at = gpui::Bounds::new(gpui::point(px(900.0), px(100.0)), gpui::size(px(24.0), px(24.0)));
        assert_eq!(beside(&face, at, 104.0), (gpui::point(px(892.0), px(104.0)), gpui::Anchor::TopRight));
        assert_eq!(beside(&Target::Tip("Add new server"), at, 104.0).0, gpui::point(px(932.0), px(104.0)));
        assert_eq!(top_beside(112.0, 40.0, 600.0), 92.0);
        assert_eq!(top_beside(10.0, 40.0, 600.0), COLLISION);
        assert_eq!(top_beside(590.0, 40.0, 600.0), 600.0 - COLLISION - 40.0);
    }
}
