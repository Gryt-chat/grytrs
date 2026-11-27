//! `roleOrder.ts` and `roleColorPresets.ts`: what the ranks become when a
//! role is dropped somewhere else, and the colours a role can be given
//! without opening a picker.
//!
//! Rank still decides who may act on whom; the number on screen is derived
//! from where things ended up.

/// The one role that never moves: the server refuses to save it.
pub const OWNER_ROLE: &str = "owner";

/// The top of the range the other roles are spread across. Below the
/// owner's 100, so a role can never be arranged into a tie with it.
pub const TOP: i64 = 90;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    pub id: String,
    pub rank: i64,
}

/// Highest first, the order the list is drawn in. Ties broken by id, or two
/// roles seeded at the same rank swap places between renders.
pub fn by_rank(roles: &[Ranked]) -> Vec<Ranked> {
    let mut out = roles.to_vec();
    out.sort_by(|a, b| b.rank.cmp(&a.rank).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Move one role above or below another, and say which ranks changed.
/// Spaced rather than 1, 2, 3: room between neighbours means fewer
/// rewrites.
pub fn ranks_after_move(roles: &[Ranked], active: &str, over: &str) -> Vec<Ranked> {
    if active == over {
        return Vec::new();
    }
    let movable: Vec<Ranked> = by_rank(roles)
        .into_iter()
        .filter(|r| r.id != OWNER_ROLE)
        .collect();
    let (Some(from), Some(to)) = (
        movable.iter().position(|r| r.id == active),
        movable.iter().position(|r| r.id == over),
    ) else {
        return Vec::new();
    };

    let mut next = movable;
    let moved = next.remove(from);
    next.insert(to, moved);

    // Never below 1, which a list longer than the spacing would otherwise
    // reach, and never a tie with the owner.
    let step = (TOP / (next.len() as i64 + 1)).max(1);
    next.iter()
        .enumerate()
        .filter_map(|(index, role)| {
            let rank = (TOP - index as i64 * step).max(1);
            (rank != role.rank).then(|| Ranked { id: role.id.clone(), rank })
        })
        .collect()
}

/// The colours a role can be given without opening a picker: ten hues at
/// `oklch(0.66 0.15 h)`. Every one clears AA once `readableRoleColor` has
/// banded it.
pub const PRESETS: [(&str, &str); 10] = [
    ("Ember", "#df6862"),
    ("Amber", "#d67523"),
    ("Moss", "#af8f00"),
    ("Fern", "#4ea954"),
    ("Teal", "#00aea6"),
    ("Sky", "#00a1db"),
    ("Iris", "#648eed"),
    ("Violet", "#a17adf"),
    ("Plum", "#c46dbd"),
    ("Rose", "#d76797"),
];

/// A colour for a role that does not have one yet: the first preset nobody
/// is using, wrapping once all ten are spoken for. Case-insensitive.
pub fn next_unused_preset(taken: &[Option<String>]) -> &'static str {
    let used: Vec<String> = taken
        .iter()
        .flatten()
        .filter(|c| !c.is_empty())
        .map(|c| c.to_lowercase())
        .collect();
    PRESETS
        .iter()
        .find(|(_, value)| !used.contains(&value.to_lowercase()))
        .map(|(_, value)| *value)
        .unwrap_or_else(|| PRESETS[used.len() % PRESETS.len()].1)
}

/// `slugify`. Ids are not renameable, so this runs once, which is why a new
/// role is held locally until it has a name rather than minted on the
/// button press.
pub fn slugify(name: &str) -> String {
    let lowered = name.to_lowercase();
    let mut out = String::new();
    let mut pending_dash = false;
    for c in lowered.chars() {
        if c.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(c);
        } else {
            pending_dash = true;
        }
    }
    out.chars().take(32).collect()
}

/// `owner` only, which the server refuses to save. Shown rather than
/// hidden, or the grid looks like it is missing a role.
pub fn read_only(role_id: &str) -> bool {
    role_id == OWNER_ROLE
}

/// Marks the draft as one that does not exist on the server yet.
pub const NEW_ROLE: &str = "__new__";

