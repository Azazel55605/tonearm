//! The Processing stage: only used when the output can't take the source
//! format as it is.
//!
//! [`choose_format`] picks the closest format a device supports, and
//! [`Converter`] turns decoded blocks into it: sample-rate conversion with
//! rubato's FFT resampler (fixed ratio, high quality), stereo downmix, float-to-integer and
//! bit-depth reduction with TPDF dither. Anything it does is reported as a
//! `Modified` Processing stage. When the device takes the source format,
//! none of this runs.

use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};
use tonearm_core::signal_path::{
    AudioFormat, SampleEncoding, Stage, StageKind, StageProperty, StageStatus,
};

use crate::decode::Block;
use crate::report::describe;

/// What a device accepts, for choosing a fallback format.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Capabilities {
    /// Sample rates the device runs at.
    pub rates: Vec<u32>,
    /// Integer bit depths it takes (16, 24, 32).
    pub int_bits: Vec<u8>,
    /// True if it takes float samples.
    pub float: bool,
}

/// Rates worth trying on a device.
pub const STANDARD_RATES: &[u32] = &[
    44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000,
];

fn same_family(a: u32, b: u32) -> bool {
    let (hi, lo) = if a > b { (a, b) } else { (b, a) };
    lo > 0 && hi % lo == 0
}

/// The format to send to a device that can't take `source`, or `None` if it
/// takes nothing usable. Rates: the source rate if supported; otherwise the
/// lowest same-family rate at or above it (44.1 → 88.2, 48 → 96), then the
/// highest below it, then any other rate the same way. Bits: the source depth
/// if supported, otherwise the next higher depth, otherwise the highest.
#[must_use]
pub fn choose_format(source: AudioFormat, caps: &Capabilities) -> Option<AudioFormat> {
    if caps.rates.is_empty() {
        return None;
    }
    let pick = |family: bool| -> Option<u32> {
        let mut c: Vec<u32> = caps
            .rates
            .iter()
            .copied()
            .filter(|r| !family || same_family(*r, source.sample_rate))
            .collect();
        c.sort_unstable();
        c.iter()
            .copied()
            .find(|r| *r >= source.sample_rate)
            .or_else(|| c.last().copied())
    };
    let rate = if caps.rates.contains(&source.sample_rate) {
        source.sample_rate
    } else {
        pick(true).or_else(|| pick(false))?
    };

    let (encoding, bit_depth) = if source.encoding == SampleEncoding::PcmFloat && caps.float {
        (SampleEncoding::PcmFloat, 32)
    } else {
        let mut bits = caps.int_bits.clone();
        bits.sort_unstable();
        let want = if source.encoding == SampleEncoding::PcmFloat {
            // Lossy sources: 24 bits hold everything a decoder produces.
            24
        } else {
            source.bit_depth
        };
        let b = bits
            .iter()
            .copied()
            .find(|b| *b >= want)
            .or_else(|| bits.last().copied())?;
        (SampleEncoding::PcmInt, b)
    };
    Some(AudioFormat {
        sample_rate: rate,
        bit_depth,
        encoding,
        ..source
    })
}

/// Frames per resampler chunk.
const CHUNK: usize = 1024;

/// Samples as `f64` in -1.0..1.0, appended to `out`.
pub(crate) fn to_f64(block: crate::Samples<'_>, bit_depth: u8, out: &mut Vec<f64>) {
    match block {
        crate::Samples::Int(s) => {
            let scale = if bit_depth >= 32 {
                2_147_483_648.0
            } else {
                f64::from(1u32 << (bit_depth.clamp(1, 32) - 1).min(31))
            };
            out.extend(s.iter().map(|v| f64::from(*v) / scale));
        }
        crate::Samples::Float(s) => out.extend(s.iter().map(|v| f64::from(*v))),
    }
}

/// Turns `f64` samples into an output format: TPDF dither of ±1 LSB for integers.
#[derive(Debug, Clone)]
pub(crate) struct Quantizer {
    to: AudioFormat,
    dither: u64,
    clipped: bool,
}

impl Quantizer {
    pub(crate) fn new(to: AudioFormat) -> Self {
        Self {
            to,
            dither: 0x9E37_79B9_7F4A_7C15,
            clipped: false,
        }
    }

    /// True once a sample went past full scale.
    pub(crate) fn clipped(&self) -> bool {
        self.clipped
    }

