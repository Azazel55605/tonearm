//! Offline presets are editable. Playback keeps an independent snapshot.
use crate::{AppState, save_json};
use serde_json::{Value, json};
use std::io;
use std::path::Path;
use tonearm_core::ambient::{self, Format, Mix, Preset, Quality, Settings};

fn read(path: &Path) -> Result<Vec<Preset>, String> {
    match std::fs::read(path) {
        Ok(data) => {
            let saved: Vec<Preset> = serde_json::from_slice(&data)
                .map_err(|e| format!("Can't read ambient presets. {e}"))?;
            saved.into_iter().map(Preset::checked).collect()
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.to_string()),
    }
}

fn update(
    path: &Path,
    change: impl FnOnce(&mut Vec<Preset>) -> Result<(), String>,
) -> Result<Vec<Preset>, String> {
    let mut list = read(path)?;
    change(&mut list)?;
    if list.len() > 128 {
        return Err("Remove a preset before saving another.".into());
    }
    save_json(path, &list)?;
    Ok(list)
}

#[tauri::command]
pub fn ambient_get(state: tauri::State<'_, AppState>) -> Result<Value, String> {
    let _guard = state
        .ambient
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let builtins: Vec<_> = Mix::presets()
        .into_iter()
        .map(|(name, mut mix)| {
            mix.settings.scene.layout = ambient::Layout::Auto;
            Preset {
                name: name.into(),
                mix,
            }
        })
        .collect();
    Ok(json!({
        "builtins":builtins, "saved":read(&state.config_dir.join("ambient.json"))?,
        "sounds":ambient::sounds(), "soundscapes":ambient::soundscapes(), "timelines":ambient::timelines(),
        "defaults":Settings::default(), "layerPresets":ambient::layer_presets(),
        "rates":ambient::RATES, "bitDepths":ambient::DEPTHS, "mobile":cfg!(target_os="android"),
        "qualities":[Quality::Auto, Quality::Standard, Quality::High, Quality::HiRes, Quality::Ultra, Quality::Custom],
    }))
}

#[tauri::command]
pub fn ambient_save(
    state: tauri::State<'_, AppState>,
    preset: Preset,
) -> Result<Vec<Preset>, String> {
    let mut preset = preset.checked()?;
    preset.mix = preset.mix.with_take(0);
    let _guard = state
        .ambient
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    update(&state.config_dir.join("ambient.json"), |list| {
        list.retain(|entry| entry.name != preset.name);
        list.push(preset);
        Ok(())
    })
}

#[tauri::command]
pub fn ambient_delete(
    state: tauri::State<'_, AppState>,
    name: String,
) -> Result<Vec<Preset>, String> {
    let _guard = state
        .ambient
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    update(&state.config_dir.join("ambient.json"), |list| {
        list.retain(|entry| entry.name != name);
        Ok(())
    })
}

fn warning(format: Format, channels: u8) -> Option<&'static str> {
    (channels > 2 || format.sample_rate > 48_000 || format.bit_depth > 24).then_some(
        "Higher quality and surround sound use more processing power and can drain your phone battery faster. Streaming from a server also uses more data."
    )
}

/// Estimates for the editor. The actual output is reported in Signal Path.
#[tauri::command]
pub fn ambient_inspect(mix: Box<Mix>) -> Result<Value, String> {
    mix.validate()?;
    let format = mix.settings.format(Format::HIGH);
    let server = mix.settings.format(Format::STANDARD);
    let channels = mix.channels();
    Ok(json!({
        "automatic":mix.settings.quality == Quality::Auto,
        "activeLayers":mix.active_layers(), "totalLevel":mix.total_level(),
        "headphonesRecommended":std::iter::once(&*mix).chain(mix.timeline.iter().map(|k|&k.mix)).any(|m|m.settings.layers.binaural.is_some_and(|s|s.level>0)),
        "changes":mix.timeline.len(),
        "channels":channels, "format":format, "mobile":cfg!(target_os="android"), "warning":warning(format, channels),
        "server":{"format":server,"bitrateKbps":server.kbps_for(channels),"byteLength":server.stream_len_for(mix.minutes, channels),
                   "container":if server.fits_wav_for(mix.minutes, channels) {"wav"} else {"caf"}},
        "receiver":mix.receiver_format(None,None,false)
    }))
}

