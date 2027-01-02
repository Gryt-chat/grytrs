use gryt_core::lang::tr;
use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release as _;
use crate::theme::{rgb, rgba};
use gryt_core::whats_new::{self as wn, Change, Release};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub struct Ahead {
    pub running: String,
    pub latest: String,
    pub empty: String,
}

#[derive(Debug, Clone)]
pub struct Shown {
    pub releases: Vec<Release>,
    pub since: Option<String>,
    pub capped: bool,
    pub ahead: Option<Ahead>,
    pub jump: Option<(String, String)>,
}

const ACCENT_A3: u32 = 0x968aff24;
const ACCENT_A5: u32 = 0x9083ff42;
const PAD_X: f32 = 22.0;
const AREA_H: f32 = 24.0;
const CARD_W: f32 = 460.0;

fn scroll() -> gpui::ScrollHandle {
    crate::tour::pane("whats-new")
}

fn area(group: gpui::Div, bg: gpui::Hsla, inset: f32, icon: &'static str, label: impl Into<gpui::SharedString>, (ink, icon_ink): (u32, u32), rows: gpui::Div) -> gpui::Div {
    let label = label.into();
    let copy = label.clone();
    let pin = move || area_heading(icon, copy.clone(), ink, icon_ink).bg(bg).into_any_element();
    group.relative().child(crate::sticky::measure("whats-new", &scroll(), inset, AREA_H, pin)).child(area_heading(icon, label, ink, icon_ink)).child(rows)
}

fn logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, include_bytes!("../assets/logo.svg").to_vec())))
        .clone()
}

fn area_icon(area: &str) -> &'static str {
    match area {
        "browser" => icons::GLOBE_FILL,
        "voice" => icons::MICROPHONE_FILL,
        "screen" => icons::MONITOR_ARROW_UP_FILL,
        "chat" => icons::CHAT_TEARDROP_TEXT_FILL,
        "dms" => icons::LOCK_FILL,
        "people" => icons::USERS_THREE_FILL,
        "notifications" => icons::BELL_SIMPLE_FILL,
        "servers" => icons::HARD_DRIVES_FILL,
        "looks" => icons::PALETTE_FILL,
        "bots" => icons::ROBOT_FILL,
        "account" => icons::DEVICES_FILL,
        "settings" => icons::GEAR_FILL,
        "phone" => icons::DEVICE_MOBILE_FILL,
        "self-hosting" => icons::HOUSE_LINE_FILL,
        _ => icons::DOTS_THREE_CIRCLE_FILL,
    }
}

static STACKED: AtomicBool = AtomicBool::new(false);
static RETRIES: AtomicU8 = AtomicU8::new(0);
static UNSEEN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static CHIP_W: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
}

// The widest pill as drawn last frame, so "Security" fits whatever the chip's padding is. None when stacked.
fn chip_column(changes: &[Change]) -> Option<f32> {
    if STACKED.load(Ordering::Relaxed) {
        return None;
    }
    let mut widest = 0.0f32;
    let mut unseen = false;
    CHIP_W.with(|w| {
        let w = w.borrow();
        for c in changes {
            match w.get(&c.kind) {
                Some(x) => widest = widest.max(*x),
                None => unseen = true,
            }
        }
    });
    if unseen {
        UNSEEN.store(true, Ordering::Relaxed);
    }
    Some(if unseen { 90.0 } else { widest })
}

