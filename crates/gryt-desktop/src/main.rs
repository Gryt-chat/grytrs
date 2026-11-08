//! The POC desktop client: a GPUI window showing a real Gryt server's members
//! and channels, joined through gryt-core.
//!
//!   gryt-desktop 127.0.0.1:5099 --nickname Sivert --secret <b64>
//!
//! Voice is not wired yet, so the speaking halos run off voice.rs's synthetic
//! feeder at its real 20Hz. The member list, the channels and the permissions
//! are real.

mod voice;

use std::ops::Range;
use std::sync::{Arc, Mutex};

use gpui::{
    div, prelude::*, px, rgb, rgba, size, uniform_list, App, Bounds, Context, Window, WindowBounds,
    WindowOptions,
};
use gpui_platform::application;
use gryt_core::identity::{b64url, Identity, SELF_ISSUER};
use gryt_core::session::{Event, Session};
use gryt_core::transport;

const BG: u32 = 0x14111f;
const PANEL: u32 = 0x1c1830;
const ACCENT: u32 = 0xb79dff;
const TEXT: u32 = 0xe6e2f5;
const DIM: u32 = 0x7d7599;
const BAD: u32 = 0xff8f8f;

const AVATAR: f32 = 34.0;
const HALO_MAX: f32 = 16.0;

#[derive(Default, Clone)]
struct Shared {
    status: String,
    failed: bool,
    server: String,
    permissions: usize,
    members: Vec<Row>,
    channels: Vec<(String, String)>,
}

#[derive(Clone)]
struct Row {
    name: String,
    role: String,
    presence: String,
    level: f32,
    target: f32,
}

struct Client {
    shared: Arc<Mutex<Shared>>,
    engine: voice::Engine,
    frames: u64,
}

fn unit(db: f32) -> f32 {
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

impl Client {
    /// Levels are keyed by position, because the synthetic feeder numbers its
    /// senders 1..n while the real member ids are opaque.
    fn tick(&mut self) {
        self.frames += 1;
        let mut levels: Vec<f32> = Vec::new();
        while let Ok(voice::Line::Report(r)) = self.engine.rx.try_recv() {
            let n = r.levels.len() as u32;
            levels = (1..=n)
                .map(|i| r.levels.get(&i).copied().map(unit).unwrap_or(0.0))
                .collect();
        }
        let mut shared = self.shared.lock().expect("ui state");
        for (ix, row) in shared.members.iter_mut().enumerate() {
            if let Some(t) = levels.get(ix) {
                row.target = *t;
            }
            row.level += (row.target - row.level) * 0.35;
        }
    }
}

impl Render for Client {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        self.tick();

        // Cloned so the lock is not held while the element tree is built.
        let view = self.shared.lock().expect("ui state").clone();
        let count = view.members.len();
        let status_colour = if view.failed { BAD } else { DIM };
        let title = if view.server.is_empty() {
            "Gryt".to_string()
        } else {
            view.server.clone()
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(BG))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_4()
                    .py_3()
                    .gap_1()
                    .child(div().text_size(px(15.0)).text_color(rgb(TEXT)).child(title))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(status_colour))
                            .child(view.status.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(DIM))
                            .child(format!(
                                "{} members · {} channels · {} permissions · {} frames",
                                count,
                                view.channels.len(),
                                view.permissions,
                                self.frames
                            )),
                    ),
            )
            .child(
                uniform_list(
                    "members",
                    count,
                    cx.processor(|this, range: Range<usize>, _w, _cx| {
                        let rows = this.shared.lock().expect("ui state").members.clone();
                        range
                            .filter_map(|ix| rows.get(ix).cloned().map(|m| (ix, m)))
                            .map(|(ix, m)| {
                                let halo = AVATAR + HALO_MAX * m.level;
                                let loud = m.level > 0.25;
                                let ring = if loud { rgba(0xb79dff66) } else { rgba(0x00000000) };
                                div()
                                    .id(ix)
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .px_4()
                                    .h(px(56.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(AVATAR + HALO_MAX))
                                            .h(px(AVATAR + HALO_MAX))
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .w(px(halo))
                                                    .h(px(halo))
                                                    .rounded_full()
                                                    .bg(ring)
                                                    .child(
                                                        div()
                                                            .w(px(AVATAR))
                                                            .h(px(AVATAR))
                                                            .rounded_full()
                                                            .bg(rgb(PANEL)),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .text_color(rgb(if loud { ACCENT } else { TEXT }))
                                                    .child(m.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.0))
                                                    .text_color(rgb(DIM))
                                                    .child(format!("{} · {}", m.presence, m.role)),
                                            ),
                                    )
                            })
                            .collect()
                    }),
                )
                .flex_1(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .px_4()
                    .py_2()
                    .gap_1()
                    .children(view.channels.iter().map(|(kind, name)| {
                        div()
                            .text_size(px(11.0))
                            .text_color(rgb(DIM))
                            .child(format!("{kind}  {name}"))
                    })),
            )
    }
}

