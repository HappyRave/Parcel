use std::collections::HashMap;

use parcel_ipc::messages::DayUsage;
use serde::Serialize;

use crate::live::{AppRow, Band, banded, color_of, spread_colors};

/// Ranges longer than this many days get a bar per week instead of per day (decided 2026-11-30).
const DAILY_UP_TO: i64 = 90;
const DAY_SECS: i64 = 86_400;

/// The History tab's bars (R4 Y1): mirrored like Live, download above, upload below.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    /// Days per bar: 1, or 7 for Monday-to-Sunday weeks.
    pub step: i64,
    /// First local day (days since 1970-01-01) counted; a week's bar can start before it.
    pub from: i64,
    /// Local day each bar starts on; the last bar holds today.
    pub bars: Vec<i64>,
    pub today: i64,
    /// Highest bar, for the ▲ / ▼ scales.
    pub down_max: u64,
    pub up_max: u64,
    pub down: Vec<u64>,
    pub up: Vec<u64>,
    /// Stacked from the axis outwards: the range's top apps, then "other".
    pub bands: Vec<Band>,
}

/// Local day of `now_ms` for a UTC offset in seconds.
#[must_use]
pub fn day_of(now_ms: u64, offset: i64) -> i64 {
    (i64::try_from(now_ms / 1000).unwrap_or(i64::MAX) + offset).div_euclid(DAY_SECS)
}

/// Local days `from` to `to` (both included) as milliseconds since the epoch, end inclusive.
#[must_use]
pub fn day_span(from: i64, to: i64, offset: i64) -> (u64, u64) {
    let ms = |day: i64| u64::try_from((day * DAY_SECS - offset).max(0)).unwrap_or(0) * 1000;
    (ms(from), ms(to + 1).saturating_sub(1))
}

/// Monday on or before `day` (1970-01-01 was a Thursday).
fn monday(day: i64) -> i64 {
    day - (day + 3).rem_euclid(7)
}

/// Builds the bars from `from` (`None`: the first recorded day) through `today`.
#[must_use]
pub fn view(days: &[DayUsage], from: Option<i64>, today: i64) -> HistoryView {
    let from = from
        .or_else(|| days.first().map(|d| d.day))
        .unwrap_or(today)
        .min(today);
    let step = if today - from + 1 > DAILY_UP_TO { 7 } else { 1 };
    let first = if step == 7 { monday(from) } else { from };
    let n = usize::try_from((today - first) / step + 1).unwrap_or(0);
    let slot = |day: i64| {
        (from..=today)
            .contains(&day)
            .then(|| usize::try_from((day - first) / step).ok())
            .flatten()
    };

    let mut totals: HashMap<&str, AppRow> = HashMap::new();
    for d in days.iter().filter(|d| slot(d.day).is_some()) {
        for a in &d.apps {
            let row = totals.entry(&a.path).or_insert_with(|| AppRow {
                path: a.path.clone(),
                name: a.name.clone(),
                color: color_of(&a.path),
                ..AppRow::default()
            });
            row.down += a.down;
            row.up += a.up;
        }
    }
    let mut apps: Vec<AppRow> = totals.into_values().collect();
    let top = banded(&apps);
    spread_colors(&mut apps, &top);

    let empty = || Band {
        down: vec![0; n],
        up: vec![0; n],
        ..Band::default()
    };
    let mut bands: Vec<Band> = top
        .iter()
        .map(|&k| Band {
            name: apps[k].name.clone(),
            color: apps[k].color,
            ..empty()
        })
        .collect();
    let mut other = Band {
        name: "other".to_owned(),
        ..empty()
    };
    let (mut down, mut up) = (vec![0; n], vec![0; n]);
    for d in days {
        let Some(i) = slot(d.day) else {
            continue;
        };
        for a in &d.apps {
            down[i] += a.down;
            up[i] += a.up;
            let band = match top.iter().position(|&k| apps[k].path == a.path) {
                Some(b) => &mut bands[b],
                None => &mut other,
            };
            band.down[i] += a.down;
            band.up[i] += a.up;
        }
    }
    if other.down.iter().chain(&other.up).any(|&v| v > 0) {
        bands.push(other);
    }
    HistoryView {
        step,
        from,
        bars: (0..n)
            .map(|i| first + i64::try_from(i).unwrap_or(0) * step)
            .collect(),
        today,
        down_max: down.iter().copied().max().unwrap_or(0),
        up_max: up.iter().copied().max().unwrap_or(0),
        down,
        up,
        bands,
    }
}

