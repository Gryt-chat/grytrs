use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release as _;
use gryt_core::addons as ad;
use serde_json::Value;

use crate::theme::{self as t, rgb};
use crate::{icons, ui, Client};

pub const TITLE: Msg = msg("Addons");
pub const OPEN_FOLDER: Msg = msg("Open Addons Folder");
pub const EMPTY: Msg = msg("No addons yet");
pub const EMPTY_TEXT: Msg = msg("Addons are folders in your addons directory, each with a manifest.json.");
pub const HOW: Msg = msg("How addons work");
pub const HOW_URL: &str = "https://gryt.chat/developers/addons";
pub const ASKS: Msg = msg("This addon asks to");
pub const ASKS_NOTE: Msg = msg("An addon runs as part of Gryt and could ignore this. Only turn on what you would trust whoever wrote it with.");
const ENABLED_PREFIX: &str = "addons.enabled.";

#[derive(Clone)]
pub(crate) struct Addon {
    pub dir: PathBuf,
    pub manifest: Value,
}

impl Addon {
    pub fn text(&self, key: &str) -> Option<&str> {
        self.manifest.get(key).and_then(Value::as_str)
    }
}

fn folder() -> Option<PathBuf> {
    let base = crate::local_store::root()?;
    Some(PathBuf::from(base).join("gryt-rs").join("addons"))
}

pub(crate) fn list() -> Vec<Addon> {
    let Some(dir) = folder() else { return Vec::new() };
    let mut out: Vec<Addon> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let dir = entry.path();
            let text = ["manifest.json", "addon.json"].iter().map(|f| dir.join(f)).find(|p| p.exists()).and_then(|p| std::fs::read_to_string(p).ok())?;
            let mut manifest: Value = serde_json::from_str(&text).ok()?;
            let folder = entry.file_name().to_str()?.to_string();
            if !ad::is_valid_manifest(&manifest) {
                return None;
            }
            manifest["id"] = Value::String(folder);
            Some(Addon { dir, manifest })
        })
        .collect();
    out.sort_by(|a, b| a.text("id").cmp(&b.text("id")));
    out
}

pub(crate) fn enabled(id: &str) -> bool {
    crate::local_store::get_item(&format!("{ENABLED_PREFIX}{id}")).as_deref() == Some("true")
}

fn grant_key(addon: &Addon, id: &str) -> Option<String> {
    type Stamp = (u64, std::time::SystemTime, String);
    static HELD: Mutex<Option<std::collections::HashMap<PathBuf, (Stamp, String)>>> = Mutex::new(None);
    let path = crate::addon_host::entry(&addon.dir, addon.text("main")?).ok()?;
    let meta = std::fs::metadata(&path).ok().filter(|m| m.len() <= crate::addon_host::MODULE_BYTES)?;
    let stamp = (meta.len(), meta.modified().ok()?, addon.manifest.to_string());
    let mut held = HELD.lock().expect("addon grant keys");
    let held = held.get_or_insert_with(Default::default);
    if let Some((_, key)) = held.get(&path).filter(|(s, _)| *s == stamp) {
        return Some(key.clone());
    }
    let key = ad::pinned_grant_key(id, &ad::fingerprint(&addon.manifest, &std::fs::read(&path).ok()?));
    held.insert(path, (stamp, key.clone()));
    Some(key)
}

pub(crate) fn prune_grants() {
    let addons = list();
    let installed: Vec<&str> = addons.iter().filter_map(|a| a.text("id")).collect();
    let current: Vec<String> = addons.iter().filter_map(|a| grant_key(a, a.text("id")?)).collect();
    let keys = crate::local_store::keys();
    for key in ad::stale_grants(&keys, &installed).into_iter().chain(ad::outdated_grants(&keys, &current)) {
        crate::local_store::remove_item(&key);
    }
}

fn banner(addon: &Addon) -> Option<Arc<gpui::RenderImage>> {
    static HELD: Mutex<Option<std::collections::HashMap<PathBuf, Option<Arc<gpui::RenderImage>>>>> = Mutex::new(None);
    let root = addon.dir.canonicalize().ok()?;
    let path = root.join(addon.text("banner")?).canonicalize().ok().filter(|p| p.starts_with(&root))?;
    let mut held = HELD.lock().expect("addon banners");
    let held = held.get_or_insert_with(Default::default);
    held.entry(path.clone())
        .or_insert_with(|| {
            let mut picture = crate::images::decode(&std::fs::read(&path).ok()?)?.into_rgba8();
            for p in picture.chunks_exact_mut(4) {
                p.swap(0, 2);
            }
            Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(picture)])))
        })
        .clone()
}

fn chip(label: String, border: u32, bg: u32, ink: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_color(rgb(ink))
        .text_size(px(t::TEXT_XS)).line_height(px(16.0))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .child(label)
        .into_any_element()
}