struct Args {
    host: String,
    secure: bool,
    nickname: String,
    secret: Option<String>,
}

fn parse() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let host = it
        .next()
        .ok_or("usage: gryt-desktop <host[:port]> [--secure] [--nickname N] [--secret B64]")?;
    let mut out = Args { host, secure: false, nickname: "Rust client".into(), secret: None };
    while let Some(a) = it.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--nickname" => out.nickname = it.next().ok_or("--nickname wants a value")?,
            "--secret" => out.secret = Some(it.next().ok_or("--secret wants a value")?),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(out)
}

/// The session runs on its own thread with its own current-thread runtime, and
/// talks to the window through the mutex. GPUI's loop stays synchronous.
fn spawn_session(args: &Args, shared: Arc<Mutex<Shared>>) {
    let identity = match &args.secret {
        Some(s) => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(s)
                .expect("--secret is base64url");
            Identity::from_secret(&bytes, SELF_ISSUER).expect("--secret is a P-256 scalar")
        }
        None => Identity::generate(),
    };
    println!("subject  {}", identity.subject());
    if args.secret.is_none() {
        println!("secret   {}", b64url(&identity.secret_bytes()));
    }

    let (host, secure, nickname) = (args.host.clone(), args.secure, args.nickname.clone());
    shared.lock().expect("ui state").status = format!("connecting to {host}");

    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            let mut session = Session::new(identity, &nickname);
            let result = transport::run(&host, secure, &mut session, |s, event| {
                let mut st = shared.lock().expect("ui state");
                match event {
                    Event::Ready => {
                        if let Some(info) = s.info() {
                            st.server = info.name.clone();
                            st.permissions = info.permissions.len();
                        }
                        st.status = "joined".into();
                    }
                    Event::Channels(cs) => {
                        st.channels = cs.into_iter().map(|c| (c.kind, c.name)).collect();
                    }
                    Event::Members(ms) => {
                        st.members = ms
                            .into_iter()
                            .map(|m| Row {
                                name: m.nickname,
                                role: m.role,
                                presence: m.status,
                                level: 0.0,
                                target: 0.0,
                            })
                            .collect();
                    }
                    Event::Message(_) => {}
                    Event::Refused(why) => {
                        st.status = format!("refused: {why}");
                        st.failed = true;
                    }
                    Event::Undecodable(what) => st.status = format!("unread: {what}"),
                }
                true
            })
            .await;
            if let Err(e) = result {
                let mut st = shared.lock().expect("ui state");
                st.status = e.to_string();
                st.failed = true;
            }
        });
    });
}

fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let shared = Arc::new(Mutex::new(Shared {
        status: "starting".into(),
        ..Default::default()
    }));
    spawn_session(&args, shared.clone());

    application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(420.0), px(640.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_window, cx| {
                cx.new(|_cx| Client {
                    shared: shared.clone(),
                    engine: voice::Engine::synthetic(12),
                    frames: 0,
                })
            },
        )
        .unwrap();
        cx.activate(true);
    });
}
