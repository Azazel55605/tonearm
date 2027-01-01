//! Explicit, one-shot Open-Meteo queries. Never use the library client,
//! send login credentials or include request URLs in errors.
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub country: Option<String>,
    pub admin1: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct Conditions {
    pub weather_code: u8,
    pub wind_speed_10m: f32,
    pub precipitation: f32,
}
impl Conditions {
    fn valid(self) -> bool {
        self.weather_code <= 99
            && (0.0..=500.).contains(&self.wind_speed_10m)
            && (0.0..=2000.).contains(&self.precipitation)
    }
}

fn get<T: serde::de::DeserializeOwned>(url: &str, args: &[(&str, &str)]) -> Option<T> {
    let agent = super::agent(true);
    let mut req = agent
        .get(url)
        .config()
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(8)))
        .build();
    for (name, value) in args {
        req = req.query(*name, *value);
    }
    let mut res = req.call().ok()?;
    if !res.status().is_success() {
        return None;
    }
    let data = res
        .body_mut()
        .with_config()
        .limit(96 * 1024)
        .read_to_vec()
        .ok()?;
    serde_json::from_slice(&data).ok()
}

#[must_use]
pub fn valid(lat: f64, lon: f64) -> bool {
    (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)
}

/// Only call in response to a user-initiated place search after consent.
#[must_use]
pub fn search(name: &str) -> Option<Vec<Place>> {
    #[derive(Deserialize)]
    struct Search {
        #[serde(default)]
        results: Vec<Place>,
    }
    let name = name.trim();
    if !(2..=100).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return None;
    }
    let v: Search = get(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", name), ("count", "8")],
    )?;
    Some(
        v.results
            .into_iter()
            .filter(|p| valid(p.latitude, p.longitude))
            .take(8)
            .collect(),
    )
}

/// One UTC hour for each hour of the maximum six-hour track, including its endpoint.
#[must_use]
pub fn forecast(lat: f64, lon: f64) -> Option<Vec<Conditions>> {
    #[derive(Deserialize)]
    struct Hourly {
        weather_code: Vec<u8>,
        precipitation: Vec<f32>,
        wind_speed_10m: Vec<f32>,
    }
    #[derive(Deserialize)]
    struct Forecast {
        hourly: Hourly,
    }
    if !valid(lat, lon) {
        return None;
    }
    // About 11 km latitude. Do not send the device's exact coordinates.
    let f: Forecast = get(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &format!("{lat:.1}")),
            ("longitude", &format!("{lon:.1}")),
            ("hourly", "weather_code,precipitation,wind_speed_10m"),
            ("forecast_hours", "7"),
        ],
    )?;
    let h = f.hourly;
    let hours: Vec<_> = h
        .weather_code
        .into_iter()
        .zip(h.precipitation)
        .zip(h.wind_speed_10m)
        .map(
            |((weather_code, precipitation), wind_speed_10m)| Conditions {
                weather_code,
                wind_speed_10m,
                precipitation,
            },
        )
        .take(7)
        .collect();
    (hours.len() == 7 && hours.iter().all(|h| h.valid())).then_some(hours)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_places_before_sending_a_request() {
        assert!(search("  ").is_none());
        assert!(search("North\nWest").is_none());
        assert!(forecast(91., 0.).is_none());
        assert!(forecast(0., f64::NAN).is_none());
    }

    #[test]
    #[ignore = "queries Open-Meteo for a fixed test city"]
    fn public_weather_for_berlin() {
        let places = search("Berlin").expect("search response");
        let p = places.iter().find(|p| p.name == "Berlin").expect("city");
        let hours = forecast(p.latitude, p.longitude).expect("forecast response");
        assert_eq!(hours.len(), 7);
    }
}
