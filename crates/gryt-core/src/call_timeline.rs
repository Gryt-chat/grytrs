#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sample {
    pub socket_rtt_ms: Option<f64>,
    pub rtt_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub jitter_buffer_ms: Option<f64>,
    pub packets_lost: Option<f64>,
    pub bitrate_kbps: Option<f64>,
    pub estimated_round_trip_ms: Option<f64>,
    pub visible: bool,
    pub focused: bool,
}

pub const MAX_LINES: usize = 300;

fn rounded(v: f64) -> String {
    crate::js::number_to_string(crate::js::round(v))
}

fn ms(v: Option<f64>) -> String {
    v.map_or_else(|| "?".into(), |v| format!("{}ms", rounded(v)))
}

pub fn format_sample(secs: f64, now: &Sample, prev: Option<&Sample>) -> String {
    use crate::js::number_to_string as n;
    let lost = match (now.packets_lost, prev.and_then(|p| p.packets_lost)) {
        (None, _) => "?".to_string(),
        (Some(now), None) => n(now),
        (Some(now), Some(before)) => format!("+{}", n(now - before)),
    };
    [
        format!("+{}s", n(secs)),
        format!("socket {}", ms(now.socket_rtt_ms)),
        format!("rtt {} jitter {} buffer {}", ms(now.rtt_ms), ms(now.jitter_ms), ms(now.jitter_buffer_ms)),
        format!("lost {lost}"),
        format!("{}kbps", now.bitrate_kbps.map_or_else(|| "?".into(), rounded)),
        format!("est {}", ms(now.estimated_round_trip_ms)),
        format!("{}{}", if now.visible { "visible" } else { "hidden" }, if now.focused { " focused" } else { "" }),
    ]
    .join(" | ")
}

#[derive(Debug, Clone, Default)]
pub struct CallTimeline {
    lines: Vec<String>,
    started: f64,
    before: Option<Sample>,
}

impl CallTimeline {
    pub fn start(&mut self, now_ms: f64) {
        self.started = now_ms;
        self.before = None;
        self.lines = vec![format!("call started {}", crate::js::iso_string(now_ms as i64))];
    }

    pub fn record(&mut self, sample: Sample, now_ms: f64) {
        if self.started == 0.0 {
            return;
        }
        let secs = crate::js::round((now_ms - self.started) / 1000.0);
        self.lines.push(format_sample(secs, &sample, self.before.as_ref()));
        if self.lines.len() > MAX_LINES {
            let cut = self.lines.len() - (MAX_LINES - 1);
            self.lines.drain(1..cut);
        }
        self.before = Some(sample);
    }

    pub fn end(&mut self, now_ms: f64) {
        if self.started == 0.0 {
            return;
        }
        self.lines.push(format!("call ended after {}s", rounded((now_ms - self.started) / 1000.0)));
        self.started = 0.0;
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }
}
