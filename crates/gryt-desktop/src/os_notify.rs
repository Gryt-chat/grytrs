use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

pub const BADGE_KEY: &str = "notificationBadgeEnabled";
pub const DESKTOP_KEY: &str = "desktopNotificationsEnabled";

pub struct Note {
    pub title: String,
    pub body: String,
    pub to: Option<(String, String)>,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub face: Option<gryt_core::owl_avatar::Face<String>>,
}

static UNREAD: AtomicU32 = AtomicU32::new(0);
static WAITING: Mutex<Vec<Note>> = Mutex::new(Vec::new());

pub fn on(key: &str) -> bool {
    crate::user_store_file::read().get(key, serde_json::json!(true)).as_bool().unwrap_or(true)
}

#[cfg(windows)]
pub fn install_shortcuts(desktop: bool) -> Result<(), String> {
    platform::install_shortcuts(desktop).map_err(|e| e.to_string())
}

pub fn prepare() {
    #[cfg(target_os = "macos")]
    if on(DESKTOP_KEY) {
        platform::prepare();
    }
}

pub fn arrived(note: Note) {
    if on(BADGE_KEY) && !crate::away::focused() {
        UNREAD.fetch_add(1, Relaxed);
    }
    if on(DESKTOP_KEY) {
        WAITING.lock().expect("notes").push(note);
    }
    crate::wake();
}

pub fn clear() {
    UNREAD.store(0, Relaxed);
    crate::wake();
}

thread_local! {
    static SHOWN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn tick(window: &mut gpui::Window, cx: &mut gpui::App) -> Option<(String, String)> {
    let unread = UNREAD.load(Relaxed);
    if SHOWN.with(|s| s.replace(unread)) != unread {
        platform::badge(unread, window);
    }
    let waiting = std::mem::take(&mut *WAITING.lock().expect("notes"));
    for note in waiting {
        platform::show(&note, cx);
    }
    platform::clicked()
}

#[cfg(any(windows, target_os = "linux"))]
const FACE: u32 = 96;

#[cfg(any(windows, target_os = "linux"))]
fn face_png(face: &gryt_core::owl_avatar::Face<String>) -> Option<std::path::PathBuf> {
    use gryt_core::owl_avatar::Face;
    let img = match face {
        Face::Designed { seed, worn } => owl(&gryt_core::owl::svg_with(seed, FACE, &gryt_core::owl::decode_worn(Some(worn))?)),
        Face::Uploaded(url) => uploaded(url),
        Face::Named(seed) => owl(&gryt_core::owl::svg(seed, FACE)),
    }?;
    let dir = crate::local_store::private_temp().join("gryt-faces");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{:016x}.png", fingerprint(img.as_raw())));
    if !path.exists() {
        img.save_with_format(&path, image::ImageFormat::Png).ok()?;
    }
    Some(path)
}

#[cfg(any(windows, target_os = "linux"))]
fn owl(svg: &str) -> Option<image::RgbaImage> {
    let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(()));
    let parsed = renderer.parse_svg(svg.as_bytes()).ok()?;
    let side = gpui::DevicePixels(FACE as i32);
    let drawn = renderer.render_parsed(&parsed, gpui::SvgSize::ExactSize(gpui::size(side, side))).ok()?;
    let mut bytes = drawn.as_bytes(0)?.to_vec();
    for p in bytes.chunks_exact_mut(4) {
        let a = p[3] as u32;
        let un = |c: u8| if a == 0 { 0 } else { ((c as u32 * 255 + a / 2) / a).min(255) as u8 };
        let (b, g, r) = (p[0], p[1], p[2]);
        p[0] = un(r);
        p[1] = un(g);
        p[2] = un(b);
    }
    image::RgbaImage::from_raw(FACE, FACE, bytes)
}

#[cfg(any(windows, target_os = "linux"))]
fn uploaded(url: &str) -> Option<image::RgbaImage> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
    let response = runtime.block_on(gryt_core::http::get(url, 8 << 20)).ok()?;
    if response.status != 200 {
        return None;
    }
    let picture = crate::images::decode(&response.body)?;
    Some(picture.resize_to_fill(FACE, FACE, image::imageops::FilterType::Lanczos3).to_rgba8())
}