#[cfg(test)]
mod tests {
    use parcel_ipc::messages::AppRate;

    use super::*;

    /// 2026-11-30, a Monday.
    const TODAY: i64 = 20_787;

    fn app(path: &str, down: u64, up: u64) -> AppRate {
        AppRate {
            path: path.into(),
            name: path.to_uppercase(),
            down,
            up,
            ..AppRate::default()
        }
    }

    fn day(day: i64, apps: Vec<AppRate>) -> DayUsage {
        DayUsage { day, apps }
    }

    #[test]
    fn today_is_a_monday() {
        assert_eq!(monday(TODAY), TODAY);
        assert_eq!(monday(TODAY + 6), TODAY);
        assert_eq!(monday(TODAY - 1), TODAY - 7);
    }

    #[test]
    fn days_follow_the_local_offset() {
        let midnight_utc = u64::try_from(TODAY * DAY_SECS).unwrap() * 1000;
        assert_eq!(day_of(midnight_utc - 1000, 0), TODAY - 1);
        assert_eq!(day_of(midnight_utc - 1000, 3600), TODAY);
        let (from, to) = day_span(TODAY, TODAY, 3600);
        assert_eq!(from, midnight_utc - 3_600_000);
        assert_eq!(to, midnight_utc + 86_400_000 - 3_600_000 - 1);
        assert_eq!(day_of(from, 3600), TODAY);
        assert_eq!(day_of(to, 3600), TODAY);
    }

    #[test]
    fn thirty_days_give_a_bar_per_day_with_gaps_at_zero() {
        let v = view(
            &[
                day(TODAY - 40, vec![app("old", 999, 999)]),
                day(TODAY - 29, vec![app("a", 10, 1)]),
                day(TODAY, vec![app("a", 5, 2), app("b", 7, 0)]),
            ],
            Some(TODAY - 29),
            TODAY,
        );
        assert_eq!(v.step, 1);
        assert_eq!(v.bars.len(), 30);
        assert_eq!((v.bars[0], v.bars[29]), (TODAY - 29, TODAY));
        assert_eq!(v.down[0], 10);
        assert_eq!(v.down[1], 0);
        assert_eq!((v.down[29], v.up[29]), (12, 2));
        assert_eq!((v.down_max, v.up_max), (12, 2));
        let names: Vec<_> = v.bands.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["A", "B"], "days outside the range don't count");
    }

    #[test]
    fn long_ranges_group_into_monday_weeks() {
        let v = view(
            &[
                day(TODAY - 100, vec![app("a", 1, 0)]),
                day(TODAY - 8, vec![app("a", 2, 0)]),
                day(TODAY - 7, vec![app("a", 4, 0)]),
                day(TODAY - 1, vec![app("a", 8, 0)]),
                day(TODAY, vec![app("a", 16, 0)]),
            ],
            None,
            TODAY,
        );
        assert_eq!((v.step, v.from), (7, TODAY - 100));
        assert!(v.bars.iter().all(|&b| monday(b) == b));
        assert_eq!(v.bars.first(), Some(&monday(TODAY - 100)));
        assert_eq!(v.bars.last(), Some(&TODAY));
        let n = v.bars.len();
        assert_eq!(&v.down[n - 3..], [2, 12, 16]);
        assert_eq!(v.down.iter().sum::<u64>(), 31);
    }

    #[test]
    fn top_four_apps_get_bands_and_the_rest_folds_into_other() {
        let apps = vec![
            app("a", 50, 0),
            app("b", 40, 0),
            app("c", 30, 0),
            app("", 25, 0),
            app("d", 20, 0),
            app("e", 10, 5),
        ];
        let v = view(&[day(TODAY, apps)], Some(TODAY - 29), TODAY);
        let names: Vec<_> = v.bands.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "C", "D", "other"]);
        let other = v.bands.last().unwrap();
        assert_eq!((other.down[29], other.up[29], other.color), (35, 5, None));
        let mut colors: Vec<_> = v.bands[..4].iter().map(|b| b.color.unwrap()).collect();
        colors.sort_unstable();
        colors.dedup();
        assert_eq!(colors.len(), 4, "banded apps never share a colour");
    }

    #[test]
    fn no_history_gives_one_empty_bar() {
        let v = view(&[], None, TODAY);
        assert_eq!(
            (v.step, v.bars.clone(), v.down.clone()),
            (1, vec![TODAY], vec![0])
        );
        assert!(v.bands.is_empty());
    }
}
