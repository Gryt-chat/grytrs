use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::channel_browser::{Access, Can, DataKey};
use serde_json::{Value, json};

use crate::http::{Client, State};
use crate::permissions::Permission;
use crate::socket::Conn;

#[derive(Default)]
pub(crate) struct Shared(Mutex<Inner>);

#[derive(Default)]
struct Inner {
    // One for each browser program this server runs, open or not.
    slots: Vec<Slot>,
    // What each connection was last told.
    sent: HashMap<String, String>,
    // Whose pictures the SFU was last told to keep from each person.
    kept: HashMap<String, BTreeSet<String>>,
}

#[derive(Default)]
struct Slot {
    // The program's identity, and who it is on this server while it's signed in.
    id: String,
    host: Option<String>,
    open: Option<Open>,
    // Which connection the host was last heard on, and what it was told.
    told: Option<(String, String)>,
    // Who may join it, and what each person may do in it, as of the last look.
    joiners: HashSet<String>,
    users: BTreeMap<String, Can>,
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
    // What the owner of a private one lets each person do, and everyone they haven't said anything about.
    access: HashMap<String, Access>,
    others: Access,
    // What everybody the owner lets in may do.
    guests: Can,
    asking: BTreeSet<String>,
    // What's in it is there next time. Not in incognito, and not for a second public one in a channel.
    kept: bool,
}

// Whose data a private browser shows. It isn't kept open for anyone else.
struct Owner {
    sid: String,
    gryt: String,
    // Held for as long as the browser is open, and never written down.
    key: DataKey,
}

impl Open {
    fn access_of(&self, who: &str) -> Access {
        match &self.owner {
            Some(o) if o.sid != who => self.access.get(who).copied().unwrap_or(self.others),
            _ => Access::Use,
        }
    }

    // Nobody uses someone's browser while they're out of the channel, even if they had let others in.
    fn users(&self, people: &HashSet<String>, may: impl Fn(&str, Permission) -> bool) -> BTreeMap<String, Can> {
        if self.owner.as_ref().is_some_and(|o| !people.contains(&o.sid)) {
            return BTreeMap::new();
        }
        let can = |who: &str| match &self.owner {
            Some(o) if o.sid == who => Can::ALL,
            Some(_) => self.guests,
            None => Can::ROLES.iter().filter(|(_, p)| may(who, p)).fold(Can(0), |all, (c, _)| all.and(*c)),
        };
        people.iter().filter(|p| self.access_of(p) == Access::Use).map(|p| (p.clone(), can(p))).filter(|(_, c)| *c != Can(0)).collect()
    }

    fn opens_with(&self) -> Permission {
        if self.owner.is_some() { "open_private_browser" } else { "open_public_browser" }
    }

    // Everyone in the channel who may join it. Whoever opened it may, for as long as they may open one.
    fn joiners(&self, people: &HashSet<String>, may: impl Fn(&str, Permission) -> bool) -> HashSet<String> {
        if self.owner.as_ref().is_some_and(|o| !may(&o.sid, "open_private_browser")) {
            return HashSet::new();
        }
        people.iter().filter(|p| self.access_of(p) > Access::No).filter(|p| may(p, "join_browser") || **p == self.opener && may(p, self.opens_with())).cloned().collect()
    }

    fn wanted(&self, people: &HashSet<String>) -> bool {
        self.owner.as_ref().map_or(!people.is_empty(), |o| people.contains(&o.sid))
    }
}

impl Inner {
    fn fill(&mut self, ids: &[String]) {
        for id in ids.iter().skip(self.slots.len()) {
            self.slots.push(Slot { id: id.clone(), ..Default::default() });
        }
    }

    // The one somebody means: the one they name, or the one they're in, or any in their channel.
    fn meant(&mut self, host: Option<&str>, channel: &str, sid: &str) -> Option<&mut Slot> {
        let there = |s: &Slot| s.open.as_ref().is_some_and(|o| o.channel == channel);
        let at = match host {
            Some(h) => self.slots.iter().position(|s| s.host.as_deref() == Some(h) && there(s)),
            None => {
                let within = |s: &Slot| there(s) && s.open.as_ref().is_some_and(|o| o.here.contains(sid));
                self.slots.iter().position(within).or(self.slots.iter().position(there))
            }
        };
        at.map(|i| &mut self.slots[i])
    }
}

