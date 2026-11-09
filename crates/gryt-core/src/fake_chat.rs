//! `dev/fakeChat.ts`: short conversations from the fake participants, played
//! through the client's own message handler. Nothing goes to the server.

use rand_core::{OsRng, RngCore};

pub struct Ctx<'a> {
    pub self_nickname: &'a str,
    /// A custom emoji on this server, or None if it has none.
    pub emoji: Option<&'a str>,
    /// Another one, so a message and its reaction aren't always the same.
    pub other_emoji: Option<&'a str>,
}

/// What one person does at one moment in a script. `who` indexes the cast,
/// which is drawn when the script starts so the same people play it through.
pub struct Beat {
    pub who: usize,
    pub say: Option<fn(&Ctx) -> String>,
    /// React to a message this script already sent, counted back from the
    /// newest: 0 is the last one.
    pub react_to: Option<usize>,
    pub react_with: Option<fn(&Ctx) -> String>,
    /// Lands on top of the previous beat rather than after it.
    pub together: bool,
}

const fn say(who: usize, f: fn(&Ctx) -> String) -> Beat {
    Beat { who, say: Some(f), react_to: None, react_with: None, together: false }
}

const fn with(who: usize, f: fn(&Ctx) -> String) -> Beat {
    Beat { who, say: Some(f), react_to: None, react_with: None, together: true }
}

const fn react(who: usize, back: usize, f: Option<fn(&Ctx) -> String>) -> Beat {
    Beat { who, say: None, react_to: Some(back), react_with: f, together: false }
}

/// Falls back to a unicode emoji, so a server with no custom ones still works.
pub fn custom_or(emoji: Option<&str>, fallback: &str) -> String {
    emoji.map(|e| format!(":{e}:")).unwrap_or_else(|| fallback.to_string())
}

/// `SCRIPTS`. The single-beat ones at the bottom cover a code block,
/// formatting and an emoji on its own.
pub static SCRIPTS: &[&[Beat]] = &[
    &[
        say(0, |_| "kan noen se på loggene? de ser rare ut".into()),
        say(1, |_| "hvilke da".into()),
        say(0, |_| "sfu-en, den spammer reconnect".into()),
        with(2, |_| "ja jeg ser det samme her".into()),
        Beat { who: 1, say: Some(|_| "skal ta en titt".into()), react_to: Some(1), react_with: None, together: false },
        say(0, |c| custom_or(c.emoji, "\u{1f64f}")),
    ],
    &[
        say(0, |c| format!("@{} har du tid et sekund?", c.self_nickname)),
        say(1, |_| "han er i møte tror jeg".into()),
        say(0, |_| "ah ok, det haster ikke".into()),
        react(1, 0, Some(|_| "\u{1f44d}".into())),
    ],
    &[
        say(0, |_| "deploya nettopp".into()),
        with(1, |_| "\u{1f389}".into()),
        say(2, |c| custom_or(c.emoji, "\u{1f389}")),
        say(1, |_| "ser bra ut her".into()),
        react(0, 0, Some(|c| custom_or(c.other_emoji, "\u{2764}\u{fe0f}"))),
    ],
    &[
        say(0, |_| "https://gryt.chat".into()),
        say(1, |_| "den er fin".into()),
        with(1, |_| "hvem laget den?".into()),
        say(0, |_| "hehe".into()),
    ],
    &[
        say(0, |_| "se her: https://docs.gryt.chat/docs/about/ai".into()),
        react(1, 0, Some(|_| "\u{1f440}".into())),
    ],
    &[
        say(0, |_| "```ts\nconst n = tiles.length;\nconsole.log(n);\n```".into()),
        say(1, |_| "den logger jo bare lengden".into()),
        say(0, |_| "ja det er poenget".into()),
    ],
    &[say(0, |_| "**dette** er _formatert_ tekst med `kode` i seg".into())],
    &[
        say(0, |_| {
            "lang melding for å se hvordan den brytes: \
             jeg satt og tenkte på hvordan vi skal håndtere de tilfellene der noen \
             kobler seg til med dårlig nett, og om vi i det hele tatt skal vise noe \
             annet enn en spinner mens vi venter på at det ordner seg av seg selv."
                .into()
        }),
        with(1, |_| "spinner holder".into()),
    ],
    &[say(0, |c| custom_or(c.emoji, "\u{1f604}"))],
];

/// `Math.random()`.
pub fn random() -> f64 {
    (OsRng.next_u64() >> 11) as f64 / (1u64 << 53) as f64
}

pub fn pick(len: usize) -> usize {
    ((random() * len as f64) as usize).min(len.saturating_sub(1))
}

pub fn jitter(ms: f64, spread: f64) -> u64 {
    (ms * (1.0 - spread + random() * spread * 2.0)).round().max(0.0) as u64
}

/// `gapFor`: reading the last line, then typing this one, so the messages
/// don't all land on the same beat.
pub fn gap_for(text: Option<&str>, together: bool) -> u64 {
    if together {
        return jitter(260.0, 0.7);
    }
    let Some(text) = text else { return jitter(900.0, 0.35) };
    let typing = (240.0 + text.chars().count() as f64 * 26.0).min(4200.0);
    jitter(650.0 + typing, 0.35)
}

/// The lull between conversations, and the only place the slider is used.
pub fn lull(every_seconds: u32) -> u64 {
    jitter(every_seconds.max(1) as f64 * 1000.0, 0.6)
}

/// A cast for one conversation: the senders in a fresh order.
pub fn cast(senders: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..senders).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, pick(i + 1));
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_hold_together() {
        let ctx = Ctx { self_nickname: "Sivert", emoji: None, other_emoji: None };
        for script in SCRIPTS {
            // A reaction only ever points back at something already said.
            let mut said = 0;
            for beat in script.iter() {
                if let Some(back) = beat.react_to {
                    assert!(back < said.max(1), "reaction before anything was said");
                }
                if let Some(f) = beat.say {
                    assert!(!f(&ctx).is_empty());
                    said += 1;
                }
            }
        }
        assert_eq!((SCRIPTS[1][0].say.unwrap())(&ctx), "@Sivert har du tid et sekund?");
        assert_eq!(custom_or(Some("pepe"), "x"), ":pepe:");
    }

    #[test]
    fn gaps_stay_in_their_ranges() {
        for _ in 0..50 {
            let g = gap_for(Some("hei"), false);
            let base = 650.0 + 240.0 + 3.0 * 26.0;
            assert!((g as f64) >= base * 0.64 && (g as f64) <= base * 1.36);
            assert!(gap_for(None, true) <= 442);
            assert!(lull(6) >= 2400 && lull(6) <= 9600);
        }
        let mut c = cast(5);
        c.sort();
        assert_eq!(c, vec![0, 1, 2, 3, 4]);
    }
}
