use super::*;
use crate::Samples;
use tonearm_core::signal_path::{AudioFormat, SampleEncoding};

fn fmt(rate: u32, bits: u8, channels: u16) -> AudioFormat {
    AudioFormat {
        sample_rate: rate,
        bit_depth: bits,
        channels,
        encoding: SampleEncoding::PcmInt,
    }
}

#[test]
fn idle_tap_keeps_nothing() {
    let tap = Tap::default();
    tap.push(Samples::Int(&[1 << 14, -(1 << 14)]), fmt(48_000, 16, 2));
    assert_eq!(tap.rate(), 0);
}

#[test]
fn normalises_integers_and_splits_channels() {
    let tap = Tap::default();
    tap.subscribe(false);
    tap.set_delay_ms(Some(0));
    let at = Instant::now();
    tap.push(
        Samples::Int(&[16_384, -16_384, 16_384, 0]),
        fmt(48_000, 16, 2),
    );
    let w = read(&tap, 2, at);
    assert_eq!(w.rate, 48_000);
    assert!((w.left[0] - 0.5).abs() < 1e-6 && (w.right[0] + 0.5).abs() < 1e-6);
    assert!((w.left[1] - 0.5).abs() < 1e-6 && w.right[1] == 0.0);
}

#[test]
fn mono_is_shown_on_both_sides() {
    let tap = Tap::default();
    tap.subscribe(false);
    tap.set_delay_ms(Some(0));
    let at = Instant::now();
    tap.push(
        Samples::Float(&[0.25, -0.25]),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(44_100, 32, 1)
        },
    );
    let w = read(&tap, 2, at);
    assert_eq!(w.left, w.right);
    assert_eq!(w.left, vec![0.25, -0.25]);
}

#[test]
fn the_window_lags_by_the_output_delay() {
    let tap = Tap::default();
    tap.subscribe(false);
    tap.set_delay_ms(Some(0));
    let at = Instant::now();
    let ramp: Vec<f32> = (0..1000).map(|i| i as f32 / 1000.0).collect();
    tap.push(
        Samples::Float(&ramp),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(1000, 32, 1)
        },
    );
    tap.set_delay_ms(Some(100)); // 100 frames at 1 kHz
    let w = read(&tap, 10, at);
    assert!(
        (w.left[9] - 0.899).abs() < 1e-6,
        "ends 100 frames before the newest sample"
    );
}

#[test]
fn clear_drops_buffered_audio() {
    let tap = Tap::default();
    tap.subscribe(false);
    tap.set_delay_ms(Some(0));
    let at = Instant::now();
    tap.push(
        Samples::Float(&[0.5; 64]),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(48_000, 32, 1)
        },
    );
    tap.clear();
    assert!(read(&tap, 8, at).left.iter().all(|s| *s == 0.0));
}

#[test]
fn dsd_is_not_tapped() {
    let tap = Tap::default();
    tap.subscribe(false);
    for encoding in [SampleEncoding::Dsd, SampleEncoding::Dop] {
        tap.push(
            Samples::Int(&[0x05_AA_AA; 4]),
            AudioFormat {
                encoding,
                ..fmt(176_400, 24, 2)
            },
        );
    }
    assert_eq!(tap.rate(), 0);
}
#[test]
fn spectrogram_has_no_bar_decay_or_extra_fft() {
    let mut a = Analyser::new(Kinds {
        spectrum: true,
        spectrogram: true,
        ..Kinds::default()
    });
    let rate = 48_000;
    let mut w = Window {
        rate,
        left: vec![0.4; a.history(rate)],
        right: vec![],
    };
    w.left[0..2048].fill(-0.4);
    let first = a.frame(&w, w.left.len(), 0.01, None);
    assert_eq!(first.spectrum, first.spectrogram);
    w.left.fill(0.);
    let quiet = a.frame(&w, w.left.len(), 0.01, None);
    assert!(quiet.spectrum.unwrap().iter().any(|db| *db > -88.));
    assert!(quiet.spectrogram.unwrap().iter().all(|db| *db <= -89.9));
}

#[test]
fn frames_carry_only_what_is_subscribed() {
    let mut a = Analyser::new(Kinds {
        meters: true,
        glow: true,
        ..Kinds::default()
    });
    let f = a.frame(
        &Window {
            rate: 48_000,
            left: vec![0.1; 4096],
            right: vec![0.1; 4096],
        },
        800,
        1.0 / 60.0,
        None,
    );
    assert!(f.meters.is_some() && f.glow.is_some());
    assert!(f.spectrum.is_none() && f.scope.is_none() && f.stereo.is_none());
}

#[test]
fn the_thread_sends_frames_and_stops_when_dropped() {
    use std::sync::mpsc;
    let tap = std::sync::Arc::new(Tap::default());
    let (tx, rx) = mpsc::channel();
    let v = Visualizer::start(
        std::sync::Arc::clone(&tap),
        Kinds {
            spectrum: true,
            ..Kinds::default()
        },
        60,
        move |f| tx.send(f).is_ok(),
    )
    .unwrap();
    assert!(tap.active());
    tap.push(
        Samples::Float(&vec![0.5; 9600]),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(48_000, 32, 2)
        },
    );
    let f = rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap();
    assert!(f.spectrum.is_some());
    drop(v);
    assert!(!tap.active());
}

