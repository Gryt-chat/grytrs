//! `smileys::preprocess` against Gryt's own `preprocessSmileys`.

#[test]
fn matches_gryt() {
    let mut n = 0;
    for line in include_str!("smiley_fixtures.tsv").lines().filter(|l| !l.is_empty()) {
        let cols: Vec<String> = line.split('\t').map(|c| serde_json::from_str(c).unwrap()).collect();
        let disabled: Vec<String> = cols[1].split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
        assert_eq!(gryt_core::smileys::preprocess(&cols[0], &disabled), cols[2], "{:?}", cols[0]);
        n += 1;
    }
    assert_eq!(n, 14);
}
