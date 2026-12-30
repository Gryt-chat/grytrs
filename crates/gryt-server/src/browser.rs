use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::http::{Client, State};
use crate::socket::Conn;

#[derive(Default)]
pub(crate) struct Shared(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    open: Option<Open>,
    // Which connection the host was last heard on, and what it was told.
    told: Option<(String, String)>,
    sent: HashMap<String, String>,
}

struct Open {
    channel: String,
    here: BTreeSet<String>,
    empty: Option<Instant>,
    owner: Option<Owner>,
    // Who the owner has let use a private browser: everyone in the channel, or these.
    everyone: bool,
    let_in: BTreeSet<String>,
}

// Whose data a private browser shows. It isn't kept open for anyone else.
struct Owner {
    sid: String,
    gryt: String,
}

impl Open {
    // Nobody uses someone's browser while they're out of the channel, even if they had let others in.
    fn users(&self, people: &HashSet<String>) -> BTreeSet<String> {
        let Some(o) = &self.owner else { return people.iter().cloned().collect() };
        if !people.contains(&o.sid) {
            return BTreeSet::new();
        }
        people.iter().filter(|p| **p == o.sid || self.everyone || self.let_in.contains(*p)).cloned().collect()
    }

    // Taking one person out while everyone is in leaves the others in, but nobody who comes later.
    fn let_in(&mut self, who: &str, on: bool, people: &HashSet<String>) {
        if self.everyone && !on {
            self.everyone = false;
            self.let_in = people.iter().cloned().collect();
        }
        if !on {
            self.let_in.remove(who);
        } else if people.contains(who) {
            self.let_in.insert(who.into());
        }
    }

    fn wanted(&self, people: &HashSet<String>) -> bool {
        self.owner.as_ref().map_or(!people.is_empty(), |o| people.contains(&o.sid))
    }
}

impl Inner {
    // Returns how long to wait before looking again, while the ones it is open for are gone.
    fn settle(&mut self, people: &HashSet<String>, linger: Duration, now: Instant) -> Option<Duration> {
        let open = self.open.as_mut()?;
        open.here.retain(|p| people.contains(p));
        open.let_in.retain(|p| people.contains(p));
        if open.wanted(people) {
            open.empty = None;
            return None;
        }
        let fresh = open.empty.is_none();
        let left = linger.saturating_sub(now.saturating_duration_since(*open.empty.get_or_insert(now)));
        if left.is_zero() {
            self.open = None;
            return None;
        }
        fresh.then_some(left)
    }
}

impl Shared {
    pub(crate) fn is_in(&self, channel: &str) -> bool {
        self.0.lock().unwrap().open.as_ref().is_some_and(|o| o.channel == channel)
    }
}

fn channel_of(c: &Client) -> Option<&str> {
    Some(c.voice.voice_channel_id.as_str()).filter(|v| c.voice.has_joined_channel && !v.is_empty())
}

fn people_in(clients: &HashMap<String, Client>, channel: &str) -> HashSet<String> {
    clients.values().filter(|c| !c.browser && channel_of(c) == Some(channel)).filter_map(|c| c.server_user_id.clone()).collect()
}

fn host_in(clients: &HashMap<String, Client>) -> Option<(&String, &Client)> {
    clients.iter().filter(|(_, c)| c.browser && c.server_user_id.is_some()).max_by_key(|(_, c)| c.seq)
}

pub(crate) fn host_id(state: &State) -> Option<String> {
    host_in(&state.clients.lock().unwrap()).and_then(|(_, c)| c.server_user_id.clone())
}

