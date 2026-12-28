use std::collections::{HashMap, HashSet};

// links is each message's id with the id it replies to, and a parent that isn't loaded ends the chain there. Answers with indexes into links, in its order.
pub fn of(links: &[(&str, Option<&str>)], id: &str) -> Vec<usize> {
    let at: HashMap<&str, usize> = links.iter().enumerate().map(|(i, (id, _))| (*id, i)).collect();
    let Some(mut first) = at.get(id).copied() else { return Vec::new() };
    let mut seen = HashSet::from([first]);
    while let Some(up) = links[first].1.and_then(|p| at.get(p).copied()).filter(|p| seen.insert(*p)) {
        first = up;
    }
    let mut answers: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, (_, parent)) in links.iter().enumerate() {
        if let Some(p) = parent.and_then(|p| at.get(p)) {
            answers.entry(*p).or_default().push(i);
        }
    }
    let (mut chain, mut next) = (HashSet::from([first]), vec![first]);
    while let Some(i) = next.pop() {
        next.extend(answers.get(&i).into_iter().flatten().filter(|a| chain.insert(**a)));
    }
    let mut chain: Vec<usize> = chain.into_iter().collect();
    chain.sort_unstable();
    chain
}

#[cfg(test)]
mod tests {
    use super::*;

    const TALK: [(&str, Option<&str>); 8] =
        [("food", None), ("film", None), ("pasta", Some("food")), ("which", Some("film")), ("sauce", Some("pasta")), ("alone", None), ("rice", Some("food")), ("lost", Some("older"))];

    #[test]
    fn two_topics_at_once_come_apart_from_any_message_in_them() {
        for id in ["food", "pasta", "sauce", "rice"] {
            assert_eq!(of(&TALK, id), [0, 2, 4, 6], "{id}");
        }
        assert_eq!(of(&TALK, "which"), [1, 3]);
    }

    #[test]
    fn a_message_by_itself_or_with_its_parent_unloaded_is_its_own_chain() {
        assert_eq!((of(&TALK, "alone"), of(&TALK, "lost"), of(&TALK, "nope")), (vec![5], vec![7], vec![]));
    }

    #[test]
    fn replies_that_go_in_a_circle_still_end() {
        assert_eq!(of(&[("a", Some("b")), ("b", Some("a")), ("c", Some("a"))], "c"), [0, 1, 2]);
    }
}
