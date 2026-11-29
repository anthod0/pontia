use jiff::{Timestamp, civil::DateTime, tz::TimeZone};
use pontia_core::{Error, Result};

/// Browser time zone for a device-local schedule slot. A POSIX zone may
/// have no IANA name and its offset can differ between slots.
pub fn device_timezone(slot: Timestamp) -> String {
    timezone_at(&TimeZone::system(), slot)
}

fn timezone_at(zone: &TimeZone, slot: Timestamp) -> String {
    zone.iana_name()
        .map(str::to_owned)
        .unwrap_or_else(|| slot.to_zoned(zone.clone()).strftime("%:z").to_string())
}

#[derive(Debug)]
pub struct Cron {
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    weekdays: Field,
}

#[derive(Debug)]
struct Field {
    bits: u64,
    wildcard: bool,
}

impl Field {
    fn parse(input: &str, min: u8, max: u8) -> Result<Self> {
        let invalid = || Error::Domain(format!("invalid cron field: {input}"));
        let number = |part: &str| {
            if !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            part.parse::<usize>().map_err(|_| invalid())
        };
        let bound = |part: &str| {
            let value = number(part)?;
            if (min as usize..=max as usize).contains(&value) {
                Ok(value as u8)
            } else {
                Err(invalid())
            }
        };
        let mut bits = 0;
        for item in input.split(',') {
            let (range, step) = match item.split_once('/') {
                Some((range, step)) => (range, number(step)?),
                None => (item, 1),
            };
            if step == 0 {
                return Err(invalid());
            }
            let (start, end) = if range == "*" {
                (min, max)
            } else if let Some((start, end)) = range.split_once('-') {
                (bound(start)?, bound(end)?)
            } else {
                let value = bound(range)?;
                (value, value)
            };
            if start > end {
                return Err(invalid());
            }
            for value in (start..=end).step_by(step) {
                bits |= 1 << value;
            }
        }
        Ok(Self {
            bits,
            wildcard: input.starts_with('*'),
        })
    }

    fn contains(&self, value: i8) -> bool {
        self.bits & (1 << value) != 0
    }
}

impl Cron {
    pub fn parse(expr: &str) -> Result<Self> {
        let fields: Vec<_> = expr.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(Error::Domain("cron requires five fields".into()));
        };
        let cron = Self {
            minutes: Field::parse(minute, 0, 59)?,
            hours: Field::parse(hour, 0, 23)?,
            days: Field::parse(day, 1, 31)?,
            months: Field::parse(month, 1, 12)?,
            weekdays: Field::parse(weekday, 0, 7)?,
        };
        // With two restricted day fields the weekday can match on its own.
        if (cron.days.wildcard || cron.weekdays.wildcard)
            && !(1..=12).any(|month| {
                let last = match month {
                    2 => 29,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                cron.months.contains(month) && (1..=last).any(|day| cron.days.contains(day))
            })
        {
            return Err(Error::Domain("cron has no matching calendar date".into()));
        }
        Ok(cron)
    }

    pub(crate) fn matches(&self, local: DateTime) -> bool {
        let weekday = local.weekday().to_sunday_zero_offset();
        let weekday =
            self.weekdays.contains(weekday) || (weekday == 0 && self.weekdays.contains(7));
        let day = self.days.contains(local.day());
        self.minutes.contains(local.minute())
            && self.hours.contains(local.hour())
            && self.months.contains(local.month())
            && if self.days.wildcard || self.weekdays.wildcard {
                day && weekday
            } else {
                day || weekday
            }
    }

    pub fn next_after(&self, after: Timestamp) -> Result<Timestamp> {
        self.next_in(after, &TimeZone::system())
    }

    fn next_in(&self, after: Timestamp, zone: &TimeZone) -> Result<Timestamp> {
        let mut minute = after.as_nanosecond().div_euclid(60_000_000_000) as i64;
        loop {
            minute += 1;
            let slot = Timestamp::from_second(minute * 60)
                .map_err(|err| Error::Domain(err.to_string()))?;
            if self.matches(zone.to_datetime(slot)) {
                return Ok(slot);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(expr: &str, after: &str, zone: &str) -> String {
        Cron::parse(expr)
            .unwrap()
            .next_in(after.parse().unwrap(), &TimeZone::get(zone).unwrap())
            .unwrap()
            .to_string()
    }

    #[test]
    fn unnamed_device_zone_uses_the_offset_at_the_slot() {
        let zone = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(
            timezone_at(&zone, "2026-01-01T00:00Z".parse().unwrap()),
            "-05:00"
        );
        assert_eq!(
            timezone_at(&zone, "2026-07-01T00:00Z".parse().unwrap()),
            "-04:00"
        );
    }

    #[test]
    fn applies_local_zone_and_skips_the_current_minute() {
        let expr = "0,30 9-11/2 * * 1-5";
        let after = "2026-11-30T01:00:15Z";
        assert_eq!(next(expr, after, "Asia/Singapore"), "2026-11-30T01:30:00Z");
        assert_eq!(next(expr, after, "UTC"), "2026-11-30T09:00:00Z");
    }

    #[test]
    fn restricted_day_fields_match_either_day() {
        for sunday in [0, 7] {
            let expr = format!("*/15 0 15 * {sunday}");
            assert_eq!(
                next(&expr, "2026-12-12T23:59:00Z", "UTC"),
                "2026-12-13T00:00:00Z"
            );
            assert_eq!(
                next(&expr, "2026-12-14T23:59:00Z", "UTC"),
                "2026-12-15T00:00:00Z"
            );
        }
    }

    #[test]
    fn skips_missing_local_minutes_and_preserves_both_fold_slots() {
        let zone = "America/New_York";
        assert_eq!(
            next("30 2 * * *", "2026-03-08T06:59:00Z", zone),
            "2026-03-09T06:30:00Z"
        );
        let first = next("30 1 * * *", "2026-11-01T05:00:00Z", zone);
        assert_eq!(first, "2026-11-01T05:30:00Z");
        assert_eq!(next("30 1 * * *", &first, zone), "2026-11-01T06:30:00Z");
    }

    #[test]
    fn rejects_invalid_fields_and_impossible_dates() {
        for expr in [
            "* * * *",
            "60 * * * *",
            "* 24 * * *",
            "* * 0 * *",
            "* * * 13 *",
            "* * * * 8",
            "*/0 * * * *",
            "2-1 * * * *",
            "1,,2 * * * *",
            "* * 30 2 *",
        ] {
            assert!(Cron::parse(expr).is_err(), "{expr}");
        }
        assert!(Cron::parse("* * 30 2 3").is_ok());
    }
}