fn capabilities(addon: &Addon, id: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let declared = ad::declared_capabilities(addon.manifest.get("capabilities").unwrap_or(&Value::Null));
    if declared.is_empty() {
        return None;
    }
    let key = grant_key(addon, id)?;
    let granted = ad::granted_capabilities(crate::local_store::get_item(&key).as_deref());
    let risk = ad::addon_risk(&declared).map(|r| {
        let (bg, ink) = match r {
            ad::Risk::Low => (t::SUCCESS_3, t::SUCCESS_11),
            ad::Risk::Medium => (t::WARNING_3, t::WARNING_11),
            ad::Risk::High => (t::DANGER_3, t::DANGER_11),
        };
        div()
            .flex()
            .child(div().px_2().py(px(2.0)).rounded(px(6.0)).bg(rgb(bg)).text_color(rgb(ink)).text_size(px(t::TEXT_XS)).line_height(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(trf!("Risk: {level}", level = ad::risk_label(r))))
    });
    let rows = declared.iter().map(|&c| {
        let on = granted.contains(&c);
        let (id, key, granted) = (id.to_string(), key.clone(), granted.clone());
        div()
            .id(gpui::SharedString::from(format!("addon-cap-{id}-{c}")))
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .text_size(px(t::TEXT_SM)).line_height(px(20.0))
            .cursor_pointer()
            .child(div().flex_1().min_w(px(0.0)).child(format!("{} ", ad::capability_label(c))).child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(format!("({:?})", ad::capability_risk(c)).to_lowercase())))
            .child(ui::switch(gpui::SharedString::from(format!("addon-cap-switch-{id}-{c}")), on).flex_none())
            .on_release(cx.listener(move |_, _, _, cx| {
                let next: Vec<&str> = if on { granted.iter().copied().filter(|g| *g != c).collect() } else { granted.iter().copied().chain([c]).collect() };
                crate::local_store::set_item(&key, ad::grant_value(&next));
                cx.notify();
            }))
    });
    Some(
        div()
            .mt_1()
            .flex()
            .flex_col()
            .gap_1()
            .children(risk)
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr(ASKS)))
            .children(rows)
            .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(ASKS_NOTE)))
            .into_any_element(),
    )
}

#[derive(Clone)]
enum Release {
    Checking,
    Current,
    New(String, String),
    Unavailable,
}

fn release(repo: &str, installed: &str, location: &str) -> Release {
    if !ad::is_valid_repository(&Value::String(repo.into())) {
        return Release::Unavailable;
    }
    let Some(tag) = location.strip_prefix(&format!("https://github.com/{repo}/releases/tag/")) else {
        return Release::Unavailable;
    };
    let parse = |s: &str| gryt_core::semver::parse(ad::tag_version(s));
    let (Some(current), Some(next)) = (parse(installed), parse(tag)) else { return Release::Unavailable };
    if !next.prerelease.is_empty() || gryt_core::semver::compare_versions(&next, &current).is_le() {
        return Release::Current;
    }
    Release::New(next.to_string(), location.into())
}

fn release_action(addon: &Addon, id: &str) -> Option<AnyElement> {
    use std::collections::HashMap;
    use std::sync::LazyLock;
    static CACHE: LazyLock<Mutex<HashMap<(String, String), Release>>> = LazyLock::new(Default::default);
    let repo = addon.text("repository")?.to_owned();
    let version = addon.text("version")?.to_owned();
    if !ad::is_valid_repository(&addon.manifest["repository"]) {
        return None;
    }
    let key = (repo.clone(), version.clone());
    let status = CACHE.lock().unwrap().get(&key).cloned();
    let label = match &status {
        None => tr("Check for updates").to_string(),
        Some(Release::Checking) => tr("Checking releases…").into(),
        Some(Release::Unavailable) => tr("Release unavailable · Retry").into(),
        Some(Release::Current) => tr("Up to date · Check again").into(),
        Some(Release::New(number, _)) => trf!("Review v{number} on GitHub", number),
    };
    Some(div().id(gpui::SharedString::from(format!("release-{id}"))).text_size(px(t::TEXT_XS))
        .text_color(rgb(t::ACCENT_11)).cursor_pointer().child(label)
        .on_release(move |_, _, cx| {
            if let Some(Release::New(_, url)) = &status {
                cx.open_url(url);
                return;
            }
            let key = key.clone();
            let mut cache = CACHE.lock().unwrap();
            if matches!(cache.get(&key), Some(Release::Checking)) {
                return;
            }
            cache.insert(key.clone(), Release::Checking);
            drop(cache);
            crate::wake();
            std::thread::spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread().enable_all().build().ok().and_then(|rt| {
                    rt.block_on(async {
                        let url = format!("https://github.com/{}/releases/latest", key.0);
                        let response = tokio::time::timeout(std::time::Duration::from_secs(8), gryt_core::http::get(&url, 128 * 1024)).await.ok()?.ok()?;
                        if !(300..400).contains(&response.status) {
                            return None;
                        }
                        Some(release(&key.0, &key.1, response.location.as_deref()?))
                    })
                }).unwrap_or(Release::Unavailable);
                CACHE.lock().unwrap().insert(key, result);
                crate::wake();
            });
        }).into_any_element())
}