#[cfg(any(windows, target_os = "linux"))]
fn fingerprint(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::OnceCell;
    use std::sync::Mutex;

    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, ClassType, MainThreadMarker};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationPresentationOptions,
        UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    const SEP: char = '\u{1f}';
    static CLICKED: Mutex<Option<String>> = Mutex::new(None);

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "GrytNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Without this, macOS drops a notification while the app is in front.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(&self, _: &UNUserNotificationCenter, _: &UNNotification, done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                done.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::List,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &block2::DynBlock<dyn Fn()>) {
                *CLICKED.lock().expect("clicked") = Some(response.notification().request().identifier().to_string());
                crate::wake();
                done.call(());
            }
        }
    );

    thread_local! {
        static CENTER: OnceCell<Option<(Retained<UNUserNotificationCenter>, Retained<Delegate>)>> = const { OnceCell::new() };
        static COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    fn center() -> Option<Retained<UNUserNotificationCenter>> {
        CENTER.with(|c| {
            c.get_or_init(|| {
                NSBundle::mainBundle().bundleIdentifier()?;
                let center = UNUserNotificationCenter::currentNotificationCenter();
                let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::class(), new] };
                center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                center.requestAuthorizationWithOptions_completionHandler(
                    UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge,
                    &RcBlock::new(|granted: Bool, error: *mut NSError| {
                        // SAFETY: the error the framework hands the block, valid for the call, or null.
                        let why = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
                        println!("notify   allowed: {}{}", granted.as_bool(), why.map(|w| format!(" ({w})")).unwrap_or_default());
                    }),
                );
                Some((center, delegate))
            })
            .as_ref()
            .map(|(c, _)| c.clone())
        })
    }

    pub fn prepare() {
        center();
    }

    pub fn badge(count: u32, _: &mut gpui::Window) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(mtm).dockTile().setBadgeLabel(label.as_deref());
    }

    pub fn show(note: &super::Note, _: &mut gpui::App) {
        let Some(center) = center() else { return };
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&note.title));
        content.setBody(&NSString::from_str(&note.body));
        let n = COUNT.with(|c| c.replace(c.get() + 1));
        let (host, channel) = note.to.clone().unwrap_or_default();
        let id = NSString::from_str(&format!("{host}{SEP}{channel}{SEP}{n}"));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
        center.addNotificationRequest_withCompletionHandler(&request, None);
    }

    pub fn clicked() -> Option<(String, String)> {
        let id = CLICKED.lock().expect("clicked").take()?;
        let mut parts = id.split(SEP);
        let (host, channel) = (parts.next()?, parts.next()?);
        (!host.is_empty() && !channel.is_empty()).then(|| (host.to_string(), channel.to_string()))
    }
}

