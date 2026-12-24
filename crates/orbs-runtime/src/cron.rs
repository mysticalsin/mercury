//! Five field schedules: minute, hour, day of the month, month and day of the week.

use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike};

/// The shortest time between two runs, in minutes.
const LEAST_MINUTES: u32 = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Cron {
    minutes: Vec<u32>,
    hours: Vec<u32>,
    days: Vec<u32>,
    months: Vec<u32>,
    weekdays: Vec<u32>,
    /// With both kinds of day given, either one is enough.
    either: bool,
}

impl Cron {
    pub fn parse(text: &str) -> Result<Self, String> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            return Err(format!("\"{text}\" is not a schedule. It needs five parts, like 0 9 * * 1."));
        };
        let part = |field: &str, name: &str, from, to| values(field, from, to).ok_or_else(|| format!("\"{field}\" is not a valid {name}."));
        let mut weekdays = part(weekday, "day of the week", 0, 7)?;
        weekdays.iter_mut().for_each(|d| *d %= 7);
        let cron = Self {
            minutes: part(minute, "minute", 0, 59)?,
            hours: part(hour, "hour", 0, 23)?,
            days: part(day, "day of the month", 1, 31)?,
            months: part(month, "month", 1, 12)?,
            weekdays,
            either: !day.starts_with('*') && !weekday.starts_with('*'),
        };
        let around = cron.minutes.first().map(|m| m + 60);
        let gap = cron.minutes.iter().copied().chain(around).collect::<Vec<_>>().windows(2).map(|w| w[1] - w[0]).min();
        match gap {
            Some(gap) if gap < LEAST_MINUTES => Err(format!("A schedule can run at most every {LEAST_MINUTES} minutes.")),
            _ => Ok(cron),
        }
    }

    pub fn matches<Z: TimeZone>(&self, at: &DateTime<Z>) -> bool {
        let (day, weekday) = (self.days.contains(&at.day()), self.weekdays.contains(&at.weekday().num_days_from_sunday()));
        let day = if self.either { day || weekday } else { day && weekday };
        day && self.minutes.contains(&at.minute()) && self.hours.contains(&at.hour()) && self.months.contains(&at.month())
    }

    /// The latest time it was due after `from`, up to and including `to`.
    /// Read in the zone of `from` and `to`.
    pub fn last_due<Z: TimeZone>(&self, from: DateTime<Z>, to: DateTime<Z>) -> Option<DateTime<Z>> {
        let past = Duration::seconds(i64::from(to.second())) + Duration::nanoseconds(i64::from(to.nanosecond()));
        let mut at = to - past;
        while at > from {
            if self.matches(&at) {
                return Some(at);
            }
            at -= Duration::minutes(1);
        }
        None
    }
}

/// `*`, `5`, `1-5`, `*/15`, `10-40/10` and lists of these.
fn values(field: &str, from: u32, to: u32) -> Option<Vec<u32>> {
    let mut out = Vec::new();
    for part in field.split(',') {
        let (range, step) = part.split_once('/').map_or(Some((part, 1)), |(r, s)| Some((r, s.parse().ok()?)))?;
        let (first, last) = match range.split_once('-') {
            _ if range == "*" => (from, to),
            Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
            None => {
                let one = range.parse().ok()?;
                (one, if part.contains('/') { to } else { one })
            }
        };
        if step == 0 || first < from || last > to || first > last {
            return None;
        }
        out.extend((first..=last).step_by(step));
    }
    out.sort_unstable();
    out.dedup();
    Some(out)
}

#[cfg(test)]
mod tests {
    use chrono::Local;

    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 6, day, hour, minute, 0).unwrap()
    }

    #[test]
    fn schedules_match_the_right_minutes() {
        // 1 June 2026 is a Monday.
        let monday = Cron::parse("0 9 * * 1").unwrap();
        assert!(monday.matches(&at(1, 9, 0)) && !monday.matches(&at(2, 9, 0)) && !monday.matches(&at(1, 9, 1)));
        assert!(Cron::parse("*/15 8-10 * * 1-5").unwrap().matches(&at(3, 10, 45)));
        assert!(Cron::parse("0 9 * * 7").unwrap().matches(&at(7, 9, 0)), "7 is Sunday too");
        let either = Cron::parse("0 9 3 * 1").unwrap();
        assert!(either.matches(&at(1, 9, 0)) && either.matches(&at(3, 9, 0)) && !either.matches(&at(4, 9, 0)));
        assert_eq!(monday.last_due(at(1, 8, 0), at(2, 8, 0)), Some(at(1, 9, 0)));
        assert_eq!(monday.last_due(at(1, 9, 0), at(1, 9, 30)), None);
    }

    #[test]
    fn schedules_that_are_too_fast_or_wrong_are_refused() {
        for wrong in ["* * * * *", "*/2 * * * *", "0,2 * * * *", "0,58 * * * *", "0-10 * * * *", "0-59/3 * * * *"] {
            assert!(Cron::parse(wrong).unwrap_err().contains("every 5 minutes"), "{wrong}");
        }
        for wrong in ["", "0 9 * *", "60 9 * * *", "0 24 * * *", "0 9 0 * *", "0 9 * * 8", "x 9 * * *", "*/0 * * * *", "30-10 9 * * *"] {
            assert!(Cron::parse(wrong).is_err(), "{wrong}");
        }
        assert!(Cron::parse("*/5 * * * *").is_ok() && Cron::parse("0 9 * * *").is_ok());
    }
}