#[test]
fn releases_require_a_newer_stable_tag_in_the_declared_repository() {
    let check = |suffix: &str| release("org/gryt", "1.2.3", &format!("https://github.com/org/gryt/releases/tag/{suffix}"));
    assert!(matches!(check("v1.10.0"), Release::New(_, _)));
    for tag in ["1.2.3+build", "1.0.0", "2.0.0-rc.1"] {
        assert!(matches!(check(tag), Release::Current));
    }
    for tag in ["latest", "../v3.0.0", "3.0.0?redirect=x"] {
        assert!(matches!(check(tag), Release::Unavailable));
    }
    assert!(matches!(release("org/gryt", "1.0.0", "https://github.com/other/gryt/releases/tag/2.0.0"), Release::Unavailable));
}

fn card(addon: &Addon, cx: &mut Context<Client>) -> AnyElement {
    let id = addon.text("id").unwrap_or_default().to_string();
    let theme = addon.text("type") == Some("theme");
    let on = enabled(&id);
    let top = match banner(addon) {
        Some(b) => div().w_full().h(px(120.0)).overflow_hidden().child(gpui::img(gpui::ImageSource::Render(b)).size_full().rounded_t(t::inner(t::radius_md())).object_fit(gpui::ObjectFit::Cover)).into_any_element(),
        None => div().w_full().h(px(120.0)).rounded_t(t::inner(t::radius_md())).bg(rgb(if theme { t::ACCENT_9 } else { t::SECONDARY_9 })).into_any_element(),
    };
    let key = id.clone();
    div()
        .flex_grow(1.0)
        .flex_basis(px(240.0))
        .min_w(px(240.0))
        .overflow_hidden()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .bg(rgb(t::NEUTRAL_2))
        .child(top)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_start()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .min_w(px(0.0))
                                .flex_1()
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .gap_2()
                                        .child(chip(if theme { tr("Theme") } else { tr("Plugin") }.into(), t::BORDER, t::SURFACE_RAISED, t::TEXT))
                                        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(format!("v{}", addon.text("version").unwrap_or_default())))
                                        .children((!theme && addon.manifest.get("requiresReloadOnDisable").and_then(Value::as_bool) == Some(true)).then(|| chip(tr("Reload on disable").into(), t::WARNING_6, t::WARNING_3, t::WARNING_11))),
                                )
                                .child(div().truncate().text_size(px(t::TEXT_BASE)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(addon.text("name").unwrap_or_default().to_string())),
                        )
                        .child(ui::switch(gpui::SharedString::from(format!("addon-on-{id}")), on).flex_none().on_release(cx.listener(move |_, _, _, cx| {
                            crate::local_store::set_item(&format!("{ENABLED_PREFIX}{key}"), (!on).to_string());
                            crate::addons::reconcile();
                            crate::appearance::refresh();
                            cx.notify();
                        }))),
                )
                .children(release_action(addon, &id))
                .children(addon.text("description").map(|d| div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).line_clamp(2).child(d.to_string())))
                .children(addon.text("author").map(|a| div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(trf!("by {author}", author = a))))
                .children(capabilities(addon, &id, cx)),
        )
        .into_any_element()
}

pub fn page(cx: &mut Context<Client>) -> AnyElement {
    let addons = list();
    let body = if addons.is_empty() {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py(px(48.0))
            .child(div().text_size(px(t::TEXT_SM)).line_height(px(20.0)).text_color(rgb(t::MUTED)).child(tr(EMPTY)))
            .child(div().max_w(px(380.0)).text_center().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(EMPTY_TEXT)))
            .child(div().id("addons-how").text_color(rgb(t::ACCENT_11)).underline().cursor_pointer().child(tr(HOW)).on_release(|_, _, cx| cx.open_url(HOW_URL)))
            .into_any_element()
    } else {
        div().flex().flex_wrap().gap(px(12.0)).children(addons.iter().map(|a| card(a, cx))).into_any_element()
    };
    crate::user_settings::container()
        .child(
            div().flex().justify_between().items_center().child(crate::user_settings::heading(TITLE)).child(
                ui::button("addons-folder", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::FOLDER_FILL, 16.0, t::TEXT)).child(tr(OPEN_FOLDER)).on_release(|_, _, cx| {
                    if let Some(dir) = folder() {
                        let _ = std::fs::create_dir_all(&dir);
                        cx.open_url(&format!("file:///{}", dir.display().to_string().replace('\\', "/")));
                    }
                }),
            ),
        )
        .child(body)
        .into_any_element()
}
