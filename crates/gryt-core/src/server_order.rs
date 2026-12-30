use crate::trn;
use crate::lang::tr;
use crate::trf;

pub fn merged_order(server_order: &[String], keep: &str, dropped: &[String]) -> Vec<String> {
    let in_group = |h: &String| h == keep || dropped.contains(h);
    let remaining: Vec<String> = server_order.iter().filter(|h| !in_group(h)).cloned().collect();
    match server_order.iter().position(in_group) {
        Some(first) => {
            let before = server_order[..first].to_vec();
            let mut out = before.clone();
            out.push(keep.to_string());
            out.extend(remaining[before.len()..].iter().cloned());
            out
        }
        None => {
            let mut out = remaining;
            out.push(keep.to_string());
            out
        }
    }
}

pub fn merge_label(others: usize) -> &'static str {
    if others == 1 { tr("Merge with the other entry\u{2026}") } else { tr("Merge the other entries\u{2026}") }
}

pub fn merge_title(host: &str) -> String {
    trf!("Merge into {host}?", host)
}

pub fn keep_label(host: &str) -> String {
    trf!("Keep {host}", host)
}

pub fn merge_description(host: &str, others: &[String]) -> String {
    trn!(
        others.len(),
        "{others} is the same server as {host}, reached at a different address. Keeping {host} removes the other entry from your list. You stay a member either way \u{2014} this is your list, not the server. Your place in the list and the channel you were last in are kept.",
        "{others} are the same server as {host}, reached at different addresses. Keeping {host} removes the other entries from your list. You stay a member either way \u{2014} this is your list, not the server. Your place in the list and the channel you were last in are kept.",
        others = others.join(", "),
        host
    )
}

pub fn order_server_hosts(all_hosts: &[String], server_order: &[String]) -> Vec<String> {
    let mut ordered: Vec<String> = server_order.iter().filter(|h| all_hosts.contains(h)).cloned().collect();
    for host in all_hosts {
        if !ordered.contains(host) {
            ordered.push(host.clone());
        }
    }
    ordered
}

#[cfg(test)]
mod merge_tests {
    use super::*;

    fn v(x: &[&str]) -> Vec<String> {
        x.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_survivor_takes_the_groups_earliest_place() {
        assert_eq!(merged_order(&v(&["x", "b", "y", "a", "z"]), "a", &v(&["b"])), v(&["x", "a", "y", "z"]));
        assert_eq!(merged_order(&v(&["a", "x", "b"]), "a", &v(&["b"])), v(&["a", "x"]));
        assert_eq!(merged_order(&v(&["x", "y"]), "a", &v(&["b"])), v(&["x", "y", "a"]));
    }

    #[test]
    fn the_wording_counts_the_other_entries() {
        assert_eq!(merge_label(1), "Merge with the other entry\u{2026}");
        assert_eq!(merge_label(2), "Merge the other entries\u{2026}");
        assert!(merge_description("a:1", &v(&["b:1"])).starts_with("b:1 is the same server as a:1, reached at a different address. Keeping a:1 removes the other entry"));
        assert!(merge_description("a:1", &v(&["b:1", "c:1"])).starts_with("b:1, c:1 are the same server as a:1, reached at different addresses. Keeping a:1 removes the other entries"));
    }
}
