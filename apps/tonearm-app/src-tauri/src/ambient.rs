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
        .map(|(name, mix)| Preset {
            name: name.into(),
            mix,
        })
        .collect();
    Ok(json!({
        "builtins":builtins, "saved":read(&state.config_dir.join("ambient.json"))?,
        "sounds":ambient::sounds(),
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
    let preset = preset.checked()?;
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

fn warning(format: Format) -> Option<&'static str> {
    (format.sample_rate > 48_000 || format.bit_depth > 24).then_some(
        "Higher quality uses more processing power and can drain your phone battery faster. Streaming from a server also uses more data."
    )
}

/// Estimates for the editor. The actual output is reported in Signal Path.
#[tauri::command]
pub fn ambient_inspect(mix: Mix) -> Result<Value, String> {
    mix.validate()?;
    let format = mix.settings.format(Format::HIGH);
    let server = mix.settings.format(Format::STANDARD);
    Ok(json!({
        "automatic":mix.settings.quality == Quality::Auto,
        "activeLayers":mix.active_layers(), "totalLevel":mix.total_level(),
        "headphonesRecommended":mix.settings.layers.binaural.is_some_and(|s| s.level > 0),
        "format":format, "mobile":cfg!(target_os="android"), "warning":warning(format),
        "server":{"format":server,"bitrateKbps":server.kbps(),"byteLength":server.stream_len(mix.minutes),
                   "container":if server.fits_wav(mix.minutes) {"wav"} else {"caf"}},
        "receiver":mix.receiver_format(None,None,false)
    }))
}

/// An edit targets only the current local source. Null restores the queued mix.
#[tauri::command]
pub fn ambient_preview(
    state: tauri::State<'_, AppState>,
    id: i64,
    mix: Option<Mix>,
) -> Result<(), String> {
    if !ambient::is_local(id) {
        return Err("Preview needs an ambient sound playing on this device.".into());
    }
    let mix = mix.map(Mix::validate).transpose()?.map(Box::new);
    state
        .playback()
        .send(tonearm_engine::Command::PreviewAmbient {
            id: id.to_string(),
            mix,
        });
    Ok(())
}

#[tauri::command]
pub fn ambient_track(state: tauri::State<'_, AppState>, preset: Preset) -> Result<Value, String> {
    let checked = preset.checked()?;
    let id = state
        .device
        .remember_ambient(&checked)
        .map_err(|e| e.to_string())?;
    metadata(id, checked)
}

pub(crate) fn metadata(id: i64, Preset { name, mix }: Preset) -> Result<Value, String> {
    let format = mix.settings.format(Format::HIGH);
    mix.validate()?;
    let ext = if format.fits_wav(mix.minutes) {
        "wav"
    } else {
        "caf"
    };
    let artist = json!({"name":"Ambient sound","id":id});
    Ok(json!({
        "id":id,"title":name,"artist":artist,"albumArtist":artist,"album":artist,
        "durationMs":mix.duration_ms(),"fileName":format!("ambient{id}.{ext}"),
        "fileSize":format.stream_len(mix.minutes),"startMs":0,"endMs":null,
        "format":{"codec":"PCM","sampleRate":format.sample_rate,"bitDepth":format.bit_depth,
                  "channels":2,"bitrateKbps":format.kbps(),"lossless":true},
        "trackNumber":null,"discNumber":null,"genre":null,"year":null,"artworkId":null,
        "ambient":mix, "ambientWarning":warning(format)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::Library;
    use std::io::{Read, Seek, SeekFrom};
    use tonearm_core::ambient::Wave;
    use tonearm_engine::StreamReader;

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
        assert!(ambient_inspect(preset.mix).unwrap()["warning"].is_string());
        assert!(ambient_inspect(Mix::presets()[0].1).unwrap()["warning"].is_null());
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
        let info = ambient_inspect(preset.mix).unwrap();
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
            ambient_inspect(muted).unwrap()["headphonesRecommended"],
            false
        );
    }

    #[test]
    fn generated_streams_decode_and_seek_beyond_wav_size() {
        use tonearm_core::ambient::{BLOCK, Renderer};
        let mut mix = Mix::presets()[0].1;
        for (rate, depth, minutes, extension) in [
            (44_100, 16, 20, "wav"),
            (96_000, 24, 12, "wav"),
            (176_400, 16, 360, "caf"),
            (192_000, 24, 360, "caf"),
            (384_000, 32, 360, "caf"),
        ] {
            mix.minutes = minutes;
            let format = Format {
                sample_rate: rate,
                bit_depth: depth,
            };
            let wave = Wave::with_format(mix, format).unwrap();
            let mut decoder =
                tonearm_engine::Decoder::open_stream(Box::new(Reader(wave)), Some(extension))
                    .unwrap();
            assert_eq!(decoder.info().format.sample_rate, rate);
            assert_eq!(decoder.info().format.bit_depth, depth);
            assert_eq!(decoder.info().total_frames, Some(format.frames(minutes)));
            let frame = format.frames(minutes) - u64::from(rate);
            decoder.seek(frame).unwrap();
            let Some(tonearm_engine::Block::Int(pcm)) = decoder.next_block().unwrap() else {
                panic!("expected integer PCM");
            };
            let mut expected = [0; 2 * BLOCK];
            let offset = usize::try_from(frame % BLOCK as u64).unwrap();
            Renderer::new(mix, format)
                .unwrap()
                .render(frame - offset as u64, &mut expected);
            let count = pcm.len().min(expected.len() - offset * 2);
            assert!(count > 0);
            assert_eq!(
                pcm[..count],
                expected[offset * 2..offset * 2 + count],
                "{rate} Hz / {depth}-bit"
            );
        }
    }
}
