//! Every query in `settings_search_fixtures.tsv` was run through Gryt's own
//! `matchSettings` by `scripts/settings-index.ts`, and its result order kept.

#[test]
fn every_fixture_query_matches_gryt() {
    for line in include_str!("settings_search_fixtures.tsv").lines().filter(|l| !l.is_empty()) {
        let (query, want) = line.split_once('\t').expect("query<TAB>ids");
        let query: String = serde_json::from_str(query).expect("a JSON string");
        let got: Vec<&str> = gryt_core::user_settings::search(&query).iter().map(|e| e.id).collect();
        assert_eq!(got.join(","), want, "query {query:?}");
    }
}