impl Slot {
    // Returns how long to wait before looking again, while the ones it is open for are gone.
    fn settle(&mut self, people: &HashSet<String>, there: &HashSet<String>, linger: Duration, now: Instant) -> Option<Duration> {
        let open = self.open.as_mut()?;
        open.here.retain(|p| people.contains(p));
        open.listening.retain(|p| people.contains(p));
        // Someone who was told no doesn't get in by leaving the call and coming back.
        open.access.retain(|p, a| there.contains(p) || *a == Access::No);
        open.asking = open.asking.iter().filter(|p| there.contains(*p) && open.access_of(p) == Access::No).cloned().collect();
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
        self.0.lock().unwrap().slots.iter().any(|s| s.users.get(sid).is_some_and(|c| c.has(Can::USE)))
    }

    pub(crate) fn sees_past(&self, sid: &str, host: &str) -> bool {
        self.0.lock().unwrap().slots.iter().filter(|s| s.host.as_deref() == Some(host)).filter_map(|s| s.open.as_ref()).any(|o| o.owner.as_ref().is_none_or(|o| o.sid == sid))
    }

    // The browser whose pages somebody asks for: the one they name, or the one they're in. None when it isn't for them.
    pub(crate) fn seen_by(&self, sid: &str, host: Option<&str>) -> Option<String> {
        let inner = self.0.lock().unwrap();
        let within = |s: &&Slot| s.open.as_ref().is_some_and(|o| o.here.contains(sid));
        let mut may = inner.slots.iter().filter(|s| s.joiners.contains(sid) && host.is_none_or(|h| s.host.as_deref() == Some(h)));
        may.clone().find(within).or_else(|| may.next()).and_then(|s| s.host.clone())
    }

    pub(crate) fn is_in(&self, channel: &str, id: Option<&str>) -> bool {
        self.0.lock().unwrap().slots.iter().any(|s| Some(s.id.as_str()) == id && s.open.as_ref().is_some_and(|o| o.channel == channel))
    }
}

fn channel_of(c: &Client) -> Option<&str> {
    Some(c.voice.voice_channel_id.as_str()).filter(|v| c.voice.has_joined_channel && !v.is_empty())
}

fn people_in(clients: &HashMap<String, Client>, channel: &str) -> HashSet<String> {
    clients.values().filter(|c| !c.browser && channel_of(c) == Some(channel)).filter_map(|c| c.server_user_id.clone()).collect()
}

fn host_in<'a>(clients: &'a HashMap<String, Client>, id: &str) -> Option<(&'a String, &'a Client)> {
    clients.iter().filter(|(_, c)| c.browser && c.gryt_user_id.as_deref() == Some(id) && c.server_user_id.is_some()).max_by_key(|(_, c)| c.seq)
}

fn joiners_of(state: &State, clients: &HashMap<String, Client>, o: &Open, people: &HashSet<String>) -> HashSet<String> {
    let Some(db) = &state.db else { return HashSet::new() };
    let db = db.lock().unwrap();
    o.joiners(people, |sid, p| may_there(&db, clients, o, sid, p))
}

fn users_of(state: &State, clients: &HashMap<String, Client>, o: &Open, joiners: &HashSet<String>) -> BTreeMap<String, Can> {
    let Some(db) = &state.db else { return BTreeMap::new() };
    let db = db.lock().unwrap();
    o.users(joiners, |sid, p| may_there(&db, clients, o, sid, p))
}

fn may_there(db: &rusqlite::Connection, clients: &HashMap<String, Client>, o: &Open, sid: &str, p: Permission) -> bool {
    let gryt = clients.values().find(|c| c.server_user_id.as_deref() == Some(sid)).and_then(|c| c.gryt_user_id.as_deref());
    crate::permissions::may_in_channel(db, &o.channel, Some(sid), p, gryt)
}

