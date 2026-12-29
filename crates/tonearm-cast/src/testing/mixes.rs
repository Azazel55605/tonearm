//! Exercise the real session worker, UPnP transport and clock translation.
use super::Renderer;
use crate::{
    Command, Control, Grants, Host, Media, MixPart, MixedMedia, Repeat, Snapshot, State,
    upnp::Policy,
};
use std::{sync::Arc, time::Duration};

fn resource(grants: &Arc<Grants>, id: i64, duration_ms: u64) -> Media {
    let grant = grants.issue(id).unwrap();
    grant.attach(None, Policy::default(), None, true);
    Media {
        url: grant.url("http://127.0.0.1"),
        title: format!("Item {id}"),
        mime: "audio/wav".into(),
        duration_ms,
        grant,
        live: false,
    }
}

fn host(renderer: &Renderer) -> (Host, Arc<Grants>) {
    let grants = Arc::<Grants>::default();
    let singles = grants.clone();
    let runs = grants.clone();
    let host = Host::with_mixes(
        renderer.device.clone(),
        Arc::new(move |id, _, _, _| Ok(resource(&singles, id, 10_000))),
        None,
        Some(Arc::new(move |queue, index, _, _| {
            let first = queue[index];
            match first {
                99 => return Ok(None), // e.g. protected album join
                98 => return Err("File unavailable.".into()),
                _ => {}
            }
            let parts: Vec<_> = queue[index..]
                .iter()
                .take(3)
                .enumerate()
                .map(|(i, &id)| MixPart {
                    id,
                    duration_ms: 10_000,
                    overlap_ms: if i == 0 { 0 } else { 2000 },
                    smart: i > 0,
                    normalization: None,
                })
                .collect();
            let duration = parts
                .iter()
                .map(|p| p.duration_ms - u64::from(p.overlap_ms))
                .sum();
            Ok(Some(MixedMedia {
                media: resource(&runs, first, duration),
                parts,
            }))
        })),
    )
    .unwrap();
    (host, grants)
}

async fn send(host: &Host, command: Command) -> Snapshot {
    host.control_for(
        Control {
            session_id: None,
            revision: None,
            command,
            pause_history: false,
        },
        Some(42),
    )
    .await
    .unwrap()
}

fn load(ids: &[i64]) -> Command {
    Command::Load {
        ids: ids.to_vec(),
        index: 0,
    }
}