fn measured_chip(kind: &str) -> gpui::Div {
    let key = kind.to_string();
    let probe = gpui::canvas(
        move |b, _, _| CHIP_W.with(|w| {
            w.borrow_mut().insert(key.clone(), f32::from(b.size.width));
        }),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    div().absolute().top_0().left_0().opacity(0.0).whitespace_nowrap().child(chip(kind)).child(probe)
}

fn chip(kind: &str) -> gpui::Div {
    let (border, bg, ink) = match kind {
        "new" => (t::ACCENT_6, t::ACCENT_3, t::ACCENT_11),
        "security" => (t::DANGER_6, t::DANGER_3, t::DANGER_11),
        _ => (t::BORDER, t::SURFACE_RAISED, t::TEXT),
    };
    div()
        .flex()
        .justify_center()
        .px_3()
        .py_1()
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .text_size(px(t::TEXT_XS))
        .font_family(t::font_body_medium())
        .font_weight(gpui::FontWeight::MEDIUM)
        .text_color(rgb(ink))
        .child(wn::kind_label(kind).to_string())
}

fn text_14(s: impl Into<gpui::SharedString>) -> gpui::Div {
    div().text_size(px(14.4)).line_height(px(14.4 * 1.52)).child(s.into())
}

fn rows(changes: &[Change], column: Option<f32>, line: u32) -> gpui::Div {
    div().flex().flex_col().children(wn::ordered(changes).into_iter().map(move |c| {
        let text = div()
            .flex_1()
            .min_w_0()
            .child(text_14(c.text.clone()))
            .children(c.thanks.clone().map(|th| text_14(th).mt(px(6.0)).italic().font_family(t::font_body_italic()).text_color(rgb(t::NEUTRAL_11))));
        let row = div().relative().flex().py(px(11.0)).border_t_1().border_color(rgb(line));
        match column {
            Some(w) => row
                .items_start()
                .gap(px(14.0))
                .child(measured_chip(&c.kind))
                .child(div().flex_none().w(px(w)).flex().child(chip(&c.kind).w_full()))
                .child(text),
            None => row.flex_col().items_start().gap(px(7.0)).child(chip(&c.kind)).child(text.w_full()),
        }
    }))
}

fn area_heading(icon: &'static str, label: impl Into<gpui::SharedString>, ink: u32, icon_ink: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(7.0))
        .h(px(24.0))
        .text_size(px(11.0))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(ink))
        .child(icons::icon(icon, 15.0, icon_ink))
        .child(label.into().to_uppercase())
}

fn line_with_post(id: &str, line: &str, post: Option<&str>) -> AnyElement {
    let Some(post) = post else { return div().child(line.to_string()).into_any_element() };
    let href = wn::blog_href(post);
    let text = format!("{line} {}", tr(wn::READ_POST));
    let range = line.len() + 1..text.len();
    let styled = gpui::StyledText::new(text).with_highlights(vec![(
        range.clone(),
        gpui::HighlightStyle {
            color: Some(rgb(t::ACCENT).into()),
            underline: Some(gpui::UnderlineStyle { thickness: px(1.0), color: Some(rgb(t::ACCENT).into()), wavy: false }),
            ..Default::default()
        },
    )]);
    gpui::InteractiveText::new(gpui::SharedString::from(format!("post-{id}")), styled)
        .on_click(vec![range], move |_, _, cx| cx.open_url(&href))
        .into_any_element()
}

fn thanks(sponsor: Option<&str>) -> Option<gpui::Div> {
    let line = crate::ui::bold_in(wn::thanks(sponsor.filter(|s| !s.trim().is_empty())?.trim()), t::TEXT);
    Some(div().mt(px(10.0)).text_size(px(14.4)).line_height(px(14.4 * 1.52)).text_color(rgb(t::TEXT)).child(line))
}

fn release_body(r: &Release, _cx: &mut Context<Client>) -> gpui::Div {
    let changes = r.changes.clone().unwrap_or_default();
    if changes.is_empty() {
        return div().text_size(px(14.4)).line_height(px(14.4 * 1.52))
            .mt_4()
            .pt(px(11.0))
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(line_with_post(&r.version, &r.line, r.post.as_deref()))
            .children(thanks(r.sponsor.as_deref()));
    }
    let column = chip_column(&changes);
    let security: Vec<Change> = changes.iter().filter(|c| c.kind == "security").cloned().collect();
    let groups = wn::grouped(&changes.iter().filter(|c| c.kind != "security").cloned().collect::<Vec<_>>());
    let mut body = div().mt_4().flex().flex_col();
    if !r.line.is_empty() {
        body = body.child(
            div().text_size(px(14.4)).line_height(px(14.4 * 1.52))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child(line_with_post(&r.version, &r.line, r.post.as_deref())),
        );
    }
    body = body.children(thanks(r.sponsor.as_deref()));
    if !security.is_empty() {
        body = body.child(
            area(
                div()
                    .mt(px(14.0))
                    .mx(px(-12.0))
                    .px(px(12.0))
                    .pt(px(12.0))
                    .rounded(px(t::radius_md()))
                    .bg(rgb(t::DANGER_2))
                    .border_1()
                    .border_color(rgb(t::DANGER_6)),
                rgb(t::DANGER_2).into(),
                12.0,
                icons::SHIELD_CHECK_FILL,
                tr(wn::SECURITY),
                (t::DANGER_11, t::DANGER_11),
                rows(&security, column, t::DANGER_6),
            ),
        );
    }
    if groups.len() == 1 && groups[0].area.is_empty() {
        body = body.child(rows(&groups[0].changes, column, t::BORDER).mt(px(12.0)));
    } else {
        for g in groups {
            body = body.child(area(div().mt(px(18.0)), crate::ui::sheet_fill(), 0.0, area_icon(&g.area), g.label, (t::MUTED, t::ACCENT_11), rows(&g.changes, column, t::BORDER)));
        }
    }
    body
}