// Someone gets no picture and no sound from these browsers.
fn keep(state: &State, inner: &mut Inner, room: &str, sid: &str, hosts: BTreeSet<String>) {
    let Some(sfu) = state.sfu.get() else { return };
    let from: Vec<String> = hosts.iter().cloned().collect();
    if sfu.hidden_peers(&crate::voice::sfu_room_id(state, room), sid, &from) {
        if hosts.is_empty() { inner.kept.remove(sid) } else { inner.kept.insert(sid.into(), hosts) };
    }
}

// For someone on their way into a call, before they can receive anything from it.
pub(crate) fn keep_from(state: &State, room: &str, sid: &str, gryt: Option<&str>) {
    let all: BTreeSet<String> = hosts(state).into_iter().collect();
    let Some(db) = state.db.as_ref().filter(|_| !all.is_empty()) else { return };
    let mut inner = state.browser.0.lock().unwrap();
    inner.kept.remove(sid);
    let out = !crate::permissions::may_in_channel(&db.lock().unwrap(), room, Some(sid), "join_browser", gryt);
    let hidden = |s: &Slot| s.open.as_ref().is_some_and(|o| o.channel == room && o.access_of(sid) == Access::No);
    let from = if out { all } else { inner.slots.iter().filter(|s| hidden(s)).filter_map(|s| s.host.clone()).collect() };
    keep(state, &mut inner, room, sid, from);
}

// Every browser that's signed in, as this server names them.
pub(crate) fn hosts(state: &State) -> Vec<String> {
    let clients = state.clients.lock().unwrap();
    state.cfg.browser_ids.iter().filter_map(|id| host_in(&clients, id)?.1.server_user_id.clone()).collect()
}

struct Look {
    channel: Option<String>,
    here: BTreeSet<String>,
    told: Value,
}

pub(crate) fn settle(state: &State) {
    if state.cfg.browser_ids.is_empty() {
        return;
    }
    let mut clients = state.clients.lock().unwrap().clone();
    clients.retain(|_, c| c.permissions.is_some());
    let sockets: HashMap<String, Conn> = state.sockets.lock().unwrap().clone();
    let mut inner = state.browser.0.lock().unwrap();
    inner.fill(&state.cfg.browser_ids);
    let looks: Vec<Look> = inner.slots.iter_mut().map(|s| settle_one(state, &clients, &sockets, s)).collect();
    let mut away: HashMap<String, (String, BTreeSet<String>)> = HashMap::new();
    for s in &inner.slots {
        let (Some(o), Some(host)) = (&s.open, &s.host) else { continue };
        for p in people_in(&clients, &o.channel) {
            let kept = &mut away.entry(p.clone()).or_insert_with(|| (o.channel.clone(), BTreeSet::new())).1;
            if !s.joiners.contains(&p) {
                kept.insert(host.clone());
            }
        }
    }
    for (sid, (room, hosts)) in away {
        if inner.kept.get(&sid).cloned().unwrap_or_default() != hosts {
            keep(state, &mut inner, &room, &sid, hosts);
        }
    }
    let available = inner.slots.iter().any(|s| s.host.is_some());
    let free = inner.slots.iter().any(|s| s.host.is_some() && s.open.is_none());
    let mut out = vec![];
    {
        let db = state.db.as_ref().map(|d| d.lock().unwrap());
        for (id, c) in clients.iter().filter(|(_, c)| !c.browser) {
            let sees = |l: &&Look| {
                let Some((channel, db)) = l.channel.as_ref().zip(db.as_ref()) else { return false };
                channel_of(c) == Some(channel) || crate::permissions::visible_channel_ids(db, c.server_user_id.as_deref(), c.gryt_user_id.as_deref()).contains(channel)
            };
            let all: Vec<&Look> = looks.iter().filter(sees).collect();
            // An older app knows of one: the one this person is in, or one in their channel.
            let near = |l: &&&Look| (c.server_user_id.as_ref().is_some_and(|s| l.here.contains(s)), l.channel.as_deref() == channel_of(c));
            let mut told = all.iter().rev().max_by_key(near).map_or_else(|| json!({}), |l| l.told.clone());
            (told["available"], told["free"]) = (available.into(), free.into());
            told["all"] = all.iter().map(|l| l.told.clone()).collect();
            let text = told.to_string();
            if inner.sent.get(id) != Some(&text)
                && let Some(conn) = sockets.get(id)
            {
                inner.sent.insert(id.clone(), text);
                out.push((conn.clone(), told));
            }
        }
    }
    inner.sent.retain(|id, _| clients.contains_key(id));
    drop(inner);
    for (conn, told) in out {
        conn.emit("browser:state", told);
    }
}

