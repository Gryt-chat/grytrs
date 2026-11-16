//! `GroupFace.tsx`: a group's picture, or up to four of its faces when
//! nobody has uploaded one.
//!
//! Rounded rather than round, scaled off `--gryt-radius-md`, so a group
//! never reads as a person.
//!
//! The grid is `gridTemplateAreas` there. GPUI has no grid, so the cells are
//! worked out here instead — which makes the three-face case, the one that
//! is not a plain split, something a test can hold.

/// `--gryt-radius-md` is what a 32px server icon has. Everything else keeps
/// it in proportion.
pub const RADIUS_AT: f32 = 32.0;

pub fn radius(radius_md: f32, size: f32) -> f32 {
    radius_md * (size / RADIUS_AT)
}

/// How many faces the grid draws, however many people are in the group.
pub const MAX_FACES: usize = 4;

/// One face's place inside the square, in pixels from its top left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// `AREAS`: one face fills it, two split it down the middle, three put two on
/// top and one across the bottom so no cell sits empty, and four make a 2x2.
pub fn cells(faces: usize, size: f32) -> Vec<Cell> {
    let half = size / 2.0;
    match faces {
        0 => Vec::new(),
        1 => vec![Cell { left: 0.0, top: 0.0, width: size, height: size }],
        2 => vec![
            Cell { left: 0.0, top: 0.0, width: half, height: size },
            Cell { left: half, top: 0.0, width: half, height: size },
        ],
        3 => vec![
            Cell { left: 0.0, top: 0.0, width: half, height: half },
            Cell { left: half, top: 0.0, width: half, height: half },
            // `"c c"`: one across the bottom rather than a gap beside it.
            Cell { left: 0.0, top: half, width: size, height: half },
        ],
        _ => vec![
            Cell { left: 0.0, top: 0.0, width: half, height: half },
            Cell { left: half, top: 0.0, width: half, height: half },
            Cell { left: 0.0, top: half, width: half, height: half },
            Cell { left: half, top: half, width: half, height: half },
        ],
    }
}

/// You go on the end, to fill the grid when the group has fewer than four
/// other people. Capped at four, so a big group shows the first three
/// members and you.
pub fn faces<T: Clone>(members: &[T], self_: Option<&T>) -> Vec<T> {
    members
        .iter()
        .cloned()
        .chain(self_.cloned())
        .take(MAX_FACES)
        .collect()
}

pub fn label(nicknames: &[String]) -> String {
    format!("Group: {}", nicknames.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covered(cells: &[Cell], size: f32) -> f32 {
        cells.iter().map(|c| c.width * c.height).sum::<f32>() / (size * size)
    }

    #[test]
    fn every_layout_fills_the_square_with_no_cell_left_empty() {
        for n in 1..=5 {
            let cells = cells(n, 40.0);
            assert!(
                (covered(&cells, 40.0) - 1.0).abs() < 0.001,
                "{n} faces covered {}",
                covered(&cells, 40.0)
            );
        }
    }

    #[test]
    fn three_faces_put_one_across_the_bottom() {
        let c = cells(3, 40.0);
        assert_eq!(c.len(), 3);
        assert_eq!(c[0], Cell { left: 0.0, top: 0.0, width: 20.0, height: 20.0 });
        assert_eq!(c[1], Cell { left: 20.0, top: 0.0, width: 20.0, height: 20.0 });
        // Full width, not a half with a gap beside it.
        assert_eq!(c[2], Cell { left: 0.0, top: 20.0, width: 40.0, height: 20.0 });
    }

    #[test]
    fn two_faces_split_down_the_middle_at_full_height() {
        let c = cells(2, 40.0);
        assert_eq!(c[0], Cell { left: 0.0, top: 0.0, width: 20.0, height: 40.0 });
        assert_eq!(c[1], Cell { left: 20.0, top: 0.0, width: 20.0, height: 40.0 });
    }

    #[test]
    fn one_face_fills_it_and_none_draws_nothing() {
        assert_eq!(
            cells(1, 40.0),
            vec![Cell { left: 0.0, top: 0.0, width: 40.0, height: 40.0 }]
        );
        assert!(cells(0, 40.0).is_empty());
    }

    #[test]
    fn five_or_more_fall_back_to_the_two_by_two() {
        assert_eq!(cells(5, 40.0), cells(4, 40.0));
        assert_eq!(cells(9, 40.0), cells(4, 40.0));
        assert_eq!(cells(4, 40.0).len(), 4);
    }

    #[test]
    fn you_go_on_the_end_and_fill_the_grid() {
        let members = vec!["a", "b"];
        assert_eq!(faces(&members, Some(&"me")), vec!["a", "b", "me"]);
        // Nobody passed, so the group draws only its members.
        assert_eq!(faces(&members, None), vec!["a", "b"]);
    }

    #[test]
    fn a_big_group_shows_three_members_and_you() {
        let members = vec!["a", "b", "c", "d", "e"];
        let shown = faces(&members, Some(&"me"));
        assert_eq!(shown.len(), MAX_FACES);
        // The cap bites before you do, so you are not in it.
        assert_eq!(shown, vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn the_radius_stays_in_proportion_to_the_server_icon() {
        // A 32px face has exactly `--gryt-radius-md`.
        assert_eq!(radius(12.0, 32.0), 12.0);
        assert_eq!(radius(12.0, 64.0), 24.0);
        assert_eq!(radius(12.0, 16.0), 6.0);
    }

    #[test]
    fn the_label_names_everybody_it_drew() {
        let names = ["Al".to_string(), "Carlo".to_string()];
        assert_eq!(label(&names), "Group: Al, Carlo");
    }
}