/// Session-only choice. A queued ambient track or a paused player never
/// starts a second transport. Playback owns the only overlay clock.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Overlay {
    pub mix: Option<Box<Mix>>,
    pub level: u8,
}

impl Default for Overlay {
    fn default() -> Self {
        Self {
            mix: None,
            level: 20,
        }
    }
}

#[tauri::command]
pub(crate) fn ambient_overlay_get(state: tauri::State<'_, AppState>) -> Overlay {
    state.playback().overlay.clone()
}

#[tauri::command]
pub(crate) fn ambient_overlay_set(
    state: tauri::State<'_, AppState>,
    mix: Option<Box<Mix>>,
    level: u8,
) -> Result<Overlay, String> {
    if level > 100 {
        return Err("Set the ambient level between 0 and 100%.".into());
    }
    if let Some(value) = mix.as_deref() {
        value.validate()?;
    }
    Ok(apply_overlay(&mut state.playback(), Overlay { mix, level }))
}

pub(crate) fn apply_overlay(
    player: &mut crate::playback::Playback,
    Overlay { mix, level }: Overlay,
) -> Overlay {
    player.send(tonearm_engine::Command::SetAmbientOverlay {
        mix: mix.clone(),
        level,
    });
    player.overlay = Overlay { mix, level };
    player.overlay.clone()
}

/// An edit targets only the current local source. Null restores the queued mix.
#[tauri::command]
pub fn ambient_preview(
    state: tauri::State<'_, AppState>,
    id: i64,
    mix: Option<Box<Mix>>,
) -> Result<(), String> {
    if !ambient::is_local(id) {
        return Err("Preview needs an ambient sound playing on this device.".into());
    }
    if let Some(value) = mix.as_deref() {
        value.validate()?;
    }
    // An edit changes the sound that's playing, not its variation.
    let mix = match mix {
        Some(mix) => {
            let playing = state.device.ambient_preset(id).map_err(|e| e.to_string())?;
            Some(Box::new(mix.with_take(playing.mix.settings.seed)))
        }
        None => None,
    };
    state
        .playback()
        .send(tonearm_engine::Command::PreviewAmbient {
            id: id.to_string(),
            mix,
        });
    Ok(())
}

#[tauri::command]
pub fn ambient_track(
    state: tauri::State<'_, AppState>,
    preset: Preset,
    keep_take: Option<bool>,
) -> Result<Value, String> {
    let mut checked = preset.checked()?;
    if !keep_take.unwrap_or(false) {
        checked.mix = checked.mix.with_take(next_take());
    }
    let id = state
        .device
        .remember_ambient(&checked)
        .map_err(|e| e.to_string())?;
    metadata(id, checked)
}

/// A different start for each play, never the same twice in a row.
pub(crate) fn next_take() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static LAST: AtomicU32 = AtomicU32::new(0);
    let micros = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.subsec_micros());
    let last = LAST.load(Ordering::Relaxed);
    let take = (last + micros % (ambient::TAKES - 1)) % ambient::TAKES + 1;
    LAST.store(take, Ordering::Relaxed);
    take
}

