//! Only roll back fields that still hold the value this scene applied.
//! A manually chosen preset, light level or timer takes priority.
use super::{AppState, Scene};
use crate::{
    ambient::{Overlay, apply_overlay},
    sleep::{self, Mode, SleepState},
};
use tauri::AppHandle;
use tonearm_core::{
    scenes::{Ambient, LightMode, Timer},
    sound::SoundStore,
};
use tonearm_lights::Light;

#[derive(Clone)]
pub struct Change<T> {
    pub before: T,
    pub applied: T,
}
fn undo<T: PartialEq + Clone>(current: &mut T, before: &T, applied: &T) {
    if current == applied {
        current.clone_from(before);
    }
}

struct Sound {
    key: String,
    values: Change<SoundStore>,
}

impl Sound {
    fn apply(store: &mut SoundStore, key: String, scene: &Scene) -> Self {
        let before = store.clone();
        if scene.eq.is_some() || scene.crossfeed.is_some() {
            let out = store.outputs.entry(key.clone()).or_default();
            if let Some(eq) = &scene.eq {
                out.preset = (eq != "off").then(|| eq.clone());
                out.bypass = false;
            }
            if let Some(v) = scene.crossfeed {
                out.crossfeed = v;
            }
        }
        if let Some(v) = scene.crossfade {
            store.crossfade = v;
        }
        if let Some(v) = scene.normalization {
            store.normalization = v;
        }
        Self {
            key,
            values: Change {
                before,
                applied: store.clone(),
            },
        }
    }
    fn restore(&self, store: &mut SoundStore) {
        let Change { before, applied } = &self.values;
        undo(
            &mut store.normalization,
            &before.normalization,
            &applied.normalization,
        );
        undo(&mut store.crossfade, &before.crossfade, &applied.crossfade);
        if let (Some(out), Some(after)) = (
            store.outputs.get_mut(&self.key),
            applied.outputs.get(&self.key),
        ) {
            let old = before.outputs.get(&self.key).cloned().unwrap_or_default();
            if out.preset == after.preset && out.bypass == after.bypass {
                out.preset = old.preset;
                out.bypass = old.bypass;
            }
            undo(&mut out.crossfeed, &old.crossfeed, &after.crossfeed);
            if !before.outputs.contains_key(&self.key)
                && *out == tonearm_core::sound::OutputSound::default()
            {
                store.outputs.remove(&self.key);
            }
        }
    }
}

fn applies(light: &Light, output: &str) -> bool {
    light.target == "local" || light.target.strip_prefix("output:") == Some(output)
}

pub fn has_lights(s: &AppState, output: &str) -> bool {
    s.lighting
        .hub
        .status()
        .lights
        .iter()
        .any(|l| applies(l, output))
}

fn restore_lights(lights: &mut [Light], changes: &[Change<Light>]) {
    for light in lights {
        if let Some(Change { before, applied }) = changes
            .iter()
            .find(|c| c.applied.address == light.address && c.applied.target == light.target)
        {
            undo(
                &mut light.brightness,
                &before.brightness,
                &applied.brightness,
            );
            undo(&mut light.mode, &before.mode, &applied.mode);
        }
    }
}

#[derive(Default)]
pub struct Effects {
    sound: Option<Sound>,
    lights: Vec<Change<Light>>,
    overlay: Option<Change<Overlay>>,
    timer: Option<Change<SleepState>>,
}

impl Effects {
    pub fn defaults(&self, mut store: SoundStore) -> SoundStore {
        if let Some(sound) = &self.sound {
            sound.restore(&mut store);
            // The editor may have removed the preset that preceded the scene.
            store.validate();
        }
        store
    }

    pub fn light_defaults(&self, lights: &mut [Light]) {
        restore_lights(lights, &self.lights);
    }

    pub fn local(&mut self, s: &AppState, scene: &Scene) {
        let mut p = s.playback();
        let output = p.output().to_owned();
        if scene.eq.is_some()
            || scene.crossfeed.is_some()
            || scene.crossfade.is_some()
            || scene.normalization.is_some()
        {
            let mut store = p.sound().clone();
            self.sound = Some(Sound::apply(&mut store, p.sound_id().into(), scene));
            p.set_sound(store);
        }
        let overlay = match &scene.ambient {
            Some(Ambient::Overlay { mix, level }) => Some(Overlay {
                mix: Some(mix.clone()),
                level: *level,
            }),
            Some(Ambient::Off) => Some(Overlay::default()),
            _ => None,
        };
        if let Some(next) = overlay {
            let before = p.overlay.clone();
            self.overlay = Some(Change {
                before,
                applied: apply_overlay(&mut p, next),
            });
        }
        let measure = p.sound().normalization.enabled();
        drop(p);
        if self.sound.is_some() {
            s.device.set_measurement(measure);
        }
        if let Some(effect) = scene.lighting {
            s.lighting.edit(|lights| {
                for light in lights.iter_mut().filter(|l| applies(l, &output)) {
                    let before = light.clone();
                    light.mode = match effect.mode {
                        LightMode::Off => tonearm_lights::Mode::Off,
                        LightMode::Ambient => tonearm_lights::Mode::Ambient,
                        LightMode::Reactive => tonearm_lights::Mode::Reactive,
                    };
                    if let Some(v) = effect.brightness {
                        light.brightness = v;
                    }
                    self.lights.push(Change {
                        before,
                        applied: light.clone(),
                    });
                }
            });
        }
    }

