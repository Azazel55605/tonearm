//! Direct casts of device and downloaded tracks. Each receiver range gets
//! independent, lazy decoders. No temporary file or whole-track PCM buffer.

use std::{
    fs::File,
    io::{self, Read},
    path::Path,
    sync::Arc,
};

use tonearm_cast::{
    GainContext,
    blend::{self, Builder, Clip, Program, Request},
};
use tonearm_core::{
    signal_path::{AudioFormat, SampleEncoding},
    smart_fade::Analysis,
};
use tonearm_engine::{Decoder, process::Converter};

use super::{Downloads, Library, Source};
use crate::server::LocalFile;

struct Cut {
    library: Arc<Library>,
    downloads: Option<Arc<Downloads>>,
    id: i64,
    name: String,
    format: AudioFormat,
    start_ms: u64,
    end_ms: Option<u64>,
}

impl Cut {
    fn extension(&self) -> Option<&str> {
        Path::new(&self.name).extension()?.to_str()
    }

    fn analysis(&self, active: Option<&dyn Fn() -> bool>) -> Option<Analysis> {
        if self.id < 0 {
            if let Some(active) = active {
                self.library.track(self.id, &self.name).smart_fade_analysis(
                    self.start_ms,
                    self.end_ms,
                    active,
                )
            } else {
                self.library
                    .cached_fade(self.id, self.start_ms, self.end_ms)?
                    .1
            }
        } else {
            self.downloads.as_ref()?.smart_fade(
                self.id,
                self.extension(),
                self.start_ms,
                self.end_ms,
                active,
            )
        }
    }

    fn open(&self, rate: u32, at: u64) -> io::Result<Box<dyn Read + Send>> {
        let file = if self.id < 0 {
            self.library.open_file(self.id).map_err(io::Error::other)?
        } else {
            let path = self
                .downloads
                .as_ref()
                .and_then(|d| d.file(self.id))
                .ok_or_else(|| io::Error::other("Download unavailable."))?;
            File::open(path)?
        };
        let file = LocalFile::new(file).map_err(io::Error::other)?;
        let mut decoder =
            Decoder::open_stream(Box::new(file), self.extension()).map_err(io::Error::other)?;
        let from = decoder.info().format;
        if from.sample_rate != self.format.sample_rate
            || from.channels != self.format.channels
            || !(1..=2).contains(&from.channels)
        {
            return Err(io::Error::other("The file format changed during casting."));
        }
        let to = AudioFormat {
            sample_rate: rate,
            channels: from.channels,
            encoding: SampleEncoding::PcmFloat,
            bit_depth: 32,
        };
        let converter = Converter::new(from, to).map_err(io::Error::other)?;
        let source_frames = |ms: u64| ms.saturating_mul(u64::from(from.sample_rate)) / 1000;
        // Align both clocks at a whole second. Warm up at least one second
        // of resampler history for non-initial requests, then discard the
        // exact number of output frames to reach the range's first sample.
        let (offset, skip) = if from.sample_rate == rate {
            (at, 0)
        } else {
            let seconds = (at / u64::from(rate)).saturating_sub(1);
            (
                seconds * u64::from(from.sample_rate),
                at - seconds * u64::from(rate),
            )
        };
        let start = source_frames(self.start_ms).saturating_add(offset);
        if start != 0 {
            decoder.seek(start).map_err(io::Error::other)?;
        }
        decoder.set_end(self.end_ms.map(source_frames));
        Ok(Box::new(Pcm {
            decoder,
            converter,
            skip: usize::try_from(skip).map_err(io::Error::other)?,
            samples: vec![],
            bytes: vec![],
            pos: 0,
            finished: false,
        }))
    }
}

struct Pcm {
    decoder: Decoder,
    converter: Converter,
    skip: usize,
    samples: Vec<f64>,
    bytes: Vec<u8>,
    pos: usize,
    finished: bool,
}