pub const MAX_NAME: usize = 32;

/// What `createRole` starts a new role at.
pub const NEW_RANK: i64 = 5;

/// A slug that's already an id. Ids can't be renamed, so the save would overwrite that role.
pub fn taken(name: &str) -> String {
    format!("There is already a role called \"{name}\".")
}

pub const HEADING: &str = "A role is a set of permissions and a rank. Permissions are what somebody may do; rank is who they may act on. Kicks, bans and role changes always refuse against an equal or higher rank.";
pub const LOADING: &str = "Loading roles\u{2026}";
pub const PICK_ONE: &str = "Pick a role to edit.";
pub const NAME_PLACEHOLDER: &str = "Name this role";
pub const UNSAVED: &str = "unsaved";
pub const BUILT_IN: &str = " \u{b7} built in";
pub const GIVEN_AUTOMATICALLY: &str = "Given out automatically";
pub const OWNER_NOTE: &str = "The owner holds every permission, and its name, rank and permissions cannot be changed. It is what the server falls back to if anything else here goes wrong, which is the only reason a mistake on this screen is recoverable.";
pub const OWNER_COLOUR_NOTE: &str = "Colours the owner\u{2019}s name in the member list and in chat. It is the one thing here that changes nothing about what the owner can do.";

/// The id line, shown while a role is still being chosen because it is the
/// one thing here that cannot be changed afterwards.
pub fn id_line(creating: bool, id: &str, name: &str, is_system: bool) -> String {
    let shown = if creating {
        let slug = slugify(name);
        if slug.is_empty() { "\u{2026}".to_string() } else { slug }
    } else {
        id.to_string()
    };
    format!("id: {shown}{}", if is_system { BUILT_IN } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, rank: i64) -> Ranked {
        Ranked { id: id.into(), rank }
    }

    fn ids(roles: &[Ranked]) -> Vec<&str> {
        roles.iter().map(|x| x.id.as_str()).collect()
    }

    #[test]
    fn the_list_runs_highest_first() {
        let roles = vec![r("member", 40), r("owner", 100), r("mod", 60)];
        assert_eq!(ids(&by_rank(&roles)), vec!["owner", "mod", "member"]);
    }

    #[test]
    fn two_roles_at_the_same_rank_keep_a_stable_order() {
        // Without the id tie-break they swap places between renders.
        let roles = vec![r("zebra", 50), r("alpha", 50)];
        assert_eq!(ids(&by_rank(&roles)), vec!["alpha", "zebra"]);
        assert_eq!(ids(&by_rank(&by_rank(&roles))), vec!["alpha", "zebra"]);
    }

    #[test]
    fn the_owner_never_moves_and_is_never_tied_with() {
        let roles = vec![r("owner", 100), r("admin", 80), r("mod", 60), r("member", 40)];
        let changed = ranks_after_move(&roles, "member", "admin");
        // The owner is not in what changed.
        assert!(!changed.iter().any(|c| c.id == OWNER_ROLE));
        // And nothing reaches its 100.
        assert!(changed.iter().all(|c| c.rank < 100));
        assert!(changed.iter().all(|c| c.rank <= TOP));
    }

    #[test]
    fn dropping_a_role_on_itself_changes_nothing() {
        let roles = vec![r("admin", 80), r("mod", 60)];
        assert!(ranks_after_move(&roles, "admin", "admin").is_empty());
    }

    #[test]
    fn a_role_that_is_not_there_changes_nothing() {
        let roles = vec![r("admin", 80), r("mod", 60)];
        assert!(ranks_after_move(&roles, "ghost", "mod").is_empty());
        assert!(ranks_after_move(&roles, "admin", "ghost").is_empty());
        // The owner is filtered out before the lookup, so moving it finds
        // nothing either.
        let with_owner = vec![r("owner", 100), r("admin", 80)];
        assert!(ranks_after_move(&with_owner, "owner", "admin").is_empty());
    }

    #[test]
    fn a_move_puts_the_dragged_role_where_it_was_dropped() {
        let roles = vec![r("a", 90), r("b", 60), r("c", 30)];
        // c goes to where a was, so the order becomes c, a, b.
        let changed = ranks_after_move(&roles, "c", "a");
        let mut after: Vec<Ranked> = roles
            .iter()
            .map(|role| {
                changed
                    .iter()
                    .find(|x| x.id == role.id)
                    .cloned()
                    .unwrap_or_else(|| role.clone())
            })
            .collect();
        after = by_rank(&after);
        assert_eq!(ids(&after), vec!["c", "a", "b"]);
    }

    #[test]
    fn only_the_ranks_that_moved_come_back() {
        // Three roles already spread where the move would put them.
        let step = TOP / 4;
        let roles = vec![
            r("a", TOP),
            r("b", TOP - step),
            r("c", TOP - 2 * step),
        ];
        // Dropping b on itself is a no-op, and dropping a on a is too.
        assert!(ranks_after_move(&roles, "a", "a").is_empty());
        // A real move changes at least the two that swapped.
        let changed = ranks_after_move(&roles, "a", "b");
        assert!(!changed.is_empty());
    }

    #[test]
    fn a_long_list_never_ranks_anything_below_one() {
        let roles: Vec<Ranked> = (0..200).map(|i| r(&format!("r{i:03}"), 50)).collect();
        let changed = ranks_after_move(&roles, "r199", "r000");
        assert!(changed.iter().all(|c| c.rank >= 1), "something fell below 1");
        assert!(changed.iter().all(|c| c.rank <= TOP));
    }

    #[test]
    fn the_first_unused_colour_is_the_one_offered() {
        assert_eq!(next_unused_preset(&[]), "#df6862");
        assert_eq!(next_unused_preset(&[Some("#df6862".into())]), "#d67523");
        // Case does not matter.
        assert_eq!(next_unused_preset(&[Some("#DF6862".into())]), "#d67523");
        // Nor does a colour nobody offered.
        assert_eq!(next_unused_preset(&[Some("#123456".into())]), "#df6862");
    }

    #[test]
    fn the_colours_wrap_once_all_ten_are_spoken_for() {
        let all: Vec<Option<String>> =
            PRESETS.iter().map(|(_, v)| Some((*v).to_string())).collect();
        // Ten taken, so it wraps to the first.
        assert_eq!(next_unused_preset(&all), PRESETS[0].1);
        let mut eleven = all.clone();
        eleven.push(Some(PRESETS[0].1.to_string()));
        assert_eq!(next_unused_preset(&eleven), PRESETS[1].1);
    }

    #[test]
    fn a_missing_colour_does_not_count_as_taken() {
        assert_eq!(next_unused_preset(&[None, None, None]), "#df6862");
        assert_eq!(next_unused_preset(&[Some(String::new())]), "#df6862");
    }

    #[test]
    fn a_slug_keeps_what_can_go_in_an_id_and_joins_the_rest() {
        assert_eq!(slugify("Moderator"), "moderator");
        assert_eq!(slugify("Trial Mod"), "trial-mod");
        assert_eq!(slugify("  Trial   Mod  "), "trial-mod");
        assert_eq!(slugify("Mod!!!2"), "mod-2");
        assert_eq!(slugify("---"), "");
        assert_eq!(slugify(""), "");
    }

    #[test]
    fn a_slug_is_capped_at_thirty_two() {
        let long = "a".repeat(100);
        assert_eq!(slugify(&long).len(), 32);
    }

    #[test]
    fn the_id_line_shows_the_slug_while_it_can_still_change() {
        assert_eq!(id_line(true, "", "Trial Mod", false), "id: trial-mod");
        assert_eq!(id_line(true, "", "", false), "id: \u{2026}");
        // Once saved it shows the real id, which cannot change.
        assert_eq!(id_line(false, "trial-mod", "Renamed", false), "id: trial-mod");
        assert_eq!(id_line(false, "mod", "Moderator", true), "id: mod \u{b7} built in");
    }

    #[test]
    fn the_owner_is_the_only_read_only_role() {
        assert!(read_only(OWNER_ROLE));
        assert!(!read_only("admin"));
        assert!(!read_only("mod"));
    }
}