#[test]
fn a_closed_receiver_ends_the_thread() {
    let tap = std::sync::Arc::new(Tap::default());
    let v = Visualizer::start(
        std::sync::Arc::clone(&tap),
        Kinds {
            glow: true,
            ..Kinds::default()
        },
        60,
        |_| false,
    )
    .unwrap();
    tap.push(
        Samples::Float(&[0.5; 960]),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(48_000, 32, 2)
        },
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while !v.finished() && Instant::now() < deadline {
        thread::yield_now();
    }
    assert!(v.finished());
    assert!(!tap.active());
}

fn read(tap: &Tap, length: usize, now: Instant) -> Window {
    let mut w = Window::default();
    tap.read(&mut w, length, 0, None, now);
    w
}

#[test]
fn no_kinds_never_starts_a_worker_or_taps_audio() {
    let tap = Arc::new(Tap::default());
    let worker = Visualizer::start(tap.clone(), Kinds::default(), 60, |_| {
        panic!("no subscriber")
    })
    .unwrap();
    assert!(worker.finished());
    assert!(!tap.active());
}

#[test]
fn queue_depth_advances_between_writes_and_each_clip_is_counted_once() {
    let tap = Tap::default();
    tap.subscribe(false);
    let mut pcm = [1000; 1000];
    pcm[890] = i32::from(i16::MAX);
    tap.push(Samples::Int(&pcm), fmt(1000, 16, 1));
    tap.set_delay_ms(Some(100));
    let now = tap.last_write_for_test().unwrap();
    let mut w = Window::default();
    let mut analyser = Analyser::new(Kinds {
        meters: true,
        ..Kinds::default()
    });
    let first = tap.read(&mut w, 128, 40, None, now);
    let m = analyser
        .frame(&w, first.fresh, 0.04, first.format)
        .meters
        .unwrap();
    assert_eq!(m.clips, 1); // Mirroring mono for display does not create another clipped sample.
    let next = tap.read(
        &mut w,
        128,
        40,
        Some(first.cursor),
        now + Duration::from_millis(40),
    );
    assert_eq!(next.cursor.heard - first.cursor.heard, 40);
    assert_eq!(
        analyser
            .frame(&w, next.fresh, 0.04, next.format)
            .meters
            .unwrap()
            .clips,
        0
    );
    let drained = read(&tap, 8, now + Duration::from_secs(3));
    assert_eq!(drained.left, [0.0; 8]);
}

#[test]
fn pause_and_resubscribe_do_not_display_old_audio() {
    let tap = Tap::default();
    tap.subscribe(false);
    let now = Instant::now();
    tap.push(Samples::Int(&[16384; 256]), fmt(1000, 16, 1));
    tap.set_delay_ms(Some(0));
    assert_eq!(read(&tap, 1, now).left, [0.5]);
    tap.set_playing(false);
    assert_eq!(read(&tap, 1, now).left, [0.0]);
    tap.unsubscribe(false);
    tap.subscribe(false);
    tap.set_playing(true);
    assert_eq!(read(&tap, 1, now).left, [0.0]);
}

#[test]
fn a_32_bit_sample_one_unit_below_full_scale_is_not_a_clip() {
    let tap = Tap::default();
    tap.subscribe(false);
    tap.set_delay_ms(Some(0));
    let at = Instant::now();
    tap.push(
        Samples::Int(&[i32::MAX - 1, i32::MIN + 1, i32::MAX, i32::MIN]),
        fmt(48_000, 32, 2),
    );
    let mut w = Window::default();
    let s = tap.read(&mut w, 2, 2, None, at);
    let meters = Meters::default().read(&w, s.fresh, 0.01, s.format);
    assert_eq!(meters.clips, 2);
}
#[test]
fn spatial_measures_all_output_channels_with_delay_and_clears_on_stereo() {
    let tap = Tap::default();
    tap.subscribe(true);
    let at = Instant::now();
    tap.set_delay_ms(Some(10));
    let first = [0, 0, 0, 0, 0, 0, 16384, 0].repeat(480);
    let second = [0, 0, 0, 16384, 0, 0, 0, 0].repeat(480);
    tap.push(Samples::Int(&first), fmt(48000, 16, 8));
    tap.push(Samples::Int(&second), fmt(48000, 16, 8));
    let read = || tap.read(&mut Window::default(), 0, 0, None, at).spatial;
    let levels = read().unwrap();
    assert_eq!(levels.channels, 8);
    assert!((levels.rms[6] + 6.0206).abs() < 0.01);
    assert!(levels.peak[3] < -119.);
    tap.clear();
    assert!(read().is_none());
    tap.set_delay_ms(Some(0));
    let channels = [0., 0., 0., 0.25, 0., 0.].repeat(96);
    tap.push(
        Samples::Float(&channels),
        AudioFormat {
            encoding: SampleEncoding::PcmFloat,
            ..fmt(48_000, 32, 6)
        },
    );
    let levels = read().unwrap();
    assert_eq!(levels.channels, 6);
    assert!((levels.peak[3] + 12.0412).abs() < 0.01);
    tap.push(Samples::Int(&[1; 256]), fmt(48000, 16, 2));
    assert!(read().is_none());
    tap.unsubscribe(true);
}