impl Read for Pcm {
    #[allow(clippy::cast_possible_truncation)]
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.pos >= self.bytes.len() {
            if self.finished {
                return Ok(0);
            }
            self.samples.clear();
            if let Some(block) = self.decoder.next_block().map_err(io::Error::other)? {
                self.converter.process_f64(&block, &mut self.samples);
            } else {
                self.converter.flush_f64(&mut self.samples);
                self.finished = true;
            }
            let channels = usize::from(self.converter.to().channels);
            let discard = self.skip.min(self.samples.len() / channels);
            self.skip -= discard;
            self.bytes.clear();
            self.pos = 0;
            for frame in self.samples[discard * channels..].chunks_exact(channels) {
                // Duplicate mono to both speakers. Gain and quantization
                // happen once in the shared mixer, after the two lanes meet.
                self.bytes
                    .extend_from_slice(&(frame[0] as f32).to_le_bytes());
                self.bytes
                    .extend_from_slice(&(frame[channels - 1] as f32).to_le_bytes());
            }
        }
        let n = out.len().min(self.bytes.len() - self.pos);
        out[..n].copy_from_slice(&self.bytes[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

fn clip(
    source: &Source,
    req: &Request,
    downloads: Option<&Arc<Downloads>>,
    i: usize,
) -> Option<(Clip, Arc<Cut>)> {
    let id = req.ids[i];
    if tonearm_core::is_provider_id(id) {
        return None;
    }
    let saved = downloads.map(AsRef::as_ref);
    if id > 0 {
        saved?.file(id)?;
    }
    let t = source.metadata(id, saved).ok()?;
    if t.get("ambient").is_some() {
        return None;
    }
    let audio = crate::casting::audio_format(&t["format"]);
    let format = blend::source_format(
        &audio.codec,
        audio.sample_rate,
        audio.bit_depth,
        audio.channels,
    )?;
    let cut = Arc::new(Cut {
        library: source.library.clone(),
        downloads: downloads.cloned(),
        id,
        format,
        name: t["fileName"].as_str()?.into(),
        start_ms: t["startMs"].as_u64().unwrap_or_default(),
        end_ms: t["endMs"].as_u64(),
    });
    let gain = source.gain(
        &t,
        req.normalization,
        GainContext::Queue(req.neighbors(i)),
        saved,
    );
    let input = cut.clone();
    let rate = req.rate;
    let clip = Clip {
        id,
        album: t["album"]["id"].as_i64(),
        format,
        duration_ms: t["durationMs"].as_u64()?,
        gain,
        analysis: if req.crossfade.smart {
            cut.analysis(None)
        } else {
            None
        },
        open: Arc::new(move |at| input.open(rate, at)),
    };
    Some((clip, cut))
}

pub(super) fn build(
    source: &Source,
    req: &Request,
    downloads: Option<&Arc<Downloads>>,
) -> Option<Arc<Program>> {
    let mut builder = Builder::new(req.crossfade, req.rate)?;
    let mut missing = vec![];
    for i in 0..req.ids.len().min(blend::MAX_PARTS) {
        let Some((clip, cut)) = clip(source, req, downloads, i) else {
            break;
        };
        let measure = req.crossfade.smart && clip.analysis.is_none();
        if !builder.push(clip) {
            break;
        }
        if measure {
            missing.push(cut);
        }
    }
    let program = builder.finish()?;
    // The advertised WAV duration must remain fixed across every range.
    // Fill any gaps for the next play without delaying the control request.
    if !missing.is_empty() {
        let lifetime = Arc::downgrade(&program);
        let _ = std::thread::Builder::new()
            .name("tonearm-relay-analysis".into())
            .spawn(move || {
                let active = || lifetime.strong_count() > 0;
                for cut in missing {
                    if !active() {
                        break;
                    }
                    let _ = cut.analysis(Some(&active));
                }
            });
    }
    Some(program)
}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        fs,
        time::{Duration, Instant},
    };
    use tonearm_client::Client;
    use tonearm_core::sound::Crossfade;
    use tonearm_engine::testing::{signal, write_wav};

    #[test]
    fn mono_cue_ranges_survive_resampling_and_do_not_leak_the_following_cut() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        let library = Library::open(&dir.path().join("index"), || {}).unwrap();
        let pcm = signal(288_000, 1, 16, 5);
        write_wav(&music.join("record.wav"), 48_000, 16, 1, &pcm);
        library.index_fixture(&music);
        let cut = Cut {
            library,
            id: -1,
            downloads: None,
            name: "record.wav".into(),
            start_ms: 1000,
            end_ms: Some(5000),
            format: AudioFormat {
                channels: 1,
                sample_rate: 48_000,
                encoding: SampleEncoding::PcmInt,
                bit_depth: 16,
            },
        };
        let mut frame = [0; 8];
        cut.open(48_000, 54)
            .unwrap()
            .read_exact(&mut frame)
            .unwrap();
        let expected = f32::from(i16::try_from(pcm[48_000 + 54]).unwrap()) / 32768.;
        assert_eq!(&frame[..4], &expected.to_le_bytes());
        assert_eq!(frame[..4], frame[4..]);
        let mut all = vec![];
        cut.open(44_100, 0).unwrap().read_to_end(&mut all).unwrap();
        assert_eq!(all.len(), 4 * 44_100 * 8);
        let mut tail = vec![];
        let pos = 133_789;
        cut.open(44_100, pos)
            .unwrap()
            .read_to_end(&mut tail)
            .unwrap();
        let bytes = usize::try_from(pos).unwrap() * 8;
        assert_eq!(tail.len(), all.len() - bytes);
        assert!(all[bytes..] == tail);
    }

