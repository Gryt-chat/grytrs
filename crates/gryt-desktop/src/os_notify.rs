use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;

pub const BADGE_KEY: &str = "notificationBadgeEnabled";
pub const DESKTOP_KEY: &str = "desktopNotificationsEnabled";

pub struct Note {
    pub title: String,
    pub body: String,
    pub to: Option<(String, String)>,
    pub face: Option<gryt_core::owl_avatar::Face<String>>,
}

static UNREAD: AtomicU32 = AtomicU32::new(0);
static WAITING: Mutex<Vec<Note>> = Mutex::new(Vec::new());

pub fn on(key: &str) -> bool {
    crate::user_store_file::read().get(key, serde_json::json!(true)).as_bool().unwrap_or(true)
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

    use gpui::{App, SystemNotification, Window};

    const SEP: char = '\u{1f}';
    static CLICKED: Mutex<Option<String>> = Mutex::new(None);

    thread_local! {
        static COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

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

    pub fn show(note: &super::Note, cx: &mut App) {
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
