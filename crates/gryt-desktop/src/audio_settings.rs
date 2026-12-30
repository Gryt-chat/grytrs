use gryt_core::trf;
use gryt_core::lang::{Msg, msg};
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::ui::Release;
use gryt_core::lang::tr;
use crate::theme::{rgb};
use gryt_core::voice_preset::{self as vp, PresetInputs, Switches, VoicePreset};

use crate::user_settings::{container, group, group_with, toggle_with};
use crate::{icons, noise_model, theme as t, ui, Client};

fn labels(p: VoicePreset) -> (&'static str, &'static str) {
    match p {
        VoicePreset::Quality if noise_model::state() != noise_model::State::Ready => {
            (tr("Best quality"), tr("Auto gain and the compressor are on. So is noise suppression, once you've installed it below."))
        }
        VoicePreset::Quality => (tr("Best quality \u{b7} about 40 ms"), tr("Noise suppression, auto gain and the compressor are on. Noise suppression adds about 40 ms before your voice is sent.")),
        VoicePreset::LowLatency => (tr("Low latency \u{b7} no processing"), tr("Noise suppression, auto gain and the compressor off, the gate at 0 and volume at 100%, so your microphone skips processing entirely. With voice activity your mic is always open; push to talk below keeps it closed until you hold the key.")),
        VoicePreset::Esports => (tr("eSports \u{b7} lowest"), tr("Everything off, push to talk, and your voice sent in 10 ms pieces. The lowest delay Gryt has.")),
        VoicePreset::Custom => (tr("Custom"), tr("Your own mix of the switches below. Pick a preset to set them all at once.")),
    }
}

const NOISE: Msg = msg("Noise suppression");
const NOISE_TEXT: Msg = msg("Removes background noise before your voice is sent. It adds about 40 ms.");
const INPUT_MODE_TEXT: Msg = msg("Voice activity transmits whenever you speak above the noise gate. Push to talk only transmits while you hold a key, and hides the gate below.");

impl Client {
    pub(crate) fn denoising(&self) -> bool {
        self.rnnoise && !self.esports_mode && noise_model::state() == noise_model::State::Ready
    }

    pub(crate) fn push_to_talk_now(&self) -> bool {
        self.esports_mode || self.push_to_talk
    }

    fn preset_now(&self) -> VoicePreset {
        vp::preset_of(&PresetInputs {
            switches: Switches { rnnoise: self.rnnoise, auto_gain: self.audio.auto_gain, compressor: self.audio.compressor },
            esports: self.esports_mode,
            noise_gate: self.audio.noise_gate,
            mic_volume: self.audio.volume,
            push_to_talk: self.push_to_talk_now(),
        })
    }

    fn choose_preset(&mut self, next: VoicePreset) {
        if next == VoicePreset::Custom || next == self.preset_now() {
            return;
        }
        if next == VoicePreset::Esports {
            self.esports_mode = true;
            self.apply_audio();
            return;
        }
        self.esports_mode = false;
        let s = if next == VoicePreset::Quality { vp::QUALITY } else { vp::LOW_LATENCY };
        self.rnnoise = s.rnnoise;
        self.set_effect(4, if s.auto_gain { 1.0 } else { 0.0 });
        self.set_effect(6, if s.compressor { 1.0 } else { 0.0 });
        if next == VoicePreset::LowLatency {
            self.set_effect(1, vp::LOW_LATENCY_GATE);
            self.set_effect(0, vp::LOW_LATENCY_VOLUME);
        }
    }
}