    fn clicks(offset: usize) -> Vec<i32> {
        (0..24_000 * 8)
            .map(|i| {
                let time = i / 8;
                if time < offset || (time - offset) % 500 >= 25 {
                    0
                } else if ((time - offset) / 500).is_multiple_of(4) {
                    20_000
                } else {
                    8_000
                }
            })
            .collect()
    }

    fn saved(dir: &Path) -> Arc<Downloads> {
        let url = "http://127.0.0.1:1";
        let client = Client::new(url).unwrap();
        let open = || Downloads::open(dir, client.clone(), "user", Arc::new(|_, _| {}));
        let d = open();
        let path = fs::read_dir(dir)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("1.audio");
        write_wav(&path, 8000, 16, 1, &clicks(300));
        let size = path.metadata().unwrap().len();
        let account = json!([url, "user"]).to_string();
        let apply = |body| {
            d.apply(&account, serde_json::from_value(body).unwrap())
                .unwrap();
        };
        apply(json!({"kind":"setOffline","value":true}));
        apply(
            json!({"kind":"add","info":{"kind":"track","key":"track:1","title":"Test","subtitle":"","seed":"1"},
            "tracks":[{"id":1,"title":"Test","fileName":"download.wav","fileSize":size,"durationMs":24000,
                       "album":{"id":1},"format":{"codec":"WAV","sampleRate":8000,"bitDepth":16,"channels":1}}]}),
        );
        d.close();
        open()
    }

    #[test]
    fn smart_fade_direct_cast_uses_device_and_offline_caches_and_freezes_the_plan() {
        let dir = tempfile::tempdir().unwrap();
        let music = dir.path().join("music");
        fs::create_dir(&music).unwrap();
        write_wav(&music.join("local.wav"), 8_000, 16, 1, &clicks(70));
        let library = Library::open(&dir.path().join("index"), || {}).unwrap();
        library.index_fixture(&music);
        let downloads = saved(&dir.path().join("downloads"));
        let src = Source::new(library.clone());
        let req = Request::from_queue(
            &[-1, 1, 99],
            0,
            false,
            Crossfade {
                enabled: true,
                smart: true,
                seconds: 8,
            },
            tonearm_core::loudness::Normalization::default(),
            48_000,
        );
        let first = src.mix(&req, Some(&downloads)).unwrap();
        assert_eq!(first.parts().len(), 2);
        assert!(!first.parts()[1].smart);
        let deadline = Instant::now() + Duration::from_secs(10);
        while library.get("tracks/-1/analysis").unwrap()["status"] != "ready"
            || downloads
                .smart_fade(1, Some("wav"), 0, None, None)
                .is_none()
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        let cached = src.mix(&req, Some(&downloads)).unwrap();
        assert!(cached.parts()[1].smart);
        assert_eq!(cached.parts()[1].overlap_ms % 2000, 230);
        assert_eq!(first.duration_ms(), 40_000);
        assert!(cached.duration_ms() > first.duration_ms());
        // A fresh range opened inside the overlap uses the same clocks.
        let mut data = vec![];
        let mut range = vec![];
        let frame = 21_070 * 48;
        cached.cursor(frame).read_pcm(2000, &mut data).unwrap();
        cached
            .cursor(frame + 100)
            .read_pcm(1900, &mut range)
            .unwrap();
        assert!(data[400..] == range);
        assert!(data.iter().any(|b| *b != 0));
    }
}
