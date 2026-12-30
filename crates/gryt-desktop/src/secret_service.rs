use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;

use crate::theme::{rgb, rgba};
use crate::{icons, theme as t, ui, Client};

const IN_FILE: Msg = msg("Your keys are saved in a private file on this computer, not in the system keyring.");
const LEFT_OVER: Msg = msg("An older copy of your keys is still in a file on this computer. The keyring's copy is the one in use.");
const UNREADABLE: Msg = msg("Couldn't open the system keyring, so your identity can't be read.");

static KEYRING: Mutex<Option<Result<Arc<oo7::Keyring>, String>>> = Mutex::new(None);
static TROUBLE: Mutex<Vec<(String, PathBuf, &'static str)>> = Mutex::new(Vec::new());

enum Fail {
    NoKeyring(String),
    Other(String),
}

impl Fail {
    fn why(&self) -> &str {
        match self {
            Fail::NoKeyring(w) | Fail::Other(w) => w,
        }
    }
}

fn no_keyring(e: &oo7::Error) -> bool {
    use oo7::dbus::{Error as D, ServiceError as S};
    use oo7::zbus::{fdo, Error as Z};
    let (oo7::Error::DBus(D::ZBus(z)) | oo7::Error::DBus(D::Service(S::ZBus(z)))) = e else { return false };
    match z {
        Z::Address(_) | Z::InputOutput(_) | Z::Connection(..) => true,
        Z::MethodError(name, ..) => matches!(name.as_str(), "org.freedesktop.DBus.Error.ServiceUnknown" | "org.freedesktop.DBus.Error.NameHasNoOwner"),
        Z::FDO(f) => matches!(**f, fdo::Error::ServiceUnknown(_) | fdo::Error::NameHasNoOwner(_)),
        _ => false,
    }
}

fn keyring() -> Result<Arc<oo7::Keyring>, Fail> {
    let mut slot = KEYRING.lock().expect("keyring");
    let opened = slot.get_or_insert_with(|| {
        let opened: oo7::Result<oo7::Keyring> = futures_lite::future::block_on(async {
            let keyring = oo7::Keyring::new().await?;
            keyring.unlock().await?;
            Ok(keyring)
        });
        opened.map(Arc::new).map_err(|e| if no_keyring(&e) { trf!("no keyring: {why}", why = e) } else { e.to_string() })
    });
    opened.clone().map_err(|e| if e.starts_with("no keyring") { Fail::NoKeyring(e) } else { Fail::Other(e) })
}

fn block<T>(f: impl std::future::Future<Output = oo7::Result<T>>) -> Result<T, Fail> {
    futures_lite::future::block_on(f).map_err(|e| Fail::Other(e.to_string()))
}

fn get(item: &str) -> Result<Option<Vec<u8>>, Fail> {
    let keyring = keyring()?;
    let service = crate::accounts::service();
    let mut found = block(keyring.search_items(&[("service", service.as_str()), ("account", item)]))?;
    if found.len() > 1 {
        return Err(Fail::Other(format!("{} items match {item}", found.len())));
    }
    let Some(found) = found.pop() else { return Ok(None) };
    block(async {
        found.unlock().await?;
        Ok(found.secret().await?.as_bytes().to_vec())
    })
    .map(Some)
}

fn set(item: &str, value: &[u8]) -> Result<(), Fail> {
    let keyring = keyring()?;
    let service = crate::accounts::service();
    block(keyring.create_item(&format!("GrytRS {item}"), &[("service", service.as_str()), ("account", item)], oo7::Secret::blob(value), true))?;
    match get(item)? {
        Some(back) if back == value => Ok(()),
        _ => Err(Fail::Other(tr("what came back isn't what was saved").into())),
    }
}

fn remove(item: &str) -> Result<(), Fail> {
    let keyring = keyring()?;
    let service = crate::accounts::service();
    block(keyring.delete(&[("service", service.as_str()), ("account", item)]))
}

fn marker(file: &Path) -> PathBuf {
    file.with_extension("in-keyring")
}

fn temp(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".next");
    name.into()
}

fn mark(file: &Path) -> Result<(), String> {
    std::fs::File::create(marker(file)).map(drop).map_err(|e| e.to_string())
}

fn trouble(item: &str, file: &Path, why: &str, says: Msg) {
    let entry = (item.to_string(), file.to_path_buf(), says);
    let mut all = TROUBLE.lock().expect("keyring trouble");
    if !all.contains(&entry) {
        eprintln!("keyring  {item}: {why}");
        all.retain(|(i, ..)| i != item);
        all.push(entry);
        crate::wake();
    }
}