fn preset_select(c: &Client, current: VoicePreset, cx: &mut Context<Client>) -> AnyElement {
    let open = c.audio_select_open;
    let trigger = div()
        .id("voice-preset")
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .child(ui::lift(labels(current).0))
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
            this.audio_select_open = !this.audio_select_open;
            if this.audio_select_open {
                ui::menu_pressed(e.position);
            }
            cx.notify();
        }));
    let options = [VoicePreset::Quality, VoicePreset::LowLatency, VoicePreset::Esports, VoicePreset::Custom]
        .into_iter()
        .filter(|p| *p != VoicePreset::Custom || current == VoicePreset::Custom);
    let rows = options.clone().count();
    let list = open.then(|| {
        div()
            .flex()
            .flex_col()
            .children(options.map(|p| {
                let on = p == current;
                div()
                    .id(("voice-preset-option", p as usize))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .child(ui::lift(labels(p).0))
                    .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_pick(cx.listener(move |this, _, _, cx| {
                        this.choose_preset(p);
                        this.audio_select_open = false;
                        cx.notify();
                    }))
            }))
    });
    div().relative().child(trigger).children(list.map(|l| gpui::deferred(crate::select::dropdown("voice-preset", rows, None, l)).with_priority(1))).into_any_element()
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let preset = c.preset_now();
    let ptt = c.push_to_talk_now();
    let a = c.audio;
    let vp_max = gryt_core::voice_effects::MAX_VOLUME_PERCENT as u32;
    let mode = |id: &'static str, label: &'static str, on: bool, to_ptt: bool, cx: &mut Context<Client>| {
        ui::tab(id, label, on).on_release(cx.listener(move |this, _, _, cx| {
            if !to_ptt && this.esports_mode {
                this.esports_mode = false;
                this.apply_audio();
            }
            this.push_to_talk = to_ptt;
            cx.notify();
        }))
    };
    container()
        .child(crate::user_settings::plain_heading(msg("Audio")))
        .child(group(msg("Voice preset").english(), labels(preset).1).child(preset_select(c, preset, cx)))
        .child(rule())
        .child(group(msg("Input mode").english(), tr(INPUT_MODE_TEXT)).child(div().flex().child(
            ui::tab_list()
                .child(mode("input-voice-activity", tr("Voice activity"), !ptt, false, cx))
                .child(mode("input-push-to-talk", tr("Push to talk"), ptt, true, cx)),
        )))
        .child(rule())
        .child(section(tr("Devices")))
        .child(device_block(c, crate::call_devices::Menu::Mic, cx))
        .child(device_block(c, crate::call_devices::Menu::Speaker, cx))
        .when(cfg!(windows), |d| {
            d.child(crate::user_settings::toggle(
                "exclusive-audio",
                msg("Exclusive output"),
                tr("During calls, Gryt keeps the output you picked above to itself. Delay can drop from 10 ms to 3 ms. Pick your headset's chat output and leave game sound on another. A system default is never taken."),
                crate::prefs::EXCLUSIVE_AUDIO.load(std::sync::atomic::Ordering::Relaxed),
                |c, on| {
                    crate::prefs::set(&crate::prefs::EXCLUSIVE_AUDIO, on);
                    c.engine.send(&format!("exclusive {}", crate::prefs::exclusive_mask()));
                },
                cx,
            ))
            .child(crate::user_settings::toggle(
                "exclusive-mic",
                msg("Exclusive mic"),
                tr("During calls, no other app can use the mic you picked above, so game voice chat won't hear you. Leave it off if you also talk in game. A system default is never taken."),
                crate::prefs::EXCLUSIVE_MIC.load(std::sync::atomic::Ordering::Relaxed),
                |c, on| {
                    crate::prefs::set(&crate::prefs::EXCLUSIVE_MIC, on);
                    c.engine.send(&format!("exclusive {}", crate::prefs::exclusive_mask()));
                },
                cx,
            ))
        })
        .child(rule())
        .child(section(tr("Input")))
        .child(slider_setting(
            "mic-volume",
            (msg("Microphone volume"), trf!("Microphone volume: {percent}%", percent = a.volume.round())),
            tr("Your microphone input level (100% = unchanged, 200% = 2x boost). At 100%, with no processing and no gate, your microphone skips processing entirely."),
            (a.volume.round() as u32, 0, vp_max, 1),
            |c, v| c.set_effect(0, v as f64),
            cx,
        ))
        .when_some(spectrum_box(c), |d, b| d.child(b))
        .when(!ptt, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_size(px(t::TEXT_BASE))
                    .line_height(px(24.0))
                    .child(medium(trf!("Noise gate: {percent}%", percent = a.noise_gate.round())))
                    .child(muted(tr("Audio below this level will be muted. The indicator shows your raw microphone input level.")))
                    .child(gate_meter(c, a.noise_gate as f32, cx))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .mt_2()
                            .child(medium(trf!("Release: {ms} ms", ms = a.noise_gate_release_ms.round())))
                            .child(muted(tr("How long the gate stays open after your voice drops below the threshold.")))
                            .child(crate::display::slider("gate-release", a.noise_gate_release_ms.round() as u32, 0, 1000, 10, |c, v| c.set_effect(2, v as f64), cx)),
                    ),
            )
        })
        .child(crate::user_settings::toggle(
            "test-mic",
            gryt_core::audio_levels::TEST_MIC,
            tr(gryt_core::audio_levels::TEST_MIC_TEXT),
            c.test_mic,
            |c, on| c.test_mic = on,
            cx,
        ))
        .child(rule())
        .child(section(tr("Voice Processing")))
        .child(div().text_size(px(t::TEXT_BASE)).line_height(px(24.0)).text_color(rgb(t::MUTED)).child(ui::lift(
            tr("While any of these is on, a limiter also runs to catch loud peaks."),
        )))
        .child(if noise_model::state() != noise_model::State::Ready {
            group(NOISE, tr(NOISE_TEXT)).child(noise_model::setting(cx))
        } else {
            toggle_with(
                "noise-suppression",
                NOISE,
                tr(NOISE_TEXT),
                c.rnnoise,
                c.rnnoise.then_some(tr("Noise suppression is on \u{2014} background noise will be filtered")),
                |c, on| {
                    c.rnnoise = on;
                    c.apply_audio();
                },
                cx,
            )
        })
        .child(toggle_with(
            "auto-gain",
            msg("Auto gain"),
            tr("Brings your microphone to a target volume. Quiet speech is boosted, loud speech is reduced. No delay of its own."),
            a.auto_gain,
            a.auto_gain.then_some(tr("Auto gain is active \u{2014} your voice will be normalized to the target level")),
            |c, on| c.set_effect(4, if on { 1.0 } else { 0.0 }),
            cx,
        ))
        .when(a.auto_gain, |d| {
            d.child(slider_setting(
                "agc-target",
                (msg("Target level"), trf!("Target level: {db} dB", db = a.auto_gain_target_db.round())),
                tr("The volume your voice is brought to. Lower is quieter, higher is louder."),
                ((a.auto_gain_target_db.round() + 30.0) as u32, 0, 25, 1),
                |c, v| c.set_effect(5, v as f64 - 30.0),
                cx,
            ))
        })
        .child(toggle_with(
            "compressor",
            msg("Compressor"),
            tr("Narrows the gap between your quietest and loudest, so your level stays steadier. Runs after auto gain."),
            a.compressor,
            a.compressor.then_some(tr("Compressor is active \u{2014} dynamic peaks will be tamed")),
            |c, on| c.set_effect(6, if on { 1.0 } else { 0.0 }),
            cx,
        ))
        .when(a.compressor, |d| {
            d.child(slider_setting(
                "compressor-amount",
                (msg("Compression amount"), trf!("Compression amount: {percent}%", percent = a.compressor_amount.round())),
                tr("How aggressively to compress. Low = subtle leveling, high = heavy squash."),
                (a.compressor_amount.round() as u32, 0, 100, 1),
                |c, v| c.set_effect(7, v as f64),
                cx,
            ))
        })
        .child(crate::user_settings::toggle(
            "mic-silent-warning",
            gryt_core::mic_silence::SETTING_TITLE,
            tr(gryt_core::mic_silence::SETTING_TEXT),
            !crate::prefs::MIC_SILENT_DISMISSED.load(std::sync::atomic::Ordering::Relaxed),
            |_, on| crate::prefs::set(&crate::prefs::MIC_SILENT_DISMISSED, !on),
            cx,
        ))
        .child(rule())
        .child(section(tr("Output")))
        .child(slider_setting(
            "output-volume",
            (msg("Output volume"), trf!("Output volume: {percent}%", percent = (c.output_gain * 100.0).round())),
            tr("Volume of all incoming audio (100% = unchanged, 200% = 2x boost)"),
            ((c.output_gain * 100.0).round() as u32, 0, vp_max, 1),
            |c, v| c.set_output(v as f32 / 100.0),
            cx,
        ))
        .into_any_element()
}