    pub(crate) fn reset_clipped(&mut self) {
        self.clipped = false;
    }

    /// Triangular dither of ±1 LSB.
    fn tpdf(&mut self) -> f64 {
        let mut next = || {
            self.dither ^= self.dither << 13;
            self.dither ^= self.dither >> 7;
            self.dither ^= self.dither << 17;
            // Top 53 bits as a fraction in [0, 1).
            #[allow(clippy::cast_precision_loss)]
            let f = (self.dither >> 11) as f64 / (1u64 << 53) as f64;
            f
        };
        next() - next()
    }

    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn quantize(&mut self, samples: &[f64]) -> Block {
        self.clipped |= samples.iter().any(|v| v.abs() > 1.0);
        if self.to.encoding == SampleEncoding::PcmFloat {
            return Block::Float(samples.iter().map(|v| *v as f32).collect());
        }
        let bits = u32::from(self.to.bit_depth.clamp(8, 32));
        let scale = if bits >= 32 {
            2_147_483_648.0
        } else {
            f64::from(1u32 << (bits - 1))
        };
        let max = scale - 1.0;
        let mut out = Vec::with_capacity(samples.len());
        for v in samples {
            let x = (v * scale + self.tpdf()).round().clamp(-scale, max);
            out.push(x as i32);
        }
        Block::Int(out)
    }
}

/// Converts blocks from one format to another. Keep one per output session:
/// consecutive tracks in the same format pass through the same converter, so
/// resampled albums stay gapless.
pub struct Converter {
    from: AudioFormat,
    to: AudioFormat,
    channels: usize,
    resampler: Option<Fft<f64>>,
    /// Input waiting for a full resampler chunk, interleaved.
    pending: Vec<f64>,
    out: Vec<f64>,
    /// Reused FFT output for one resampler chunk.
    scratch: Vec<f64>,
    /// Resampler start-up delay still to drop from the output, in frames.
    skip: usize,
    frames_in: u64,
    frames_out: u64,
    quantizer: Quantizer,
    /// Folding a generated scene to stereo, rather than recorded surround.
    scene: bool,
}

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Converter")
            .field("from", &self.from)
            .field("to", &self.to)
            .finish_non_exhaustive()
    }
}

impl Converter {
    /// A converter from `from` to `to` (same channel count or surround fold-down).
    ///
    /// # Errors
    /// Fails if the resampler can't be built for these rates.
    pub fn new(from: AudioFormat, to: AudioFormat) -> tonearm_core::Result<Self> {
        if !matches!(
            from.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) || !matches!(
            to.encoding,
            SampleEncoding::PcmInt | SampleEncoding::PcmFloat
        ) {
            return Err(tonearm_core::Error::UnsupportedFormat(
                "DSD and DoP require an unchanged output format".into(),
            ));
        }
        if from.channels == 0
            || (from.channels != to.channels
                && !matches!((from.channels, to.channels), (6 | 8, 2) | (8, 6)))
            || from.sample_rate == 0
            || to.sample_rate == 0
        {
            return Err(tonearm_core::Error::UnsupportedFormat(
                "Unsupported output channel count or sample rate".into(),
            ));
        }
        let channels = usize::from(to.channels);
        let resampler = if from.sample_rate == to.sample_rate {
            None
        } else {
            Some(
                Fft::<f64>::new(
                    from.sample_rate as usize,
                    to.sample_rate as usize,
                    CHUNK,
                    channels,
                    FixedSync::Input,
                )
                .map_err(|e| tonearm_core::Error::UnsupportedFormat(e.to_string()))?,
            )
        };
        let skip = resampler.as_ref().map_or(0, Resampler::output_delay);
        let scratch =
            vec![0.0; resampler.as_ref().map_or(0, Resampler::output_frames_max) * channels];
        Ok(Self {
            from,
            to,
            channels,
            resampler,
            pending: Vec::new(),
            out: Vec::new(),
            scratch,
            skip,
            frames_in: 0,
            frames_out: 0,
            quantizer: Quantizer::new(to),
            scene: false,
        })
    }

    /// Generated scenes have known, separate channels with peaks well below
    /// full scale. Fold them at the level of their own stereo mix instead of
    /// leaving 10 dB of headroom for correlated surround recordings.
    pub fn set_scene(&mut self, scene: bool) {
        self.scene = scene;
    }

