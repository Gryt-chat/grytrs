use gryt_core::trf;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, Session};
use futures_lite::future::block_on;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Monitor { session: u64, node: u32, width: u32, height: u32 },
    Window { session: u64, node: u32, title: String, width: u32, height: u32 },
}

impl Source {
    pub fn label(&self, index: usize) -> String {
        match self {
            Source::Monitor { .. } => trf!("Screen {number}", number = index + 1),
            Source::Window { title, .. } => title.clone(),
        }
    }

    pub fn same(&self, other: &Source) -> bool {
        self.node() == other.node() && self.session() == other.session()
    }

    pub(crate) fn node(&self) -> u32 {
        match self {
            Source::Monitor { node, .. } | Source::Window { node, .. } => *node,
        }
    }

    pub(crate) fn x11(&self) -> Option<crate::x11_share::Target> {
        match self {
            Source::Monitor { session: 0, node, .. } => Some(crate::x11_share::Target::Monitor(*node as usize)),
            Source::Window { session: 0, node, .. } => Some(crate::x11_share::Target::Window(*node)),
            _ => None,
        }
    }

    fn session(&self) -> u64 {
        match self {
            Source::Monitor { session, .. } | Source::Window { session, .. } => *session,
        }
    }

    pub(crate) fn pixels(&self) -> (u32, u32) {
        match self {
            Source::Monitor { width, height, .. } | Source::Window { width, height, .. } => (*width, *height),
        }
    }

    // shortcut: the portal doesn't say the display's rate, so every rate is offered and the compositor sends what it draws.
    pub(crate) fn limits(&self) -> (u32, u32) {
        (self.pixels().1, 240)
    }
}

pub(crate) struct Portal {
    proxy: Screencast,
    session: Session<Screencast>,
}

impl Portal {
    pub(crate) fn remote(&self) -> Result<OwnedFd, String> {
        block_on(self.proxy.open_pipe_wire_remote(&self.session, Default::default())).map_err(|e| e.to_string())
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        let _ = block_on(self.session.close());
    }
}

static PORTALS: Mutex<Vec<(u64, Arc<Portal>)>> = Mutex::new(Vec::new());
static PICKED: Mutex<Option<Vec<Source>>> = Mutex::new(None);
static SESSIONS: AtomicU64 = AtomicU64::new(1);

pub(crate) fn portal_of(source: &Source) -> Option<Arc<Portal>> {
    PORTALS.lock().unwrap().iter().find(|(id, _)| *id == source.session()).map(|(_, p)| p.clone())
}

// The portal's own dialog picks; the next picker that opens asks it again.
pub fn forget_pick() {
    *PICKED.lock().unwrap() = None;
}

fn x11_sources() -> Vec<Source> {
    let Some(conn) = crate::x11_share::Conn::open() else { return Vec::new() };
    conn.list()
        .into_iter()
        .map(|i| match i.target {
            crate::x11_share::Target::Window(id) => Source::Window { session: 0, node: id, title: i.title, width: i.width, height: i.height },
            crate::x11_share::Target::Monitor(n) => Source::Monitor { session: 0, node: n as u32, width: i.width, height: i.height },
        })
        .collect()
}

pub fn list() -> Vec<Source> {
    if crate::x11_share::active() {
        return x11_sources();
    }
    let mut picked = PICKED.lock().unwrap();
    if let Some(sources) = picked.as_ref() {
        return sources.clone();
    }
    let sources = block_on(pick()).unwrap_or_else(|e| {
        eprintln!("share    the portal didn't share a screen: {e}");
        Vec::new()
    });
    *picked = Some(sources.clone());
    sources
}

async fn pick() -> ashpd::Result<Vec<Source>> {
    let proxy = Screencast::new().await?;
    let session = proxy.create_session(Default::default()).await?;
    let offered = proxy.available_source_types().await.unwrap_or(SourceType::Monitor.into());
    let cursor = if proxy.available_cursor_modes().await.is_ok_and(|m| m.contains(CursorMode::Embedded)) { CursorMode::Embedded } else { CursorMode::Hidden };
    let options = SelectSourcesOptions::default().set_cursor_mode(cursor).set_sources(offered & (SourceType::Monitor | SourceType::Window)).set_multiple(true).set_persist_mode(PersistMode::DoNot);
    proxy.select_sources(&session, options).await?.response()?;
    let streams = proxy.start(&session, None, Default::default()).await?.response()?;
    let id = SESSIONS.fetch_add(1, Ordering::Relaxed);
    let sources = streams
        .streams()
        .iter()
        .enumerate()
        .map(|(n, s)| {
            let (width, height) = s.size().map_or((1920, 1080), |(w, h)| (w.max(2) as u32, h.max(2) as u32));
            let node = s.pipe_wire_node_id();
            match s.source_type() {
                Some(SourceType::Window) => Source::Window { session: id, node, title: trf!("Window {number}", number = n + 1), width, height },
                _ => Source::Monitor { session: id, node, width, height },
            }
        })
        .collect();
    let mut portals = PORTALS.lock().unwrap();
    portals.retain(|(_, p)| Arc::strong_count(p) > 1);
    portals.push((id, Arc::new(Portal { proxy, session })));
    Ok(sources)
}

pub struct Thumbnailer(crate::x11_share::Conn);

impl Thumbnailer {
    pub fn new() -> Option<Thumbnailer> {
        crate::x11_share::Conn::open().map(Thumbnailer)
    }

    pub fn of(&self, source: &Source, max: u32) -> Option<(u32, u32, Vec<u8>)> {
        self.0.thumbnail(source.x11()?, max)
    }
}
