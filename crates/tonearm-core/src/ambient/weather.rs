//! A soundscape made from the weather outside. Everything here is a pure
//! function of a forecast, a place and a time. The caller fetches, and only
//! the finished sound settings ever go into a track.
#![allow(clippy::cast_precision_loss)] // Times here are far below 2^52.
use super::catalogue::{Daylight, Forest, Snowstorm, SummerNight, Thunderstorm};
use super::{Environment, Keyframe, Layout, Mix, Room, Surface};
use serde::{Deserialize, Serialize};

/// The longest track, so an all-day sound has as few seams as possible.
pub const MINUTES: u16 = 360;
/// The plan looks at the weather and the sun this often.
const STEP: u64 = 30 * 60;
/// A planned change takes its time.
const FADE: u64 = 10 * 60;
/// Newer weather than the plan had.
const CORRECTION: u64 = 2 * 60;

/// One moment of weather, in the units the forecast uses.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sky {
    /// WMO code.
    pub code: u8,
    /// °C.
    pub temperature: f32,
    /// Millimetres an hour.
    pub precipitation: f32,
    /// Kilometres an hour.
    pub wind: f32,
    pub gusts: f32,
}

impl Sky {
    #[must_use]
    pub fn valid(self) -> bool {
        self.code <= 99
            && (-100.0..=70.).contains(&self.temperature)
            && (0.0..=2000.).contains(&self.precipitation)
            && (0.0..=500.).contains(&self.wind)
            && (0.0..=500.).contains(&self.gusts)
    }
    fn snows(self) -> bool {
        matches!(self.code, 71..=77 | 85..=86)
    }
    fn rains(self) -> bool {
        matches!(self.code, 51..=67 | 80..=82 | 95..)
    }
}

/// The weather now and for the coming hours.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlook {
    /// Unix seconds, when `now` was measured.
    pub at: u64,
    pub now: Sky,
    /// Unix seconds and the weather of the hour that ends then.
    pub hours: Vec<(u64, Sky)>,
}

impl Outlook {
    /// The weather at a time. Past the last hour it stays as it was.
    #[must_use]
    pub fn sky(&self, time: u64) -> Sky {
        // The measurement holds for its quarter of an hour.
        if time < self.at + 15 * 60 {
            return self.now;
        }
        let next = self.hours.partition_point(|(end, _)| *end < time);
        let Some(&(end, sky)) = self.hours.get(next) else {
            return self.hours.last().map_or(self.now, |h| h.1);
        };
        let (start, before) = match next.checked_sub(1) {
            Some(i) => self.hours[i],
            None => (self.at, self.now),
        };
        // Rain and the code describe the whole hour. The rest is measured on the hour.
        let t = time.saturating_sub(start) as f32 / end.saturating_sub(start).max(1) as f32;
        let mix = |a: f32, b: f32| a + (b - a) * t.clamp(0., 1.);
        Sky {
            temperature: mix(before.temperature, sky.temperature),
            wind: mix(before.wind, sky.wind),
            gusts: mix(before.gusts, sky.gusts),
            ..sky
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    Night,
    Dawn,
    Day,
    Dusk,
}

/// Where the listener is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Listening {
    #[default]
    Outside,
    Window,
}

/// The sun's height in degrees, and whether it's climbing. Good to a fraction
/// of a degree, far finer than the forecast's grid.
fn sun(time: u64, latitude: f64, longitude: f64) -> (f64, bool) {
    let days = time as f64 / 86_400. - 10_957.5;
    let anomaly = (357.529 + 0.985_600_28 * days).to_radians();
    let ecliptic =
        (280.459 + 0.985_647_36 * days + 1.915 * anomaly.sin() + 0.020 * (2. * anomaly).sin())
            .to_radians();
    let tilt = 23.439_f64.to_radians();
    let declination = (tilt.sin() * ecliptic.sin()).asin();
    let ascension = (tilt.cos() * ecliptic.sin()).atan2(ecliptic.cos());
    let sidereal = (18.697_374_558 + 24.065_709_824_419_08 * days) * 15.;
    let hour = (sidereal + longitude).to_radians() - ascension;
    let latitude = latitude.to_radians();
    let height =
        latitude.sin() * declination.sin() + latitude.cos() * declination.cos() * hour.cos();
    (height.asin().to_degrees(), hour.sin() < 0.)
}

#[must_use]
pub fn part(time: u64, latitude: f64, longitude: f64) -> Part {
    match sun(time, latitude, longitude) {
        (height, _) if height < -8. => Part::Night,
        // Birds start well before sunrise and keep at it for a while after.
        (height, true) if height < 9. => Part::Dawn,
        (height, false) if height < 4. => Part::Dusk,
        _ => Part::Day,
    }
}

/// In steps of four, so tiny changes in the forecast don't move anything.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn amount(value: f32) -> u8 {
    ((value.clamp(0., 100.) / 4.).round() * 4.) as u8
}

