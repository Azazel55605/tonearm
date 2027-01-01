use super::{BLOCK, Format, Layout, Mix, Quality, Renderer, Room, Wave};
use std::io::{Read, Seek, SeekFrom};

fn surround(minutes: u16) -> Mix {
    let mut mix = Mix::presets()[4].1.clone();
    mix.minutes = minutes;
    mix.settings.scene.layout = Layout::Surround51;
    mix
}

#[test]
fn surround_wave_declares_the_speaker_order_and_interleaves_integer_pcm() {
    let mix = surround(1);
    for bit_depth in [16, 24, 32] {
        let format = Format {
            bit_depth,
            ..Format::STANDARD
        };
        let mut wave = Wave::with_channels(mix.clone(), format, 6).unwrap();
        let mut header = [0; 68];
        wave.read_exact(&mut header).unwrap();
        let width = 6 * u16::from(bit_depth / 8);
        let size = u32::from(width) * 48_000 * 60;
        assert_eq!(wave.byte_len(), u64::from(size) + 68);
        assert_eq!(&header[..4], b"RIFF");
        assert_eq!(&header[4..8], &(size + 60).to_le_bytes());
        assert_eq!(&header[8..24], b"WAVEfmt \x28\0\0\0\xfe\xff\x06\0");
        assert_eq!(&header[28..32], &(48_000 * u32::from(width)).to_le_bytes());
        assert_eq!(&header[32..34], &width.to_le_bytes());
        assert_eq!(&header[34..40], &[bit_depth, 0, 22, 0, bit_depth, 0]);
        assert_eq!(&header[40..44], &0x3fu32.to_le_bytes());
        assert_eq!(
            &header[44..60],
            b"\x01\0\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71"
        );
        assert_eq!(&header[60..64], b"data");
        assert_eq!(&header[64..], &size.to_le_bytes());

        let mut renderer = Renderer::new(mix.clone(), format).unwrap();
        let mut pcm = [0; BLOCK * 6];
        let mut expected = Vec::new();
        for start in [0, BLOCK as u64] {
            renderer.render_surround(start, &mut pcm);
            for sample in pcm {
                expected.extend_from_slice(&sample.to_le_bytes()[..usize::from(bit_depth / 8)]);
            }
        }
        assert!(expected.iter().any(|&v| v != 0));
        let mut actual = vec![0; expected.len()];
        wave.read_exact(&mut actual).unwrap();
        assert_eq!(actual, expected);
        let edge = BLOCK * usize::from(width);
        wave.seek(SeekFrom::Start(68 + edge as u64 - 17)).unwrap();
        let mut range = [0; 49];
        wave.read_exact(&mut range).unwrap();
        assert_eq!(&range, &expected[edge - 17..edge + 32]);
    }
}

#[test]
fn fresh_surround_http_range_matches_continuous_reverb_and_bass() {
    let mut mix = surround(1);
    mix.settings.scene.room = Room::Hall;
    mix.settings.scene.reverb = 70;
    let format = Format {
        bit_depth: 32,
        ..Format::STANDARD
    };
    let mut continuous = Wave::with_channels(mix.clone(), format, 6).unwrap();
    let mut ranged = Wave::with_channels(mix, format, 6).unwrap();
    let frames = 100 * BLOCK as u64;
    let offset = 68 + frames * format.frame_bytes_for(6) + 7;
    std::io::copy(&mut continuous.by_ref().take(offset), &mut std::io::sink()).unwrap();
    ranged.seek(SeekFrom::Start(offset)).unwrap();
    let mut expected = [0; 301];
    let mut actual = [0; 301];
    continuous.read_exact(&mut expected).unwrap();
    ranged.read_exact(&mut actual).unwrap();
    assert_eq!(actual, expected);
}

#[test]
fn surround_caf_is_seekable_past_four_gibibytes_and_video_stays_stereo() {
    let mix = surround(360);
    let format = Format::STANDARD;
    let mut source = Wave::with_channels(mix.clone(), format, 6).unwrap();
    assert!(source.is_caf());
    let size = 48_000u64 * 360 * 60 * 6 * 2;
    assert_eq!(source.byte_len(), size + 92);
    let mut h = [0; 92];
    source.read_exact(&mut h).unwrap();
    assert_eq!(&h[..4], b"caff");
    assert_eq!(&h[36..40], &12u32.to_be_bytes());
    assert_eq!(&h[44..48], &6u32.to_be_bytes());
    assert_eq!(&h[52..56], b"chan");
    assert_eq!(&h[56..64], &12u64.to_be_bytes());
    assert_eq!(&h[64..68], &(1u32 << 16).to_be_bytes());
    assert_eq!(&h[68..72], &0x3fu32.to_be_bytes());
    assert_eq!(&h[76..80], b"data");
    assert_eq!(&h[80..88], &(size + 4).to_be_bytes());
    let mut tail = [0; 9521];
    source.seek(SeekFrom::End(-9521)).unwrap();
    source.read_exact(&mut tail).unwrap();
    // The very end has faded out. Look a few seconds earlier.
    source.seek(SeekFrom::End(-3_000_000)).unwrap();
    let mut earlier = [0; 9521];
    source.read_exact(&mut earlier).unwrap();
    assert!(earlier.iter().any(|&v| v != 0));
    let mut range = [0; 211];
    source.seek(SeekFrom::End(-211)).unwrap();
    source.read_exact(&mut range).unwrap();
    assert_eq!(&range, &tail[9310..]);
    assert_eq!(source.read(&mut range).unwrap(), 0);

    let mut stereo = Wave::new(mix.clone()).unwrap();
    assert_eq!(stereo.byte_len(), format.stream_len(360));
    let mut h = [0; 44];
    stereo.read_exact(&mut h).unwrap();
    assert_eq!(&h[22..24], &2u16.to_le_bytes());
    assert_eq!(&h[36..40], b"data");
    let mut wide = Wave::with_channels(mix.clone(), format, 8).unwrap();
    let mut header = [0; 92];
    wide.read_exact(&mut header).unwrap();
    assert_eq!(&header[44..48], &8u32.to_be_bytes());
    assert_eq!(&header[68..72], &0x63fu32.to_be_bytes());
    assert!(Wave::with_channels(mix, format, 10).is_err());
}

#[test]
fn receiver_wav_only_uses_surround_when_supported_and_within_riff_limits() {
    let mut mix = surround(60);
    mix.settings.quality = Quality::Ultra;
    let pick = |m: Mix, cast, surround| m.receiver_stream(Some(192_000), Some(24), cast, surround);
    assert_eq!(
        pick(mix.clone(), false, 6),
        (
            Format {
                sample_rate: 96_000,
                bit_depth: 16
            },
            6
        )
    );
    assert_eq!(pick(mix.clone(), false, 2).1, 2);
    assert_eq!(pick(mix.clone(), true, 6), (Format::STANDARD, 2));
    mix.settings.scene.layout = Layout::Auto;
    assert_eq!(pick(mix.clone(), false, 8).1, 8);
    assert_eq!(pick(mix.clone(), true, 8), (Format::STANDARD, 2));
    // At 110 minutes even 44.1 kHz/16-bit 7.1 overflows RIFF,
    // but 5.1 still fits without shortening the scene.
    mix.minutes = 110;
    assert_eq!(pick(mix.clone(), false, 8).1, 6);
    mix.minutes = 360;
    assert_eq!(pick(mix, false, 6), (Format::STANDARD, 2));
    assert_eq!(pick(Mix::presets()[0].1.clone(), false, 6).1, 2);
}
