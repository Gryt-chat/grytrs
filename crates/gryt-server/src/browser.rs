use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::channel_browser::DataKey;
use serde_json::{Value, json};

use crate::http::{Client, State};
use crate::permissions::Permission;
use crate::socket::Conn;

#[derive(Default)]
pub(crate) struct Shared(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    open: Option<Open>,
    // Which connection the host was last heard on, and what it was told.
    told: Option<(String, String)>,
    sent: HashMap<String, String>,
    // Who may join it and who may use it, as of the last look.
    joiners: HashSet<String>,
    users: BTreeSet<String>,
    // Whom the SFU was last told to keep the browser's picture from.
    kept_from: HashSet<String>,
}

struct Open {
    channel: String,
    opened: i64,
    opener: String,
    here: BTreeSet<String>,
    // Those of them who hear it without taking its picture.
    listening: BTreeSet<String>,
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
    // Held for as long as the browser is open, and never written down.
    key: DataKey,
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

    fn opens_with(&self) -> Permission {
        if self.owner.is_some() { "open_private_browser" } else { "open_public_browser" }
    }

    // Everyone in the channel who may join it. Whoever opened it may, for as long as they may open one.
    fn joiners(&self, people: &HashSet<String>, may: impl Fn(&str, Permission) -> bool) -> HashSet<String> {
        if self.owner.as_ref().is_some_and(|o| !may(&o.sid, "open_private_browser")) {
            return HashSet::new();
        }
        people.iter().filter(|p| may(p, "join_browser") || **p == self.opener && may(p, self.opens_with())).cloned().collect()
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
        open.listening.retain(|p| people.contains(p));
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
    pub(crate) fn may_use(&self, sid: &str) -> bool {
        self.0.lock().unwrap().users.contains(sid)
    }

    pub(crate) fn may_join(&self, sid: &str) -> bool {
        self.0.lock().unwrap().joiners.contains(sid)
    }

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

fn joiners_of(state: &State, clients: &HashMap<String, Client>, o: &Open, people: &HashSet<String>) -> HashSet<String> {
    let Some(db) = &state.db else { return HashSet::new() };
    let db = db.lock().unwrap();
    let gryt = |sid: &str| clients.values().find(|c| c.server_user_id.as_deref() == Some(sid)).and_then(|c| c.gryt_user_id.as_deref());
    o.joiners(people, |sid, p| crate::permissions::may_in_channel(&db, &o.channel, Some(sid), p, gryt(sid)))
}

fn keep(state: &State, inner: &mut Inner, room: &str, sid: &str, host: &str, out: bool) {
    let Some(sfu) = state.sfu.get() else { return };
    let from: &[String] = if out { &[host.to_string()] } else { &[] };
    if sfu.hidden_peers(&crate::voice::sfu_room_id(state, room), sid, from) {
        if out { inner.kept_from.insert(sid.into()) } else { inner.kept_from.remove(sid) };
    }
}

// For someone on their way into a call, before they can receive anything from it.
pub(crate) fn keep_from(state: &State, room: &str, sid: &str, gryt: Option<&str>) {
    if state.cfg.browser_id.is_none() {
        return;
    }
    let host = host_id(state);
    let mut inner = state.browser.0.lock().unwrap();
    inner.kept_from.remove(sid);
    let (Some(host), Some(db)) = (host, &state.db) else { return };
    let out = !crate::permissions::may_in_channel(&db.lock().unwrap(), room, Some(sid), "join_browser", gryt);
    keep(state, &mut inner, room, sid, &host, out);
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
    let joiners = inner.open.as_ref().map(|o| joiners_of(state, &clients, o, &people)).unwrap_or_default();
    if let Some(left) = inner.settle(&joiners, state.cfg.browser_linger, Instant::now())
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
    if let (Some(room), Some(sid)) = (&channel, host.as_ref().and_then(|(_, c)| c.server_user_id.as_ref())) {
        for p in &people {
            if inner.kept_from.contains(p) == joiners.contains(p) {
                keep(state, &mut inner, room, p, sid, !joiners.contains(p));
            }
        }
    }
    let owner = inner.open.as_ref().and_then(|o| o.owner.as_ref());
    let owner_id = owner.map(|o| &o.sid);
    let users = inner.open.as_ref().map(|o| o.users(&joiners)).unwrap_or_default();
    let everyone = inner.open.as_ref().is_some_and(|o| o.everyone);
    if let Some((id, _)) = &host {
        let room = json!({ "channelId": channel, "profile": owner.map(|o| crate::browser_process::profile_of(&o.gryt)), "key": owner.map(|o| o.key.text()), "ownerId": owner_id, "users": users });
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
    let listening: Vec<&String> = inner.open.iter().flat_map(|o| &o.listening).collect();
    let kept_out: BTreeSet<&String> = if channel.is_some() { people.difference(&joiners).collect() } else { BTreeSet::new() };
    let away = json!({ "available": host.is_some() }).to_string();
    let shown = json!({ "available": host.is_some(), "channelId": channel, "openedAt": inner.open.as_ref().map(|o| o.opened), "hostId": host.as_ref().map(|(_, c)| &c.server_user_id), "live": live, "here": here, "listening": listening, "ownerId": owner_id, "users": users, "keptOut": kept_out, "everyone": everyone }).to_string();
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
    (inner.joiners, inner.users) = (joiners.clone(), users);
    let room = inner.open.as_ref().map(|o| o.owner.as_ref().map_or("public".into(), |o| crate::browser_process::profile_of(&o.gryt).as_str().unwrap_or_default().to_string()));
    state.browser_page.settle(room);
    inner.sent.retain(|id, _| clients.contains_key(id));
    drop(inner);
    for (conn, text) in out {
        conn.emit("browser:state", serde_json::from_str(&text).unwrap_or_default());
    }
}

#[track_caller]
fn refuse(conn: &Conn, message: &str) {
    conn.emit("browser:error", json!({ "message": message }));
}

// The voice channel this connection is in, when it has the permission there.
fn may(state: &State, conn: &Conn, permission: Permission) -> Result<(String, String), &'static str> {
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
        let key = DataKey::parse(&p["key"]);
        if private && key.is_none() {
            return refuse(conn, "Update the app to open a private browser here.");
        }
        let owner = match key.filter(|_| private).zip(clients.get(&conn.id).and_then(|c| c.gryt_user_id.clone())) {
            None if !private => None,
            Some((key, gryt)) => Some(Owner { sid: sid.clone(), gryt, key }),
            None => return refuse(conn, "You're not signed in to this server."),
        };
        let mut inner = state.browser.0.lock().unwrap();
        let joiners = inner.open.as_ref().map(|o| joiners_of(state, &clients, o, &people_in(&clients, &o.channel))).unwrap_or_default();
        match &mut inner.open {
            Some(o) if o.wanted(&joiners) => {
                if o.channel != channel {
                    return refuse(conn, "The browser is in use in another channel.");
                }
                if !joiners.contains(&sid) {
                    return refuse(conn, "Someone has opened the browser already, and you don't have permission to join it.");
                }
                o.here.insert(sid);
            }
            _ => inner.open = Some(Open { channel, opened: crate::time::now_ms(), opener: sid.clone(), here: BTreeSet::from([sid]), listening: BTreeSet::new(), empty: None, owner, everyone: false, let_in: BTreeSet::new() }),
        }
    }
    settle(state);
}

pub(crate) fn close(state: &State, conn: &Conn) {
    if !owns(state, conn) {
        match may(state, conn, "join_browser") {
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
        let joiners = joiners_of(state, &clients, o, &people_in(&clients, &o.channel));
        if p["on"] == true && !joiners.contains(who) {
            return refuse(conn, "They don't have permission to join a browser here.");
        }
        o.let_in(who, p["on"] == true, &joiners);
    }
    settle(state);
}

pub(crate) fn here(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| !c.browser) else { return };
    let (Some(sid), Some(channel)) = (c.server_user_id.clone(), channel_of(&c)) else { return };
    let mut inner = state.browser.0.lock().unwrap();
    let joins = inner.joiners.contains(&sid);
    if let Some(o) = inner.open.as_mut().filter(|o| o.channel == channel) {
        if p["in"] == true && joins {
            if p["listening"] == true { o.listening.insert(sid.clone()) } else { o.listening.remove(&sid) };
            o.here.insert(sid);
        } else {
            o.listening.remove(&sid);
            o.here.remove(&sid);
        }
    }
    drop(inner);
    settle(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINGER: Duration = Duration::from_secs(300);

    fn opened() -> Inner {
        Inner { open: Some(Open { channel: "voice".into(), opened: 1, opener: "mia".into(), here: BTreeSet::from(["mia".into(), "leo".into()]), listening: BTreeSet::from(["leo".into()]), empty: None, owner: None, everyone: false, let_in: BTreeSet::new() }), ..Default::default() }
    }

    fn private() -> Inner {
        let mut b = opened();
        let o = b.open.as_mut().unwrap();
        o.owner = Some(Owner { sid: "mia".into(), gryt: "g".into(), key: [7; 32].into() });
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
        assert!(b.open.as_ref().unwrap().listening.is_empty());
        assert_eq!(users(b.open.as_ref().unwrap(), &all), ["mia"]);
    }

    #[test]
    fn joining_takes_a_permission_and_opening_brings_it_along() {
        let all = group(&["mia", "leo", "kim"]);
        let joiners = |o: &Open, held: &[(&str, &str)]| {
            let mut j: Vec<_> = o.joiners(&all, |who, p| held.contains(&(who, p))).into_iter().collect();
            j.sort();
            j
        };
        let (public, private) = (opened().open.unwrap(), private().open.unwrap());
        assert_eq!(joiners(&public, &[("leo", "join_browser"), ("mia", "open_public_browser"), ("kim", "share_screen")]), ["leo", "mia"]);
        assert!(joiners(&public, &[("mia", "open_private_browser"), ("kim", "open_public_browser")]).is_empty(), "only for the one they opened");
        assert_eq!(joiners(&private, &[("leo", "join_browser"), ("mia", "open_private_browser")]), ["leo", "mia"]);
        assert!(joiners(&private, &[("leo", "join_browser"), ("mia", "join_browser")]).is_empty(), "it closes when its owner may no longer open one");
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
