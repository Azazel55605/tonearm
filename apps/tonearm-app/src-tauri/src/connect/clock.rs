//! Convert a server-clock play cue into a monotonic local deadline. The
//! phone's wall clock can be wrong or change while a track is buffered.
use super::local::check;
use crate::{AppState, playback};
use std::time::{Duration, Instant};
use tonearm_cast::{State, connect::Request};
use tonearm_client::Client;
use tonearm_engine::Command;

fn wait_ms(at: i64, server: i64, round_trip: i64) -> Result<i64, String> {
    let delay = at.saturating_sub(server.saturating_add(round_trip / 2));
    if !(-2000..=2500).contains(&delay) || round_trip > 1500 {
        return Err("The player could not follow the room clock.".into());
    }
    Ok(delay)
}

pub(super) async fn align(
    s: &AppState,
    client: &Client,
    request: &Request,
    remote: bool,
    at: i64,
    position: u64,
) -> Result<Command, String> {
    let connection = client.clone();
    let (server, started, received) = tokio::task::spawn_blocking(move || {
        let start = Instant::now();
        let reply = connection
            .get_json("rooms/clock")
            .map_err(|e| e.to_string())?;
        let ms = reply["serverMs"].as_i64().ok_or("Missing server clock.")?;
        Ok::<_, String>((ms, start, Instant::now()))
    })
    .await
    .map_err(|e| e.to_string())??;
    let delay = wait_ms(
        at,
        server,
        i64::try_from(received.duration_since(started).as_millis()).unwrap_or(i64::MAX),
    )?;
    let due = received + Duration::from_millis(u64::try_from(delay).unwrap_or_default());
    let state = check(s, client, request, remote)?;
    if state.state == State::Stopped
        || state.queue.is_empty()
        || s.playback().output() == playback::SILENT
    {
        return Err("The selected player is not ready.".into());
    }
    let paused = state.state == State::Paused;
    if paused {
        #[cfg(target_os = "android")]
        crate::android::prepare()?;
        // Seek ahead while paused so the decoder can fetch its first block.
        s.playback().send(Command::Seek(position));
    }
    tokio::time::sleep_until(due.into()).await;
    check(s, client, request, remote)?;
    let late = u64::try_from(due.elapsed().as_millis())
        .unwrap_or_default()
        .saturating_add(u64::try_from(-delay).unwrap_or_default());
    if paused {
        if late > 75 {
            s.playback()
                .send(Command::Seek(position.saturating_add(late)));
        }
        Ok(Command::Play)
    } else {
        Ok(Command::Seek(position.saturating_add(late)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_compensates_transit_and_rejects_stale_cues() {
        assert_eq!(wait_ms(2000, 1400, 60), Ok(570));
        assert_eq!(wait_ms(2000, 2010, 20), Ok(-20));
        assert!(wait_ms(2000, 10000, 0).is_err());
        assert!(wait_ms(i64::MAX, 0, 10).is_err());
        assert!(wait_ms(2000, 1000, 2500).is_err());
    }
}