fn forget_file(item: &str, file: &Path) {
    let _ = std::fs::remove_file(temp(file));
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => eprintln!("keyring  {item} is in the keyring, but {} is still there: {e}", file.display()),
        _ => {}
    }
}

fn write_file(file: &Path, value: &[u8], replace: bool) -> Result<(), String> {
    let fail = |e: std::io::Error| e.to_string();
    std::fs::create_dir_all(file.parent().expect("has a parent")).map_err(fail)?;
    let target = if replace { temp(file) } else { file.to_path_buf() };
    if replace {
        let _ = std::fs::remove_file(&target);
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&target).and_then(|mut f| f.write_all(value)).map_err(fail)?;
    if replace {
        std::fs::rename(&target, file).map_err(fail)?;
    }
    Ok(())
}

pub fn load(item: &str, file: &Path) -> Result<Option<Vec<u8>>, String> {
    let old = match std::fs::read(file) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let marked = marker(file).exists();
    match (get(item), old) {
        (Ok(Some(saved)), Some(old)) if old != saved => {
            let why = format!("{} isn't the keyring's copy", file.display());
            if !marked {
                trouble(item, file, &why, UNREADABLE);
                return Err(why);
            }
            trouble(item, file, &format!("{why}; the keyring's wins and the file is left alone"), LEFT_OVER);
            Ok(Some(saved))
        }
        (Ok(Some(saved)), _) => {
            forget_file(item, file);
            if !marked {
                let _ = mark(file);
            }
            Ok(Some(saved))
        }
        (Ok(None), Some(old)) => {
            match set(item, &old).map_err(|f| f.why().to_string()).and_then(|()| mark(file)) {
                Ok(()) => {
                    println!("keyring  moved {item} into the keyring");
                    forget_file(item, file);
                }
                Err(e) => trouble(item, file, &e, IN_FILE),
            }
            Ok(Some(old))
        }
        (Err(f), Some(old)) => {
            trouble(item, file, f.why(), IN_FILE);
            Ok(Some(old))
        }
        (Ok(None), None) if marked => {
            let why = format!("{item} was in the keyring and is gone");
            trouble(item, file, &why, UNREADABLE);
            Err(why)
        }
        (Ok(None), None) => Ok(None),
        (Err(Fail::NoKeyring(_)), None) if !marked => Ok(None),
        (Err(f), None) => {
            trouble(item, file, f.why(), UNREADABLE);
            Err(f.why().to_string())
        }
    }
}

pub fn save(item: &str, file: &Path, value: Option<&[u8]>, replace: bool) -> Result<(), String> {
    let Some(value) = value else {
        let _ = std::fs::remove_file(file);
        return match remove(item) {
            Ok(()) => {
                let _ = std::fs::remove_file(marker(file));
                Ok(())
            }
            Err(f) if marker(file).exists() => Err(f.why().to_string()),
            Err(_) => Ok(()),
        };
    };
    if !replace && (file.exists() || matches!(get(item), Ok(Some(_)))) {
        return Err(format!("{item} is already saved"));
    }
    match set(item, value) {
        Ok(()) => {
            mark(file)?;
            forget_file(item, file);
            Ok(())
        }
        Err(Fail::NoKeyring(why)) if !marker(file).exists() => {
            trouble(item, file, &why, IN_FILE);
            write_file(file, value, replace)
        }
        Err(f) => Err(f.why().to_string()),
    }
}

fn retry() {
    *KEYRING.lock().expect("keyring") = None;
    let all = std::mem::take(&mut *TROUBLE.lock().expect("keyring trouble"));
    for (item, file, _) in all {
        let _ = load(&item, &file);
    }
    crate::wake();
}

pub fn strip(cx: &mut Context<Client>) -> Option<AnyElement> {
    let says = TROUBLE.lock().expect("keyring trouble").iter().map(|(.., says)| *says).max_by_key(|s| *s == UNREADABLE)?;
    let tint = |alpha: u32| rgba((t::WARNING_9 << 8) | alpha);
    Some(
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(crate::service_banner::HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .px_3()
            .bg(tint(0x1a))
            .border_b_1()
            .border_color(tint(0x33))
            .child(icons::icon(icons::WARNING_FILL, 14.0, t::WARNING_11))
            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::WARNING_11)).child(tr(says)))
            .child(ui::button("keyring-retry", ui::Tone::Ghost, ui::Size::XSmall).child(tr("Try again")).on_release(
                cx.listener(|_, _, _, cx| {
                    std::thread::spawn(retry);
                    cx.notify();
                }),
            ))
            .into_any_element(),
    )
}