fn device_block(c: &Client, menu: crate::call_devices::Menu, cx: &mut Context<Client>) -> AnyElement {
    use crate::call_devices::Menu;
    use gryt_core::call_devices as cd;
    let view = c.shared.lock().expect("ui state");
    let (title, placeholder, id, options, current, os_default): (&str, &str, &'static str, Vec<(String, Option<String>)>, Option<String>, Option<String>) = match menu {
        Menu::Mic => (
            tr("Microphone"),
            tr("Select microphone device"),
            "audio-mic",
            cd::device_options(&view.mic_devices),
            Some(cd::chosen(&view.mic_name).to_string()),
            view.os_mic.clone(),
        ),
        Menu::Speaker => (
            tr("Speaker"),
            tr("Select output device"),
            "audio-speaker",
            cd::device_options(&view.speaker_devices),
            Some(cd::chosen(&view.speaker_name).to_string()),
            view.os_speaker.clone(),
        ),
        Menu::Camera => return div().into_any_element(),
    };
    drop(view);
    let open = c.audio_device_open == Some(menu);
    let trigger = div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::radius_field()))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .child(match &current {
            Some(name) => div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.clone()),
            None => div().text_color(rgb(t::MUTED)).child(placeholder),
        })
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
            this.audio_device_open = if this.audio_device_open == Some(menu) { None } else { Some(menu) };
            if this.audio_device_open.is_some() {
                ui::menu_pressed(e.position);
            }
            cx.notify();
        }));
    let rows = options.len();
    let list = open.then(|| {
        div()
            .flex()
            .flex_col()
            .children(options.into_iter().enumerate().map(|(ix, (label, value))| {
                let on = current.as_deref() == Some(label.as_str());
                let system = value.is_some() && value == os_default;
                div()
                    .id((id, ix))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::radius_sm()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .child(div().min_w(px(0.0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                    .child(div().flex().items_center().gap_2().children(system.then(crate::call_devices::default_pill)).children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT))))
                    .on_pick(cx.listener(move |this, _, _, cx| {
                        match menu {
                            Menu::Mic => this.choose_mic(value.clone().unwrap_or_default()),
                            Menu::Speaker => this.choose_speaker(value.clone()),
                            Menu::Camera => {}
                        }
                        this.audio_device_open = None;
                        cx.notify();
                    }))
            }))
    });
    let refresh = ui::icon_button(("audio-refresh", menu as usize), ui::Tone::Neutral, ui::Size::XSmall)
        .aria_label(tr("Refresh devices"))
        .child(icons::icon(icons::ARROWS_CLOCKWISE_FILL, 12.0, t::TEXT))
        .on_release(cx.listener(|this, _, _, cx| {
            this.ask_devices();
            cx.notify();
        }));
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(div().flex().items_center().justify_between().child(medium(title.to_string())).child(refresh))
        .child(div().relative().child(trigger).children(list.map(|l| gpui::deferred(crate::select::dropdown(id, rows, None, l)).with_priority(1))))
        .into_any_element()
}