    pub fn timer(&mut self, app: &AppHandle, s: &AppState, timer: Timer) {
        let before = s.sleep.get();
        let mut applied = SleepState::OFF;
        applied.mode = match timer {
            Timer::Off => Mode::Off,
            Timer::Track => Mode::Track,
            Timer::Album => Mode::Album,
            Timer::Minutes { minutes } => {
                applied.ends_at = Some(sleep::now_ms() + u64::from(minutes) * 60_000);
                Mode::Minutes
            }
        };
        sleep::install(app, applied);
        self.timer = Some(Change { before, applied });
    }
    pub fn restore(&self, app: &AppHandle, s: &AppState, same_route: bool) {
        let mut p = s.playback();
        if self.sound.is_some() {
            let store = self.defaults(p.sound().clone());
            p.set_sound(store);
        }
        if let Some(c) = &self.overlay
            && p.overlay == c.applied
        {
            apply_overlay(&mut p, c.before.clone());
        }
        let measure = p.sound().normalization.enabled();
        drop(p);
        if self.sound.is_some() {
            s.device.set_measurement(measure);
        }
        if !self.lights.is_empty() {
            s.lighting
                .edit(|lights| restore_lights(lights, &self.lights));
        }
        if let Some(t) = &self.timer
            && s.sleep.get() == t.applied
        {
            let valid = same_route && t.before.ends_at.is_none_or(|end| end > sleep::now_ms());
            sleep::install(app, if valid { t.before } else { SleepState::OFF });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tonearm_core::sound::Crossfeed;
    #[test]
    fn restores_only_unchanged_settings() {
        let scene=serde_json::from_value(json!({"id":"desk","name":"Desk","eq":"builtin:x","crossfeed":"strong",
            "crossfade":{"enabled":true,"seconds":5,"smart":true},"normalization":{"mode":"track"}})).unwrap();
        let mut store = SoundStore::default();
        let saved = Sound::apply(&mut store, "a".into(), &scene);
        assert!(store.crossfade.smart && store.normalization.enabled());
        store.outputs.get_mut("a").unwrap().crossfeed = Crossfeed::Light;
        store.crossfade.seconds = 9;
        saved.restore(&mut store);
        assert_eq!(store.outputs["a"].crossfeed, Crossfeed::Light);
        assert_eq!(store.outputs["a"].preset, None);
        assert_eq!(store.crossfade.seconds, 9);
        assert!(!store.normalization.enabled());
    }
    #[test]
    fn saving_a_manual_edit_keeps_other_scene_values_temporary() {
        let scene=serde_json::from_value(json!({"id":"desk","name":"Desk","crossfeed":"strong",
            "crossfade":{"enabled":true,"seconds":5,"smart":true},"normalization":{"mode":"track"}})).unwrap();
        let mut live = SoundStore::default();
        let effects = Effects {
            sound: Some(Sound::apply(&mut live, "a".into(), &scene)),
            ..Effects::default()
        };
        live.outputs.get_mut("a").unwrap().crossfeed = Crossfeed::Light;
        let disk = effects.defaults(live.clone());
        assert_eq!(disk.outputs["a"].crossfeed, Crossfeed::Light);
        assert!(live.crossfade.enabled && live.normalization.enabled());
        assert!(!disk.crossfade.enabled && !disk.normalization.enabled());
    }
    #[test]
    fn changed_and_reassigned_lights_are_preserved() {
        let before = Light {
            address: "192.168.1.5".parse().unwrap(),
            target: "local".into(),
            name: "Lamp".into(),
            mode: tonearm_lights::Mode::Off,
            brightness: 20,
            smoothing: 40,
            delay_ms: 0,
        };
        let applied = Light {
            mode: tonearm_lights::Mode::Ambient,
            brightness: 50,
            ..before.clone()
        };
        let mut lights = [Light {
            brightness: 30,
            ..applied.clone()
        }];
        restore_lights(&mut lights, &[Change { before, applied }]);
        assert_eq!(lights[0].brightness, 30);
        assert_eq!(lights[0].mode, tonearm_lights::Mode::Off);
    }
}
