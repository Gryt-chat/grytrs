//! `VoiceView`'s tile order: the dnd-kit half, without dnd-kit.
//!
//! Dragging a tile does not reorder the people in the call. It writes a
//! `customOrder` that the drawn list is merged against, so somebody who
//! leaves and comes back lands where they were put, and somebody new goes on
//! the end rather than wherever an index happens to point.

/// `orderedItems`: what `customOrder` says, filtered to who is actually here,
/// then anyone here that it has not heard of.
pub fn ordered(custom: &[String], here: &[String]) -> Vec<String> {
    let mut out: Vec<String> = custom
        .iter()
        .filter(|id| here.iter().any(|h| h == *id))
        .cloned()
        .collect();
    for id in here {
        if !out.iter().any(|o| o == id) {
            out.push(id.clone());
        }
    }
    out
}

/// dnd-kit's `arrayMove`: take it out at `from`, put it in at `to`.
pub fn array_move(items: &[String], from: usize, to: usize) -> Vec<String> {
    let mut out = items.to_vec();
    if from >= out.len() || to >= out.len() {
        return out;
    }
    let moved = out.remove(from);
    out.insert(to, moved);
    out
}

/// `handleDragEnd`. `None` when the drop changes nothing: no target, the same
/// tile, or an id the drawn list does not hold.
pub fn drag_end(ordered: &[String], active: &str, over: Option<&str>) -> Option<Vec<String>> {
    let over = over?;
    if active == over {
        return None;
    }
    let from = ordered.iter().position(|id| id == active)?;
    let to = ordered.iter().position(|id| id == over)?;
    Some(array_move(ordered, from, to))
}

/// What a tile is ranked by. Video outranks an avatar tile, which is what the
/// member list already gives you.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// A camera or a screen share.
    Live = 0,
    /// Here, with neither.
    Plain = 1,
    /// An id the client list has nothing for.
    Unknown = 2,
}

/// `prioritisedPeople`. Stable, so a drag holds within a rank and not across
/// one: moving somebody above a camera puts them first among the avatars, not
/// first overall.
pub fn prioritise<F>(items: &[String], rank: F) -> Vec<String>
where
    F: Fn(&str) -> Rank,
{
    let mut out = items.to_vec();
    out.sort_by_key(|id| rank(id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    fn seen(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    #[test]
    fn with_nothing_dragged_the_order_is_the_order_they_came_in() {
        assert_eq!(seen(&ordered(&[], &ids(&["a", "b", "c"]))), vec!["a", "b", "c"]);
    }

    #[test]
    fn somebody_new_goes_on_the_end() {
        let custom = ids(&["c", "a"]);
        assert_eq!(
            seen(&ordered(&custom, &ids(&["a", "b", "c"]))),
            vec!["c", "a", "b"]
        );
    }

    #[test]
    fn somebody_who_left_is_dropped_but_not_forgotten() {
        // `customOrder` keeps them; `orderedItems` filters them out. Coming
        // back puts them where they were rather than on the end.
        let custom = ids(&["c", "a", "b"]);
        assert_eq!(seen(&ordered(&custom, &ids(&["a", "c"]))), vec!["c", "a"]);
        assert_eq!(
            seen(&ordered(&custom, &ids(&["a", "b", "c"]))),
            vec!["c", "a", "b"]
        );
    }

    #[test]
    fn a_move_takes_it_out_and_puts_it_back_in() {
        let items = ids(&["a", "b", "c", "d"]);
        assert_eq!(seen(&array_move(&items, 0, 2)), vec!["b", "c", "a", "d"]);
        assert_eq!(seen(&array_move(&items, 3, 0)), vec!["d", "a", "b", "c"]);
        assert_eq!(seen(&array_move(&items, 1, 1)), vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn a_move_past_the_end_changes_nothing() {
        let items = ids(&["a", "b"]);
        assert_eq!(seen(&array_move(&items, 5, 0)), vec!["a", "b"]);
        assert_eq!(seen(&array_move(&items, 0, 5)), vec!["a", "b"]);
    }

    #[test]
    fn a_drop_on_nothing_or_on_itself_is_not_a_reorder() {
        let items = ids(&["a", "b", "c"]);
        assert_eq!(drag_end(&items, "a", None), None);
        assert_eq!(drag_end(&items, "a", Some("a")), None);
        assert_eq!(drag_end(&items, "a", Some("nobody")), None);
        assert_eq!(drag_end(&items, "nobody", Some("a")), None);
    }

    #[test]
    fn a_drop_on_another_tile_moves_it_there() {
        let items = ids(&["a", "b", "c"]);
        assert_eq!(
            drag_end(&items, "c", Some("a")).as_deref().map(seen),
            Some(vec!["c", "a", "b"])
        );
    }

    #[test]
    fn a_drag_holds_within_a_rank_rather_than_across_one() {
        // b was dragged to the front, but a has a camera, so a stays first.
        let order = ids(&["b", "a", "c"]);
        let out = prioritise(&order, |id| {
            if id == "a" { Rank::Live } else { Rank::Plain }
        });
        assert_eq!(seen(&out), vec!["a", "b", "c"]);
    }

    #[test]
    fn an_unknown_id_sorts_last() {
        let order = ids(&["ghost", "a"]);
        let out = prioritise(&order, |id| {
            if id == "a" { Rank::Plain } else { Rank::Unknown }
        });
        assert_eq!(seen(&out), vec!["a", "ghost"]);
    }
}