/// What it sounds like outside.
#[must_use]
#[allow(clippy::too_many_lines)] // One recipe, read from top to bottom.
pub fn scape(sky: Sky, part: Part, listening: Listening) -> Mix {
    let window = listening == Listening::Window;
    // Glass keeps out birds more than it does rain hitting it.
    let (through, further) = if window { (0.55, 35.) } else { (1., 0.) };
    let blow = ((sky.wind * 0.7 + sky.gusts * 0.3) / 70.).clamp(0., 1.);
    let wet = if sky.rains() || sky.snows() {
        (sky.precipitation / 8.).sqrt().clamp(0.1, 1.)
    } else {
        0.
    };
    let thunder = sky.code >= 95;
    let fog = matches!(sky.code, 45..=48);
    let warmth = sky.temperature;
    let mut mix = Mix {
        minutes: MINUTES,
        ..Mix::default()
    };
    mix.settings.scene.layout = Layout::Auto;
    mix.settings.scene.evolution = 48;
    mix.settings.scene.period = 190;
    if window {
        mix.settings.scene.room = Room::Studio;
        mix.settings.scene.reverb = 20;
    }

    if blow > 0.08 {
        mix.wind = amount(68. * blow.powf(0.7) * through);
        let w = &mut mix.settings.wind;
        w.strength = amount(10. + 80. * blow);
        w.gust_strength = amount(25. + 1.5 * (sky.gusts - sky.wind).max(0.));
        w.environment = Environment::Trees;
        mix.settings.scene.positions.wind.azimuth = -120;
        mix.settings.scene.positions.wind.motion = 45;
    }

    if sky.rains() {
        mix.rain = amount(30. + 58. * wet);
        let r = &mut mix.settings.rain;
        r.intensity = amount(12. + 80. * wet);
        r.drop_size = amount(16. + 64. * wet);
        r.surface = if window {
            Surface::Window
        } else {
            Surface::Leaves
        };
        r.drips = amount(if window { 20. + 30. * wet } else { 16. });
        r.distance = if window { 8 } else { 20 };
    }
    let layers = &mut mix.settings.layers;
    let positions = &mut mix.settings.scene.positions;
    if thunder {
        // Codes 96 and 99 are thunderstorms with hail.
        let close = sky.code > 95;
        layers.thunderstorm = Some(Thunderstorm {
            level: if close { 64 } else { 52 },
            intensity: if close { 76 } else { 56 },
            interval: if close { 22 } else { 40 },
            distance: amount(if close { 36. } else { 64. } + further * 0.6),
            rain: 0,
            roll: 76,
        });
        positions.thunderstorm.azimuth = 130;
        positions.thunderstorm.motion = 40;
    }
    if sky.snows() {
        layers.snowstorm = Some(Snowstorm {
            level: amount((34. + 30. * blow + 12. * wet) * if window { 0.8 } else { 1. }),
            wind: amount(6. + 90. * blow),
            snow: amount(34. + 50. * wet),
            gusts: amount(4. + 1.4 * (sky.gusts - sky.wind).max(0.) * (0.3 + blow)),
            shelter: if window { 92 } else { 24 },
        });
    }

    // Animals sit out wind, heavy rain, snow and thunder.
    let calm =
        (1. - 0.75 * blow) * (1. - 0.85 * wet) * if thunder || sky.snows() { 0.2 } else { 1. };
    let cold = ((warmth + 6.) / 14.).clamp(0.2, 1.);
    if part != Part::Night {
        let (song, time) = match part {
            Part::Dawn => (86., Daylight::Dawn),
            Part::Dusk => (38., Daylight::Dusk),
            _ => (48., Daylight::Day),
        };
        layers.forest = Some(Forest {
            level: amount(if fog { 42. } else { 54. } * through),
            density: 60,
            leaves: amount(10. + 78. * blow),
            birds: amount(song * calm * cold * if fog { 0.6 } else { 1. }),
            insects: amount((warmth - 15.) * 5. * calm),
            distance: amount(if fog { 62. } else { 28. } + further),
            time,
        });
        positions.forest.azimuth = 20;
        positions.forest.motion = 20;
    }
    if part == Part::Night || (part == Part::Dusk && warmth > 12.) {
        let dusk = if part == Part::Dusk { 0.55 } else { 1. };
        // Frogs are the ones who like it wet.
        let frogs = if warmth > 9. {
            18. + 60. * (wet * 2.).min(1.) * (1. - wet)
        } else {
            0.
        };
        layers.summer_night = Some(SummerNight {
            level: amount(56. * through * dusk),
            crickets: amount((warmth - 9.) * 7. * calm),
            cicadas: amount((warmth - 20.) * 9. * calm),
            frogs: amount(frogs * (1. - blow)),
            owls: amount(22. * calm),
            breeze: amount(10. + 60. * blow),
        });
        positions.summer_night.azimuth = -24;
        positions.summer_night.motion = 20;
    }
    mix
}

