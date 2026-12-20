use std::sync::{Mutex, OnceLock};

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS, CreateBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, FF_DONTCARE, FW_BOLD, HBITMAP, OUT_DEFAULT_PRECIS, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::Foundation::CLASS_E_NOAGGREGATION;
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_ToastActivatorCLSID};
use windows::Win32::System::Com::StructuredStorage::{InitPropVariantFromCLSID, PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoRegisterClassObject, IClassFactory, IClassFactory_Impl, IPersistFile, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, IShellLinkW, ITaskbarList3, KF_FLAG_DEFAULT, SHGetKnownFolderPath, SHStrDupW, ShellLink, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, HICON,
    ICONINFO,
};
use windows::core::{BOOL, GUID, HSTRING, IUnknown, Interface, PCWSTR, Ref, Result, implement};

use super::face_png;

const APP_ID: &str = "Gryt.Desktop";
const ACTIVATOR: GUID = GUID::from_u128(0x677b9f6f_6f81_4a48_b8e7_a0100a0980e5);
const GROUP: &str = "gryt";

static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);
static CLICKED: Mutex<Option<Option<(String, String)>>> = Mutex::new(None);
static SHOWN: Mutex<Vec<ToastNotification>> = Mutex::new(Vec::new());

thread_local! {
    static TASKBAR: std::cell::OnceCell<Option<ITaskbarList3>> = const { std::cell::OnceCell::new() };
}

// Creating the taskbar object takes ~200 ms, so badges are set on a thread of their own, in order.
pub fn badge(count: u32, _: &mut gpui::Window) {
    static WORKER: OnceLock<std::sync::mpsc::Sender<(usize, u32)>> = OnceLock::new();
    let hwnd = crate::tray::main_window() as usize;
    if hwnd == 0 {
        return;
    }
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(usize, u32)>();
        std::thread::spawn(move || {
            while let Ok((hwnd, count)) = rx.recv() {
                set_badge(HWND(hwnd as *mut _), count);
            }
        });
        tx
    });
    let _ = worker.send((hwnd, count));
}

fn set_badge(hwnd: HWND, count: u32) {
    let flags = if count > 0 { FLASHW_TRAY | FLASHW_TIMERNOFG } else { FLASHW_STOP };
    let flash = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: flags, uCount: 0, dwTimeout: 0 };
    unsafe {
        let _ = FlashWindowEx(&flash);
    }
    if let Err(e) = overlay(hwnd, count) {
        eprintln!("badge    {e}");
    }
}

pub fn show(note: &super::Note, _: &mut gpui::App) {
    let (title, body, to, face) = (note.title.clone(), note.body.clone(), note.to.clone(), note.face.clone());
    std::thread::spawn(move || {
        let picture = face.as_ref().and_then(face_png);
        if let Err(e) = toast(&title, &body, to.clone(), picture.as_deref()) {
            eprintln!("toast    {e}, falling back to the tray balloon");
            *LAST.lock().unwrap() = to;
            crate::tray::balloon(&title, &body);
        }
    });
}

pub fn clicked() -> Option<(String, String)> {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(serve_clicks);
    });
    if let Some(to) = CLICKED.lock().unwrap().take() {
        return to;
    }
    crate::tray::balloon_clicked().then(|| LAST.lock().unwrap().take()).flatten()
}

fn registered() -> Result<()> {
    static DONE: OnceLock<std::result::Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| shortcut().map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| fail(&e))
}

fn fail(e: &dyn std::fmt::Display) -> windows::core::Error {
    windows::core::Error::new(windows::core::HRESULT(-1), e.to_string())
}

fn shortcut() -> Result<()> {
    let programs = std::path::PathBuf::from(std::env::var_os("APPDATA").ok_or_else(|| fail(&"no APPDATA"))?)
        .join("Microsoft\\Windows\\Start Menu\\Programs");
    save_link(&programs, true)
}

pub fn install_shortcuts(desktop: bool) -> Result<()> {
    shortcut()?;
    if !desktop {
        return Ok(());
    }
    let dir = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let dir = path.to_string().map_err(|e| fail(&e));
        CoTaskMemFree(Some(path.0 as *const _));
        dir?
    };
    save_link(std::path::Path::new(&dir), false)
}

fn save_link(dir: &std::path::Path, ids: bool) -> Result<()> {
    let exe = crate::updater::launch_exe().map_err(|e| fail(&e))?;
    std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        if let Some(work) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(work.as_os_str()))?;
        }
        if ids {
            set_ids(&link)?;
        }
        let file: IPersistFile = link.cast()?;
        file.Save(&HSTRING::from(dir.join("GrytRS.lnk").as_os_str()), true)?;
    }
    Ok(())
}