    #[must_use]
    pub fn from(&self) -> AudioFormat {
        self.from
    }

    #[must_use]
    pub fn to(&self) -> AudioFormat {
        self.to
    }

    /// Drops buffered audio, e.g. after a seek.
    pub fn reset(&mut self) {
        if let Some(r) = self.resampler.as_mut() {
            r.reset();
            self.skip = r.output_delay();
        }
        self.pending.clear();
        self.frames_in = 0;
        self.frames_out = 0;
    }

    /// Converts one block. The output may be shorter or longer than the
    /// input while the resampler fills; [`Converter::flush`] returns the rest.
    pub fn process(&mut self, block: &Block) -> Block {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        self.process_f64(block, &mut out);
        let block = self.quantizer.quantize(&out);
        self.out = out;
        block
    }

    /// Render a receiver file with one gain and one final quantization.
    pub fn process_with_gain(
        &mut self,
        block: &Block,
        gain: tonearm_core::loudness::AppliedGain,
    ) -> Block {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        let scale = gain.linear();
        self.process_adjusted(block.samples(), &mut out, |pcm| {
            for sample in pcm {
                *sample *= scale;
            }
        });
        let result = self.quantizer.quantize(&out);
        self.out = out;
        result
    }

    /// Like [`Converter::process`], but appends unquantized samples to `out`.
    pub fn process_f64(&mut self, block: &Block, out: &mut Vec<f64>) {
        self.process_samples(block.samples(), out);
    }

    /// Also accept borrowed PCM rendered directly into a fixed-size buffer.
    pub(crate) fn process_samples(&mut self, samples: crate::Samples<'_>, out: &mut Vec<f64>) {
        self.process_adjusted(samples, out, |_| {});
    }

    pub(crate) fn process_adjusted(
        &mut self,
        samples: crate::Samples<'_>,
        out: &mut Vec<f64>,
        adjust: impl FnOnce(&mut [f64]),
    ) {
        let mut input = std::mem::take(&mut self.pending);
        let start = input.len();
        to_f64(samples, self.from.bit_depth, &mut input);
        adjust(&mut input[start..]);
        self.feed(input, start, out);
    }

    /// Feeds an equal-power mix into the resampler without quantizing it at the source depth.
    pub(crate) fn process_mix(&mut self, mixed: &[f64], out: &mut Vec<f64>) {
        let mut input = std::mem::take(&mut self.pending);
        let start = input.len();
        input.extend_from_slice(mixed);
        self.feed(input, start, out);
    }

    fn feed(&mut self, mut input: Vec<f64>, start: usize, out: &mut Vec<f64>) {
        // The resampler's pending prefix already has the output channel
        // count. Fold only the appended frames, before any rate conversion.
        if self.from.channels != self.to.channels {
            use std::f64::consts::FRAC_1_SQRT_2 as SIDE;
            // WAVE order FL, FR, FC, LFE, BL, BR, SL, SR. Combine back and
            // side per ear, with headroom even for fully correlated channels.
            let n = usize::from(self.from.channels);
            let frames = (input.len() - start) / n;
            for i in 0..frames {
                let src = start + i * n;
                let dst = start + i * self.channels;
                if self.channels == 6 {
                    let l = input[src + 4].midpoint(input[src + 6]);
                    let r = input[src + 5].midpoint(input[src + 7]);
                    input.copy_within(src..src + 4, dst);
                    input[dst + 4] = l;
                    input[dst + 5] = r;
                } else {
                    let common = input[src + 2] * SIDE + input[src + 3] * 0.5;
                    let scale = if self.scene {
                        0.85
                    } else {
                        1. / (1.5 + SIDE + if n == 8 { 1. } else { SIDE })
                    };
                    for ear in 0..2 {
                        let rear = if n == 8 {
                            input[src + 4 + ear].midpoint(input[src + 6 + ear])
                        } else {
                            input[src + 4 + ear] * SIDE
                        };
                        input[dst + ear] = (input[src + ear] + common + rear) * scale;
                    }
                }
            }
            input.truncate(start + frames * self.channels);
        }
        self.frames_in += ((input.len() - start) / self.channels) as u64;
        self.run(input, false, out);
    }

    /// Returns what is still buffered at the end of the stream.
    pub fn flush(&mut self) -> Block {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        self.flush_f64(&mut out);
        let block = self.quantizer.quantize(&out);
        self.out = out;
        block
    }