/// Sets the coming hours into a track that is at `position` seconds.
/// `scene` gives the sound a number of seconds from now. With the mix that
/// plays now, the new one continues from exactly what is heard, even in the
/// middle of a fade. Without it, the sound starts at once.
#[must_use]
pub fn journey(playing: Option<&Mix>, position: u64, scene: impl Fn(u64) -> Mix) -> Mix {
    let end = u64::from(MINUTES) * 60;
    let mut mix = playing.map_or_else(|| scene(0), |old| heard(old, position));
    let mut last = mix
        .timeline
        .last()
        .map_or(position, |cue| u64::from(cue.at_sec).max(position));
    let first = if playing.is_some() { CORRECTION } else { STEP };
    let mut next = last + first;
    while next <= end && mix.timeline.len() < 24 {
        let target = scene(next - position);
        let same = {
            let before = mix.timeline.last().map_or(&mix, |cue| &cue.mix);
            Mix {
                timeline: Vec::new(),
                ..before.clone()
            } == target
        };
        if !same {
            mix.timeline.push(Keyframe {
                at_sec: u16::try_from(next).unwrap_or(u16::MAX),
                fade_sec: u16::try_from((next - last).min(FADE)).ok(),
                mix: target,
            });
            last = next;
        }
        next += STEP;
    }
    mix
}

