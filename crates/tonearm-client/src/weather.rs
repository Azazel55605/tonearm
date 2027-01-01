//! Explicit, one-shot Open-Meteo queries. Never use the library client,
//! send login credentials or include request URLs in errors.
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tonearm_core::ambient::weather::{Outlook, Sky};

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

const MEASURES: &str = "weather_code,temperature_2m,precipitation,wind_speed_10m,wind_gusts_10m";

#[derive(Deserialize)]
struct Current {
    time: u64,
    /// Seconds the amount of rain covers.
    interval: u16,
    weather_code: u8,
    temperature_2m: f32,
    precipitation: f32,
    wind_speed_10m: f32,
    wind_gusts_10m: Option<f32>,
}
#[derive(Deserialize)]
struct Hours {
    time: Vec<u64>,
    weather_code: Vec<u8>,
    temperature_2m: Vec<f32>,
    precipitation: Vec<f32>,
    wind_speed_10m: Vec<f32>,
    // Not every model has gusts.
    wind_gusts_10m: Vec<Option<f32>>,
}
#[derive(Deserialize)]
struct Report {
    current: Current,
    hourly: Hours,
}

impl Report {
    fn outlook(self) -> Option<Outlook> {
        let c = self.current;
        let now = Sky {
            code: c.weather_code,
            temperature: c.temperature_2m,
            precipitation: c.precipitation * 3600. / f32::from(c.interval.max(1)),
            wind: c.wind_speed_10m,
            gusts: c.wind_gusts_10m.unwrap_or(c.wind_speed_10m),
        };
        let h = self.hourly;
        let hours: Vec<_> = h
            .time
            .into_iter()
            .zip(h.weather_code)
            .zip(h.temperature_2m)
            .zip(h.precipitation)
            .zip(h.wind_speed_10m)
            .zip(h.wind_gusts_10m)
            .map(
                |(((((time, code), temperature), precipitation), wind), gusts)| {
                    let gusts = gusts.unwrap_or(wind);
                    let sky = Sky {
                        code,
                        temperature,
                        precipitation,
                        wind,
                        gusts,
                    };
                    (time, sky)
                },
            )
            .filter(|(time, _)| *time > c.time)
            .collect();
        let ordered = hours.windows(2).all(|w| w[0].0 < w[1].0);
        (now.valid() && !hours.is_empty() && ordered && hours.iter().all(|h| h.1.valid()))
            .then_some(Outlook {
                at: c.time,
                now,
                hours,
            })
    }
}

/// The weather now and for the next half day, for a sound that follows it.
#[must_use]
pub fn outlook(lat: f64, lon: f64) -> Option<Outlook> {
    if !valid(lat, lon) {
        return None;
    }
    let report: Report = get(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &format!("{lat:.1}")),
            ("longitude", &format!("{lon:.1}")),
            ("current", MEASURES),
            ("hourly", MEASURES),
            ("forecast_hours", "13"),
            ("timeformat", "unixtime"),
        ],
    )?;
    report.outlook()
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
        let outlook = outlook(p.latitude, p.longitude).expect("outlook response");
        assert!(outlook.hours.len() >= 12);
    }

    #[test]
    fn reads_rain_as_an_hourly_rate_and_skips_hours_already_measured() {
        let report = r#"{"current":{"time":1798831800,"interval":900,"weather_code":61,
            "temperature_2m":3.8,"precipitation":0.3,"wind_speed_10m":17.5,"wind_gusts_10m":40.7},
            "hourly":{"time":[1798830000,1798833600,1798837200],"weather_code":[3,61,80],
            "temperature_2m":[4.4,3.0,2.2],"precipitation":[0.0,1.4,1.3],
            "wind_speed_10m":[17.4,17.2,18.1],"wind_gusts_10m":[37.1,null,38.9]}}"#;
        let parse = |text: &str| serde_json::from_str::<Report>(text).unwrap().outlook();
        let outlook = parse(report).unwrap();
        assert!((outlook.now.precipitation - 1.2).abs() < 0.001);
        assert_eq!(outlook.hours.len(), 2);
        assert!((outlook.hours[0].1.gusts - 17.2).abs() < 0.001);
        assert!(parse(&report.replace('-', "").replace("3.8", "380")).is_none());
    }
}