unsafe fn set_ids(link: &IShellLinkW) -> Result<()> {
    unsafe {
        let store: IPropertyStore = link.cast()?;
        let mut id = PROPVARIANT::default();
        (*id.Anonymous.Anonymous).vt = VT_LPWSTR;
        (*id.Anonymous.Anonymous).Anonymous.pwszVal = SHStrDupW(&HSTRING::from(APP_ID))?;
        let mut class = InitPropVariantFromCLSID(&ACTIVATOR)?;
        let set = store
            .SetValue(&PKEY_AppUserModel_ID, &id)
            .and_then(|_| store.SetValue(&PKEY_AppUserModel_ToastActivatorCLSID, &class))
            .and_then(|_| store.Commit());
        let _ = PropVariantClear(&mut id);
        let _ = PropVariantClear(&mut class);
        set
    }
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn toast(title: &str, body: &str, to: Option<(String, String)>, picture: Option<&std::path::Path>) -> Result<()> {
    registered()?;
    let image = picture
        .map(|p| format!("<image placement=\"appLogoOverride\" hint-crop=\"circle\" src=\"{}\"/>", escaped(&p.to_string_lossy())))
        .unwrap_or_default();
    let tag = format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_micros());
    let launch = match &to {
        Some((host, channel)) => format!("{tag} {host} {channel}"),
        None => tag.clone(),
    };
    let xml = format!(
        "<toast launch=\"{}\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text>{image}</binding></visual><audio silent=\"true\"/></toast>",
        escaped(&launch),
        escaped(title),
        escaped(body)
    );
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    toast.SetTag(&HSTRING::from(&tag))?;
    toast.SetGroup(&HSTRING::from(GROUP))?;
    let shown_to = to.clone();
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        open(&tag, to.clone());
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?.Show(&toast)?;
    eprintln!("toast    shown, a click opens {shown_to:?}");
    let mut shown = SHOWN.lock().unwrap();
    if shown.len() >= 20 {
        shown.remove(0);
    }
    shown.push(toast);
    Ok(())
}

fn open(tag: &str, to: Option<(String, String)>) {
    static LAST_TAG: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST_TAG.lock().unwrap();
    if !tag.is_empty() && *last == tag {
        return;
    }
    *last = tag.to_string();
    eprintln!("toast    clicked, opening {to:?}");
    if let Err(e) = ToastNotificationManager::History().and_then(|h| {
        h.RemoveGroupedTagWithId(&HSTRING::from(tag), &HSTRING::from(GROUP), &HSTRING::from(APP_ID))
    }) {
        eprintln!("toast    could not clear it from the centre: {e}");
    }
    *CLICKED.lock().unwrap() = Some(to);
    crate::tray::bring_window_forward();
    crate::wake();
}

fn launched(args: &str) -> (String, Option<(String, String)>) {
    let mut parts = args.split_whitespace();
    let tag = parts.next().unwrap_or_default().to_string();
    let to = parts.next().zip(parts.next()).map(|(host, channel)| (host.to_string(), channel.to_string()));
    (tag, to)
}

#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(&self, _: &PCWSTR, args: &PCWSTR, _: *const NOTIFICATION_USER_INPUT_DATA, _: u32) -> Result<()> {
        let (tag, to) = launched(&unsafe { args.to_string() }.unwrap_or_default());
        open(&tag, to);
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, riid: *const GUID, object: *mut *mut core::ffi::c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let callback: INotificationActivationCallback = Activator.into();
        unsafe { callback.query(riid, object).ok() }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

fn serve_clicks() {
    // Before the shortcut, whose apartment-threaded init would win and leave calls waiting on a message loop.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    if let Err(e) = registered() {
        eprintln!("toast    no shortcut, so no clicks after a restart: {e}");
        return;
    }
    // Windows only routed old toasts here once this key named the class; the shortcut's CLSID alone wasn't enough.
    let app = format!(r"HKCU\Software\Classes\AppUserModelId\{APP_ID}");
    // A click with the app closed starts LocalServer32's command, with -Embedding appended.
    let server = format!(r"HKCU\Software\Classes\CLSID\{{{ACTIVATOR:?}}}\LocalServer32");
    let exe = crate::updater::launch_exe().map(|e| format!("\"{}\"", e.display())).unwrap_or_default();
    for (key, name, data) in [(&app, Some("DisplayName"), "GrytRS".to_string()), (&app, Some("CustomActivator"), format!("{{{ACTIVATOR:?}}}")), (&server, None, exe)] {
        let value = name.map_or(vec!["/ve"], |n| vec!["/v", n]);
        let mut reg = std::process::Command::new("reg");
        std::os::windows::process::CommandExt::creation_flags(&mut reg, 0x0800_0000);
        let added = reg.arg("add").arg(key).args(&value).args(["/d", &data, "/f"]).output();
        if !added.is_ok_and(|o| o.status.success()) {
            eprintln!("toast    could not write {} under {key}", name.unwrap_or("the default value"));
        }
    }
    unsafe {
        let factory: IClassFactory = Factory.into();
        match CoRegisterClassObject(&ACTIVATOR, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) {
            Ok(_) => eprintln!("toast    listening for clicks on toasts from earlier runs"),
            Err(e) => eprintln!("toast    could not listen for clicks on old toasts: {e}"),
        }
        // A multithreaded apartment needs no message loop, only a thread that stays.
        loop {
            std::thread::park();
        }
    }
}

