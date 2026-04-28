//! Trading calendars, computed from rules so that no data file is needed.

use std::collections::HashSet;

use serde::Serialize;

use super::date::{day_of, weekday, year};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Calendar {
    Nyse,
    Weekdays,
    Always,
}

/// The nth given weekday of a month.
fn nth(year: i32, month: u32, day: i32, n: i32) -> i32 {
    let first = day_of(year, month, 1);
    first + (day - weekday(first)).rem_euclid(7) + 7 * (n - 1)
}

/// The last given weekday of a month before December.
fn last(year: i32, month: u32, day: i32) -> i32 {
    let end = day_of(year, month + 1, 1) - 1;
    end - (weekday(end) - day).rem_euclid(7)
}

/// Easter Sunday, by the anonymous Gregorian algorithm.
pub fn easter(year: i32) -> i32 {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let k = h + l - 7 * m + 114;
    day_of(year, (k / 31) as u32, (k % 31 + 1) as u32)
}

/// Closures that no rule predicts.
const SPECIAL: [(i32, u32, u32); 10] = [
    (2001, 9, 11),
    (2001, 9, 12),
    (2001, 9, 13),
    (2001, 9, 14),
    (2004, 6, 11),
    (2007, 1, 2),
    (2012, 10, 29),
    (2012, 10, 30),
    (2018, 12, 5),
    (2025, 1, 9),
];

/// Full-day New York Stock Exchange holidays, valid from 1998.
pub fn nyse_holidays(year: i32) -> Vec<i32> {
    // A holiday on a Saturday is kept on Friday, and one on a Sunday is kept on Monday.
    let observed = |day: i32| match weekday(day) {
        6 => day - 1,
        0 => day + 1,
        _ => day,
    };
    let new_year = day_of(year, 1, 1);
    let mut days = vec![
        nth(year, 1, 1, 3),
        nth(year, 2, 1, 3),
        easter(year) - 2,
        last(year, 5, 1),
        observed(day_of(year, 7, 4)),
        nth(year, 9, 1, 1),
        nth(year, 11, 4, 4),
        observed(day_of(year, 12, 25)),
    ];
    days.extend(SPECIAL.iter().filter(|s| s.0 == year).map(|&(y, m, d)| day_of(y, m, d)));
    // The exchange does not move a Saturday New Year's Day back into December.
    if weekday(new_year) != 6 {
        days.push(observed(new_year));
    }
    if year >= 2022 {
        days.push(observed(day_of(year, 6, 19)));
    }
    days.sort_unstable();
    days
}

pub fn sessions(calendar: Calendar, from: i32, to: i32) -> Vec<i32> {
    let closed: HashSet<i32> = if calendar == Calendar::Nyse {
        (year(from)..=year(to)).flat_map(nyse_holidays).collect()
    } else {
        HashSet::new()
    };
    let weekend = |d: i32| matches!(weekday(d), 0 | 6);
    (from..=to)
        .filter(|d| calendar == Calendar::Always || !weekend(*d))
        .filter(|d| !closed.contains(d))
        .collect()
}

pub struct Match {
    pub calendar: Calendar,
    /// Sessions of the calendar that the data does not have, and days that it should not have.
    pub missing: Vec<i32>,
    pub unexpected: Vec<i32>,
}

/// Guess which calendar a set of days follows, and list where the two disagree.
pub fn match_calendar(days: &[i32]) -> Match {
    let (from, to) = (days[0], days[days.len() - 1]);
    let have: HashSet<i32> = days.iter().copied().collect();
    let weekends = days.iter().filter(|d| weekday(**d) % 6 == 0).count();
    let options: &[Calendar] = if weekends * 10 > days.len() {
        &[Calendar::Always]
    } else {
        &[Calendar::Nyse, Calendar::Weekdays]
    };
    options
        .iter()
        .map(|&calendar| {
            let expected = sessions(calendar, from, to);
            let set: HashSet<i32> = expected.iter().copied().collect();
            Match {
                calendar,
                missing: expected.into_iter().filter(|d| !have.contains(d)).collect(),
                unexpected: days.iter().copied().filter(|d| !set.contains(d)).collect(),
            }
        })
        .min_by_key(|m| m.missing.len() + m.unexpected.len())
        .expect("at least one calendar")
}
