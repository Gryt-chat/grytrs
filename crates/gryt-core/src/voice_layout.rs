#![allow(dead_code)]

pub const GRID_GAP: f32 = 12.0;
pub const GRID_PADDING: f32 = 16.0;

pub const MIN_TILE_WIDTH: f32 = 140.0;

pub const MIN_TILE_ASPECT: f32 = 3.0 / 4.0;
pub const MAX_TILE_ASPECT: f32 = 16.0 / 9.0;

pub const WIDE_LAYOUT_MIN_ASPECT: f32 = 1.0;

pub const MIN_READABLE_TILE_HEIGHT: f32 = 110.0;

pub const SPEAKING_RING: f32 = 2.5;

pub fn tile_radius(height: f32) -> f32 {
    if height >= 400.0 {
        24.0
    } else if height >= 150.0 {
        16.0
    } else {
        12.0
    }
}

pub fn avatar_size_for_height(height: f32) -> f32 {
    if height >= 450.0 {
        96.0
    } else if height >= 170.0 {
        72.0
    } else if height >= 110.0 {
        48.0
    } else {
        36.0
    }
}

pub fn distribute_rows(count: usize, columns: usize) -> Vec<usize> {
    if count == 0 || columns == 0 {
        return Vec::new();
    }
    let rows = count.div_ceil(columns);
    let base = count / rows;
    let with_extra = count % rows;
    (0..rows)
        .map(|i| if i >= rows - with_extra { base + 1 } else { base })
        .collect()
}