fn overlay(hwnd: HWND, count: u32) -> Result<()> {
    let taskbar = TASKBAR.with(|t| {
        t.get_or_init(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).ok()?;
            list.HrInit().ok()?;
            Some(list)
        })
        .clone()
    });
    let Some(taskbar) = taskbar else { return Ok(()) };
    if count == 0 {
        return unsafe { taskbar.SetOverlayIcon(hwnd, HICON::default(), &HSTRING::new()) };
    }
    let label = if count > 9 { "9+".to_string() } else { count.to_string() };
    let icon = badge_icon(&label)?;
    let shown = unsafe { taskbar.SetOverlayIcon(hwnd, icon, &HSTRING::from(format!("{count} unread"))) };
    unsafe {
        let _ = DestroyIcon(icon);
    }
    shown
}

const SIZE: usize = 32;
const RED: [u8; 3] = [0xe5, 0x48, 0x4d];
const RING: [u8; 3] = [0x14, 0x14, 0x1a];

fn top_down_32bpp() -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE as i32,
            biHeight: -(SIZE as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn text_coverage(label: &str) -> Result<Vec<u8>> {
    let info = top_down_32bpp();
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let old_bitmap = SelectObject(dc, bitmap.into());
        let height = if label.len() > 1 { -19 } else { -24 };
        let font = CreateFontW(
            height, 0, 0, 0, FW_BOLD.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY, FF_DONTCARE.0 as u32, &HSTRING::from("Segoe UI"),
        );
        let old_font = SelectObject(dc, font.into());
        SetTextColor(dc, COLORREF(0x00ffffff));
        SetBkMode(dc, TRANSPARENT);
        let mut text: Vec<u16> = label.encode_utf16().collect();
        let mut rect = RECT { left: 0, top: 0, right: SIZE as i32, bottom: SIZE as i32 };
        DrawTextW(dc, &mut text, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        let px = std::slice::from_raw_parts(bits as *const u8, SIZE * SIZE * 4);
        let coverage = px.chunks_exact(4).map(|p| p[0].max(p[1]).max(p[2])).collect();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        Ok(coverage)
    }
}

fn pixels(coverage: &[u8]) -> Vec<u8> {
    let mut px = vec![0u8; SIZE * SIZE * 4];
    let centre = SIZE as f32 / 2.0;
    for y in 0..SIZE {
        for x in 0..SIZE {
            let d = ((x as f32 + 0.5 - centre).powi(2) + (y as f32 + 0.5 - centre).powi(2)).sqrt();
            let outer = (centre - d).clamp(0.0, 1.0);
            let red = (centre - 2.0 - d).clamp(0.0, 1.0);
            let white = coverage[y * SIZE + x] as f32 / 255.0 * red;
            let mix = |c: usize| {
                let base = RING[c] as f32 * (1.0 - red) + RED[c] as f32 * red;
                (base * (1.0 - white) + 255.0 * white) * outer
            };
            let i = (y * SIZE + x) * 4;
            px[i] = mix(2) as u8;
            px[i + 1] = mix(1) as u8;
            px[i + 2] = mix(0) as u8;
            px[i + 3] = (255.0 * outer) as u8;
        }
    }
    px
}

fn badge_icon(label: &str) -> Result<HICON> {
    let px = pixels(&text_coverage(label)?);
    let info = top_down_32bpp();
    unsafe {
        let mut bits = std::ptr::null_mut();
        let color: HBITMAP = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u8, px.len());
        let mask = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, Some(vec![0u8; SIZE * SIZE / 8].as_ptr() as *const _));
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_toast_launch_carries_its_tag_host_and_channel() {
        let to = Some(("127.0.0.1:5099".to_string(), "general".to_string()));
        assert_eq!(super::launched("19a1 127.0.0.1:5099 general"), ("19a1".into(), to));
        assert_eq!(super::launched("19a2"), ("19a2".into(), None), "a direct message only opens the app");
    }

    #[test]
    fn the_badge_is_a_red_disc_in_a_ring_with_white_digits() {
        let coverage = super::text_coverage("3").unwrap();
        assert!(coverage.iter().any(|&c| c > 200), "the digit is drawn");
        let px = super::pixels(&coverage);
        let at = |x: usize, y: usize| &px[(y * super::SIZE + x) * 4..(y * super::SIZE + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "outside the disc is clear");
        assert_eq!(at(16, 1)[0..3], [0x1a, 0x14, 0x14], "just inside the edge is the dark ring");
        assert_eq!(at(3, 16), [0x4d, 0x48, 0xe5, 255], "inside is the badge red");
    }
}