async fn wait(host: &Host, ready: impl Fn(&Snapshot) -> bool) -> Snapshot {
    tokio::time::timeout(Duration::from_secs(7), async {
        loop {
            let state = host.snapshot();
            if ready(&state) {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "No matching receiver snapshot. Last was {:?}",
            host.snapshot()
        )
    })
}

#[tokio::test]
async fn one_uri_uses_track_clocks_for_history_and_controls() {
    let renderer = Renderer::start().await;
    let (host, grants) = host(&renderer);
    let initial = send(&host, load(&[1, 2, 3])).await;
    let uri = renderer.url();
    assert_eq!(initial.transition.unwrap().id, 2);
    renderer.state().time = "0:00:08.500".into();
    let state = wait(&host, |s| s.index == 1).await;
    assert_eq!(state.position_ms, 500);
    assert_eq!(state.track_ends, Some(1));
    assert_ne!(state.load_id, initial.load_id);
    assert_eq!(state.transition.unwrap().id, 2);
    let playback = host.audible_playback().unwrap();
    assert_eq!(playback.track_id, 2);
    assert_eq!(playback.user, Some(42));
    assert_eq!(playback.duration_ms, 10_000);
    assert_eq!(playback.position_ms, 500);

    send(&host, Command::Pause).await;
    let seek = send(&host, Command::Seek { position_ms: 4000 }).await;
    assert_eq!(seek.state, State::Paused);
    assert_eq!(seek.position_ms, 4000);
    assert_eq!(seek.transition.unwrap().id, 3);
    assert_eq!(renderer.state().time, "00:00:12.000");
    assert_eq!(renderer.loads(), 1);
    let repeat = send(&host, Command::Repeat { mode: Repeat::One }).await;
    assert_eq!(repeat.state, State::Paused);
    assert!(repeat.transition.is_none());
    assert_eq!(repeat.load_id, state.load_id);
    assert_eq!(renderer.state().time, "00:00:04.000");
    assert_eq!(renderer.loads(), 2);
    assert_eq!(grants.lookup(uri.rsplit('/').next().unwrap()), None);
    send(&host, Command::Stop).await;
    assert!(host.playback().is_none());
}

#[tokio::test]
async fn queue_edits_discard_buffered_audio_without_losing_position() {
    let renderer = Renderer::start().await;
    let (host, _) = host(&renderer);
    let initial = send(&host, load(&[1, 2, 3])).await;
    renderer.state().time = "0:00:03.250".into();
    let edited = send(&host, Command::Remove { index: 1 }).await;
    assert_eq!(edited.transition.unwrap().id, 3);
    assert_eq!(edited.position_ms, 3250);
    assert_eq!(edited.load_id, initial.load_id);
    assert_eq!(renderer.state().time, "00:00:03.250");
    assert_eq!(renderer.loads(), 2);
    send(
        &host,
        Command::Insert {
            ids: vec![4],
            next: false,
        },
    )
    .await;
    assert_eq!(renderer.loads(), 2);
    let skipped = send(&host, Command::Next).await;
    assert_eq!(host.playback().unwrap().track_id, 3);
    assert_eq!(skipped.position_ms, 0);
    assert_eq!(skipped.track_ends, Some(0));
    assert_eq!(skipped.transition.unwrap().id, 4);
    assert_eq!(renderer.loads(), 3);
    let single = send(&host, Command::Seek { position_ms: 9500 }).await;
    assert!(single.transition.is_none());
    assert_eq!(single.load_id, skipped.load_id);
    assert_eq!(renderer.loads(), 4);
}

#[tokio::test]
async fn physical_eof_continues_after_every_part_even_when_polls_miss_joins() {
    let renderer = Renderer::start().await;
    let (host, _) = host(&renderer);
    send(&host, load(&[1, 2, 3, 4])).await;
    renderer.finish();
    let state = wait(&host, |s| s.index == 3).await;
    assert_eq!(state.track_ends, Some(3));
    assert_eq!(state.load_id, Some(4));
    assert_eq!(host.playback().unwrap().track_id, 4);
    assert!(state.transition.is_none());
    assert_eq!(renderer.loads(), 2);
}

#[tokio::test]
async fn preload_resolves_next_run_and_never_queues_its_inner_tracks() {
    let renderer = Renderer::with_formats("http-get:*:audio/wav:*").await;
    let (host, _) = host(&renderer);
    let initial = send(&host, load(&[99, 2, 3, 4])).await;
    assert!(initial.transition.is_none());
    wait(&host, |_| !renderer.next_url().is_empty()).await;
    renderer.advance();
    // The automatic switch may reach the renderer between status polls.
    let run = send(&host, Command::Pause).await;
    assert_eq!(run.index, 1);
    assert_eq!(run.state, State::Paused);
    assert_eq!(run.transition.unwrap().id, 3);
    send(&host, Command::Play).await;
    renderer.state().time = "0:00:11.000".into();
    let middle = wait(&host, |s| s.index == 2).await;
    assert_eq!(middle.transition.unwrap().id, 4);
    assert_eq!(middle.position_ms, 3000);
    assert_eq!(middle.track_ends, Some(2));
    assert_eq!(renderer.loads(), 1);
    assert_eq!(renderer.next_url(), "");
}

#[tokio::test]
async fn failed_preparation_or_startup_falls_back_to_one_track() {
    let renderer = Renderer::start().await;
    let (host, _) = host(&renderer);
    let fallback = send(&host, load(&[98, 1])).await;
    assert!(fallback.transition.is_none());
    assert!(fallback.playback_note.is_some());
    let run = send(&host, load(&[1, 2, 3])).await;
    assert!(run.transition.is_some());
    renderer.set_state("STOPPED");
    let retry = wait(&host, |s| s.playback_note.is_some()).await;
    assert_eq!(retry.state, State::Playing);
    assert_eq!(retry.load_id, run.load_id);
    assert_eq!(retry.track_ends, Some(0));
    assert!(retry.transition.is_none());
    let next = send(&host, Command::Next).await;
    assert_eq!(next.index, 1);
    assert!(next.transition.is_none());
}

#[tokio::test]
async fn cast_clock_and_its_seek_target_use_the_same_resource() {
    let (address, loads) = super::television();
    let device = crate::Device::probe(crate::Protocol::Chromecast, &address.to_string()).unwrap();
    // The test TV reports 500 ms after LOAD. Start the incoming part at
    // that exact instant and use another status request to verify SEEK.
    let grants = Arc::<Grants>::default();
    let host = Host::with_mixes(
        device,
        Arc::new(|_, _, _, _| Err("Unexpected single-track request".into())),
        None,
        Some(Arc::new(move |_, _, _, _| {
            Ok(Some(MixedMedia {
                media: resource(&grants, 1, 10_500),
                parts: vec![
                    MixPart {
                        id: 1,
                        duration_ms: 1000,
                        overlap_ms: 0,
                        smart: false,
                        normalization: None,
                    },
                    MixPart {
                        id: 2,
                        duration_ms: 10_000,
                        overlap_ms: 500,
                        smart: true,
                        normalization: None,
                    },
                ],
            }))
        })),
    )
    .unwrap();
    send(&host, load(&[1, 2])).await;
    assert_eq!(loads.try_recv().unwrap()["duration"], 10.5);
    let joined = wait(&host, |s| s.index == 1).await;
    assert_eq!(joined.position_ms, 0);
    assert_eq!(joined.track_ends, Some(1));
    assert_eq!(host.playback().unwrap().track_id, 2);
    send(&host, Command::Seek { position_ms: 3200 }).await;
    let observed = send(&host, Command::Repeat { mode: Repeat::All }).await;
    assert_eq!(observed.position_ms, 3200);
    assert!(loads.try_recv().is_err());
    send(&host, Command::Stop).await;
}

#[tokio::test]
async fn poll_recovers_after_an_outage_only_while_the_same_uri_is_loaded() {
    let renderer = Renderer::start().await;
    let (host, _grants) = host(&renderer);
    let initial = send(&host, load(&[99])).await;
    renderer.state().time = "0:00:04".into();
    wait(&host, |s| s.position_ms == 4000).await;
    renderer.state().unreachable = true;
    wait(&host, |s| s.error.is_some()).await;
    renderer.set_state("STOPPED");
    renderer.state().unreachable = false;
    let recovered = wait(&host, |s| s.error.is_none() && s.state == State::Playing).await;
    assert_eq!(renderer.loads(), 2);
    assert_eq!(recovered.load_id, initial.load_id);
    assert_eq!(recovered.position_ms, 4000);
    renderer.state().time = "0:00:05".into();
    wait(&host, |s| s.position_ms == 5000).await;
    renderer.state().unreachable = true;
    wait(&host, |s| s.error.is_some()).await;
    renderer.state().uri = "http://127.0.0.1/other".into();
    renderer.state().unreachable = false;
    wait(&host, |s| s.state == State::Stopped).await;
    assert_eq!(renderer.loads(), 2);
}