fn settle_one(state: &State, clients: &HashMap<String, Client>, sockets: &HashMap<String, Conn>, slot: &mut Slot) -> Look {
    let host = host_in(clients, &slot.id).map(|(id, c)| (id.clone(), c.clone()));
    slot.host = host.as_ref().and_then(|(_, c)| c.server_user_id.clone());
    let people = slot.open.as_ref().map(|o| people_in(clients, &o.channel)).unwrap_or_default();
    let joiners = slot.open.as_ref().map(|o| joiners_of(state, clients, o, &people)).unwrap_or_default();
    if let Some(left) = slot.settle(&joiners, &people, state.cfg.browser_linger, Instant::now())
        && let (Some(weak), Ok(rt)) = (state.this.get().cloned(), tokio::runtime::Handle::try_current())
    {
        rt.spawn(async move {
            tokio::time::sleep(left + Duration::from_millis(50)).await;
            if let Some(state) = weak.upgrade() {
                settle(&state);
            }
        });
    }
    let o = slot.open.as_ref();
    let channel = o.map(|o| o.channel.clone());
    let owner = o.and_then(|o| o.owner.as_ref());
    let users = o.map(|o| users_of(state, clients, o, &joiners)).unwrap_or_default();
    let can: BTreeMap<&String, u8> = users.iter().map(|(who, c)| (who, c.0)).collect();
    if let Some((id, _)) = &host {
        let room = json!({ "channelId": channel, "profile": owner.map(|o| crate::browser_process::profile_of(&o.gryt)), "key": owner.map(|o| o.key.text()), "ownerId": owner.map(|o| &o.sid), "can": can, "kept": o.is_some_and(|o| o.kept) });
        let told = Some((id.clone(), room.to_string()));
        if slot.told != told
            && let Some(conn) = sockets.get(id)
        {
            conn.emit("browser:room", room);
            slot.told = told;
        }
    }
    let live = host.as_ref().is_some_and(|(_, c)| channel.is_some() && channel_of(c) == channel.as_deref() && c.voice.screen_share_enabled);
    let (hidden, kept_out): (BTreeSet<&String>, BTreeSet<&String>) = if channel.is_some() { people.difference(&joiners).partition(|p| o.is_some_and(|o| o.access_of(p) == Access::No)) } else { Default::default() };
    let here = o.map(|o| o.here.clone()).unwrap_or_default();
    let told = json!({ "available": host.is_some(), "channelId": channel, "openedAt": o.map(|o| o.opened), "openerId": o.map(|o| &o.opener), "hostId": slot.host, "live": live, "here": here, "listening": o.map(|o| &o.listening), "ownerId": owner.map(|o| &o.sid), "users": users.keys().collect::<Vec<_>>(), "can": can, "guests": o.map(|o| o.guests.0), "keptOut": kept_out, "hiddenFrom": hidden, "asking": o.map(|o| &o.asking), "incognito": o.is_some_and(|o| !o.kept) });
    if let Some(host) = &slot.host {
        let room = o.map(|o| o.owner.as_ref().map_or("public".into(), |o| crate::browser_process::profile_of(&o.gryt).as_str().unwrap_or_default().to_string()));
        state.browser_page.of(host).settle(room);
    }
    (slot.joiners, slot.users) = (joiners, users);
    Look { channel, here, told }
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
    let (private, incognito) = (p["private"] == true, p["incognito"] == true);
    let (sid, channel) = match may(state, conn, if private { "open_private_browser" } else { "open_public_browser" }) {
        Ok(m) => m,
        Err(e) => return refuse(conn, e),
    };
    {
        let clients = state.clients.lock().unwrap().clone();
        let mut inner = state.browser.0.lock().unwrap();
        inner.fill(&state.cfg.browser_ids);
        if !inner.slots.iter().any(|s| host_in(&clients, &s.id).is_some()) {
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
        let mut old = None;
        for (i, s) in inner.slots.iter_mut().enumerate() {
            let joiners = s.open.as_ref().map(|o| joiners_of(state, &clients, o, &people_in(&clients, &o.channel))).unwrap_or_default();
            let Some(o) = s.open.as_mut().filter(|o| o.wanted(&joiners)) else { continue };
            let theirs = private && o.kept != incognito && o.owner.as_ref().is_some_and(|w| w.sid == sid);
            // Somebody's own browser can only be open once, as two would save over each other.
            if theirs && o.channel != channel {
                return refuse(conn, "Your private browser is open in another channel.");
            }
            // An older app doesn't know there can be another one.
            if theirs || p["another"] != true && o.channel == channel {
                old = Some((i, joiners.contains(&sid)));
                break;
            }
        }
        // Nobody is in two at once.
        let leave = |s: &mut Slot| s.open.iter_mut().for_each(|o| drop((o.here.remove(&sid), o.listening.remove(&sid))));
        if let Some((i, may)) = old {
            if !may {
                return refuse(conn, "Someone has opened the browser already, and you don't have permission to join it.");
            }
            inner.slots.iter_mut().for_each(leave);
            inner.slots[i].open.iter_mut().for_each(|o| drop(o.here.insert(sid.clone())));
        } else {
            let unused = |s: &Slot| {
                let joiners = s.open.as_ref().map(|o| joiners_of(state, &clients, o, &people_in(&clients, &o.channel))).unwrap_or_default();
                host_in(&clients, &s.id).is_some() && s.open.as_ref().is_none_or(|o| !o.wanted(&joiners))
            };
            let Some(i) = inner.slots.iter().position(unused) else {
                return refuse(conn, "Every browser on this server is in use. Close one first.");
            };
            let taken = inner.slots.iter().filter_map(|s| s.open.as_ref()).any(|o| o.kept && o.owner.is_none() && o.channel == channel);
            let kept = !incognito && (private || !taken);
            inner.slots.iter_mut().for_each(leave);
            inner.slots[i].open = Some(Open { channel, opened: crate::time::now_ms(), opener: sid.clone(), here: BTreeSet::from([sid]), listening: BTreeSet::new(), empty: None, owner, access: HashMap::new(), others: Access::No, guests: Can::GUEST, asking: BTreeSet::new(), kept });
        }
    }
    settle(state);
}

// What a channel's public browser had saved goes with the channel. An open one saves it once more as it closes.
pub(crate) fn forget_channel(state: &State, channel: &str) {
    let file = state.cfg.data_dir.join("browser").join("channels").join(gryt_core::channel_browser::channel_file(channel));
    let _ = std::fs::remove_file(&file);
    tokio::spawn(async move {
        tokio::time::sleep(CLOSED_BY).await;
        let _ = std::fs::remove_file(file);
    });
}

const CLOSED_BY: Duration = Duration::from_secs(30);

// Runs this for the browser somebody means, when it's theirs.
fn owned(state: &State, conn: &Conn, p: &Value, work: impl FnOnce(&mut Slot)) -> bool {
    let Some(c) = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| !c.browser) else { return false };
    let Some(sid) = c.server_user_id else { return false };
    let mut inner = state.browser.0.lock().unwrap();
    let theirs = |s: &&mut Slot| s.open.as_ref().and_then(|o| o.owner.as_ref()).is_some_and(|o| o.sid == sid) && p["hostId"].as_str().is_none_or(|h| s.host.as_deref() == Some(h));
    inner.slots.iter_mut().find(theirs).map(work).is_some()
}