pub fn fit_tile(cell_width: f32, cell_height: f32) -> (f32, f32) {
    if cell_width <= 0.0 || cell_height <= 0.0 {
        return (0.0, 0.0);
    }
    let aspect = (cell_width / cell_height).clamp(MIN_TILE_ASPECT, MAX_TILE_ASPECT);
    let height = cell_height.min(cell_width / aspect);
    (height * aspect, height)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridRow {
    pub count: usize,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GridLayout {
    pub rows: Vec<GridRow>,
    pub tile_height: f32,
}

fn row_cell_width(width: f32, count: usize) -> f32 {
    (width - (count as f32 - 1.0) * GRID_GAP) / count as f32
}

fn narrow_layout(width: f32, height: f32, count: usize) -> GridLayout {
    let mut best: Option<GridLayout> = None;
    let mut best_area = 0.0f32;

    for cols in 1..=count {
        let per_row = distribute_rows(count, cols);
        let cell_h = (height - (per_row.len() as f32 - 1.0) * GRID_GAP) / per_row.len() as f32;
        if cell_h <= 0.0 {
            continue;
        }
        if row_cell_width(width, cols) < MIN_TILE_WIDTH {
            break;
        }
        let rows: Vec<GridRow> = per_row
            .iter()
            .map(|&n| {
                let (w, h) = fit_tile(row_cell_width(width, n), cell_h);
                GridRow { count: n, width: w, height: h }
            })
            .collect();
        let area: f32 = rows.iter().map(|r| r.count as f32 * r.width * r.height).sum();
        if area > best_area {
            best_area = area;
            let tile_height = rows.iter().map(|r| r.height).fold(0.0f32, f32::max);
            best = Some(GridLayout { rows, tile_height });
        }
    }

    best.unwrap_or(GridLayout {
        rows: vec![GridRow { count, width: 0.0, height: 0.0 }],
        tile_height: 0.0,
    })
}

fn wide_layout(width: f32, height: f32, count: usize) -> GridLayout {
    if count == 4 {
        let cell_w = row_cell_width(width, 2);
        let tile_h = ((height - GRID_GAP) / 2.0).min(cell_w / MAX_TILE_ASPECT);
        let row = GridRow {
            count: 2,
            width: cell_w.min(tile_h * MAX_TILE_ASPECT),
            height: tile_h,
        };
        return GridLayout { rows: vec![row, row], tile_height: tile_h };
    }

    let mut best: Option<GridLayout> = None;
    let mut best_height = 0.0f32;

    for cols in 1..=count {
        let per_row = distribute_rows(count, cols);
        let widest = per_row.iter().copied().max().unwrap_or(1);
        if row_cell_width(width, widest) < MIN_TILE_WIDTH {
            break;
        }
        let available_h = (height - (per_row.len() as f32 - 1.0) * GRID_GAP) / per_row.len() as f32;
        if available_h <= 0.0 {
            continue;
        }
        let portrait_cap = per_row
            .iter()
            .map(|&n| row_cell_width(width, n) / MIN_TILE_ASPECT)
            .fold(f32::INFINITY, f32::min);
        let tile_h = available_h.min(portrait_cap);
        if tile_h > best_height {
            best_height = tile_h;
            best = Some(GridLayout {
                rows: per_row
                    .iter()
                    .map(|&n| GridRow {
                        count: n,
                        width: row_cell_width(width, n).min(tile_h * MAX_TILE_ASPECT),
                        height: tile_h,
                    })
                    .collect(),
                tile_height: tile_h,
            });
        }
    }

    best.unwrap_or(GridLayout {
        rows: vec![GridRow { count, width: 0.0, height: 0.0 }],
        tile_height: 0.0,
    })
}

pub fn compute_grid_layout(width: f32, height: f32, count: usize, large: bool) -> GridLayout {
    if count == 0 || width <= 0.0 || height <= 0.0 {
        return GridLayout { rows: Vec::new(), tile_height: 0.0 };
    }
    if !large && width / height >= WIDE_LAYOUT_MIN_ASPECT {
        wide_layout(width, height, count)
    } else {
        narrow_layout(width, height, count)
    }
}

pub const CONTROLS_HEIGHT: f32 = 80.0;

pub const SHARE_STRIP_MAX_SLOTS: usize = 6;

pub const PIP_WIDTH: f32 = 235.0;
pub const PIP_HEIGHT: f32 = 132.0;
pub const PIP_INSET: f32 = 16.0;
pub const PIP_RADIUS: f32 = 12.0;

pub fn grid_capacity(width: f32, height: f32, count: usize, large: bool) -> usize {
    if width <= 0.0 || height <= 0.0 {
        return count;
    }
    let mut capacity = 1;
    for k in 1..=count.min(49) {
        if compute_grid_layout(width, height, k, large).tile_height >= MIN_READABLE_TILE_HEIGHT {
            capacity = k;
        }
    }
    capacity
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slots {
    pub visible: usize,
    pub hidden: usize,
    pub laid_out: usize,
}

pub fn plan_slots(count: usize, capacity: usize, in_popout: bool) -> Slots {
    if in_popout || count <= capacity {
        return Slots { visible: count, hidden: 0, laid_out: count };
    }
    let visible = capacity.saturating_sub(1).max(1);
    Slots { visible, hidden: count - visible, laid_out: visible + 1 }
}

pub fn grid_area(width: f32, height: f32, in_popout: bool) -> (f32, f32, f32, f32) {
    let padding = if in_popout { 8.0 } else { GRID_PADDING };
    let controls = if in_popout { padding } else { CONTROLS_HEIGHT };
    (
        (width - 2.0 * padding).max(0.0),
        (height - controls - padding).max(0.0),
        padding,
        controls,
    )
}

pub const SHARE_STRIP_HEIGHT_FRACTION: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ShareOrientation {
    ShareAbove,
    StripAbove,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShareLayout {
    pub orientation: ShareOrientation,
    pub share: (f32, f32),
    pub participants: (f32, f32),
}

pub fn compute_share_layout(width: f32, height: f32, share_aspect: f32) -> ShareLayout {
    let aspect = if share_aspect > 0.0 { share_aspect } else { 16.0 / 9.0 };
    if width / height >= WIDE_LAYOUT_MIN_ASPECT {
        let strip = (height * SHARE_STRIP_HEIGHT_FRACTION).round();
        let share_h = (height - strip - GRID_GAP).max(0.0);
        let share_w = width.min(share_h * aspect);
        ShareLayout {
            orientation: ShareOrientation::StripAbove,
            share: (share_w, share_h.min(share_w / aspect)),
            participants: (width, strip),
        }
    } else {
        let share_h = (width / aspect).min(height * 0.6);
        ShareLayout {
            orientation: ShareOrientation::ShareAbove,
            share: (width.min(share_h * aspect), share_h),
            participants: (width, (height - share_h - GRID_GAP).max(0.0)),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_wide_stage_puts_the_strip_above_the_share() {
        let l = compute_share_layout(1600.0, 900.0, 16.0 / 9.0);
        assert_eq!(l.orientation, ShareOrientation::StripAbove);
        assert_eq!(l.participants, (1600.0, 225.0));
        assert!((l.share.1 - 663.0).abs() < 0.01, "share height {}", l.share.1);
        assert!((l.share.0 - 663.0 * 16.0 / 9.0).abs() < 0.01);
    }

    #[test]
    fn a_narrow_sidebar_puts_the_share_on_top() {
        let l = compute_share_layout(400.0, 900.0, 0.0);
        assert_eq!(l.orientation, ShareOrientation::ShareAbove);
        assert!((l.share.1 - 225.0).abs() < 0.01);
        assert_eq!(l.share.0, 400.0);
        assert!((l.participants.1 - (900.0 - 225.0 - 12.0)).abs() < 0.01);
        let tall = compute_share_layout(400.0, 1000.0, 0.25);
        assert!((tall.share.1 - 600.0).abs() < 0.01, "capped at 60% of the height");
    }

    use super::*;

    #[test]
    fn capacity_is_the_last_count_that_stayed_readable() {
        let (w, h, _, _) = grid_area(352.0, 700.0, false);
        let fits = grid_capacity(w, h, 20, false);
        assert!(fits >= 1 && fits <= 20, "{fits}");
        assert!(compute_grid_layout(w, h, fits, false).tile_height >= MIN_READABLE_TILE_HEIGHT);
    }

    #[test]
    fn a_box_with_no_room_takes_everyone_rather_than_nobody() {
        assert_eq!(grid_capacity(0.0, 400.0, 9, false), 9);
        assert_eq!(grid_capacity(400.0, 0.0, 9, false), 9);
    }

    #[test]
    fn the_overflow_tile_takes_a_real_slot() {
        assert_eq!(plan_slots(4, 9, false), Slots { visible: 4, hidden: 0, laid_out: 4 });
        assert_eq!(plan_slots(10, 9, false), Slots { visible: 8, hidden: 2, laid_out: 9 });
        assert_eq!(plan_slots(5, 1, false), Slots { visible: 1, hidden: 4, laid_out: 2 });
    }

    #[test]
    fn the_popout_lays_everyone_out() {
        assert_eq!(plan_slots(30, 4, true), Slots { visible: 30, hidden: 0, laid_out: 30 });
    }

    #[test]
    fn the_grid_area_leaves_room_for_the_bar() {
        let (w, h, pad, controls) = grid_area(352.0, 700.0, false);
        assert_eq!((pad, controls), (GRID_PADDING, CONTROLS_HEIGHT));
        assert_eq!(w, 352.0 - 32.0);
        assert_eq!(h, 700.0 - 80.0 - 16.0);
        let (_, h, pad, controls) = grid_area(352.0, 700.0, true);
        assert_eq!((pad, controls), (8.0, 8.0));
        assert_eq!(h, 700.0 - 16.0);
    }

    #[test]
    fn a_box_smaller_than_its_own_chrome_is_empty_rather_than_negative() {
        let (w, h, _, _) = grid_area(10.0, 10.0, false);
        assert_eq!((w, h), (0.0, 0.0));
    }

    #[test]
    fn the_short_row_is_at_the_top() {
        assert_eq!(distribute_rows(3, 2), vec![1, 2]);
        assert_eq!(distribute_rows(9, 5), vec![4, 5]);
        assert_eq!(distribute_rows(4, 2), vec![2, 2]);
        assert_eq!(distribute_rows(0, 3), Vec::<usize>::new());
    }

    #[test]
    fn the_radius_steps_at_the_measured_heights() {
        assert_eq!(tile_radius(132.0), 12.0);
        assert_eq!(tile_radius(296.0), 16.0);
        assert_eq!(tile_radius(526.0), 24.0);
        assert_eq!(tile_radius(777.0), 24.0);
    }

    #[test]
    fn a_tile_is_clamped_into_the_allowed_aspect() {
        let (w, h) = fit_tile(1600.0, 200.0);
        assert!((w / h - MAX_TILE_ASPECT).abs() < 0.001, "{w}x{h}");
        let (w, h) = fit_tile(300.0, 900.0);
        assert!((w / h - MIN_TILE_ASPECT).abs() < 0.001, "{w}x{h}");
    }

    #[test]
    fn four_on_a_stage_is_an_exact_two_by_two() {
        let layout = compute_grid_layout(1200.0, 700.0, 4, false);
        assert_eq!(layout.rows.len(), 2);
        assert!(layout.rows.iter().all(|r| r.count == 2));
        let r = layout.rows[0];
        assert!((r.width / r.height - MAX_TILE_ASPECT).abs() < 0.001, "{r:?}");
    }

    #[test]
    fn one_participant_fills_the_stage() {
        let layout = compute_grid_layout(1200.0, 700.0, 1, false);
        assert_eq!(layout.rows.len(), 1);
        assert_eq!(layout.rows[0].count, 1);
        assert!(layout.tile_height > 0.0);
    }

    #[test]
    fn a_sidebar_takes_the_area_rule() {
        let layout = compute_grid_layout(300.0, 800.0, 3, false);
        assert!(layout.rows.iter().all(|r| r.count == 1), "{layout:?}");
    }

    #[test]
    fn large_is_the_area_rule_on_a_wide_stage_too() {
        let large = compute_grid_layout(880.0, 495.0, 9, true);
        assert_eq!(large.rows.len(), narrow_layout(880.0, 495.0, 9).rows.len());
        assert!((large.tile_height - narrow_layout(880.0, 495.0, 9).tile_height).abs() < 0.001);
        let meet = compute_grid_layout(880.0, 495.0, 9, false);
        assert_ne!(meet.rows.iter().map(|r| r.count).collect::<Vec<_>>(), large.rows.iter().map(|r| r.count).collect::<Vec<_>>());
    }

    #[test]
    fn nothing_to_draw_is_an_empty_layout() {
        assert!(compute_grid_layout(1200.0, 700.0, 0, false).rows.is_empty());
        assert!(compute_grid_layout(0.0, 700.0, 4, false).rows.is_empty());
    }

    #[test]
    fn the_avatar_steps_with_the_tile() {
        assert_eq!(avatar_size_for_height(500.0), 96.0);
        assert_eq!(avatar_size_for_height(200.0), 72.0);
        assert_eq!(avatar_size_for_height(120.0), 48.0);
    }
}
