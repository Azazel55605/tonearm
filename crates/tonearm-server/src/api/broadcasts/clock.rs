//! Pure programme clock. Advancing a station after a year offline takes the same
//! work as joining twice within a minute. A listener never owns this clock.
use super::{ApiError, ApiResult, Programme, Station, invalid};
use jiff::{Timestamp, tz::TimeZone};
use serde::Serialize;
use sqlx::SqliteConnection;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Slot {
    pub track_id: i64,
    pub programme: usize,
    pub start_ms: i64,
    pub end_ms: i64,
    pub requested: bool,
}

pub(super) struct Clock {
    starts: Vec<(i64, usize)>,
    songs: Vec<Vec<(i64, i64)>>,
    requests: Vec<(i64, i64, i64)>,
    published: i64,
}

fn calendar(zone: &TimeZone, shows: &[Programme], now: i64) -> ApiResult<Vec<(i64, usize)>> {
    let bad = |_| invalid("The programme time is outside the supported range.");
    let mut day = Timestamp::from_millisecond(now)
        .map_err(bad)?
        .to_zoned_datetime(zone.clone())
        .date();
    for _ in 0..15 {
        day = day.yesterday().map_err(bad)?;
    }
    let mut starts = Vec::new();
    for _ in 0..31 {
        for (index, show) in shows.iter().enumerate() {
            if show.days.contains(&day.weekday().to_monday_one_offset()) {
                let local = day.at(
                    i8::try_from(show.minute / 60).unwrap_or_default(),
                    i8::try_from(show.minute % 60).unwrap_or_default(),
                    0,
                    0,
                );
                let ts = zone.to_timestamp(local).map_err(bad)?.as_millisecond();
                starts.push((ts, index));
            }
        }
        day = day.tomorrow().map_err(bad)?;
    }
    starts.sort_unstable();
    Ok(starts)
}

impl Clock {
    pub async fn read(db: &mut SqliteConnection, station: &Station, now: i64) -> ApiResult<Self> {
        let zone =
            TimeZone::get(&station.zone).map_err(|_| invalid("Choose a valid time zone."))?;
        let starts = calendar(&zone, &station.schedule, now)?;
        let mut songs = vec![vec![]; station.schedule.len()];
        let tracks: Vec<(i64, i64, i64)> = sqlx::query_as(
            "SELECT b.programme,b.track_id,b.duration_ms
            FROM broadcast_tracks b JOIN tracks t ON t.id=b.track_id AND t.duration_ms=b.duration_ms
            WHERE b.station=? ORDER BY b.programme,b.position",
        )
        .bind(&station.id)
        .fetch_all(&mut *db)
        .await?;
        for (show, id, length) in tracks {
            if let Some(items) = usize::try_from(show).ok().and_then(|i| songs.get_mut(i)) {
                items.push((id, length));
            }
        }
        let requests = sqlx::query_as(
            "SELECT at_ms,track_id,duration_ms FROM broadcast_requests
             WHERE station=? AND track_id IS NOT NULL AND at_ms>=? ORDER BY at_ms",
        )
        .bind(&station.id)
        .bind(now - 16 * tonearm_listening::DAY_MS)
        .fetch_all(db)
        .await?;
        Ok(Self {
            starts,
            songs,
            requests,
            published: station.published_ms,
        })
    }

    fn window(&self, at: i64) -> Option<(i64, i64, usize)> {
        if at < self.published {
            return None;
        }
        let idx = self.starts.partition_point(|(start, _)| *start <= at);
        let &(start, show) = self.starts.get(idx.checked_sub(1)?)?;
        Some((start.max(self.published), self.starts.get(idx)?.0, show))
    }

    pub fn at(&self, at: i64) -> Option<Slot> {
        let (start, end, programme) = self.window(at)?;
        let mut origin = start;
        for &(from, id, duration) in &self.requests {
            if from > at {
                break;
            }
            if from < start {
                continue;
            }
            if from + duration > at {
                return Some(Slot {
                    track_id: id,
                    programme,
                    start_ms: from,
                    end_ms: (from + duration).min(end),
                    requested: true,
                });
            }
            origin += duration;
        }
        let tracks = self.songs.get(programme)?;
        let length = tracks.iter().map(|(_, ms)| ms).sum::<i64>();
        if length == 0 {
            return None;
        }
        let mut t = origin + (at - origin).div_euclid(length) * length;
        for &(track_id, ms) in tracks {
            if at < t + ms {
                return Some(Slot {
                    track_id,
                    programme,
                    start_ms: t,
                    end_ms: (t + ms).min(end),
                    requested: false,
                });
            }
            t += ms;
        }
        None
    }

    pub fn next_slot(&self, now: i64, duration: i64) -> ApiResult<i64> {
        let current = self
            .at(now)
            .ok_or_else(|| ApiError::Conflict("This programme is off air.".into()))?;
        let mut at = current.end_ms;
        if let Some(&(t, _, ms)) = self.requests.last() {
            at = at.max(t + ms);
        }
        if self
            .window(now)
            .is_none_or(|(_, end, _)| at + duration > end)
        {
            return Err(ApiError::Conflict(
                "That request would overlap the next programme.".into(),
            ));
        }
        Ok(at)
    }
    pub fn next_show(&self, now: i64) -> Option<i64> {
        self.window(now).map(|w| w.1)
    }

    pub fn line(&self, now: i64, direction: i64, count: usize) -> Vec<Slot> {
        let mut at = now;
        let mut slots = vec![];
        for _ in 0..count {
            let Some(song) = self.at(at) else {
                break;
            };
            at = if direction > 0 {
                song.end_ms
            } else {
                song.start_ms - 1
            };
            slots.push(song);
        }
        slots
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_join_request_and_hard_programme_boundary() {
        let mut c = Clock {
            starts: vec![(0, 0), (1_000_000, 1), (2_000_000, 0)],
            songs: vec![vec![(11, 60_000), (12, 90_000)], vec![(13, 70_000)]],
            requests: vec![],
            published: 100,
        };
        let now = 904_100;
        let s = c.at(now).unwrap();
        assert_eq!((s.track_id, now - s.start_ms), (11, 4_000));
        let at = c.next_slot(now, 20_000).unwrap();
        assert_eq!(at, 960_100);
        c.requests.push((at, 42, 20_000));
        assert_eq!(c.at(now), Some(s));
        assert_eq!(c.at(965_000).unwrap().track_id, 42);
        assert!(c.next_slot(now, 20_000).is_err());
        let next = c.at(980_100).unwrap();
        assert_eq!((next.track_id, next.end_ms), (12, 1_000_000));
        assert_eq!(c.at(1_000_000).unwrap().track_id, 13);
    }
    #[test]
    fn weekly_slots_remain_on_local_time_through_dst() {
        let zone = TimeZone::get("Europe/Vienna").unwrap();
        let show:Programme=serde_json::from_value(serde_json::json!({"name":"Morning","minute":480,"days":[7],"source":{"kind":"tracks","trackIds":[1]}})).unwrap();
        let at = |s: &str| s.parse::<Timestamp>().unwrap().as_millisecond();
        let starts = calendar(&zone, &[show], at("2026-03-29T08:00:00Z")).unwrap();
        assert!(starts.contains(&(at("2026-03-22T07:00:00Z"), 0)));
        assert!(starts.contains(&(at("2026-03-29T06:00:00Z"), 0)));
    }
}