pub(crate) fn settle(state: &State) {
    if state.cfg.browser_id.is_none() {
        return;
    }
    let mut clients = state.clients.lock().unwrap().clone();
    clients.retain(|_, c| c.permissions.is_some());
    let sockets: HashMap<String, Conn> = state.sockets.lock().unwrap().clone();
    let host = host_in(&clients).map(|(id, c)| (id.clone(), c.clone()));
    let mut inner = state.browser.0.lock().unwrap();
    let was = inner.open.as_ref().map(|o| o.channel.clone());
    let people = was.as_deref().map(|c| people_in(&clients, c)).unwrap_or_default();
    if let Some(left) = inner.settle(&people, state.cfg.browser_linger, Instant::now())
        && let (Some(weak), Ok(rt)) = (state.this.get().cloned(), tokio::runtime::Handle::try_current())
    {
        rt.spawn(async move {
            tokio::time::sleep(left + Duration::from_millis(50)).await;
            if let Some(state) = weak.upgrade() {
                settle(&state);
            }
        });
    }
    let channel = inner.open.as_ref().map(|o| o.channel.clone());
    let owner = inner.open.as_ref().and_then(|o| o.owner.as_ref());
    let owner_id = owner.map(|o| &o.sid);
    let users = inner.open.as_ref().map(|o| o.users(&people)).unwrap_or_default();
    let everyone = inner.open.as_ref().is_some_and(|o| o.everyone);
    if let Some((id, _)) = &host {
        let room = json!({ "channelId": channel, "profile": owner.map(|o| crate::browser_process::profile_of(&o.gryt)), "ownerId": owner_id, "users": users });
        let told = Some((id.clone(), room.to_string()));
        if inner.told != told
            && let Some(conn) = sockets.get(id)
        {
            conn.emit("browser:room", room);
            inner.told = told;
        }
    }
    let owner_id = inner.open.as_ref().and_then(|o| o.owner.as_ref()).map(|o| &o.sid);
    let live = host.as_ref().is_some_and(|(_, c)| channel.is_some() && channel_of(c) == channel.as_deref() && c.voice.screen_share_enabled);
    let here: Vec<&String> = inner.open.iter().flat_map(|o| &o.here).collect();
    let away = json!({ "available": host.is_some() }).to_string();
    let shown = json!({ "available": host.is_some(), "channelId": channel, "hostId": host.as_ref().map(|(_, c)| &c.server_user_id), "live": live, "here": here, "ownerId": owner_id, "users": users, "everyone": everyone }).to_string();
    let mut out = vec![];
    {
        let db = state.db.as_ref().map(|d| d.lock().unwrap());
        for (id, c) in clients.iter().filter(|(_, c)| !c.browser) {
            let sees = channel.as_ref().zip(db.as_ref()).is_some_and(|(channel, db)| {
                channel_of(c) == Some(channel) || crate::permissions::visible_channel_ids(db, c.server_user_id.as_deref(), c.gryt_user_id.as_deref()).contains(channel)
            });
            let text = if sees { &shown } else { &away };
            if inner.sent.get(id) != Some(text)
                && let Some(conn) = sockets.get(id)
            {
                inner.sent.insert(id.clone(), text.clone());
                out.push((conn.clone(), text.clone()));
            }
        }
    }
    inner.sent.retain(|id, _| clients.contains_key(id));
    drop(inner);
    for (conn, text) in out {
        conn.emit("browser:state", serde_json::from_str(&text).unwrap_or_default());
    }
}

fn refuse(conn: &Conn, message: &str) {
    conn.emit("browser:error", json!({ "message": message }));
}

// The voice channel this connection is in, when it has the permission there.
fn may(state: &State, conn: &Conn, permission: crate::permissions::Permission) -> Result<(String, String), &'static str> {
    let c = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| !c.browser && c.permissions.is_some()).ok_or("You're not signed in to this server.")?;
    let (Some(sid), Some(channel)) = (c.server_user_id.clone(), channel_of(&c)) else { return Err("Join a voice channel first.") };
    if channel.starts_with("dm_") {
        return Err("The browser only works in voice channels.");
    }
    let db = state.db.as_ref().ok_or("The server isn't ready yet.")?.lock().unwrap();
    if !crate::permissions::may_in_channel(&db, channel, Some(&sid), permission, c.gryt_user_id.as_deref()) {
        return Err(match permission {
            "open_private_browser" => "You don't have permission to open a private browser here.",
            "open_public_browser" => "You don't have permission to open a public browser here.",
            _ => "You don't have permission to join a browser here.",
        });
    }
    Ok((sid, channel.to_string()))
}

