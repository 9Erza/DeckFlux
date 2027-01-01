//! What a day is called: public holidays and occasions, worked out offline.

use chrono::{Datelike, Days, NaiveDate, Weekday};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Occasion {
    /// The name is the locale text `calendar.<key>`.
    pub key: &'static str,
    /// A day off, or a Sunday-like holiday.
    pub free: bool,
}

/// Easter Sunday, by the anonymous Gregorian algorithm.
fn easter(year: i32) -> Option<NaiveDate> {
    let a = year % 19;
    let (b, c) = (year / 100, year % 100);
    let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
    let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let n = h + l - 7 * m + 114;
    NaiveDate::from_ymd_opt(year, (n / 31) as u32, (n % 31) as u32 + 1)
}

/// The `n`th Sunday of the month.
fn is_sunday(date: NaiveDate, n: u32) -> bool {
    date.weekday() == Weekday::Sun && (date.day() - 1) / 7 + 1 == n
}

/// What `date` is, in Poland or, without `polish`, the days known widely.
pub fn occasion(date: NaiveDate, polish: bool) -> Option<Occasion> {
    let from_easter = |days: i64| {
        let sunday = easter(date.year());
        sunday.and_then(|e| {
            if days < 0 {
                e.checked_sub_days(Days::new(days.unsigned_abs()))
            } else {
                e.checked_add_days(Days::new(days.unsigned_abs()))
            }
        }) == Some(date)
    };
    let free = |key| Some(Occasion { key, free: true });
    let day = |key| Some(Occasion { key, free: false });
    let on = (date.month(), date.day());
    if from_easter(0) {
        return free("easter");
    }
    if !polish {
        return match on {
            (1, 1) => free("newYear"),
            (2, 14) => day("valentines"),
            (3, 8) => day("womensDay"),
            (10, 31) => day("halloween"),
            (12, 24) => day("christmasEve"),
            (12, 25) => free("christmas"),
            (12, 31) => day("newYearsEve"),
            (5, _) if is_sunday(date, 2) => day("mothersDay"),
            (6, _) if is_sunday(date, 3) => day("fathersDay"),
            _ => None,
        };
    }
    if from_easter(1) {
        return free("easterMonday");
    }
    if from_easter(49) {
        return free("pentecost");
    }
    if from_easter(60) {
        return free("corpusChristi");
    }
    if from_easter(-52) {
        return day("fatThursday");
    }
    match on {
        (1, 1) => free("newYear"),
        (1, 6) => free("epiphany"),
        (1, 21) => day("grandmothersDay"),
        (1, 22) => day("grandfathersDay"),
        (2, 14) => day("valentines"),
        (3, 8) => day("womensDay"),
        (3, 10) => day("mensDay"),
        (5, 1) => free("labourDay"),
        (5, 2) => day("flagDay"),
        (5, 3) => free("constitutionDay"),
        (5, 26) => day("mothersDay"),
        (6, 1) => day("childrensDay"),
        (6, 23) => day("fathersDay"),
        (8, 15) => free("assumption"),
        (9, 30) => day("boysDay"),
        (11, 1) => free("allSaints"),
        (11, 11) => free("independenceDay"),
        (12, 6) => day("saintNicholas"),
        // A day off since 2025.
        (12, 24) => free("christmasEve"),
        (12, 25) | (12, 26) => free("christmas"),
        (12, 31) => day("newYearsEve"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(y: i32, m: u32, d: u32, polish: bool) -> Option<&'static str> {
        occasion(NaiveDate::from_ymd_opt(y, m, d)?, polish).map(|o| o.key)
    }

    #[test]
    fn knows_fixed_and_moving_days() {
        assert_eq!(key(2027, 3, 28, true), Some("easter"));
        assert_eq!(key(2027, 3, 29, true), Some("easterMonday"));
        assert_eq!(key(2027, 2, 4, true), Some("fatThursday"));
        assert_eq!(key(2027, 5, 27, true), Some("corpusChristi"));
        assert_eq!(key(2026, 4, 5, false), Some("easter"));
        assert_eq!(key(2027, 5, 26, true), Some("mothersDay"));
        assert_eq!(key(2027, 5, 9, false), Some("mothersDay"));
        assert_eq!(key(2027, 6, 20, false), Some("fathersDay"));
        assert_eq!(key(2027, 7, 7, true), None);
    }
}
