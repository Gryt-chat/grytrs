use crate::lang::{Msg, msg, tr};
use crate::trf;
use crate::pairing::HistoryProgress;

// The list both devices show from the pictures matching until the link is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    SigningIn,
    Joining,
    Chats,
    Messages,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Done,
    Now,
    Next,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Row {
    pub title: &'static str,
    pub detail: Option<String>,
    pub state: State,
    // How far the step has come, 0 to 1, when that's known.
    pub share: Option<f32>,
}

// Done and total are None until they're known, and a total of 0 leaves the step out.
#[derive(Debug, Clone, PartialEq)]
pub struct Linking {
    pub at: Step,
    pub receiving: bool,
    pub account: Option<String>,
    pub servers: Option<(u32, u32)>,
    pub chats: Option<(u32, u32)>,
    pub history: Option<HistoryProgress>,
}

pub const KEEP_OPEN_TITLE: Msg = msg("Don\u{2019}t close Gryt");
pub const KEEP_OPEN: Msg = msg("Keep it open on both devices until every step is done.");
pub const QUIT_TITLE: Msg = msg("Still linking");
pub const STOP_BODY: Msg = msg("Stopping now can leave some of your messages behind.");
pub const QUIT_STAY: Msg = msg("Keep linking");
pub const QUIT_ANYWAY: Msg = msg("Quit anyway");
pub const STOP: Msg = msg("Stop linking");

pub fn heading(device: Option<&str>, done: bool) -> String {
    match (device.filter(|d| !d.is_empty()), done) {
        (Some(d), false) => trf!("Linking {device}", device = d),
        (Some(d), true) => trf!("{device} is linked", device = d),
        (None, false) => tr("Linking this device").into(),
        (None, true) => tr("This device is linked").into(),
    }
}

impl Linking {
    pub fn new(at: Step, receiving: bool) -> Self {
        Linking { at, receiving, account: None, servers: None, chats: None, history: None }
    }

    // Only the new device is moved on by messages; the other one packs them before anything else is done.
    fn now(&self) -> Step {
        if self.receiving && self.at == Step::Chats && self.history.is_some() { Step::Messages } else { self.at }
    }

    pub fn rows(&self) -> Vec<Row> {
        let now = self.now();
        let mut rows = vec![Row { title: tr("Checked it\u{2019}s yours"), detail: Some(tr("The pictures matched").into()), state: State::Done, share: None }];
        let messages = self.history.as_ref().map(|h| (h.messages.min(h.total.unwrap_or(u64::MAX)), h.total));
        let steps = [
            (Step::SigningIn, tr("Signing in"), tr("Signed in"), None),
            (Step::Joining, tr("Joining your servers"), tr("Joined your servers"), self.servers),
            (Step::Chats, tr("Adding it to your chats"), tr("Added to your chats"), self.chats),
            (Step::Messages, tr("Copying older messages"), tr("Copied older messages"), None),
        ];
        for (step, doing, did, count) in steps {
            let state = if now > step { State::Done } else if now == step { State::Now } else { State::Next };
            let nothing = match step {
                Step::Messages => state == State::Done && messages.is_none_or(|(n, _)| n == 0),
                _ => count.is_some_and(|(_, total)| total == 0) && state != State::Now,
            };
            if nothing {
                continue;
            }
            let (detail, share) = match step {
                Step::SigningIn => (self.account.clone().filter(|a| !a.is_empty()), None),
                Step::Messages => match messages.filter(|_| state != State::Next) {
                    Some((n, Some(total))) => (Some(trf!("{done} of {total}", done = n, total)), (total > 0).then(|| n as f32 / total as f32)),
                    Some((n, None)) => (Some(trf!("{done} so far", done = n)), None),
                    None => (None, None),
                },
                _ => match count.filter(|(_, total)| state != State::Next && *total > 0) {
                    Some((done, total)) => (Some(format!("{done} of {total}")), Some(done as f32 / total as f32)),
                    None => (None, None),
                },
            };
            rows.push(Row { title: if state == State::Done { did } else { doing }, detail, state, share: share.filter(|_| state == State::Now) });
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(l: &Linking) -> Vec<String> {
        l.rows().into_iter().map(|r| format!("{:?} {} {}", r.state, r.title, r.detail.unwrap_or_default()).trim().to_string()).collect()
    }

    #[test]
    fn every_step_shows_from_the_start_and_only_the_current_one_moves() {
        let mut l = Linking::new(Step::SigningIn, true);
        assert_eq!(line(&l), ["Done Checked it\u{2019}s yours The pictures matched", "Now Signing in", "Next Joining your servers", "Next Adding it to your chats", "Next Copying older messages"]);
        (l.at, l.account, l.servers) = (Step::Joining, Some("sam".into()), Some((2, 3)));
        assert_eq!(line(&l)[1..3], ["Done Signed in sam", "Now Joining your servers 2 of 3"]);
        assert_eq!(l.rows()[2].share, Some(2.0 / 3.0));
    }

    #[test]
    fn messages_arriving_end_the_chats_step() {
        let mut l = Linking::new(Step::Chats, true);
        assert_eq!(line(&l)[3], "Now Adding it to your chats");
        l.history = Some(HistoryProgress { messages: 12, total: Some(291), ..Default::default() });
        assert_eq!(line(&l)[3..], ["Done Added to your chats", "Now Copying older messages 12 of 291"]);
        l.history = Some(HistoryProgress { messages: 12, ..Default::default() });
        assert_eq!((line(&l)[4].as_str(), l.rows()[4].share), ("Now Copying older messages 12 so far", None));
    }

    #[test]
    fn packing_messages_early_doesnt_move_the_device_that_approves() {
        let mut l = Linking::new(Step::Joining, false);
        l.history = Some(HistoryProgress { messages: 96, total: Some(96), ..Default::default() });
        assert_eq!(line(&l)[2..], ["Now Joining your servers", "Next Adding it to your chats", "Next Copying older messages"]);
        l.at = Step::Chats;
        assert_eq!(line(&l)[3..], ["Now Adding it to your chats", "Next Copying older messages"]);
        l.at = Step::Messages;
        assert_eq!(line(&l)[4], "Now Copying older messages 96 of 96");
    }

    #[test]
    fn steps_with_nothing_to_do_are_left_out() {
        let l = Linking { servers: Some((0, 0)), chats: Some((0, 0)), ..Linking::new(Step::Done, true) };
        assert_eq!(line(&l), ["Done Checked it\u{2019}s yours The pictures matched", "Done Signed in"]);
    }
}
