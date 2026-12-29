use super::*;
use axum::{
    body::to_bytes,
    http::{HeaderMap, Method, StatusCode, header},
};
use tonearm_core::{
    loudness::{GainSource, NormalizationMode},
    smart_fade::Edge,
};

fn settings() -> Crossfade {
    Crossfade {
        enabled: true,
        seconds: 1,
        smart: true,
    }
}
fn clip(id: i64, sample: f32) -> Clip {
    Clip {
        id,
        album: Some(id),
        format: source_format("flac", Some(44_100), Some(24), Some(2)).unwrap(),
        duration_ms: 3000,
        gain: None,
        analysis: None,
        open: Arc::new(move |offset| {
            let mut bytes = Vec::new();
            for frame in offset..144_000 {
                bytes.extend(sample.to_le_bytes());
                let marker = if frame % 64 == 0 { 0.25_f32 } else { 0.0 };
                bytes.extend(marker.to_le_bytes());
            }
            Ok(Box::new(io::Cursor::new(bytes)))
        }),
    }
}

fn two() -> Arc<Program> {
    let mut b = Builder::new(settings(), 48_000).unwrap();
    let mut a = clip(1, 0.5);
    a.gain = Some(AppliedGain {
        mode: NormalizationMode::Track,
        source: GainSource::Measured,
        gain_milli_db: -6021,
        peak_limited: false,
    });
    assert!(b.push(a));
    assert!(b.push(clip(2, -0.25)));
    b.finish().unwrap()
}

#[test]
fn protections_and_receiver_limits() {
    let mut policy = Policy::default();
    assert_eq!(rate(&policy), Some(48_000));
    policy.limits.max_rate = Some(44_100);
    assert_eq!(rate(&policy), Some(44_100));
    policy.limits.format = Format::Original;
    assert_eq!(rate(&policy), None);
    assert!(source_format("dsd", Some(48_000), Some(16), Some(2)).is_none());
    assert!(Builder::new(Crossfade::default(), 48_000).is_none());
    for i in 0..6 {
        let mut b = Builder::new(settings(), 48_000).unwrap();
        assert!(b.push(clip(1, 0.)));
        let mut next = clip(2, 0.);
        match i {
            0 => next.album = Some(1),
            1 => next.id = 1,
            2 => next.duration_ms = 1999,
            3 => next.format.encoding = SampleEncoding::Dop,
            4 => next.format.sample_rate = 48_000,
            _ => next.format.channels = 6,
        }
        assert!(!b.push(next));
        assert!(b.finish().is_none());
    }
}

#[test]
fn plans_beat_alignment_on_the_same_clock_as_a_range_reader() {
    let mut b = Builder::new(settings(), 48_000).unwrap();
    let mut a = clip(1, 0.);
    let mut next = clip(2, 0.);
    let edge = Edge {
        start_ms: 0,
        end_ms: 3000,
        bpm: Some(120),
        beat_confidence: 0.9,
        beats_ms: (0..6).map(|i| i * 500).collect(),
        energy: vec![80; 30],
        ..Default::default()
    };
    a.analysis = Some(Analysis {
        duration_ms: 3000,
        outro: Edge {
            boundary_ms: 3000,
            beats_ms: (0..6).map(|i| i * 500 + 100).collect(),
            ..edge.clone()
        },
        ..Default::default()
    });
    next.analysis = Some(Analysis {
        duration_ms: 3000,
        intro: edge,
        ..Default::default()
    });
    assert!(b.push(a));
    assert!(b.push(next));
    let p = b.finish().unwrap();
    assert!(p.parts()[1].smart);
    assert_eq!(p.parts()[1].overlap_ms, 900);
    assert_eq!(p.frames(), 5100 * 48);
}

#[test]
fn equal_power_overlap_applies_gain_before_mixing_and_preserves_samples_on_seek() {
    let p = two();
    assert_eq!(p.duration_ms(), 5000);
    assert!(!p.parts()[1].smart);
    assert_eq!(p.parts()[1].overlap_ms, 1000);
    assert_eq!(p.parts()[0].normalization.unwrap().gain_milli_db, -6021);
    assert!(p.parts()[1].normalization.is_none());
    let mut entire = vec![];
    let mut reader = p.cursor(0);
    while reader.read_pcm(5001, &mut entire).unwrap() != 0 {}
    assert_eq!(entire.len(), 240_000 * 4);
    let left = |at: usize| i16::from_le_bytes(entire[at * 4..at * 4 + 2].try_into().unwrap());
    assert!((8191..=8193).contains(&left(0)));
    assert!(left(120_000).abs() <= 1);
    assert_eq!(left(144_000), -8192);
    for f in [95_999_usize, 120_065, 143_999, 185_360, 239_992] {
        let mut segment = vec![];
        p.cursor(f as u64).read_pcm(4096, &mut segment).unwrap();
        assert_eq!(segment, entire[f * 4..f * 4 + segment.len()]);
    }
}

#[tokio::test]
async fn head_then_odd_ranges_across_header_and_fade_are_exact() {
    let p = two();
    let empty = HeaderMap::new();
    let head = serve(p.clone(), &Method::HEAD, &empty, "audio/wav");
    assert_eq!(head.headers()[header::CONTENT_LENGTH], "960044");
    assert!(to_bytes(head.into_body(), 0).await.unwrap().is_empty());
    let full = serve(p.clone(), &Method::GET, &empty, "audio/wav");
    let body = to_bytes(full.into_body(), 960_044).await.unwrap();
    assert_eq!(&body[..4], b"RIFF");
    assert_eq!(&body[36..40], b"data");
    for (lo, hi) in [(1, 50), (377_935, 493_263), (960_043, 960_043)] {
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, format!("bytes={lo}-{hi}").parse().unwrap());
        let res = serve(p.clone(), &Method::GET, &headers, "audio/wav");
        assert_eq!(res.status(), StatusCode::PARTIAL_CONTENT);
        let segment = to_bytes(res.into_body(), hi + 1 - lo).await.unwrap();
        assert_eq!(segment, body[lo..=hi]);
    }
    let mut invalid = HeaderMap::new();
    invalid.insert(header::RANGE, "bytes=960044-".parse().unwrap());
    let res = serve(p, &Method::GET, &invalid, "audio/wav");
    assert_eq!(res.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(res.headers()[header::CONTENT_RANGE], "bytes */960044");
}
