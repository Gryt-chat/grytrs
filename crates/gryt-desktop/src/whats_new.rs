use crate::{icons, theme as t, ui, Client, Shared};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};
use gryt_core::whats_new::{self as wn, Change, Release};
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
}

const ACCENT_A3: u32 = 0x968aff24;
const ACCENT_A5: u32 = 0x9083ff42;
const PAD_X: f32 = 22.0;
const AREA_H: f32 = 24.0;

struct Pinned {
    icon: &'static str,
    label: gpui::SharedString,
    ink: u32,
    icon_ink: u32,
    bg: u32,
    inset: f32,
}

thread_local! {
    static PINNED: std::cell::RefCell<Vec<Pinned>> = const { std::cell::RefCell::new(Vec::new()) };
    static SPANS: std::cell::RefCell<Vec<(f32, f32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn scroll() -> gpui::ScrollHandle {
    crate::tour::pane("whats-new")
}

// Draws a heading copy over the real one while pinned (`pinned_headings`); GPUI has no sticky.
fn area(group: gpui::Div, bg: u32, inset: f32, icon: &'static str, label: impl Into<gpui::SharedString>, (ink, icon_ink): (u32, u32), rows: gpui::Div) -> gpui::Div {
    let label = label.into();
    let n = PINNED.with(|p| {
        let mut p = p.borrow_mut();
        p.push(Pinned { icon, label: label.clone(), ink, icon_ink, bg, inset });
        p.len() - 1
    });
    let pane = scroll();
    let measure = gpui::canvas(
        move |b, _, _| {
            let top = f32::from(b.origin.y - pane.bounds().origin.y - pane.offset().y);
            SPANS.with(|s| {
                let mut s = s.borrow_mut();
                if s.len() <= n {
                    s.resize(n + 1, (0.0, 0.0));
                }
                s[n] = (top, top + f32::from(b.size.height));
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0();
    group.relative().child(measure).child(area_heading(icon, label, ink, icon_ink)).child(rows)
}

fn pinned_headings() -> Vec<AnyElement> {
    let scrolled = -f32::from(scroll().offset().y);
    PINNED.with(|p| {
        let spans = SPANS.with(|s| s.borrow().clone());
        p.borrow()
            .iter()
            .zip(spans)
            .filter_map(|(a, (top, bottom))| {
                let natural = top + a.inset;
                if natural >= scrolled || bottom <= scrolled {
                    return None;
                }
                let y = scrolled.min(bottom - AREA_H) - scrolled;
                Some(
                    area_heading(a.icon, a.label.clone(), a.ink, a.icon_ink)
                        .absolute()
                        .left(px(PAD_X))
                        .right(px(PAD_X))
                        .top(px(y))
                        .bg(rgb(a.bg))
                        .into_any_element(),
                )
            })
            .collect()
    })
}

fn logo() -> Arc<gpui::Image> {
    static LOGO: OnceLock<Arc<gpui::Image>> = OnceLock::new();
    LOGO.get_or_init(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, include_bytes!("../assets/logo.svg").to_vec())))
        .clone()
}

fn area_icon(area: &str) -> &'static str {
    match area {
        "voice" => icons::MICROPHONE_FILL,
        "chat" => icons::CHAT_TEARDROP_TEXT_FILL,
        "notifications" => icons::BELL_SIMPLE_FILL,
        "servers" => icons::HARD_DRIVES_FILL,
        "settings" => icons::GEAR_FILL,
        "phone" => icons::DEVICE_MOBILE_FILL,
        "self-hosting" => icons::HOUSE_LINE_FILL,
        _ => icons::DOTS_THREE_CIRCLE_FILL,
    }
}

fn chip_column(changes: &[Change]) -> f32 {
    changes
        .iter()
        .map(|c| match c.kind.as_str() {
            "new" => 30.0,
            "fixed" => 32.0,
            "changed" | "security" => 54.0,
            other => other.chars().count() as f32 * 7.0,
        })
        .fold(0.0, f32::max)
        + 26.0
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

fn rows(changes: &[Change], column: f32, line: u32) -> gpui::Div {
    div().flex().flex_col().children(wn::ordered(changes).into_iter().map(move |c| {
        div()
            .flex()
            .items_start()
            .gap(px(14.0))
            .py(px(11.0))
            .border_t_1()
            .border_color(rgb(line))
            .child(div().flex_none().w(px(column)).flex().child(chip(&c.kind).w_full()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(text_14(c.text.clone()))
                    .children(c.thanks.clone().map(|th| text_14(th).mt(px(6.0)).italic().font_family(t::font_body_italic()).text_color(rgb(t::NEUTRAL_11)))),
            )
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
    let text = format!("{line} {}", wn::READ_POST);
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

fn release_body(r: &Release, cx: &mut Context<Client>) -> gpui::Div {
    let changes = r.changes.clone().unwrap_or_default();
    if changes.is_empty() {
        return div().text_size(px(14.4)).line_height(px(14.4 * 1.52))
            .mt_4()
            .pt(px(11.0))
            .border_t_1()
            .border_color(rgb(t::BORDER))
            .child(line_with_post(&r.version, &r.line, r.post.as_deref()));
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
                t::DANGER_2,
                12.0,
                icons::SHIELD_CHECK_FILL,
                wn::SECURITY,
                (t::DANGER_11, t::DANGER_11),
                rows(&security, column, t::DANGER_6),
            ),
        );
    }
    if groups.len() == 1 && groups[0].area.is_empty() {
        body = body.child(rows(&groups[0].changes, column, t::BORDER).mt(px(12.0)));
    } else {
        for g in groups {
            body = body.child(area(div().mt(px(18.0)), t::SURFACE, 0.0, area_icon(&g.area), g.label, (t::MUTED, t::ACCENT_11), rows(&g.changes, column, t::BORDER)));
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
        let mut li = div().child(div().text_size(px(13.44)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(name.to_string()));
        if let Some(lead) = lead {
            li = li.child(small(lead));
        }
        if !cmd.is_empty() {
            li = li.child(command(cmd));
        }
        if let Some(code) = after {
            li = li.child(
                div()
                    .mt_1()
                    .flex()
                    .text_size(px(13.44))
                    .text_color(rgb(t::MUTED))
                    .child(div().font_family(t::font_mono()).text_size(px(12.8)).child(code.to_string()))
                    .child(wn::SHOWS_THE_NAME),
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
        .child(area_heading(icons::ARROWS_CLOCKWISE_FILL, wn::HOW_TO_UPDATE, t::TEXT, t::ACCENT_11))
        .child(text_14(if hosted_here { wn::HOSTED_HERE } else { wn::DEPENDS }).mt(px(10.0)))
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

fn head(title: String, meta: String) -> gpui::Div {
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
                .child(div().mt(px(3.0)).font_family(t::font_mono()).text_size(px(11.52)).text_color(rgb(t::MUTED)).child(meta)),
        )
}

fn picture(releases: &[Release]) -> Option<AnyElement> {
    let url = releases.iter().find_map(|r| r.image.clone().filter(|u| u.starts_with("https://gryt.chat/")))?;
    let image = crate::images::cache().get(&url)?;
    Some(
        div()
            .mt_4()
            .w_full()
            .h(px((460.0 - PAD_X * 2.0) * 9.0 / 16.0))
            .overflow_hidden()
            .rounded(px(12.0))
            .border_1()
            .border_color(rgba(t::NEUTRAL_A4))
            .bg(rgb(t::NEUTRAL_3))
            .child(gpui::img(image).size_full().object_fit(gpui::ObjectFit::Cover))
            .into_any_element(),
    )
}

fn close(c: &Client) {
    c.shared.lock().expect("ui state").whats_new = None;
}

pub fn dialog(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shown = view.whats_new.clone()?;
    crate::confirm_dialog::escape_closes(cx, |c, _, _| close(c));
    let newest = shown.releases.first().cloned().unwrap_or_default();
    let several = shown.releases.len() > 1 || shown.ahead.is_some();
    PINNED.with(|p| p.borrow_mut().clear());
    let mut pad = div().id("whats-new-pad").flex_1().min_h_0().track_scroll(&scroll()).overflow_y_scroll().px(px(PAD_X)).pb_1().flex().flex_col();
    match &shown.ahead {
        Some(ahead) => {
            let count = shown.releases.len();
            pad = pad.child(head(wn::server_runs(&ahead.running), wn::ahead_line(count, shown.capped, &ahead.latest)));
            if count == 0 {
                pad = pad.child(text_14(ahead.empty.clone()).mt_4().pt(px(11.0)).border_t_1().border_color(rgb(t::BORDER)));
            } else {
                pad = pad.child(text_14(wn::ahead_lead(&ahead.latest)).mt_4()).child(
                    div()
                        .mt(px(20.0))
                        .child(area_heading(icons::CLOUD_ARROW_DOWN_FILL, wn::NOT_YET, t::MUTED, t::ACCENT_11))
                        .child(release_list(&shown.releases, cx)),
                );
            }
            pad = pad.child(update_steps(crate::embedded_server::hosted_at(&view.host).is_some()));
        }
        None => {
            pad = pad
                .child(head(wn::greeting(several, shown.since.as_deref()), wn::meta(&shown.releases, several, shown.capped)))
                .children(picture(&shown.releases));
            pad = if several { pad.child(release_list(&shown.releases, cx)) } else { pad.child(release_body(&newest, cx)) };
        }
    }
    let (href, label) = wn::foot_link(several, &newest.version, shown.ahead.as_ref().map(|_| wn::SERVER_CHANGELOG));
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
        .bg(rgb(t::SURFACE_RAISED))
        .child(
            div()
                .id("whats-new-link")
                .cursor_pointer()
                .text_size(px(13.44))
                .text_color(rgb(t::ACCENT))
                .underline()
                .child(label)
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.open_url(&href))),
        )
        .child(ui::button("whats-new-done", ui::Tone::Primary, ui::Size::Small).child(wn::DONE).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                close(this);
                cx.notify();
            }),
        ));
    let popup = div()
        .flex()
        .flex_col()
        .w(px(460.0))
        .max_h(px(608.0))
        .overflow_hidden()
        .rounded(px(t::radius_surface()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .text_color(rgb(t::TEXT))
        .child(div().relative().flex().flex_col().flex_1().min_h_0().overflow_hidden().child(pad).children(pinned_headings()))
        .child(foot);
    Some(crate::identity_prompts::backdrop("whats-new", popup))
}

pub fn open(st: &mut Shared, running: Option<&str>, seen: Option<&str>) -> Result<(), &'static str> {
    let (app, _) = crate::notices::releases().ok_or("changelog not loaded yet")?;
    let running = running.map(str::to_string).or_else(|| app.iter().find(|r| r.channel.is_none()).map(|r| r.version.clone())).ok_or("no releases")?;
    let beta = running.contains('-');
    let picked = wn::releases_to_show(&app, seen, &running, beta);
    if picked.releases.is_empty() {
        return Err("no line for that version");
    }
    st.whats_new = Some(Shown { releases: picked.releases, since: picked.since, capped: picked.capped, ahead: None });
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
        ahead: Some(Ahead { running: running.into(), latest, empty: wn::NO_NOTES_YET.into() }),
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

pub fn at_launch(c: &Client) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::Relaxed;
    if DONE.load(Relaxed) {
        return;
    }
    let running = env!("CARGO_PKG_VERSION");
    let seen = seen_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if seen.as_deref() == Some(running) {
        DONE.store(true, Relaxed);
        return;
    }
    if seen.is_none() && c.servers.is_empty() {
        remember(running);
        DONE.store(true, Relaxed);
        return;
    }
    crate::notices::load();
    let Some((app, _)) = crate::notices::releases() else { return };
    DONE.store(true, Relaxed);
    let picked = wn::releases_to_show(&app, seen.as_deref(), running, running.contains('-'));
    if picked.releases.is_empty() {
        return;
    }
    c.shared.lock().expect("ui state").whats_new = Some(Shown { releases: picked.releases, since: picked.since, capped: picked.capped, ahead: None });
    remember(running);
}
