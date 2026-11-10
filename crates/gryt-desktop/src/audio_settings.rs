//! `audioSettings.tsx`'s first two sections: the voice preset and the input
//! mode. Devices, the sliders and the switches under them come after.

use gpui::{div, prelude::*, px, rgb, AnyElement, Context, MouseButton};
use gryt_core::voice_preset::{self as vp, PresetInputs, Switches, VoicePreset};

use crate::user_settings::{container, group};
use crate::{icons, theme as t, ui, Client};

/// `PRESETS`: the label in the select and the line under the title.
fn labels(p: VoicePreset) -> (&'static str, &'static str) {
    match p {
        VoicePreset::Quality => ("Best quality \u{b7} about 36 ms", "Noise reduction and the compressor are on. Together they add about 36 ms before your voice is sent."),
        VoicePreset::LowLatency => ("Low latency \u{b7} no processing", "Noise reduction, auto gain and the compressor off, the gate at 0 and volume at 100%, so your microphone skips processing entirely. With voice activity your mic is always open; push to talk below keeps it closed until you hold the key."),
        VoicePreset::Esports => ("eSports \u{b7} lowest", "Everything off, push to talk, and your voice sent in 10 ms pieces. The lowest delay Gryt has."),
        VoicePreset::Custom => ("Custom", "Your own mix of the switches below. Pick a preset to set them all at once."),
    }
}

const INPUT_MODE_TEXT: &str = "Voice activity transmits whenever you speak above the noise gate. Push to talk only transmits while you hold a key, and hides the gate below.";

impl Client {
    /// eSports takes the input mode over, so push to talk is on while it is.
    fn push_to_talk_now(&self) -> bool {
        self.esports_mode || self.push_to_talk
    }

    fn preset_now(&self) -> VoicePreset {
        vp::preset_of(&PresetInputs {
            switches: Switches { rnnoise: self.rnnoise, auto_gain: self.effects[4] != 0.0, compressor: self.effects[6] != 0.0 },
            esports: self.esports_mode,
            noise_gate: self.effects[1],
            mic_volume: self.effects[0],
            push_to_talk: self.push_to_talk_now(),
        })
    }

    /// `choosePreset`: Custom is a state, not a choice, and leaving eSports puts the input mode back.
    fn choose_preset(&mut self, next: VoicePreset) {
        if next == VoicePreset::Custom || next == self.preset_now() {
            return;
        }
        if next == VoicePreset::Esports {
            self.esports_mode = true;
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

/// `Select`: a 44px field with the value and an up-down caret, and the list under it while open.
fn preset_select(c: &Client, current: VoicePreset, cx: &mut Context<Client>) -> AnyElement {
    let open = c.audio_select_open;
    let trigger = div()
        .id("voice-preset")
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px_4()
        .rounded(px(t::RADIUS_FIELD))
        .bg(rgb(t::SURFACE_RAISED))
        .border_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .text_size(px(t::TEXT_SM))
        .line_height(px(20.0))
        .child(ui::lift(labels(current).0))
        .child(icons::icon(icons::CARET_UP_DOWN, 16.0, t::MUTED))
        .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
            this.audio_select_open = !this.audio_select_open;
            cx.notify();
        }));
    // Custom is listed only while it's what you have.
    let options = [VoicePreset::Quality, VoicePreset::LowLatency, VoicePreset::Esports, VoicePreset::Custom]
        .into_iter()
        .filter(|p| *p != VoicePreset::Custom || current == VoicePreset::Custom);
    let list = open.then(|| {
        div()
            .absolute()
            .top(px(48.0))
            .left_0()
            .right_0()
            .flex()
            .flex_col()
            .p_1()
            .rounded(px(t::RADIUS_MD))
            .bg(rgb(t::SURFACE))
            .border_1()
            .border_color(rgb(t::BORDER))
            .shadow_lg()
            .children(options.map(|p| {
                let on = p == current;
                div()
                    .id(("voice-preset-option", p as usize))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .py_2()
                    .rounded(px(t::RADIUS_SM))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_RAISED)))
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .child(ui::lift(labels(p).0))
                    .children(on.then(|| icons::icon(icons::CHECK_BOLD, 14.0, t::TEXT)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        this.choose_preset(p);
                        this.audio_select_open = false;
                        cx.notify();
                    }))
            }))
    });
    div().relative().child(trigger).children(list).into_any_element()
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let preset = c.preset_now();
    let ptt = c.push_to_talk_now();
    let mode = |id: &'static str, label: &'static str, on: bool, to_ptt: bool, cx: &mut Context<Client>| {
        ui::tab(id, label, on).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
            // eSports holds push to talk, so choosing voice activity leaves it.
            if !to_ptt {
                this.esports_mode = false;
            }
            this.push_to_talk = to_ptt;
            cx.notify();
        }))
    };
    container()
        // A plain `h2`, 16px on a 24px line.
        .child(div().line_height(px(24.0)).child(ui::lift("Audio")))
        .child(group("Voice preset", labels(preset).1).child(preset_select(c, preset, cx)))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .child(group("Input mode", INPUT_MODE_TEXT).child(div().flex().child(
            ui::tab_list()
                .child(mode("input-voice-activity", "Voice activity", !ptt, false, cx))
                .child(mode("input-push-to-talk", "Push to talk", ptt, true, cx)),
        )))
        .child(div().h(px(1.0)).w_full().bg(rgb(t::BORDER)))
        .into_any_element()
}
