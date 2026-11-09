//! The client's `common/utils/owlAvatar.ts`: which face a person gets.

use crate::owl;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Face<U> {
    /// The owl they designed: their seed wearing `worn`, which decodes.
    Designed { seed: String, worn: String },
    Uploaded(U),
    /// The owl their name draws.
    Named(String),
}

/// `resolveAvatarSrc`: the owl they designed, then a picture they uploaded,
/// then the owl their name draws. A worn code that doesn't decode is skipped.
pub fn face<U>(uploaded: Option<U>, nickname: &str, worn: Option<&str>) -> Option<Face<U>> {
    let seed = owl::avatar_seed(nickname);
    if let (Some(seed), Some(worn)) = (&seed, worn.filter(|w| !w.is_empty())) {
        if owl::decode_worn(Some(worn)).is_some() {
            return Some(Face::Designed { seed: seed.clone(), worn: worn.to_string() });
        }
    }
    if let Some(u) = uploaded {
        return Some(Face::Uploaded(u));
    }
    seed.map(Face::Named)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: &str = "afby----ciajac--------aa--cj------";

    #[test]
    fn a_designed_owl_comes_before_a_picture() {
        assert_eq!(face(Some("pic"), " Kari ", Some(LOOK)), Some(Face::Designed { seed: "kari".into(), worn: LOOK.into() }));
    }

    #[test]
    fn a_broken_or_empty_code_falls_through() {
        assert_eq!(face(Some("pic"), "Kari", Some("a")), Some(Face::Uploaded("pic")));
        assert_eq!(face(None::<&str>, "Kari", Some("")), Some(Face::Named("kari".into())));
    }

    #[test]
    fn no_name_still_shows_a_picture() {
        assert_eq!(face(Some("pic"), "   ", Some(LOOK)), Some(Face::Uploaded("pic")));
        assert_eq!(face(None::<&str>, "   ", Some(LOOK)), None);
    }
}
