use gryt_core::lang::tr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::now_playing::{self as np, NowPlaying};

static STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

#[cfg(any(windows, target_os = "linux", test))]
fn track(source: &str, title: &str, artist: &str, album: &str) -> Option<NowPlaying> {
    let source = source.to_ascii_lowercase();
    let base = source.strip_prefix("org.mpris.mediaplayer2.").unwrap_or(&source)
        .split(".instance").next()?.split('!').next()?.rsplit(['/', '\\']).next()?;
    let base = base.strip_suffix(".exe").unwrap_or(base);
    let id = match base {
        "spotifyab.spotifymusic_zpdnekdrzrea0" => "spotify",
        "appleinc.applemusicwin_nzyj5cx40ttqa" => "music",
        "chromium" | "google-chrome" => "chrome",
        _ => base,
    };
    let mut id = id.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
    id.truncate(40);
    if id.is_empty() {
        return None;
    }
    let player = match id.as_str() {
        "spotify" => "Spotify", "music" => tr("Apple Music"), "chrome" => tr("Chrome"), "firefox" => tr("Firefox"),
        "msedge" => tr("Edge"), "vlc" => "VLC", "tidal" => "TIDAL", "deezer" => tr("Deezer"),
        _ => &id,
    };
    Some(NowPlaying {
        key: format!("app:{id}"), player: player.into(), title: np::clean(title, 128)?,
        artist: np::clean(artist, 128), album: np::clean(album, 128),
    })
}

#[cfg(windows)]
fn read() -> Option<NowPlaying> {
    use windows::Media::Control::{GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.ok()?;
    let _apartment = Apartment;
    let manager = Manager::RequestAsync().ok()?.join().ok()?;
    let session = manager.GetCurrentSession().ok()?;
    if session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
        return None;
    }
    let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    track(&session.SourceAppUserModelId().ok()?.to_string(), &properties.Title().ok()?.to_string(),
        &properties.Artist().unwrap_or_default().to_string(), &properties.AlbumTitle().unwrap_or_default().to_string())
}

#[cfg(target_os = "linux")]
fn read() -> Option<NowPlaying> {
    use std::collections::HashMap;
    use zbus::zvariant::OwnedValue;
    futures_lite::future::block_on(async {
        let bus = zbus::connection::Builder::session().ok()?.method_timeout(Duration::from_secs(2)).build().await.ok()?;
        let dbus = zbus::fdo::DBusProxy::new(&bus).await.ok()?;
        let names = dbus.list_names().await.ok()?;
        for name in names.iter().map(|n| n.as_str()).filter(|n| n.starts_with("org.mpris.MediaPlayer2.")) {
            let Ok(proxy) = zbus::proxy::Builder::<zbus::Proxy<'_>>::new(&bus)
                .destination(name).ok()?.path("/org/mpris/MediaPlayer2").ok()?.interface("org.mpris.MediaPlayer2.Player").ok()?
                .cache_properties(zbus::proxy::CacheProperties::No).build().await else { continue };
            if proxy.get_property::<String>("PlaybackStatus").await.ok().as_deref() != Some(tr("Playing")) {
                continue;
            }
            let Ok(mut data) = proxy.get_property::<HashMap<String, OwnedValue>>(tr("Metadata")).await else { continue };
            let artist = data.remove("xesam:artist").and_then(|v| Vec::<String>::try_from(v).ok()).and_then(|a| a.into_iter().next());
            let field = |key: &str| data.get(key).and_then(|v| <&str>::try_from(v).ok()).unwrap_or("");
            if let Some(item) = track(name, field("xesam:title"), artist.as_deref().unwrap_or(""), field("xesam:album")) {
                return Some(item);
            }
        }
        None
    })
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn read() -> Option<NowPlaying> {
    None
}

#[test]
fn stable_player_keys_and_clean_fields() {
    for name in ["Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "org.mpris.MediaPlayer2.spotify.instance42"] {
        let item = track(name, " Title ", "A\nB", "").unwrap();
        assert_eq!(item.key, "app:spotify");
        assert_eq!(item.title, "Title");
        assert_eq!(item.artist.as_deref(), Some("A B"));
        assert!(item.album.is_none());
    }
    assert!(track("vlc", " ", "", "").is_none());
    assert_eq!(track("org.mpris.MediaPlayer2.chromium.instance1", "Track", "", "").unwrap().key, "app:chrome");
}

#[cfg(target_os = "macos")]
fn run(script: &str) -> String {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new("osascript").args(["-e", script]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return String::new() };
    let end = std::time::Instant::now() + Duration::from_secs(4);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if status.success() && let Some(mut o) = child.stdout.take() {
                    let _ = o.read_to_string(&mut out);
                }
                return out;
            }
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return String::new();
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn read() -> Option<NowPlaying> {
    let running = crate::watched_programs::list_running();
    np::MAC_PLAYERS.iter().filter(|p| running.iter().any(|r| r.contains(&format!("/{}.app/", p.app)))).find_map(|p| np::parse_mac(p, &run(&np::mac_script(p.app))))
}

pub fn want(on: bool) {
    let mut stop = STOP.lock().expect("now playing");
    if on == stop.is_some() {
        return;
    }
    if !on {
        stop.take().expect("running").store(true, Ordering::Relaxed);
        crate::addons::media(serde_json::Value::Null);
        return;
    }
    let flag = Arc::new(AtomicBool::new(false));
    *stop = Some(flag.clone());
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            let playing = read();
            {
                let active = STOP.lock().expect("now playing");
                if !active.as_ref().is_some_and(|current| Arc::ptr_eq(current, &flag)) {
                    return;
                }
                crate::addons::media(playing.and_then(|p| serde_json::to_value(p).ok()).unwrap_or_default());
            }
            for _ in 0..np::POLL_MS / 250 {
                if flag.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    });
}