    /// Like [`Converter::flush`], but appends unquantized samples to `out`.
    pub fn flush_f64(&mut self, out: &mut Vec<f64>) {
        let input = std::mem::take(&mut self.pending);
        self.run(input, true, out);
    }

    fn run(&mut self, mut input: Vec<f64>, last: bool, out: &mut Vec<f64>) {
        let Some(resampler) = self.resampler.as_mut() else {
            self.frames_out += (input.len() / self.channels) as u64;
            out.extend_from_slice(&input);
            input.clear();
            self.pending = input;
            return;
        };
        let ch = self.channels;
        let frames = input.len() / ch;
        let mut offset = 0;
        let buf = &mut self.scratch;
        // Total output this stream should have, so the tail is exact.
        let expected =
            self.frames_in * u64::from(self.to.sample_rate) / u64::from(self.from.sample_rate);
        loop {
            let need = resampler.input_frames_next();
            let available = frames - offset;
            let partial = if available >= need {
                None
            } else if last {
                Some(available)
            } else {
                break;
            };
            let Ok(adapter_in) = InterleavedSlice::new(&input[offset * ch..], ch, available) else {
                break;
            };
            let out_frames = buf.len() / ch;
            let Ok(mut adapter_out) = InterleavedSlice::new_mut(buf, ch, out_frames) else {
                break;
            };
            let indexing = Indexing {
                input_offset: 0,
                output_offset: 0,
                partial_len: partial,
                active_channels_mask: None,
            };
            let Ok((used, made)) =
                resampler.process_into_buffer(&adapter_in, &mut adapter_out, Some(&indexing))
            else {
                break;
            };
            offset += used.min(available);
            let drop = self.skip.min(made);
            self.skip -= drop;
            let mut keep = made - drop;
            if last {
                // Stop at the exact length; the rest is filter tail.
                let room = expected.saturating_sub(self.frames_out);
                keep = keep.min(usize::try_from(room).unwrap_or(usize::MAX));
            }
            out.extend_from_slice(&buf[drop * ch..(drop + keep) * ch]);
            self.frames_out += keep as u64;
            if last && (self.frames_out >= expected || (partial.is_some() && made == 0)) {
                break;
            }
        }
        let used = offset * ch;
        input.copy_within(used.., 0);
        input.truncate(if last { 0 } else { input.len() - used });
        self.pending = input;
    }

    /// The Processing stage for the Signal Path.
    #[must_use]
    pub fn stage(&self, reason: &str) -> Stage {
        let (from, to) = (self.from, self.to);
        let mut what = Vec::new();
        if from.channels != to.channels {
            let input = if from.channels == 8 { "7.1" } else { "5.1" };
            let output = if to.channels == 6 { "5.1" } else { "stereo" };
            what.push(format!("downmixed {input} PCM to {output}"));
        }
        if from.sample_rate != to.sample_rate {
            what.push(format!("resampled to {}", describe_rate(to.sample_rate)));
        }
        if from.encoding != to.encoding || from.bit_depth != to.bit_depth {
            what.push(match to.encoding {
                SampleEncoding::PcmFloat => "converted to float".to_owned(),
                _ => format!("converted to {}-bit", to.bit_depth),
            });
        }
        let mut summary = what.join(", ");
        if let Some(first) = summary.get(..1) {
            summary = first.to_uppercase() + &summary[1..];
        }
        let mut stage = Stage::new(StageKind::Processing, StageStatus::Modified, summary);
        stage.input = Some(from);
        stage.output = Some(to);
        if from.sample_rate != to.sample_rate {
            stage.properties.push(StageProperty::new(
                "resampler",
                Some("auto"),
                Some(format!("FFT, {}", describe(&to))),
            ));
        }
        if to.encoding == SampleEncoding::PcmInt
            && (from.encoding == SampleEncoding::PcmFloat
                || from.sample_rate != to.sample_rate
                || from.channels != to.channels
                || to.bit_depth < from.bit_depth)
        {
            stage
                .properties
                .push(StageProperty::new("dither", Some("TPDF"), Some("TPDF")));
        }
        stage.notes.push(reason.to_owned());
        stage
    }
}

