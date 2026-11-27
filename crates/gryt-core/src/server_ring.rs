//! `ServerStatusRing.tsx`: the sweep drawn around a rail icon while its server
//! is connecting or reconnecting. Coordinates are the TSX's 48x48 viewBox.

/// What the connect loop knows about a server, for the rail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    Connecting,
    Up,
    Reconnecting,
    /// Stopped retrying; `useSockets` calls this "disconnected".
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    None,
    Starting,
    Connecting,
    Reconnecting,
}

/// `ringStateOf`, less `settling`: Gryt sets a status in the same effect that adds the
/// socket, and so does the port, so there is never a frame without one.
pub fn ring(link: Link, starting: bool) -> Ring {
    match link {
        _ if starting => Ring::Starting,
        Link::Connecting => Ring::Connecting,
        Link::Reconnecting => Ring::Reconnecting,
        Link::Up | Link::Down => Ring::None,
    }
}

/// `gryt-ring-sweep`: one lap of the dash every 1.6s.
pub const SWEEP_MS: i64 = 1_600;
/// The dash's share of the ring, out of `pathLength` 100.
pub const SWEEP_DASH: f32 = 22.0;
pub const STROKE: f32 = 2.5;
pub const VIEWBOX: f32 = 48.0;

const X: f32 = 2.0;
const SIDE: f32 = 44.0;
const R: f32 = 13.0;

fn perimeter() -> f32 {
    4.0 * (SIDE - 2.0 * R) + 2.0 * std::f32::consts::PI * R
}

/// A point `s` along the rect's outline, starting where SVG starts a rounded
/// rect: the top edge at `x + rx`, going clockwise.
fn point_at(s: f32) -> (f32, f32) {
    let straight = SIDE - 2.0 * R;
    let corner = std::f32::consts::FRAC_PI_2 * R;
    let mut s = s.rem_euclid(perimeter());
    let (l, t, r, b) = (X, X, X + SIDE, X + SIDE);
    let corners = [(r - R, t + R, -90.0f32), (r - R, b - R, 0.0), (l + R, b - R, 90.0), (l + R, t + R, 180.0)];
    let edges = [((l + R, t), (1.0, 0.0)), ((r, t + R), (0.0, 1.0)), ((r - R, b), (-1.0, 0.0)), ((l, b - R), (0.0, -1.0))];
    for i in 0..4 {
        if s <= straight {
            let ((x, y), (dx, dy)) = edges[i];
            return (x + dx * s, y + dy * s);
        }
        s -= straight;
        if s <= corner {
            let (cx, cy, start) = corners[i];
            let a = (start + (s / corner) * 90.0).to_radians();
            return (cx + R * a.cos(), cy + R * a.sin());
        }
        s -= corner;
    }
    (l + R, t)
}

/// The dash at `elapsed_ms` into the sweep, as a polyline in viewBox units.
pub fn sweep(elapsed_ms: i64) -> Vec<(f32, f32)> {
    let total = perimeter();
    let start = (elapsed_ms.rem_euclid(SWEEP_MS) as f32 / SWEEP_MS as f32) * total;
    let len = SWEEP_DASH / 100.0 * total;
    const STEPS: usize = 24;
    (0..=STEPS).map(|i| point_at(start + len * i as f32 / STEPS as f32)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_on_the_top_edge() {
        assert_eq!(point_at(0.0), (15.0, 2.0));
        let quarter = point_at(perimeter() * 0.25);
        assert!((quarter.0 - 46.0).abs() < 0.01, "{quarter:?}");
    }

    #[test]
    fn dash_is_a_fifth_of_the_ring() {
        let pts = sweep(0);
        assert_eq!(pts.first().copied(), Some((15.0, 2.0)));
        let walked: f32 = pts.windows(2).map(|w| ((w[1].0 - w[0].0).powi(2) + (w[1].1 - w[0].1).powi(2)).sqrt()).sum();
        assert!((walked - 0.22 * perimeter()).abs() < 0.5, "{walked}");
    }

    #[test]
    fn only_working_states_ring() {
        assert_eq!(ring(Link::Up, false), Ring::None);
        assert_eq!(ring(Link::Down, false), Ring::None);
        assert_eq!(ring(Link::Reconnecting, false), Ring::Reconnecting);
        assert_eq!(ring(Link::Down, true), Ring::Starting);
        assert_eq!(ring(Link::Reconnecting, true), Ring::Starting);
    }
}