#[cfg(windows)]
#[path = "os_notify_windows.rs"]
mod platform;

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::sync::Mutex;

    use gpui::{App, Window};

    const SEP: char = '\u{1f}';
    static CLICKED: Mutex<Option<String>> = Mutex::new(None);

    pub fn badge(count: u32, window: &mut Window) {
        if count > 0 {
            window.request_attention();
        }
        #[cfg(target_os = "linux")]
        launcher_entry(count);
    }

    #[cfg(target_os = "linux")]
    fn launcher_entry(count: u32) {
        use std::sync::mpsc::{channel, Sender};
        use std::sync::OnceLock;
        static SEND: OnceLock<Sender<u32>> = OnceLock::new();
        let send = SEND.get_or_init(|| {
            let (send, wanted) = channel::<u32>();
            std::thread::spawn(move || {
                let conn = match futures_lite::future::block_on(zbus::Connection::session()) {
                    Ok(c) => c,
                    Err(e) => return eprintln!("notify   no session bus for the badge: {e}"),
                };
                let uri = format!("application://{}.desktop", crate::APP_ID);
                while let Ok(mut count) = wanted.recv() {
                    while let Ok(newer) = wanted.try_recv() {
                        count = newer;
                    }
                    let shown = count > 0;
                    let props = std::collections::HashMap::from([
                        ("count", zbus::zvariant::Value::from(i64::from(count))),
                        ("count-visible", zbus::zvariant::Value::from(shown)),
                        ("urgent", zbus::zvariant::Value::from(shown)),
                    ]);
                    let body = (uri.as_str(), props);
                    let sent = conn.emit_signal(None::<()>, "/com/canonical/unity/launcherentry/gryt", "com.canonical.Unity.LauncherEntry", "Update", &body);
                    if let Err(e) = futures_lite::future::block_on(sent) {
                        eprintln!("notify   the badge didn't go out: {e}");
                    }
                }
            });
            send
        });
        let _ = send.send(count);
    }

    #[cfg(target_os = "linux")]
    const BUS: &str = "org.freedesktop.Notifications";
    #[cfg(target_os = "linux")]
    static OURS: Mutex<Vec<(u32, String)>> = Mutex::new(Vec::new());

    // Not through GPUI: its notification carries no picture and drops the click's activation token.
    #[cfg(target_os = "linux")]
    pub fn show(note: &super::Note, _: &mut App) {
        use std::collections::HashMap;
        use zbus::zvariant::Value;
        static CONN: std::sync::OnceLock<Option<zbus::Connection>> = std::sync::OnceLock::new();
        let conn = CONN.get_or_init(|| {
            let started = futures_lite::future::block_on(async {
                let conn = zbus::Connection::session().await?;
                let proxy = zbus::Proxy::new(&conn, BUS, "/org/freedesktop/Notifications", BUS).await?;
                let signals = proxy.receive_all_signals().await?;
                zbus::Result::Ok((conn, proxy, signals))
            });
            let (conn, proxy, signals) = started.map_err(|e| eprintln!("notify   no notification server: {e}")).ok()?;
            std::thread::spawn(move || futures_lite::future::block_on(listen(proxy, signals)));
            Some(conn)
        });
        let Some(conn) = conn.clone() else { return };
        let (title, body, to, face) = (note.title.clone(), note.body.clone(), note.to.clone(), note.face.clone());
        std::thread::spawn(move || {
            let image = face.as_ref().and_then(super::face_png).map(|p| format!("file://{}", p.display()));
            let mut hints = HashMap::from([("desktop-entry", Value::from(crate::APP_ID))]);
            if let Some(image) = &image {
                hints.insert("image-path", Value::from(image.as_str()));
            }
            // Notification servers may read the body as markup, so a stranger's tags stay text.
            let body = body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let args = ("GrytRS", 0u32, crate::APP_ID, title.as_str(), body.as_str(), vec!["default", gryt_core::lang::tr("Open")], hints, -1i32);
            let sent = conn.call_method(Some(BUS), "/org/freedesktop/Notifications", Some(BUS), "Notify", &args);
            match futures_lite::future::block_on(sent).and_then(|reply| reply.body().deserialize::<u32>()) {
                Ok(id) => {
                    if let Some((host, channel)) = to {
                        OURS.lock().expect("notes").push((id, format!("{host}{SEP}{channel}")));
                    }
                }
                Err(e) => eprintln!("notify   {e}"),
            }
        });
    }

    // The server sends ActivationToken just before ActionInvoked for the same id.
    #[cfg(target_os = "linux")]
    async fn listen(_proxy: zbus::Proxy<'static>, mut signals: zbus::proxy::SignalStream<'static>) {
        use futures_lite::StreamExt;
        let mut token = None;
        while let Some(signal) = signals.next().await {
            let header = signal.header();
            match header.member().map(|m| m.as_str()) {
                Some("ActivationToken") => token = signal.body().deserialize::<(u32, String)>().ok(),
                Some("ActionInvoked") => {
                    let Ok((id, _)) = signal.body().deserialize::<(u32, String)>() else { continue };
                    let Some(tag) = take_ours(id) else { continue };
                    if let Some((_, t)) = token.take().filter(|(of, _)| *of == id) {
                        *crate::ACTIVATION_TOKEN.lock().expect("token") = Some(t);
                    }
                    *CLICKED.lock().expect("clicked") = Some(tag);
                    crate::wake();
                }
                Some("NotificationClosed") => {
                    if let Ok((id, _)) = signal.body().deserialize::<(u32, u32)>() {
                        take_ours(id);
                    }
                }
                _ => {}
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn take_ours(id: u32) -> Option<String> {
        let mut ours = OURS.lock().expect("notes");
        let at = ours.iter().position(|(of, _)| *of == id)?;
        Some(ours.remove(at).1)
    }

    #[cfg(not(target_os = "linux"))]
    pub fn show(note: &super::Note, cx: &mut App) {
        use gpui::SystemNotification;
        thread_local! {
            static COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
        }
        let n = COUNT.with(|c| c.replace(c.get() + 1));
        if n == 0 {
            cx.set_app_identity("chat.gryt.rs", "GrytRS");
            cx.on_system_notification_response(|response, _| {
                *CLICKED.lock().expect("clicked") = Some(response.tag.to_string());
                crate::wake();
            });
        }
        let (host, channel) = note.to.clone().unwrap_or_default();
        cx.show_system_notification(SystemNotification {
            tag: format!("{host}{SEP}{channel}{SEP}{n}").into(),
            title: note.title.clone().into(),
            body: note.body.clone().into(),
            actions: Vec::new(),
        });
    }

    pub fn clicked() -> Option<(String, String)> {
        let id = CLICKED.lock().expect("clicked").take()?;
        let mut parts = id.split(SEP);
        let (host, channel) = (parts.next()?, parts.next()?);
        (!host.is_empty() && !channel.is_empty()).then(|| (host.to_string(), channel.to_string()))
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    #[test]
    fn a_named_owl_becomes_a_picture_for_the_notification() {
        let path = super::face_png(&gryt_core::owl_avatar::Face::Named("echo".into())).unwrap();
        let img = image::open(&path).unwrap().to_rgba8();
        assert_eq!((img.width(), img.height()), (super::FACE, super::FACE));
        assert!(img.pixels().any(|p| p[3] == 255), "the owl is drawn");
    }
}