pub(crate) fn close(state: &State, conn: &Conn, p: &Value) {
    if !owned(state, conn, p, |s| s.open = None) {
        match may(state, conn, "join_browser") {
            Ok((sid, channel)) => {
                let mut inner = state.browser.0.lock().unwrap();
                if let Some(s) = inner.meant(p["hostId"].as_str(), &channel, &sid) {
                    if s.open.as_ref().is_some_and(|o| o.owner.is_some()) {
                        return refuse(conn, "Only the person who opened a private browser can close it.");
                    }
                    s.open = None;
                }
            }
            Err(e) => return refuse(conn, e),
        }
    }
    settle(state);
}

// The owner of a private browser says who may see it or use it, and what those who use it may do.
pub(crate) fn show(state: &State, conn: &Conn, p: &Value) {
    if let Some(can) = Can::parse(&p["guests"]) {
        if !owned(state, conn, p, |s| s.open.iter_mut().for_each(|o| o.guests = can)) {
            return refuse(conn, "Only the person who opened a private browser can show it to others.");
        }
        return settle(state);
    }
    let Some(access) = Access::parse(&p["access"]) else { return };
    let clients = state.clients.lock().unwrap().clone();
    let mut may = true;
    let theirs = owned(state, conn, p, |s| {
        let Some(o) = &mut s.open else { return };
        if let Some(who) = p["userId"].as_str() {
            o.asking.remove(who);
            o.access.insert(who.into(), access);
            may = access == Access::No || joiners_of(state, &clients, o, &people_in(&clients, &o.channel)).contains(who);
            if !may {
                o.access.remove(who);
            }
        } else {
            o.asking.clear();
            (o.access, o.others) = (HashMap::new(), access);
        }
    });
    if !theirs {
        return refuse(conn, "Only the person who opened a private browser can show it to others.");
    }
    if !may {
        return refuse(conn, "They don't have permission to join a browser here.");
    }
    settle(state);
}