pub(crate) fn open(state: &State, conn: &Conn, p: &Value) {
    let private = p["private"] == true;
    let (sid, channel) = match may(state, conn, if private { "open_private_browser" } else { "open_public_browser" }) {
        Ok(m) => m,
        Err(e) => return refuse(conn, e),
    };
    {
        let clients = state.clients.lock().unwrap().clone();
        if host_in(&clients).is_none() {
            return refuse(conn, "The browser isn't running on this server.");
        }
        let owner = match (private, clients.get(&conn.id).and_then(|c| c.gryt_user_id.clone())) {
            (false, _) => None,
            (true, Some(gryt)) => Some(Owner { sid: sid.clone(), gryt }),
            (true, None) => return refuse(conn, "You're not signed in to this server."),
        };
        let mut inner = state.browser.0.lock().unwrap();
        match &mut inner.open {
            Some(o) if o.wanted(&people_in(&clients, &o.channel)) => {
                if o.channel != channel {
                    return refuse(conn, "The browser is in use in another channel.");
                }
                o.here.insert(sid);
            }
            _ => inner.open = Some(Open { channel, here: BTreeSet::from([sid]), empty: None, owner, everyone: false, let_in: BTreeSet::new() }),
        }
    }
    settle(state);
}

pub(crate) fn close(state: &State, conn: &Conn) {
    if !owns(state, conn) {
        match may(state, conn, "open_public_browser") {
            Ok((_, channel)) => {
                let mut inner = state.browser.0.lock().unwrap();
                match &inner.open {
                    Some(o) if o.owner.is_some() => return refuse(conn, "Only the person who opened a private browser can close it."),
                    Some(o) if o.channel == channel => inner.open = None,
                    _ => {}
                }
            }
            Err(e) => return refuse(conn, e),
        }
    } else {
        state.browser.0.lock().unwrap().open = None;
    }
    settle(state);
}

fn owns(state: &State, conn: &Conn) -> bool {
    let me = state.clients.lock().unwrap().get(&conn.id).filter(|c| !c.browser).and_then(|c| c.server_user_id.clone());
    let inner = state.browser.0.lock().unwrap();
    me.is_some() && inner.open.as_ref().and_then(|o| o.owner.as_ref()).map(|o| &o.sid) == me.as_ref()
}

// Letting everyone in the channel use a private browser, or no longer.
pub(crate) fn share(state: &State, conn: &Conn, p: &Value) {
    if !owns(state, conn) {
        return refuse(conn, "Only the person who opened a private browser can let others use it.");
    }
    if let Some(o) = &mut state.browser.0.lock().unwrap().open {
        o.everyone = p["everyone"] == true;
        o.let_in.clear();
    }
    settle(state);
}

pub(crate) fn let_in(state: &State, conn: &Conn, p: &Value) {
    if !owns(state, conn) {
        return refuse(conn, "Only the person who opened a private browser can let others use it.");
    }
    let clients = state.clients.lock().unwrap().clone();
    if let (Some(o), Some(who)) = (&mut state.browser.0.lock().unwrap().open, p["userId"].as_str()) {
        let people = people_in(&clients, &o.channel);
        o.let_in(who, p["on"] == true, &people);
    }
    settle(state);
}