fn gate_meter(c: &Client, threshold: f32, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::audio_levels as al;
    let view = c.shared.lock().expect("ui state");
    let (level, shown) = (view.gate_level, view.meter_shown);
    let processed = al::percent(view.mic_db);
    drop(view);
    let slider = crate::display::slider("noise-gate", threshold.round() as u32, 0, 100, 1, |c, v| c.set_effect(1, v as f64), cx);
    let Some(raw) = level else {
        return slider;
    };
    let live = raw > threshold;
    let (shown, moving) = crate::display::follow("gate-meter", 0, f64::from(shown), gryt_core::spring::LEVEL);
    let f = (shown as f32 / 100.0).clamp(0.0, 1.0);
    let meter = div()
        .relative()
        .child(crate::display::keep_drawing(moving).absolute())
        .child(
            div()
                .absolute()
                .left_0()
                .top(px(7.0))
                .h(px(8.0))
                .w(gpui::relative(f))
                .rounded(px(4.0))
                .bg(if live { crate::theme::rgba((t::SUCCESS_9 << 8) | 0x1a) } else { crate::theme::rgba(t::NEUTRAL_A4) }),
        )
        .child(slider)
        .child(
            div()
                .absolute()
                .top(px(1.0))
                .left(gpui::relative(f))
                .ml(px(-1.5))
                .w(px(3.0))
                .h(px(20.0))
                .rounded(px(2.0))
                .bg(rgb(if live { t::SUCCESS_9 } else { t::NEUTRAL_9 })),
        );
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(meter)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(muted_owned(al::readout(raw, processed)))
                .child(medium(al::gate_label(al::gate(raw, threshold)).to_string())),
        )
        .into_any_element()
}