pub(crate) fn ask(state: &State, conn: &Conn, p: &Value) {
    let (sid, channel) = match may(state, conn, "join_browser") {
        Ok(m) => m,
        Err(e) => return refuse(conn, e),
    };
    if let Some(o) = state.browser.0.lock().unwrap().meant(p["hostId"].as_str(), &channel, &sid).and_then(|s| s.open.as_mut()).filter(|o| o.access_of(&sid) == Access::No) {
        o.asking.insert(sid);
    }
    settle(state);
}

pub(crate) fn here(state: &State, conn: &Conn, p: &Value) {
    let Some(c) = state.clients.lock().unwrap().get(&conn.id).cloned().filter(|c| !c.browser) else { return };
    let (Some(sid), Some(channel)) = (c.server_user_id.clone(), channel_of(&c)) else { return };
    let mut inner = state.browser.0.lock().unwrap();
    let on = p["in"] == true;
    let host = inner.meant(p["hostId"].as_str(), channel, &sid).and_then(|s| s.host.clone());
    for s in &mut inner.slots {
        let (meant, joins) = (s.host == host, s.joiners.contains(&sid));
        let Some(o) = s.open.as_mut().filter(|_| host.is_some()) else { continue };
        if meant && on && joins {
            if p["listening"] == true { o.listening.insert(sid.clone()) } else { o.listening.remove(&sid) };
            o.here.insert(sid.clone());
        } else if meant || on {
            // Nobody is in two at once.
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

    fn opened() -> Slot {
        Slot { open: Some(Open { channel: "voice".into(), opened: 1, opener: "mia".into(), here: BTreeSet::from(["mia".into(), "leo".into()]), listening: BTreeSet::from(["leo".into()]), empty: None, owner: None, access: HashMap::new(), others: Access::No, guests: Can::GUEST, asking: BTreeSet::new(), kept: true }), ..Default::default() }
    }

    fn private() -> Slot {
        let mut b = opened();
        let o = b.open.as_mut().unwrap();
        o.owner = Some(Owner { sid: "mia".into(), gryt: "g".into(), key: [7; 32].into() });
        b
    }

    #[test]
    fn a_private_browser_goes_when_its_owner_does() {
        let (mut b, t, leo) = (private(), Instant::now(), HashSet::from(["leo".to_string()]));
        assert!(b.settle(&group(&["mia", "leo"]), &group(&["mia", "leo"]), LINGER, t).is_none());
        assert_eq!(b.settle(&leo, &leo, LINGER, t), Some(LINGER), "leo staying doesn't keep it open");
        b.settle(&leo, &leo, LINGER, t + LINGER);
        assert!(b.open.is_none());
    }

    #[test]
    fn others_only_use_it_while_the_owner_lets_them_and_is_there() {
        let (mut b, both, leo) = (private(), group(&["mia", "leo"]), group(&["leo"]));
        let o = b.open.as_mut().unwrap();
        assert_eq!(users(o, &both), ["mia"]);
        o.others = Access::Watch;
        assert_eq!(users(o, &both), ["mia"]);
        o.others = Access::Use;
        assert_eq!((users(o, &both), users(o, &leo)), (vec!["leo".to_string(), "mia".into()], vec![]));
        assert_eq!(users(&opened().open.unwrap(), &leo), ["leo"]);
    }

    #[test]
    fn the_owner_says_for_each_person() {
        let (mut b, all, t) = (private(), group(&["mia", "leo", "kim", "tor"]), Instant::now());
        let o = b.open.as_mut().unwrap();
        let sees = |o: &Open| o.joiners(&all, |_, _| true).into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>();
        assert_eq!(sees(o), ["mia"], "nobody sees it until it's shown");
        o.access = HashMap::from([("leo".into(), Access::Use), ("kim".into(), Access::Watch)]);
        assert_eq!((sees(o), users(o, &all)), (vec!["kim".into(), "leo".into(), "mia".into()], vec!["leo".to_string(), "mia".into()]));
        (o.others, o.access) = (Access::Watch, HashMap::from([("tor".into(), Access::No), ("leo".into(), Access::Use)]));
        o.asking = BTreeSet::from(["tor".into(), "kim".into()]);
        b.settle(&group(&["mia", "kim", "leo"]), &all, LINGER, t);
        assert_eq!(b.open.as_ref().unwrap().asking, BTreeSet::from(["tor".into()]), "Kim sees it already");
        // Tor and Leo leave the call and come back.
        b.settle(&group(&["mia", "kim"]), &group(&["mia", "kim"]), LINGER, t);
        let o = b.open.as_ref().unwrap();
        assert!(o.asking.is_empty() && users(o, &all) == ["mia"] && !sees(o).contains(&"tor".to_string()) && sees(o).contains(&"leo".to_string()));
    }

    #[test]
    fn joining_takes_a_permission_and_opening_brings_it_along() {
        let all = group(&["mia", "leo", "kim"]);
        let joiners = |o: &Open, held: &[(&str, &str)]| {
            let mut j: Vec<_> = o.joiners(&all, |who, p| held.contains(&(who, p))).into_iter().collect();
            j.sort();
            j
        };
        let (public, mut private) = (opened().open.unwrap(), private().open.unwrap());
        private.others = Access::Watch;
        assert_eq!(joiners(&public, &[("leo", "join_browser"), ("mia", "open_public_browser"), ("kim", "share_screen")]), ["leo", "mia"]);
        assert!(joiners(&public, &[("mia", "open_private_browser"), ("kim", "open_public_browser")]).is_empty(), "only for the one they opened");
        assert_eq!(joiners(&private, &[("leo", "join_browser"), ("mia", "open_private_browser")]), ["leo", "mia"]);
        assert!(joiners(&private, &[("leo", "join_browser"), ("mia", "join_browser")]).is_empty(), "it closes when its owner may no longer open one");
    }

    #[test]
    fn roles_decide_in_a_public_one_and_the_owner_in_a_private_one() {
        let (both, held) = (group(&["mia", "leo"]), [("leo", "navigate_browser"), ("leo", "use_browser"), ("mia", "clear_browser_data")]);
        let can = |o: &Open, who: &str| o.users(&both, |w, p| held.contains(&(w, p))).get(who).copied();
        let (public, mut private) = (opened().open.unwrap(), private().open.unwrap());
        assert_eq!((can(&public, "leo"), can(&public, "mia")), (Some(Can::USE.and(Can::GO)), Some(Can::CLEAR)));
        private.others = Access::Use;
        assert_eq!((can(&private, "mia"), can(&private, "leo")), (Some(Can::ALL), Some(Can::GUEST)));
        private.guests = Can::TABS;
        assert_eq!(can(&private, "leo"), Some(Can::TABS));
        private.guests = Can(0);
        assert_eq!((can(&private, "leo"), can(&private, "mia")), (None, Some(Can::ALL)), "then they only watch");
    }

    fn group(all: &[&str]) -> HashSet<String> {
        all.iter().map(|p| p.to_string()).collect()
    }

    fn users(o: &Open, people: &HashSet<String>) -> Vec<String> {
        o.users(people, |_, _| true).into_keys().collect()
    }

    #[test]
    fn it_stays_a_while_after_the_last_person_leaves() {
        let (mut b, t) = (opened(), Instant::now());
        assert_eq!(b.settle(&HashSet::new(), &HashSet::new(), LINGER, t), Some(LINGER));
        assert_eq!(b.settle(&HashSet::new(), &HashSet::new(), LINGER, t + LINGER / 2), None);
        assert!(b.open.is_some());
        b.settle(&HashSet::new(), &HashSet::new(), LINGER, t + LINGER);
        assert!(b.open.is_none());
    }

    #[test]
    fn someone_coming_back_starts_the_wait_over() {
        let (mut b, t) = (opened(), Instant::now());
        b.settle(&HashSet::new(), &HashSet::new(), LINGER, t);
        b.settle(&group(&["mia"]), &group(&["mia"]), LINGER, t + LINGER / 2);
        assert_eq!(b.settle(&HashSet::new(), &HashSet::new(), LINGER, t + LINGER), Some(LINGER));
        assert!(b.open.is_some());
    }

    #[test]
    fn leaving_the_channel_leaves_the_browser() {
        let mut b = opened();
        b.settle(&group(&["leo"]), &group(&["leo"]), LINGER, Instant::now());
        assert_eq!(b.open.unwrap().here, BTreeSet::from(["leo".into()]));
    }

    #[test]
    fn the_browser_is_not_one_of_the_people() {
        let mut person = Client { server_user_id: Some("mia".into()), ..Default::default() };
        (person.voice.has_joined_channel, person.voice.voice_channel_id) = (true, "voice".into());
        let host = Client { server_user_id: Some("host".into()), gryt_user_id: Some("one".into()), browser: true, ..person.clone() };
        let clients = HashMap::from([("a".to_string(), person), ("b".to_string(), host)]);
        assert_eq!(people_in(&clients, "voice"), HashSet::from(["mia".into()]));
        assert_eq!(host_in(&clients, "one").unwrap().0, "b");
        assert!(host_in(&clients, "two").is_none());
        assert_eq!(crate::details::public_client_list(&clients, None).len(), 1);
    }

    #[test]
    fn everyone_means_the_browser_they_are_in() {
        let slot = |host: &str, channel: &str, here: &[&str]| {
            let mut s = opened();
            s.host = Some(host.into());
            s.joiners = group(&["mia", "leo"]);
            let o = s.open.as_mut().unwrap();
            (o.channel, o.here) = (channel.into(), here.iter().map(|h| h.to_string()).collect());
            s
        };
        let mut i = Inner { slots: vec![slot("a", "voice", &["leo"]), slot("b", "voice", &["mia"]), slot("c", "other", &[])], ..Default::default() };
        let mut host = |named: Option<&str>, channel: &str, who: &str| i.meant(named, channel, who).and_then(|s| s.host.clone()).unwrap_or_default();
        assert_eq!([host(None, "voice", "mia"), host(None, "voice", "kim"), host(Some("a"), "voice", "mia"), host(Some("c"), "voice", "mia"), host(None, "third", "mia")], ["b", "a", "a", "", ""]);
        let all = Shared(Mutex::new(i));
        assert_eq!((all.seen_by("mia", None), all.seen_by("mia", Some("a")), all.seen_by("kim", Some("a"))), (Some("b".into()), Some("a".into()), None));
    }

    #[test]
    fn a_slot_is_made_once_for_each_program() {
        let mut i = Inner::default();
        i.fill(&["one".into()]);
        i.slots[0].open = opened().open;
        i.fill(&["one".into(), "two".into()]);
        assert!(i.slots.len() == 2 && i.slots[0].open.is_some() && i.slots[1].id == "two");
    }
}