pub(crate) fn metadata(id: i64, Preset { name, mix }: Preset) -> Result<Value, String> {
    let format = mix.settings.format(Format::HIGH);
    mix.validate()?;
    let channels = mix.channels();
    let ext = if format.fits_wav_for(mix.minutes, channels) {
        "wav"
    } else {
        "caf"
    };
    let artist = json!({"name":"Ambient sound","id":id});
    Ok(json!({
        "id":id,"title":name,"artist":artist,"albumArtist":artist,"album":artist,
        "durationMs":mix.duration_ms(),"fileName":format!("ambient{id}.{ext}"),
        "fileSize":format.stream_len_for(mix.minutes, channels),"startMs":0,"endMs":null,
        "format":{"codec":"PCM","sampleRate":format.sample_rate,"bitDepth":format.bit_depth,
                  "channels":channels,"bitrateKbps":format.kbps_for(channels),"lossless":true},
        "trackNumber":null,"discNumber":null,"genre":null,"year":null,"artworkId":null,
        "ambient":mix, "ambientWarning":warning(format, channels)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Library;
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::Wave;
    use tonearm_engine::StreamReader;

    #[test]
    fn surround_inspection_uses_the_requested_channel_count_and_actual_container() {
        let mut preset = ambient::soundscapes().remove(0);
        assert_eq!(
            ambient_inspect(Box::new(preset.mix.clone())).unwrap()["channels"],
            8
        );
        preset.mix.settings.scene.layout = ambient::Layout::Stereo;
        let stereo = ambient_inspect(Box::new(preset.mix.clone())).unwrap();
        assert_eq!(stereo["channels"], 2);
        assert!(stereo["warning"].is_null());
        preset.mix.settings.scene.layout = ambient::Layout::Surround51;
        let info = ambient_inspect(Box::new(preset.mix.clone())).unwrap();
        assert_eq!(info["channels"], 6);
        assert!(info["warning"].is_string());
        assert_eq!(info["server"]["bitrateKbps"], 4608);
        assert_eq!(info["server"]["byteLength"], 68_u64 + 48_000 * 12 * 3600);
        assert_eq!(info["server"]["container"], "wav");
        preset.mix.minutes = 360;
        let long = ambient_inspect(Box::new(preset.mix.clone())).unwrap();
        assert_eq!(long["server"]["container"], "caf");
        assert_eq!(
            long["server"]["byteLength"],
            92_u64 + 48_000 * 12 * 3600 * 6
        );
        let track = metadata(-12, preset).unwrap();
        assert_eq!(track["format"]["channels"], 6);
        assert_eq!(track["format"]["bitrateKbps"], 6912);
        assert_eq!(track["fileSize"], 92_u64 + 48_000 * 18 * 3600 * 6);
    }

    #[test]
    fn each_play_gets_another_take_but_a_chosen_variation_stays() {
        let mut last = 0;
        for _ in 0..200 {
            let take = next_take();
            assert!((1..=ambient::TAKES).contains(&take));
            assert_ne!(take, last);
            last = take;
        }
        let timeline = ambient::timelines().remove(0).mix;
        let played = timeline.clone().with_take(7);
        assert_eq!(played.settings.seed, 7);
        assert!(played.timeline.iter().all(|k| k.mix.settings.seed == 7));
        assert_eq!(played.with_take(0), timeline.clone().with_take(0));
        let mut chosen = timeline;
        chosen.settings.seed = 94;
        assert_eq!(chosen.with_take(3).settings.seed, 94);
    }

    struct Reader(Wave);
    impl Read for Reader {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.0.read(out)
        }
    }
    impl Seek for Reader {
        fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
            self.0.seek(pos)
        }
    }
    impl StreamReader for Reader {
        fn byte_len(&self) -> Option<u64> {
            Some(self.0.byte_len())
        }
    }
    #[test]
    fn offline_snapshots_survive_preset_deletion_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ambient.json");
        let mut preset = Preset {
            name: "Sea".into(),
            mix: Mix {
                ocean: 65,
                pink: 20,
                minutes: 12,
                ..Mix::default()
            },
        };
        let legacy = preset.mix.local_id();
        preset.mix.settings.ocean.interval = 21;
        preset.mix.settings.quality = Quality::HiRes;
        update(&path, |saved| {
            saved.push(preset.clone());
            Ok(())
        })
        .unwrap();
        let library = Library::open(dir.path(), || {}).unwrap();
        let id = library.remember_ambient(&read(&path).unwrap()[0]).unwrap();
        assert_eq!(library.remember_ambient(&preset).unwrap(), id);
        assert!(ambient::is_local(id));
        assert_ne!(legacy, id);
        update(&path, |list| {
            list.clear();
            Ok(())
        })
        .unwrap();
        drop(library);
        let library = Library::open(dir.path(), || {}).unwrap();
        assert_eq!(
            library.ambient_preset(legacy).unwrap().mix.settings,
            Settings::default()
        );
        let track = library.get(&format!("tracks/{id}")).unwrap();
        assert_eq!(track["ambient"], json!(preset.mix));
        assert_eq!(track["title"], "Sea");
        assert_eq!(track["format"]["sampleRate"], 96_000);
        assert!(ambient_inspect(Box::new(preset.mix.clone())).unwrap()["warning"].is_string());
        assert!(
            ambient_inspect(Box::new(Mix::presets()[0].1.clone())).unwrap()["warning"].is_null()
        );
        std::fs::write(&path, "{").unwrap();
        assert!(update(&path, |_| Ok(())).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
    }

    #[test]
    fn new_layers_play_without_legacy_levels_and_survive_saving() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ambient.json");
        let preset:Preset = serde_json::from_value(json!({
            "name":"Hearth",
            "mix":{"settings":{"layers":{"fireplace":{"level":81,"wood":"birch"},"binaural":{"level":25,"beat":8}}}}
        })).unwrap();
        let info = ambient_inspect(Box::new(preset.mix.clone())).unwrap();
        assert_eq!(info["activeLayers"], 2);
        assert_eq!(info["totalLevel"], 106);
        assert_eq!(info["headphonesRecommended"], true);
        update(&path, |list| {
            list.push(preset.clone());
            Ok(())
        })
        .unwrap();
        let saved = read(&path).unwrap().remove(0);
        let library = Library::open(dir.path(), || {}).unwrap();
        let id = library.remember_ambient(&saved).unwrap();
        let track = library.get(&format!("tracks/{id}")).unwrap();
        assert_eq!(track["ambient"], json!(preset.mix));
        let mut muted = saved.mix;
        muted.settings.layers.binaural.as_mut().unwrap().level = 0;
        assert_eq!(
            ambient_inspect(Box::new(muted)).unwrap()["headphonesRecommended"],
            false
        );
    }

    #[test]
    fn generated_streams_decode_and_seek_beyond_wav_size() {
        use tonearm_core::ambient::{BLOCK, Renderer};
        let mut mix = Mix::presets()[0].1.clone();
        for (rate, depth, minutes, extension, channels) in [
            (44_100, 16, 20, "wav", 2),
            (44_100, 16, 20, "wav", 6),
            (96_000, 24, 12, "wav", 2),
            (96_000, 24, 12, "wav", 6),
            (96_000, 24, 12, "wav", 8),
            (176_400, 16, 360, "caf", 2),
            (176_400, 16, 360, "caf", 6),
            (192_000, 24, 360, "caf", 2),
            (192_000, 24, 360, "caf", 6),
            (384_000, 32, 360, "caf", 2),
            (384_000, 32, 360, "caf", 6),
            (384_000, 32, 360, "caf", 8),
        ] {
            mix.minutes = minutes;
            let format = Format {
                sample_rate: rate,
                bit_depth: depth,
            };
            mix.settings.scene.layout = match channels {
                6 => ambient::Layout::Surround51,
                8 => ambient::Layout::Surround71,
                _ => ambient::Layout::Stereo,
            };
            let wave = Wave::with_channels(mix.clone(), format, channels).unwrap();
            let mut decoder =
                tonearm_engine::Decoder::open_stream(Box::new(Reader(wave)), Some(extension))
                    .unwrap();
            assert_eq!(decoder.info().format.sample_rate, rate);
            assert_eq!(decoder.info().format.bit_depth, depth);
            assert_eq!(decoder.info().format.channels, u16::from(channels));
            assert_eq!(decoder.info().total_frames, Some(format.frames(minutes)));
            let frame = format.frames(minutes) - u64::from(rate);
            decoder.seek(frame).unwrap();
            let Some(tonearm_engine::Block::Int(pcm)) = decoder.next_block().unwrap() else {
                panic!("expected integer PCM");
            };
            let mut expected = [0; 8 * BLOCK];
            let offset = usize::try_from(frame % BLOCK as u64).unwrap();
            let mut renderer = Renderer::new(mix.clone(), format).unwrap();
            let start = frame - offset as u64;
            if channels == 8 {
                renderer.render_71(start, &mut expected);
            } else if channels == 6 {
                renderer.render_surround(start, (&mut expected[..6 * BLOCK]).try_into().unwrap());
            } else {
                renderer.render(start, (&mut expected[..2 * BLOCK]).try_into().unwrap());
            }
            let offset = offset * usize::from(channels);
            let count = pcm.len().min(BLOCK * usize::from(channels) - offset);
            assert!(count > 0);
            assert_eq!(
                pcm[..count],
                expected[offset..offset + count],
                "{rate} Hz / {depth}-bit / {channels} channels"
            );
        }
    }
}
