use super::{fill, msg, msgc, tr, trc, Msg};

const MONTHS: [Msg; 12] = [
    msg("January"), msg("February"), msg("March"), msg("April"), msg("May"), msg("June"),
    msg("July"), msg("August"), msg("September"), msg("October"), msg("November"), msg("December"),
];
const SHORT_MONTHS: [Msg; 12] = [
    msgc("short month", "Jan"), msgc("short month", "Feb"), msgc("short month", "Mar"), msgc("short month", "Apr"),
    msgc("short month", "May"), msgc("short month", "Jun"), msgc("short month", "Jul"), msgc("short month", "Aug"),
    msgc("short month", "Sep"), msgc("short month", "Oct"), msgc("short month", "Nov"), msgc("short month", "Dec"),
];
const WEEKDAYS: [Msg; 7] = [msg("Monday"), msg("Tuesday"), msg("Wednesday"), msg("Thursday"), msg("Friday"), msg("Saturday"), msg("Sunday")];
const SHORT_WEEKDAYS: [Msg; 7] = [
    msgc("short weekday", "Mon"), msgc("short weekday", "Tue"), msgc("short weekday", "Wed"), msgc("short weekday", "Thu"),
    msgc("short weekday", "Fri"), msgc("short weekday", "Sat"), msgc("short weekday", "Sun"),
];

// month is 1 to 12, weekday 0 for Monday.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Moment {
    pub year: i64,
    pub month: usize,
    pub day: i64,
    pub weekday: usize,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
}

impl Moment {
    pub fn day(year: i64, month: usize, day: i64) -> Moment {
        Moment { year, month, day, ..Moment::default() }
    }

    // The clock and calendar of a time in milliseconds since 1970, in UTC.
    pub fn utc(ms: i64) -> Moment {
        let secs = ms.div_euclid(1000);
        let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        Moment {
            year: yoe + era * 400 + i64::from(month <= 2),
            month: month as usize,
            day: doy - (153 * mp + 2) / 5 + 1,
            weekday: (days + 3).rem_euclid(7) as usize,
            hour: rem / 3600,
            minute: rem % 3600 / 60,
            second: rem % 60,
        }
    }

    // Fills a pattern like tr("{weekday}, {month} {day}, {year}"). mon and wday are the short names, hour is 12-hour.
    pub fn show(&self, pattern: &str) -> String {
        let hour = (self.hour + 11) % 12 + 1;
        let ampm = if self.hour < 12 { trc("clock", "AM") } else { trc("clock", "PM") };
        let name = |of: Option<&Msg>| of.map_or("", |m| tr(*m));
        fill(pattern, &[
            ("year", &self.year),
            ("month", &name(MONTHS.get(self.month.wrapping_sub(1)))),
            ("mon", &name(SHORT_MONTHS.get(self.month.wrapping_sub(1)))),
            ("month_number", &self.month),
            ("day", &self.day),
            ("weekday", &name(WEEKDAYS.get(self.weekday))),
            ("wday", &name(SHORT_WEEKDAYS.get(self.weekday))),
            ("hour", &hour),
            ("hh", &format_args!("{hour:02}")),
            ("hour24", &format_args!("{:02}", self.hour)),
            ("minute", &format_args!("{:02}", self.minute)),
            ("second", &format_args!("{:02}", self.second)),
            ("ampm", &ampm),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_a_time_in_a_pattern() {
        let at = Moment::utc(1_794_233_104_000);
        assert_eq!(at, Moment { year: 2026, month: 11, day: 9, weekday: 0, hour: 14, minute: 5, second: 4 });
        assert_eq!(at.show("{weekday}, {month} {day}, {year} at {hour}:{minute}:{second} {ampm}"), "Monday, November 9, 2026 at 2:05:04 PM");
        assert_eq!(at.show("{wday} {mon} {month_number} {hh} {hour24}"), "Mon Nov 11 02 14");
        assert_eq!(Moment { hour: 0, ..at }.show("{hour} {ampm}"), "12 AM");
        assert_eq!(Moment::day(2026, 5, 1).show("{day} {mon}"), "1 May");
    }
}
