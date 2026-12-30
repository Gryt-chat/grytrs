use gryt_core::trn;
use gryt_core::trf;
use gryt_core::lang::tr;
use gryt_core::polls::{self, PublicPoll};
use gryt_session::state::ServerState;
use serde_json::{json, Value};

fn votes(n: u32) -> String {
    format!("{n} vote{}", if n == 1 { "" } else { "s" })
}

pub fn view(st: &ServerState, conversation_id: &str, p: &PublicPoll, now_ms: i64) -> Value {
    let mine = p.mine.clone().unwrap_or_default();
    let ended = polls::ended(p, now_ms);
    let held = gryt_core::permissions::held_role_ids(&st.role, st.role_ids.as_deref());
    let role_ok = p.allowed_roles.as_ref().is_none_or(|rs| rs.iter().any(|r| held.contains(r)));
    let answers = st.channels.iter().find(|c| c.id == conversation_id).map(|c| &c.answers);
    let vote = !ended && role_ok && gryt_core::permissions::can_in(answers, |x| st.can(x), "add_reactions");
    let results = ended || !mine.is_empty() || !vote;
    let top = p.options.iter().map(|o| o.count).max().unwrap_or(0);
    let name = |id: &str| st.members.iter().find(|m| m.id == id).map(|m| m.name.clone());
    let options: Vec<Value> = p.options.iter().enumerate().map(|(i, o)| {
        let pct = polls::poll_percent(o.count, p.voter_count);
        let voters = Some(polls::voter_line(o.voters.as_deref(), &st.me, name)).filter(|l| !l.is_empty());
        json!({
            "text": o.text, "picked": mine.contains(&i), "pct": pct, "votes": votes(o.count),
            "winner": ended && o.count > 0 && o.count == top, "voters": voters,
            "choices": polls::next_picks(p.multi, &mine, i),
            "label": if results { trn!(o.count, "{answer}, {percent} percent, {count} vote", "{answer}, {percent} percent, {count} votes", answer = o.text, percent = pct) } else { o.text.clone() },
        })
    }).collect();
    let mut footer = match (ended, polls::ends_in_text(p.ends_at.as_deref(), now_ms)) {
        (true, _) => trf!("Final results · {votes}", votes = votes(p.voter_count)),
        (false, Some(ends)) => format!("{} · {ends}", votes(p.voter_count)),
        (false, None) => votes(p.voter_count),
    };
    if p.anonymous {
        footer.push_str(" · ");
        footer.push_str(tr("anonymous"));
    }
    let roles: Vec<String> = p.allowed_roles.iter().flatten().map(|id| st.roles.iter().find(|r| &r.id == id).map_or(id.clone(), |r| r.name.clone())).collect();
    let deadline = p.ends_at.as_deref().and_then(gryt_core::protocol::iso_to_ms).filter(|_| !ended);
    let final_view = deadline.map(|at| view(st, conversation_id, p, at));
    json!({
        "deadline_ms": deadline, "final_view": final_view,
        "question": p.question, "multi": p.multi, "results": results, "vote": vote,
        "hint": (!results).then_some(if p.multi { tr("Pick one or more") } else { tr("Pick one") }),
        "options": options, "footer": footer, "take_back": !ended && !mine.is_empty() && vote,
        "roles": (!roles.is_empty()).then(|| trf!("Only {roles} can answer", roles = polls::list_of(&roles))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::polls::PollOption;

    #[test]
    fn deadline_snapshot_matches_the_server_view_at_expiration() {
        let st = ServerState::default();
        let p = PublicPoll { ends_at: Some("2026-01-01T00:00:00Z".into()), ..Default::default() };
        let before = view(&st, "c", &p, 0);
        let at = before["deadline_ms"].as_i64().unwrap();
        let after = view(&st, "c", &p, at);
        assert_eq!(before["final_view"], after);
        assert!(after["final_view"].is_null());
        assert_eq!(after["vote"], false);
        assert_eq!(after["take_back"], false);
    }

    #[test]
    fn options_turn_into_bars_once_you_have_voted() {
        let st = ServerState { me: "me".into(), ..Default::default() };
        let mut p = PublicPoll { question: "Lunch?".into(), voter_count: 3, options: vec![PollOption { text: "Pizza".into(), count: 2, voters: Some(vec!["me".into(), "kari".into()]) }, PollOption { text: "Soup".into(), count: 1, voters: None }], ..Default::default() };
        let v = view(&st, "c", &p, 0);
        assert_eq!((v["results"].clone(), v["hint"].clone(), v["footer"].clone()), (json!(false), json!("Pick one"), json!("3 votes")));
        assert_eq!(v["options"][1]["choices"], json!([1]));
        p.mine = Some(vec![0]);
        p.anonymous = true;
        let v = view(&st, "c", &p, 0);
        assert_eq!((v["results"].clone(), v["take_back"].clone(), v["footer"].clone()), (json!(true), json!(true), json!("3 votes · anonymous")));
        assert_eq!((v["options"][0]["pct"].clone(), v["options"][0]["voters"].clone()), (json!(67), json!("You, Someone")));
        p.closed = true;
        let v = view(&st, "c", &p, 0);
        assert_eq!((v["options"][0]["winner"].clone(), v["take_back"].clone(), v["footer"].clone()), (json!(true), json!(false), json!("Final results · 3 votes · anonymous")));
    }
}