fn command(text: &str) -> gpui::Div {
    div()
        .mt(px(7.0))
        .py(px(8.0))
        .px(px(10.0))
        .rounded(px(t::radius_md()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .font_family(t::font_mono())
        .text_size(px(12.8))
        .line_height(px(12.8 * 1.6))
        .children(text.lines().map(|l| div().child(l.to_string())))
}

fn update_steps(hosted_here: bool) -> gpui::Div {
    let small = |s: &str| div().mt_1().text_size(px(13.44)).line_height(px(13.44 * 1.5)).text_color(rgb(t::MUTED)).child(s.to_string());
    let routes = wn::ROUTES.iter().map(|(name, lead, cmd, after)| {
        let mut li = div().child(div().text_size(px(13.44)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(*name)));
        if let Some(lead) = lead {
            li = li.child(small(tr(*lead)));
        }
        if !cmd.is_empty() {
            li = li.child(command(cmd));
        }
        if let Some(code) = after {
            li = li.child(
                crate::ui::line_with(gryt_core::spans!(wn::SHOWS_THE_NAME, command = code), [div().font_family(t::font_mono()).text_size(px(12.8)).child(code.to_string()).into_any_element()])
                    .mt_1()
                    .text_size(px(13.44))
                    .text_color(rgb(t::MUTED)),
            );
        }
        li
    });
    div()
        .mt_6()
        .pt(px(18.0))
        .pb_3()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .child(area_heading(icons::ARROWS_CLOCKWISE_FILL, tr(wn::HOW_TO_UPDATE), t::TEXT, t::ACCENT_11))
        .child(text_14(if hosted_here { tr(wn::HOSTED_HERE) } else { tr(wn::DEPENDS) }).mt(px(10.0)))
        .when(!hosted_here, |d| d.child(div().mt(px(14.0)).flex().flex_col().gap_4().children(routes)))
}

fn release_list(releases: &[Release], cx: &mut Context<Client>) -> gpui::Div {
    div().flex().flex_col().children(releases.iter().enumerate().map(|(i, r)| {
        div()
            .when(i > 0, |d| d.mt_2())
            .child(
                div()
                    .mt(px(20.0))
                    .font_family(t::font_mono_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(px(12.48))
                    .text_color(rgb(t::MUTED))
                    .child(wn::version_heading(r)),
            )
            .child(release_body(r, cx).mt_2())
            .into_any_element()
    }))
}

fn version_chip(version: &str, now: bool) -> gpui::Div {
    let (border, bg, ink) = if now { (t::ACCENT_6, t::ACCENT_3, t::ACCENT_11) } else { (t::BORDER, t::SURFACE_RAISED, t::MUTED) };
    div()
        .px(px(10.0))
        .py(px(2.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(border))
        .bg(rgb(bg))
        .font_family(t::font_mono())
        .text_size(px(t::TEXT_XS))
        .text_color(rgb(ink))
        .child(version.to_string())
}

fn jump(from: &str, to: &str) -> AnyElement {
    div()
        .mt(px(6.0))
        .flex()
        .items_center()
        .gap_2()
        .child(version_chip(from, false))
        .child(icons::icon(icons::ARROW_RIGHT_BOLD, 14.0, t::MUTED))
        .child(version_chip(to, true))
        .into_any_element()
}

fn head(title: String, meta: String) -> gpui::Div {
    head_with(title, div().mt(px(3.0)).font_family(t::font_mono()).text_size(px(11.52)).text_color(rgb(t::MUTED)).child(meta).into_any_element())
}

fn head_with(title: String, below: AnyElement) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .pt(px(20.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(38.0))
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgba(ACCENT_A5))
                .bg(rgba(ACCENT_A3))
                .child(gpui::img(logo()).size(px(26.0)).rounded(px(7.0))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(div().text_size(px(15.52)).line_height(px(15.52 * 1.3)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(title))
                .child(below),
        )
}

fn picture(card: f32, releases: &[Release]) -> Option<AnyElement> {
    let url = releases.iter().find_map(|r| r.image.clone().filter(|u| u.starts_with("https://gryt.chat/")))?;
    let image = crate::images::cache().get(&url)?;
    Some(
        div()
            .mt_4()
            .w_full()
            .h(px((card - PAD_X * 2.0) * 9.0 / 16.0))
            .overflow_hidden()
            .rounded(px(12.0))
            .border_1()
            .border_color(rgba(t::NEUTRAL_A4))
            .bg(rgb(t::NEUTRAL_3))
            .child(gpui::img(image).size_full().rounded(t::inner(12.0)).object_fit(gpui::ObjectFit::Cover))
            .into_any_element(),
    )
}

fn close(c: &Client) {
    c.shared.lock().expect("ui state").whats_new = None;
}

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = view.whats_new.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close(c));
    let card = (view.window_width() as f32 - 48.0).min(CARD_W);
    STACKED.store(card - 2.0 <= 380.0, Ordering::Relaxed);
    UNSEEN.store(false, Ordering::Relaxed);
    let newest = shown.releases.first().cloned().unwrap_or_default();
    let several = shown.releases.len() > 1 || shown.ahead.is_some();
    crate::sticky::begin("whats-new");
    let top;
    let mut pad = div().id("whats-new-pad").flex_1().min_h_0().track_scroll(&scroll()).overflow_y_scroll().px(px(PAD_X)).pb_1().flex().flex_col();
    match &shown.ahead {
        Some(ahead) => {
            let count = shown.releases.len();
            top = Some(head(wn::server_runs(&ahead.running), wn::ahead_line(count, shown.capped, &ahead.latest)));
            if count == 0 {
                pad = pad.child(text_14(ahead.empty.clone()).mt_4().pt(px(11.0)).border_t_1().border_color(rgb(t::BORDER)));
            } else {
                pad = pad.child(text_14(wn::ahead_lead(&ahead.latest)).mt_4()).child(
                    div()
                        .mt(px(20.0))
                        .child(area_heading(icons::CLOUD_ARROW_DOWN_FILL, tr(wn::NOT_YET), t::MUTED, t::ACCENT_11))
                        .child(release_list(&shown.releases, cx)),
                );
            }
            pad = pad.child(update_steps(crate::embedded_server::hosted_at(&view.host).is_some()));
        }
        None if shown.releases.is_empty() => {
            let (from, to) = shown.jump.clone().unwrap_or_default();
            top = Some(head_with(tr(wn::UPDATED).into(), jump(&from, &to)));
            pad = pad.child(text_14(tr(wn::NO_NOTES)).mt_4().pt(px(11.0)).border_t_1().border_color(rgb(t::BORDER)).text_color(rgb(t::MUTED)));
        }
        None => {
            let title = wn::greeting(several && shown.jump.is_none(), shown.since.as_deref());
            top = Some(match &shown.jump {
                Some((from, to)) => head_with(title, jump(from, to)),
                None => head(title, wn::meta(&shown.releases, several, shown.capped)),
            });
            pad = pad.children(picture(card, &shown.releases));
            pad = if several { pad.child(release_list(&shown.releases, cx)) } else { pad.child(release_body(&newest, cx)) };
        }
    }
    let (href, label) = wn::foot_link(several || shown.releases.is_empty(), &newest.version, shown.ahead.as_ref().map(|_| wn::SERVER_CHANGELOG));
    let foot = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .mt_4()
        .px(px(PAD_X))
        .pt(px(14.0))
        .pb(px(18.0))
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .when(!crate::ui::glassy(), |d| d.bg(rgb(t::SURFACE_RAISED)))
        .rounded_b(t::inner(t::radius_surface()))
        .child(
            div()
                .id("whats-new-link")
                .cursor_pointer()
                .text_size(px(13.44))
                .flex()
                .items_center()
                .gap_1()
                .text_color(rgb(t::ACCENT_11))
                .underline()
                .child(label)
                .child(icons::icon(icons::ARROW_SQUARE_OUT_BOLD, 13.0, t::ACCENT_11))
                .on_release(cx.listener(move |_, _, _, cx| cx.open_url(&href))),
        )
        .child(ui::button("whats-new-done", ui::Tone::Primary, ui::Size::Small).child(tr(wn::DONE)).on_release(
            cx.listener(|this, _, _, cx| {
                close(this);
                cx.notify();
            }),
        ));
    let popup = crate::ui::sheet_dialog(div().flex().flex_col().w(px(card)).max_h(px(608.0)).overflow_hidden().rounded(px(t::radius_surface())))
        .text_color(rgb(t::TEXT))
        // The greeting stays put above the notes; a hairline shows once they scroll under it.
        .children(top.map(|h| {
            let under = scroll().offset().y < px(0.0);
            h.flex_none().px(px(PAD_X)).pb_3().border_b_1().border_color(if under { rgb(t::BORDER).into() } else { gpui::transparent_black() })
        }))
        .child(div().relative().flex().flex_col().flex_1().min_h_0().overflow_hidden().child(pad).children(crate::sticky::pinned("whats-new", &scroll(), PAD_X, PAD_X)).children(crate::ui::scrollbar_inset("whats-new-bar", &scroll(), t::radius_surface())))
        .child(foot);
    if UNSEEN.load(Ordering::Relaxed) && RETRIES.load(Ordering::Relaxed) < 3 {
        RETRIES.fetch_add(1, Ordering::Relaxed);
        cx.notify();
    } else if !UNSEEN.load(Ordering::Relaxed) {
        RETRIES.store(0, Ordering::Relaxed);
    }
    Some(crate::identity_prompts::backdrop("whats-new", popup))
}

pub fn open(st: &mut Shared, running: Option<&str>, seen: Option<&str>) -> Result<(), &'static str> {
    let (app, _) = crate::notices::releases().ok_or("changelog not loaded yet")?;
    let running = running.map(str::to_string).or_else(|| app.iter().find(|r| r.channel.is_none()).map(|r| r.version.clone())).ok_or("no releases")?;
    let beta = running.contains('-');
    let picked = wn::releases_to_show(&app, seen, &running, beta);
    if picked.releases.is_empty() && seen.is_none() {
        return Err("no line for that version");
    }
    st.whats_new = Some(Shown { releases: picked.releases, since: picked.since, capped: picked.capped, ahead: None, jump: seen.map(|s| (s.to_string(), running.clone())) });
    Ok(())
}

pub fn open_ahead(st: &mut Shared, running: &str, latest: Option<&str>, beta: bool) -> Result<(), &'static str> {
    let (_, server) = crate::notices::releases().ok_or("changelog not loaded yet")?;
    let latest = match latest {
        Some(l) => l.to_string(),
        None => server.iter().find(|r| r.channel.is_none()).map(|r| r.version.clone()).ok_or("no server releases")?,
    };
    let (releases, capped) = wn::releases_ahead(&server, running, &latest, beta);
    st.whats_new = Some(Shown {
        releases,
        since: None,
        capped,
        ahead: Some(Ahead { running: running.into(), latest, empty: tr(wn::NO_NOTES_YET).into() }),
        jump: None,
    });
    Ok(())
}

