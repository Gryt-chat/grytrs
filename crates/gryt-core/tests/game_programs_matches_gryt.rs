use std::collections::HashSet;

use gryt_core::game_programs::{Answer, Detector, ListedGame, Os, answers_json, build_program_index, curated, name_for_app, read_answers, read_game_list};
use serde_json::{Value, json};

fn strings(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect()
}

#[test]
fn game_programs_match_gryt() {
    let mut n = 0;
    for (case, line) in include_str!("game_programs_fixtures.jsonl").lines().enumerate() {
        let f: Value = serde_json::from_str(line).unwrap();
        let os = Os::from_word(f["platform"].as_str().unwrap()).unwrap();
        let games = if f["curated"] == "full" { curated() } else { read_game_list(&f["curated"]) };
        let entries: Vec<ListedGame> = f["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| ListedGame {
                id: e["id"].as_str().unwrap().to_string(),
                programs: ["win32", "darwin", "linux"].iter().filter_map(|w| Some((Os::from_word(w)?, strings(&e["programs"][w])))).collect(),
            })
            .collect();
        let index = build_program_index(&entries, os, &games);

        let mut by_program: Vec<(String, String)> = index.by_program.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
        by_program.sort();
        let want: Vec<(String, String)> = f["byProgram"].as_array().unwrap().iter().map(|p| (p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into())).collect();
        assert_eq!(by_program, want, "byProgram, case {case}");

        let mut known: Vec<Value> = index
            .known
            .iter()
            .map(|(k, v)| json!([k, { "name": v.name, "kind": if v.app { "app" } else { "game" }, "rpcIds": v.rpc_ids }]))
            .collect();
        known.sort_by(|a, b| a[0].as_str().cmp(&b[0].as_str()));
        assert_eq!(Value::Array(known), f["known"], "known, case {case}");

        for (id, want) in f["names"].as_object().unwrap() {
            assert_eq!(json!(name_for_app(&games, id)), *want, "name {id}, case {case}");
        }

        let answers = read_answers(Some(&f["rawAnswers"]));
        assert_eq!(answers_json(&answers), f["answers"], "answers, case {case}");
        let reporting: HashSet<String> = strings(&f["reporting"]).into_iter().collect();
        let mut detector = Detector::default();
        for (i, step) in f["steps"].as_array().unwrap().iter().enumerate() {
            let running = strings(&step["running"]);
            let poll = detector.poll(&running, &index.by_program, os, &answers, &reporting, step["now"].as_i64().unwrap());
            assert_eq!(json!(poll.asks), step["asks"], "asks, case {case} step {i}");
            let changed = poll.changed.map(|s| json!(s.iter().map(|a| json!({ "appId": a.app_id, "since": a.since })).collect::<Vec<_>>()));
            assert_eq!(changed.unwrap_or(Value::Null), step["changed"], "changed, case {case} step {i}");
        }
        n += 1;
    }
    assert_eq!(n, 120);
    let _ = Answer::Show;
}