pub(crate) fn here(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| !c.browser) else { return };
    let (Some(sid), Some(channel)) = (c.server_user_id.clone(), channel_of(&c)) else { return };
    if let Some(o) = state.browser.0.lock().unwrap().open.as_mut().filter(|o| o.channel == channel) {
        if p["in"] == true {
            o.here.insert(sid);
        } else {
            o.here.remove(&sid);
        }
    }
    settle(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINGER: Duration = Duration::from_secs(300);

    fn opened() -> Inner {
        Inner { open: Some(Open { channel: "voice".into(), here: BTreeSet::from(["mia".into(), "leo".into()]), empty: None, owner: None, everyone: false, let_in: BTreeSet::new() }), ..Default::default() }
    }

    fn private() -> Inner {
        let mut b = opened();
        let o = b.open.as_mut().unwrap();
        o.owner = Some(Owner { sid: "mia".into(), gryt: "g".into() });
        b
    }

    #[test]
    fn a_private_browser_goes_when_its_owner_does() {
        let (mut b, t, leo) = (private(), Instant::now(), HashSet::from(["leo".to_string()]));
        assert!(b.settle(&HashSet::from(["mia".into(), "leo".into()]), LINGER, t).is_none());
        assert_eq!(b.settle(&leo, LINGER, t), Some(LINGER), "leo staying doesn't keep it open");
        b.settle(&leo, LINGER, t + LINGER);
        assert!(b.open.is_none());
    }

    #[test]
    fn others_only_use_it_while_the_owner_lets_them_and_is_there() {
        let (mut b, both, leo) = (private(), group(&["mia", "leo"]), group(&["leo"]));
        let o = b.open.as_mut().unwrap();
        assert_eq!(users(o, &both), ["mia"]);
        o.everyone = true;
        assert_eq!((users(o, &both), users(o, &leo)), (vec!["leo".to_string(), "mia".into()], vec![]));
        assert_eq!(users(&opened().open.unwrap(), &leo), ["leo"]);
    }

    #[test]
    fn the_owner_picks_people_one_by_one() {
        let (mut b, all) = (private(), group(&["mia", "leo", "kim"]));
        let o = b.open.as_mut().unwrap();
        o.let_in("leo", true, &all);
        o.let_in("someone-elsewhere", true, &all);
        assert_eq!((users(o, &all), o.let_in.len()), (vec!["leo".to_string(), "mia".into()], 1));
        o.let_in("leo", false, &all);
        assert_eq!(users(o, &all), ["mia"]);
        o.everyone = true;
        o.let_in("leo", false, &all);
        assert_eq!((users(o, &all), o.everyone), (vec!["kim".to_string(), "mia".into()], false));
        assert_eq!(users(o, &group(&["mia", "kim", "tor"])), ["kim", "mia"], "who comes later isn't let in");
    }

    #[test]
    fn leaving_the_call_takes_someone_off_the_list() {
        let (mut b, all, t) = (private(), group(&["mia", "leo"]), Instant::now());
        b.open.as_mut().unwrap().let_in("leo", true, &all);
        b.settle(&group(&["mia"]), LINGER, t);
        b.settle(&all, LINGER, t);
        assert_eq!(users(b.open.as_ref().unwrap(), &all), ["mia"]);
    }

    fn group(all: &[&str]) -> HashSet<String> {
        all.iter().map(|p| p.to_string()).collect()
    }

    fn users(o: &Open, people: &HashSet<String>) -> Vec<String> {
        o.users(people).into_iter().collect()
    }

    #[test]
    fn it_stays_a_while_after_the_last_person_leaves() {
        let (mut b, t) = (opened(), Instant::now());
        assert_eq!(b.settle(&HashSet::new(), LINGER, t), Some(LINGER));
        assert_eq!(b.settle(&HashSet::new(), LINGER, t + LINGER / 2), None);
        assert!(b.open.is_some());
        b.settle(&HashSet::new(), LINGER, t + LINGER);
        assert!(b.open.is_none());
    }

    #[test]
    fn someone_coming_back_starts_the_wait_over() {
        let (mut b, t) = (opened(), Instant::now());
        b.settle(&HashSet::new(), LINGER, t);
        b.settle(&HashSet::from(["mia".into()]), LINGER, t + LINGER / 2);
        assert_eq!(b.settle(&HashSet::new(), LINGER, t + LINGER), Some(LINGER));
        assert!(b.open.is_some());
    }

    #[test]
    fn leaving_the_channel_leaves_the_browser() {
        let mut b = opened();
        b.settle(&HashSet::from(["leo".into()]), LINGER, Instant::now());
        assert_eq!(b.open.unwrap().here, BTreeSet::from(["leo".into()]));
    }

    #[test]
    fn the_browser_is_not_one_of_the_people() {
        let mut person = Client { server_user_id: Some("mia".into()), ..Default::default() };
        (person.voice.has_joined_channel, person.voice.voice_channel_id) = (true, "voice".into());
        let host = Client { server_user_id: Some("host".into()), browser: true, ..person.clone() };
        let clients = HashMap::from([("a".to_string(), person), ("b".to_string(), host)]);
        assert_eq!(people_in(&clients, "voice"), HashSet::from(["mia".into()]));
        assert_eq!(host_in(&clients).unwrap().0, "b");
        assert_eq!(crate::details::public_client_list(&clients, None).len(), 1);
    }
}