fn seen_path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("whats-new-seen"))
}

fn remember(version: &str) {
    if let Some(p) = seen_path() {
        let _ = p.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(p, version);
    }
}

pub(crate) fn seen() -> Option<String> {
    seen_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

static UNREAD: AtomicBool = AtomicBool::new(false);

pub fn unread() -> bool {
    UNREAD.load(Ordering::Relaxed)
}

pub fn unread_dot() -> gpui::Div {
    div().size(px(10.0)).rounded_full().bg(rgb(t::ACCENT_9))
}

pub fn at_launch(c: &Client) {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.load(Ordering::Relaxed) {
        return;
    }
    let running = env!("CARGO_PKG_VERSION");
    let seen = seen();
    if seen.as_deref() == Some(running) {
        DONE.store(true, Ordering::Relaxed);
        return;
    }
    if seen.is_none() && c.servers.is_empty() {
        remember(running);
        DONE.store(true, Ordering::Relaxed);
        return;
    }
    // Waits while the crash form is due or any report form is up, so it never covers one.
    if crate::crash::reopened() || c.shared.lock().expect("ui state").bug_report.is_some() {
        return;
    }
    crate::notices::load();
    let Some((app, _)) = crate::notices::releases() else { return };
    DONE.store(true, Ordering::Relaxed);
    let picked = wn::releases_to_show(&app, seen.as_deref(), running, running.contains('-'));
    if picked.releases.is_empty() && seen.is_none() {
        return;
    }
    c.shared.lock().expect("ui state").whats_new = Some(Shown { releases: picked.releases, since: picked.since, capped: picked.capped, ahead: None, jump: seen.map(|s| (s, running.to_string())) });
    remember(running);
}

pub fn open_from_menu(c: &Client) {
    let running = env!("CARGO_PKG_VERSION");
    let seen = seen().filter(|_| unread());
    let mut st = c.shared.lock().expect("ui state");
    if open(&mut st, Some(running), seen.as_deref()).or_else(|_| open(&mut st, None, None)).is_err() {
        crate::notices::load();
        crate::toasts::push(&mut st, crate::toasts::line("whats-new", tr("Couldn\u{2019}t load what\u{2019}s new. Try again in a moment."), crate::toasts::Tone::Bad, crate::now_ms()));
        return;
    }
    UNREAD.store(false, Ordering::Relaxed);
    remember(running);
}