fn describe_rate(rate: u32) -> String {
    if rate.is_multiple_of(1000) {
        format!("{} kHz", rate / 1000)
    } else {
        format!("{:.1} kHz", f64::from(rate) / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(rate: u32, bits: u8, encoding: SampleEncoding) -> AudioFormat {
        AudioFormat {
            sample_rate: rate,
            bit_depth: bits,
            channels: 2,
            encoding,
        }
    }

    fn caps(rates: &[u32], bits: &[u8], float: bool) -> Capabilities {
        Capabilities {
            rates: rates.to_vec(),
            int_bits: bits.to_vec(),
            float,
        }
    }

    #[test]
    fn seven_one_folds_back_and_side_together_on_each_side_only() {
        let from = AudioFormat {
            channels: 8,
            ..fmt(48_000, 32, SampleEncoding::PcmFloat)
        };
        let to = AudioFormat {
            channels: 6,
            ..from
        };
        let mut converter = Converter::new(from, to).unwrap();
        let mut folded = vec![];
        converter.process_mix(
            &[
                1., 0.5, -0.5, 0.25, 1., 0., 0., -1., 0., 0., 0., 0., 1., -1., 1., -1.,
            ],
            &mut folded,
        );
        assert_eq!(
            folded,
            [1., 0.5, -0.5, 0.25, 0.5, -0.5, 0., 0., 0., 0., 1., -1.]
        );
    }

    #[test]
    fn surround_downmix_keeps_a_partial_resampler_buffer_and_rejects_dsd() {
        let mut from = fmt(96_000, 32, SampleEncoding::PcmFloat);
        from.channels = 6;
        let to = fmt(48_000, 32, SampleEncoding::PcmFloat);
        let mut converter = Converter::new(from, to).unwrap();
        let mut mixed = vec![];
        for _ in 0..7 {
            converter.process_mix(&vec![1.; 6 * 317], &mut mixed);
        }
        converter.flush_f64(&mut mixed);
        assert_eq!(mixed.len(), (7 * 317 / 2) * 2);
        assert!(mixed[500..1500].iter().all(|v| (v - 1.).abs() < 0.001));
        for encoding in [SampleEncoding::Dsd, SampleEncoding::Dop] {
            assert!(Converter::new(AudioFormat { encoding, ..from }, to).is_err());
        }
    }

    #[test]
    fn picks_the_nearest_rate_in_the_same_family() {
        let src = fmt(44_100, 16, SampleEncoding::PcmInt);
        let c = caps(&[48_000, 88_200, 96_000], &[16, 24], false);
        assert_eq!(choose_format(src, &c).unwrap().sample_rate, 88_200);
        let c = caps(&[48_000, 96_000], &[16, 24], false);
        assert_eq!(choose_format(src, &c).unwrap().sample_rate, 48_000);
        let hi = fmt(192_000, 24, SampleEncoding::PcmInt);
        let c = caps(&[44_100, 48_000, 96_000], &[24], false);
        assert_eq!(choose_format(hi, &c).unwrap().sample_rate, 96_000);
        assert_eq!(choose_format(src, &caps(&[], &[16], false)), None);
    }

    #[test]
    fn picks_bit_depths_and_converts_float_for_integer_devices() {
        let src = fmt(48_000, 24, SampleEncoding::PcmInt);
        let to = choose_format(src, &caps(&[48_000], &[16, 32], false)).unwrap();
        assert_eq!(to.bit_depth, 32);
        let to = choose_format(src, &caps(&[48_000], &[16], false)).unwrap();
        assert_eq!(to.bit_depth, 16);
        let mp3 = fmt(44_100, 32, SampleEncoding::PcmFloat);
        let to = choose_format(mp3, &caps(&[44_100], &[16, 24, 32], false)).unwrap();
        assert_eq!((to.encoding, to.bit_depth), (SampleEncoding::PcmInt, 24));
    }

    /// Resampling keeps length and pitch: a 1 kHz tone at 44.1 kHz becomes a
    /// 1 kHz tone at 48 kHz with the expected number of frames.
    #[test]
    fn resampling_keeps_length_and_pitch() {
        let from = fmt(44_100, 24, SampleEncoding::PcmInt);
        let to = fmt(48_000, 24, SampleEncoding::PcmInt);
        let mut c = Converter::new(from, to).unwrap();
        let frames = 44_100;
        let amp = 0.5 * f64::from(1 << 23);
        let tone: Vec<i32> = (0..frames)
            .flat_map(|i| {
                let v = (2.0 * std::f64::consts::PI * 1000.0 * f64::from(i) / 44_100.0).sin();
                #[allow(clippy::cast_possible_truncation)]
                let s = (v * amp).round() as i32;
                [s, s]
            })
            .collect();
        let mut out = Vec::new();
        for chunk in tone.chunks(4410 * 2) {
            if let Block::Int(b) = c.process(&Block::Int(chunk.to_vec())) {
                out.extend(b);
            }
        }
        if let Block::Int(b) = c.flush() {
            out.extend(b);
        }
        assert_eq!(out.len() / 2, 48_000, "length changed");
        // Count rising zero crossings in the left channel, away from the edges.
        let left: Vec<i32> = out.iter().step_by(2).copied().collect();
        let crossings = left[4800..43_200]
            .windows(2)
            .filter(|w| w[0] < 0 && w[1] >= 0)
            .count();
        assert!(
            (799..=801).contains(&crossings),
            "{crossings} crossings in 0.8 s"
        );
        let peak = left[4800..43_200].iter().map(|v| v.abs()).max().unwrap();
        #[allow(clippy::cast_possible_truncation)]
        let expected = amp as i32;
        assert!(
            (peak - expected).abs() < expected / 100,
            "level changed: {peak}"
        );
        let stage = c.stage("The device doesn't take 44.1 kHz.");
        assert_eq!(stage.summary, "Resampled to 48 kHz");
        assert_eq!(stage.effective_status(), StageStatus::Modified);
    }

    #[test]
    fn high_rate_conversion_is_identical_across_packet_and_gapless_boundaries() {
        let from = fmt(384_000, 24, SampleEncoding::PcmInt);
        let to = fmt(192_000, 24, SampleEncoding::PcmInt);
        let signal = crate::testing::signal(384_013, 2, 24, 91);
        let render = |packet: usize| {
            let mut converter = Converter::new(from, to).unwrap();
            let mut output = Vec::new();
            for chunk in signal.chunks(packet * 2) {
                let Block::Int(block) = converter.process(&Block::Int(chunk.to_vec())) else {
                    panic!("expected interleaved integer PCM");
                };
                output.extend(block);
            }
            let Block::Int(tail) = converter.flush() else {
                panic!("expected PCM tail")
            };
            output.extend(tail);
            output
        };
        let expected = render(384_013);
        assert_eq!(expected.len(), 192_006 * 2);
        assert_eq!(render(2305), expected);
        assert_eq!(render(4096), expected);
    }

    #[test]
    fn float_to_integer_is_scaled_and_dithered() {
        let from = fmt(48_000, 32, SampleEncoding::PcmFloat);
        let to = fmt(48_000, 24, SampleEncoding::PcmInt);
        let mut c = Converter::new(from, to).unwrap();
        let Block::Int(out) = c.process(&Block::Float(vec![0.5, -0.5, 1.0, -1.0])) else {
            panic!("expected integers");
        };
        let half = 1 << 22;
        assert!(
            (out[0] - half).abs() <= 1 && (out[1] + half).abs() <= 1,
            "{out:?}"
        );
        assert_eq!(out[2], (1 << 23) - 1, "clipped at full scale");
        assert_eq!(out[3], -(1 << 23));
        assert_eq!(c.stage("x").summary, "Converted to 24-bit");
    }
    #[test]
    fn float_output_equals_the_quantized_block() {
        use tonearm_core::signal_path::SampleEncoding;
        let from = AudioFormat {
            sample_rate: 44_100,
            bit_depth: 24,
            channels: 2,
            encoding: SampleEncoding::PcmInt,
        };
        let to = AudioFormat {
            sample_rate: 48_000,
            bit_depth: 16,
            ..from
        };
        // Leave headroom for ringing when the full-band test noise is resampled.
        let block = Block::Int(
            crate::testing::signal(4096, 2, 24, 7)
                .into_iter()
                .map(|v| v / 4)
                .collect(),
        );
        let mut a = Converter::new(from, to).unwrap();
        let mut b = Converter::new(from, to).unwrap();
        let quantized = a.process(&block);
        let mut floats = Vec::new();
        b.process_f64(&block, &mut floats);
        assert_eq!(floats.len(), quantized.len());
        let mut q = Quantizer::new(to);
        assert_eq!(q.quantize(&floats), quantized);
        assert!(!q.clipped());
        assert!(q.quantize(&[1.5, 0.0]).len() == 2 && q.clipped());
    }
}
