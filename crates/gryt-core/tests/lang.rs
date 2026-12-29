use gryt_core::lang::{self, msg, msgc, tr, trc, Msg};
use gryt_core::{trf, trn};

const GONE: Msg = msg("Expired");
const MAY: Msg = msgc("short month", "May");

// One test, because the language is the whole process's.
#[test]
fn the_app_speaks_the_language_it_is_set_to() {
    assert_eq!((lang::code(), tr(GONE), trf!("Yesterday at {time}", time = "12")), ("en", "Expired", "Yesterday at 12".into()));
    assert!(lang::lines().is_empty());

    assert_eq!(lang::set("nb", &[], true), "nb");
    assert_eq!((tr("Today"), tr(GONE), tr(MAY), trc("clock", "AM")), ("I dag", "Utløpt", "mai", "a.m."));
    assert_eq!(trf!("Yesterday at {time}", time = "12"), "I går 12");
    assert_eq!((trn!(1, "{count} reaction", "{count} reactions"), trn!(3usize, "{count} reaction", "{count} reactions")), ("1 reaksjon".into(), "3 reaksjoner".into()));
    assert_eq!((lang::number(12_345.5), lang::list(&["a", "b", "c"])), ("12\u{a0}345,5".into(), "a, b og c".into()));
    assert_eq!(gryt_core::plan_mode::day(1_794_233_100_000), "9. nov.");
    assert_eq!(tr("Not in any file"), "Not in any file");
    assert_eq!(lang::lines()["short month\u{4}May"], ["mai"]);
    assert_eq!((lang::current_form(1), lang::current_form(0)), (0, 1));

    assert_eq!(lang::set(lang::PRETEND, &[], true), lang::PRETEND);
    assert!(tr("Today").starts_with("[!!") && trf!("Yesterday at {time}", time = "12").contains("12"));

    assert_eq!(lang::set(lang::SYSTEM, &["de-DE".into()], true), "en");
    assert_eq!(tr("Today"), "Today");
}