/// Only what plays at a position: the sound, and a change that's under way.
#[must_use]
pub fn heard(playing: &Mix, position: u64) -> Mix {
    let mut now = Mix {
        timeline: Vec::new(),
        ..playing.clone()
    };
    for cue in &playing.timeline {
        let at = u64::from(cue.at_sec);
        if at <= position {
            now = Mix {
                minutes: playing.minutes,
                ..cue.mix.clone()
            };
        } else {
            if at - u64::from(cue.fade_sec.unwrap_or(1)) < position {
                now.timeline.push(cue.clone());
            }
            break;
        }
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ambient::{BLOCK, Format, Renderer};

    const BERLIN: (f64, f64) = (52.5, 13.4);
    /// 21 June 2026, 00:00 UTC.
    const JUNE: u64 = 1_782_000_000;
    const HOUR: u64 = 3600;

    fn sky(code: u8, temperature: f32, precipitation: f32, wind: f32) -> Sky {
        Sky {
            code,
            temperature,
            precipitation,
            wind,
            gusts: wind * 1.6,
        }
    }

    #[test]
    fn the_sun_rises_and_sets_when_it_does() {
        // Berlin at midsummer: sunrise 02:43, solar noon 11:08 at 60.9°, sunset 19:33 UTC.
        let height = |h: f64| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let time = JUNE + (h * 3600.) as u64;
            sun(time, BERLIN.0, BERLIN.1)
        };
        assert!((height(2.72).0 + 0.83).abs() < 0.5, "{:?}", height(2.72));
        assert!((height(11.14).0 - 60.9).abs() < 0.3, "{:?}", height(11.14));
        assert!((height(19.55).0 + 0.83).abs() < 0.5, "{:?}", height(19.55));
        assert!(height(5.).1 && !height(15.).1);
        let at = |h| part(JUNE + h * HOUR, BERLIN.0, BERLIN.1);
        assert_eq!(
            [at(3), at(11), at(19), at(23)],
            [Part::Dawn, Part::Day, Part::Dusk, Part::Night]
        );
        // The same moment is midday on the other side of the world.
        assert_eq!(part(JUNE + 23 * HOUR, BERLIN.0, -170.), Part::Day);
    }

    #[test]
    fn every_weather_makes_an_audible_valid_mix() {
        for code in 0..=99 {
            for temperature in [-40., -3., 8., 19., 41.] {
                for (rain, wind) in [(0., 0.), (0.2, 12.), (3., 45.), (90., 180.)] {
                    for part in [Part::Night, Part::Dawn, Part::Day, Part::Dusk] {
                        for listening in [Listening::Outside, Listening::Window] {
                            let mix = scape(sky(code, temperature, rain, wind), part, listening);
                            mix.validate().unwrap();
                            assert!(mix.total_level() >= 20, "{code} {part:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_sound_follows_the_weather() {
        let outside = |s, p| scape(s, p, Listening::Outside);
        let clear = outside(sky(0, 18., 0., 4.), Part::Dawn);
        assert_eq!((clear.rain, clear.wind), (0, 0));
        let birds = |m: &Mix| m.settings.layers.forest.unwrap().birds;
        let drizzle = outside(sky(51, 12., 0.2, 10.), Part::Dawn);
        let pouring = outside(sky(65, 12., 9., 30.), Part::Dawn);
        assert!(birds(&clear) > birds(&drizzle) && birds(&drizzle) > birds(&pouring));
        assert!(pouring.rain > drizzle.rain && drizzle.rain > 0);
        assert!(pouring.wind > drizzle.wind);

        let night = |t| {
            outside(sky(1, t, 0., 3.), Part::Night)
                .settings
                .layers
                .summer_night
                .unwrap()
        };
        assert!(night(24.).crickets > 50);
        assert_eq!((night(2.).crickets, night(2.).frogs), (0, 0));

        let snow = outside(sky(73, -3., 1., 15.), Part::Day);
        assert!(snow.settings.layers.snowstorm.is_some() && snow.rain == 0);
        let storm = outside(sky(95, 20., 6., 40.), Part::Day);
        assert!(storm.settings.layers.thunderstorm.is_some() && storm.rain > 0);
        let window = scape(sky(63, 12., 3., 10.), Part::Day, Listening::Window);
        assert_eq!(window.settings.rain.surface, Surface::Window);
    }

    #[test]
    fn hours_describe_the_time_before_them() {
        let wet = sky(63, 8., 4., 20.);
        let dry = sky(1, 10., 0., 10.);
        let outlook = Outlook {
            at: JUNE,
            now: dry,
            hours: vec![
                (JUNE + HOUR, dry),
                (JUNE + 2 * HOUR, wet),
                (JUNE + 3 * HOUR, dry),
            ],
        };
        assert!(!outlook.sky(JUNE + 3500).rains());
        let raining = outlook.sky(JUNE + HOUR + 1800);
        assert!(raining.rains() && (raining.temperature - 9.).abs() < 0.01);
        assert!(!outlook.sky(JUNE + 2 * HOUR + 60).rains());
        assert_eq!(outlook.sky(JUNE + 40 * HOUR), dry);
    }

    #[test]
    fn a_new_plan_keeps_what_is_heard_and_then_changes() {
        let day = |s: u64| {
            let code = if s > 2 * HOUR { 63 } else { 1 };
            scape(sky(code, 14., 2., 12.), Part::Day, Listening::Outside)
        };
        let first = journey(None, 0, day);
        first.validate().unwrap();
        assert!(first.timeline.iter().any(|cue| cue.mix.rain > 0));

        let storm = |_| scape(sky(95, 14., 8., 50.), Part::Day, Listening::Outside);
        let start = u64::from(first.timeline[0].at_sec) - 300;
        for position in [700, start, 21_500, 21_600] {
            let next = journey(Some(&first), position, storm);
            next.validate().unwrap();
            // The same samples on both sides of the change, whatever was going on.
            let block = (position * 48_000).next_multiple_of(BLOCK as u64);
            let mut changed = Renderer::new(first.clone(), Format::STANDARD).unwrap();
            let mut same = Renderer::new(first.clone(), Format::STANDARD).unwrap();
            for i in 0..4 {
                let at = block + i * BLOCK as u64;
                let (mut a, mut b) = ([0; BLOCK * 2], [0; BLOCK * 2]);
                if i == 2 {
                    changed.preview(next.clone()).unwrap();
                }
                changed.render(at, &mut a);
                same.render(at, &mut b);
                let off = a.iter().zip(b).map(|(a, b)| (a - b).abs()).max().unwrap();
                assert!(off <= 1, "{off} at {position}");
            }
            if position < 20_000 {
                let arrived = heard(&next, position + FADE + 2 * CORRECTION);
                assert_eq!(arrived, storm(0));
            }
        }
        // Weather that stays the same needs no changes at all.
        assert_eq!(journey(None, 0, storm).timeline, []);
    }
}