fn spectrum_box(c: &Client) -> Option<AnyElement> {
    let view = c.shared.lock().expect("ui state");
    let (bins, level) = (view.mic_spectrum.clone(), view.gate_level);
    drop(view);
    if bins.is_empty() {
        return None;
    }
    let live = level.is_some_and(|l| l.round() > c.audio.noise_gate as f32);
    let mut moving = false;
    let bars: Vec<_> = bins.iter().take(32).enumerate().map(|(i, &v)| {
        let (v, m) = crate::display::follow("mic-spectrum", i, f64::from(v), gryt_core::spring::LEVEL);
        moving |= m;
        div()
            .w(px(3.0))
            .h(px((v as f32 / 255.0 * 40.0).max(2.0)))
            .mr(px(1.0))
            .rounded(px(1.0))
            .bg(rgb(if live { t::SUCCESS_9 } else { t::NEUTRAL_9 }))
    }).collect();
    let status = if c.test_mic { tr("Status: Active | Playback on") } else { tr("Status: Active") };
    let frame = div()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(48.0))
        .p(px(4.0))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .rounded(px(4.0))
        .bg(rgb(t::NEUTRAL_3))
        .child(div().flex().items_end().h(px(40.0)).p(px(4.0)).children(bars))
        .child(crate::display::keep_drawing(moving).absolute());
    Some(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(t::TEXT_BASE))
            .line_height(px(24.0))
            .child(medium(tr("Audio Levels").into()))
            .child(div().flex().flex_col().gap_1().child(muted(tr("Audio Spectrum (Raw Input)"))).child(frame))
            .child(muted(status))
            .into_any_element(),
    )
}

fn muted_owned(text: String) -> gpui::Div {
    div().text_color(rgb(t::MUTED)).child(ui::lift(text))
}

fn medium(text: String) -> gpui::Div {
    div().font_family(t::font_body_medium()).font_weight(gpui::FontWeight::MEDIUM).child(ui::lift(text))
}

fn muted(text: &'static str) -> gpui::Div {
    div().text_color(rgb(t::MUTED)).child(ui::lift(text))
}

fn rule() -> gpui::Div {
    div().h(px(1.0)).w_full().bg(rgb(t::BORDER))
}

fn section(label: &'static str) -> gpui::Div {
    div()
        .text_size(px(t::TEXT_BASE))
        .line_height(px(24.0))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(rgb(t::MUTED))
        .child(ui::lift(label))
}

fn slider_setting(
    id: &'static str,
    (title, text): (Msg, String),
    description: &'static str,
    (value, min, max, step): (u32, u32, u32, u32),
    set: impl Fn(&mut Client, u32) + Clone + 'static,
    cx: &mut Context<Client>,
) -> gpui::Div {
    group_with(title, text, description).child(crate::display::slider(id, value, min, max, step, set, cx))
}
