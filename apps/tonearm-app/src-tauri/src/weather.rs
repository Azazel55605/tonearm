//! Location consent is per app session. Weather never runs on a playback
//! thread. Receivers and saved presets receive ordinary ambient recipes only.
use crate::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use tauri::State;
use tonearm_client::weather::{self, Conditions};
use tonearm_core::ambient::{Keyframe, Mix};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Consent {
    enabled: bool,
    device_location: bool,
    shared_rooms: bool,
}
#[derive(Default)]
pub struct Weather {
    consent: Mutex<(u64, Consent)>,
    /// The soundscape that keeps following the weather.
    pub live: crate::weather_live::Live,
}
impl Weather {
    pub fn clear(&self) {
        self.consent(Some(Consent::default()));
        #[cfg(target_os = "android")]
        crate::android::cancel_weather();
    }
    fn consent(&self, next: Option<Consent>) -> (u64, Consent) {
        let mut v = self
            .consent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(c) = next {
            v.0 = v.0.wrapping_add(1);
            v.1 = if c.enabled { c } else { Consent::default() };
            if !v.1.enabled || (!v.1.device_location && self.live.uses_device()) {
                self.live.stop();
            }
        }
        *v
    }
    fn allowed(&self, generation: u64, device: bool, shared: bool) -> bool {
        let (version, c) = self.consent(None);
        version == generation
            && c.enabled
            && (!device || c.device_location)
            && (!shared || c.shared_rooms)
    }
}

#[tauri::command]
pub fn weather_consent(state: State<'_, AppState>, next: Option<Consent>) -> Value {
    let (version, consent) = state.weather.consent(next);
    #[cfg(target_os = "android")]
    if next.is_some() && !consent.device_location {
        crate::android::cancel_weather();
    }
    json!({"version":version,"consent":consent,"android":cfg!(target_os="android"),"offline":state.server.info().is_some_and(|s|s.offline_mode)})
}

pub(crate) fn allowed(s: &AppState, version: u64, device: bool, shared: bool) -> bool {
    s.weather.allowed(version, device, shared) && !s.server.info().is_some_and(|x| x.offline_mode)
}

#[tauri::command]
pub async fn weather_places(
    state: State<'_, AppState>,
    version: u64,
    query: String,
) -> Result<Vec<weather::Place>, String> {
    let s = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let check = || allowed(&s, version, false, false);
        if !check() {
            return Err("Enable online weather and allow place search first.".into());
        }
        let results = weather::search(&query);
        results.filter(|_| check()).ok_or_else(|| {
            "Place search unavailable. Continue without weather or try again.".into()
        })
    })
    .await
    .map_err(|_| "Place search unavailable.")?
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Request {
    version: u64,
    shared: bool,
    strength: u8,
    device: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
}

/// The place to ask about. Only Android reads the device's location here.
pub(crate) fn location(
    device: bool,
    latitude: Option<f64>,
    longitude: Option<f64>,
) -> Option<(f64, f64)> {
    #[cfg(not(target_os = "android"))]
    let _ = device;
    #[cfg(target_os = "android")]
    if device {
        let place = crate::android::weather_location().ok()?;
        return Some((place["latitude"].as_f64()?, place["longitude"].as_f64()?));
    }
    Some((latitude?, longitude?))
}

fn react(mix: &mut Mix, hour: Conditions, strength: u8) {
    let boost = |level: u8, amount: u16| {
        level.max(u8::try_from(amount.min(100) * u16::from(strength) / 100).unwrap_or(100))
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wind = hour.wind_speed_10m.min(80.).round() as u16;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let wet = (hour.precipitation.min(10.).sqrt() * 20.).round() as u16;
    mix.wind = boost(mix.wind, wind);
    match hour.weather_code {
        71..=77 | 85..=86 => {
            let old = mix.settings.layers.snowstorm.map_or(0, |s| s.level);
            mix.settings
                .layers
                .snowstorm
                .get_or_insert_with(Default::default)
                .level = boost(old, 20 + wet);
        }
        51..=67 | 80..=82 | 95..=99 => {
            mix.rain = boost(mix.rain, 18 + wet);
            if hour.weather_code >= 95 {
                mix.settings.rain.thunder = boost(mix.settings.rain.thunder, 65);
            }
        }
        _ => {}
    }
}

// Weather modifies a fresh copy. Reopening or retrying never compounds gains.
fn resolved(mut mix: Mix, hours: &[Conditions], strength: u8, elapsed: u16) -> Mix {
    if mix.timeline.is_empty() {
        let base = mix.clone();
        for i in 1..hours.len() {
            let at = u16::try_from(i).unwrap_or(7) * 3600 - elapsed;
            if at >= mix.minutes * 60 {
                break;
            }
            mix.timeline.push(Keyframe {
                at_sec: at,
                fade_sec: Some(at.min(120)),
                mix: base.clone(),
            });
        }
    }
    react(&mut mix, hours[0], strength);
    for cue in &mut mix.timeline {
        let i = usize::from((cue.at_sec + elapsed) / 3600).min(hours.len() - 1);
        react(&mut cue.mix, hours[i], strength);
    }
    mix
}

#[tauri::command]
pub async fn weather_mix(
    state: State<'_, AppState>,
    request: Request,
    mix: Box<Mix>,
) -> Result<Value, String> {
    mix.validate()?;
    if request.strength > 100 {
        return Err("Use a weather level from 0 to 100.".into());
    }
    let s = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let fallback = |reason: &str| json!({"mix":mix,"applied":false,"reason":reason});
        let check = || allowed(&s, request.version, request.device, request.shared);
        if request.strength == 0 {
            return fallback("off");
        }
        if !check() {
            return fallback("consentOrOffline");
        }
        let Some((lat, lon)) =
            location(request.device, request.latitude, request.longitude).filter(|_| check())
        else {
            return fallback("locationUnavailable");
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let elapsed = u16::try_from(now.as_secs() % 3600).unwrap_or(0);
        let Some(hours) = weather::forecast(lat, lon) else {
            return fallback("forecastUnavailable");
        };
        if !check() {
            return fallback("consentOrOffline");
        }
        let result = resolved(*mix, &hours, request.strength, elapsed);
        json!({"mix":result,"applied":true,"current":hours[0]})
    })
    .await
    .map_err(|_| "Weather unavailable.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permission_is_scoped_and_in_flight_work_is_invalid_after_reconsent() {
        let w = Weather::default();
        assert!(!w.allowed(0, false, false));
        let c = Consent {
            enabled: true,
            device_location: true,
            shared_rooms: false,
        };
        let v = w.consent(Some(c)).0;
        assert!(w.allowed(v, true, false));
        assert!(!w.allowed(v, true, true));
        w.consent(Some(Consent::default()));
        w.consent(Some(c));
        assert!(!w.allowed(v, true, false));
    }
    #[test]
    fn only_a_valid_mix_and_no_coordinates_go_in_the_queue() {
        let source = Mix {
            pink: 20,
            minutes: 120,
            ..Mix::default()
        };
        let mut hours = [Conditions {
            weather_code: 0,
            wind_speed_10m: 5.,
            precipitation: 0.,
        }; 7];
        hours[1].weather_code = 95;
        hours[2].weather_code = 75;
        let m = resolved(source, &hours, 50, 1800);
        m.validate().unwrap();
        assert_eq!(m.timeline.len(), 2);
        assert_eq!(m.timeline[0].at_sec, 1800);
        assert!(m.timeline[0].mix.settings.rain.thunder > 0);
        assert!(m.timeline[1].mix.settings.layers.snowstorm.is_some());
        assert!(!json!(m).to_string().contains("latitude"));
    }
}
