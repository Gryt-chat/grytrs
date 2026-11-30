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

pub fn array_move(items: &[String], from: usize, to: usize) -> Vec<String> {
    let mut out = items.to_vec();
    if from >= out.len() || to >= out.len() {
        return out;
    }
    let moved = out.remove(from);
    out.insert(to, moved);
    out
}

pub fn drag_end(ordered: &[String], active: &str, over: Option<&str>) -> Option<Vec<String>> {
    let over = over?;
    if active == over {
        return None;
    }
    let from = ordered.iter().position(|id| id == active)?;
    let to = ordered.iter().position(|id| id == over)?;
    Some(array_move(ordered, from, to))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Live = 0,
    Plain = 1,
    Unknown = 2,
}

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
