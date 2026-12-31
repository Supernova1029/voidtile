//! Dates and times, as the user has them.

use crate::call;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    pub year: u16,
    pub month: u16,
    /// From Sunday, which is 0.
    pub weekday: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    ms: u16,
}

const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn now() -> Moment {
    let mut now = Moment::default();
    call!(GetLocalTime, &mut now);
    now
}

/// Turns the time of Windows, in steps of 100 ns from the year 1601, into that
/// of a clock here.
pub fn local(when: i64) -> Moment {
    let (mut plain, mut here) = (Moment::default(), Moment::default());
    call!(FileTimeToSystemTime, &when, &mut plain);
    call!(SystemTimeToTzSpecificLocalTime, 0, &plain, &mut here);
    here
}

const FROM_1601_TO_1970: i64 = 116_444_736_000_000_000;

/// The same as a time of this program, if it is later than 1970.
pub fn moment_of(when: i64) -> Option<SystemTime> {
    let since = u64::try_from(when - FROM_1601_TO_1970).ok().filter(|since| *since > 0)?;
    Some(UNIX_EPOCH + Duration::from_nanos(since.saturating_mul(100)))
}

pub fn month_name(month: i32) -> &'static str {
    MONTHS[(month - 1).rem_euclid(12) as usize]
}

/// Counts the days from the first of January 1970.
pub fn days(year: i32, month: i32, day: i32) -> i32 {
    let year = if month <= 2 { year - 1 } else { year };
    let (age, in_age) = (year.div_euclid(400), year.rem_euclid(400));
    let in_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    age * 146_097 + in_age * 365 + in_age / 4 - in_age / 100 + in_year - 719_468
}

/// The other way around: year, month and day.
pub fn date(days: i32) -> (i32, i32, i32) {
    let days = days + 719_468;
    let (age, in_age) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (in_age - in_age / 1460 + in_age / 36_524 - in_age / 146_096) / 365;
    let in_year = in_age - (365 * year + year / 4 - year / 100);
    let part = (5 * in_year + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    (year + age * 400 + (month <= 2) as i32, month, in_year - (153 * part + 2) / 5 + 1)
}

/// How many days a date is after the last Monday.
pub fn after_monday(days: i32) -> i32 {
    (days + 3).rem_euclid(7)
}

/// Fills in a pattern such as %H:%M.
pub fn clock_text(pattern: &str, now: &Moment) -> String {
    let (mut text, mut letters) = (String::new(), pattern.chars().peekable());
    let (day, month) = (DAYS[now.weekday as usize % 7], month_name(now.month as i32));
    while let Some(letter) = letters.next() {
        let Some(kind) = (letter == '%').then(|| letters.next()).flatten() else {
            text.push(letter);
            continue;
        };
        text += &match kind {
            'H' => format!("{:02}", now.hour),
            'I' => format!("{:02}", (now.hour + 11) % 12 + 1),
            'M' => format!("{:02}", now.minute),
            'S' => format!("{:02}", now.second),
            'p' => if now.hour < 12 { "AM" } else { "PM" }.to_string(),
            'a' => day[..3].to_string(),
            'A' => day.to_string(),
            'd' => format!("{:02}", now.day),
            'e' => now.day.to_string(),
            'm' => format!("{:02}", now.month),
            'b' => month[..3].to_string(),
            'B' => month.to_string(),
            'y' => format!("{:02}", now.year % 100),
            'Y' => now.year.to_string(),
            other => other.to_string(),
        };
    }
    text
}

/// Minutes and seconds, as players write them.
pub fn minutes(time: Duration) -> String {
    format!("{}:{:02}", time.as_secs() / 60, time.as_secs() % 60)
}

/// Writes a time in words, such as 1 hour, 23 minutes.
pub fn spoken(time: Duration) -> String {
    let all = time.as_secs() / 60;
    let mut list = Vec::new();
    for (n, word) in [(all / 1440, "day"), (all / 60 % 24, "hour"), (if all < 1440 { all % 60 } else { 0 }, "minute")] {
        if n > 0 {
            list.push(format!("{n} {word}{}", if n == 1 { "" } else { "s" }));
        }
    }
    if list.is_empty() {
        return "a moment".into();
    }
    list.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_times() {
        assert_eq!((days(1970, 1, 1), days(2000, 3, 1), days(2026, 12, 31)), (0, 11_017, 20_818));
        assert_eq!(after_monday(days(2026, 12, 31)), 3, "it is a Thursday");
        for day in -200_000..200_000 {
            let (y, m, d) = date(day);
            assert!((1..=12).contains(&m) && (1..=31).contains(&d) && days(y, m, d) == day, "{day}: {y}-{m}-{d}");
        }
        let at = Moment { year: 2026, month: 3, weekday: 1, day: 5, hour: 0, minute: 7, second: 9, ms: 0 };
        assert_eq!(clock_text("%H:%M:%S %I %p, %a %A %d %e %m %b %B %y %Y é%% %", &at), "00:07:09 12 AM, Mon Monday 05 5 03 Mar March 26 2026 é% %");
        assert_eq!(spoken(Duration::from_secs(90_000)), "1 day, 1 hour");
        assert_eq!(spoken(Duration::from_secs(7_260)), "2 hours, 1 minute");
        assert_eq!((spoken(Duration::from_secs(5)), minutes(Duration::from_secs(215))), ("a moment".into(), "3:35".into()));
    }
}
