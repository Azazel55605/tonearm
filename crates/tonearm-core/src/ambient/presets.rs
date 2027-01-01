//! Single-layer starting points. Editors copy just the named layer's
//! settings, preserving the listener's mix levels and output preferences.
use super::{Environment, Mix, Noise, Ocean, Preset, Rain, Settings, Surface, Wind};
use std::collections::BTreeMap;

#[must_use]
#[allow(clippy::too_many_lines)] // Declarative list of recipes.
pub fn layer_presets() -> BTreeMap<&'static str, Vec<Preset>> {
    let builtin = Mix::presets();
    let mut list = BTreeMap::new();
    let mut group = |layer, index: usize, recipes: [(&str, Settings); 3]| {
        let base = &builtin[index].1;
        list.insert(
            layer,
            recipes
                .into_iter()
                .map(|(name, settings)| Preset {
                    name: name.to_owned(),
                    mix: Mix {
                        settings,
                        ..base.clone()
                    },
                })
                .collect(),
        );
    };
    let white = |white| Settings {
        white,
        ..Settings::default()
    };
    let pink = |pink| Settings {
        pink,
        ..Settings::default()
    };
    let brown = |brown| Settings {
        brown,
        ..Settings::default()
    };
    let ocean = |ocean| Settings {
        ocean,
        ..Settings::default()
    };
    let rain = |rain| Settings {
        rain,
        ..Settings::default()
    };
    let wind = |wind| Settings {
        wind,
        ..Settings::default()
    };
    group(
        "white",
        0,
        [
            (
                "Soft fan",
                white(Noise {
                    colour: Some(22),
                    high_cut_hz: 4200,
                    width: 40,
                    ..Noise::default()
                }),
            ),
            (
                "Air",
                white(Noise {
                    low_cut_hz: 1800,
                    high_cut_hz: 13000,
                    modulation: 12,
                    ..Noise::default()
                }),
            ),
            (
                "Quiet room",
                white(Noise {
                    colour: Some(34),
                    low_cut_hz: 100,
                    high_cut_hz: 2200,
                    width: 15,
                    ..Noise::default()
                }),
            ),
        ],
    );
    group(
        "pink",
        1,
        [
            (
                "Warm wash",
                pink(Noise {
                    colour: Some(62),
                    high_cut_hz: 4800,
                    ..Noise::default()
                }),
            ),
            (
                "Soft pulse",
                pink(Noise {
                    modulation: 45,
                    period: 8,
                    width: 60,
                    ..Noise::default()
                }),
            ),
            (
                "Focus",
                pink(Noise {
                    low_cut_hz: 160,
                    high_cut_hz: 8000,
                    width: 0,
                    ..Noise::default()
                }),
            ),
        ],
    );
    group(
        "brown",
        2,
        [
            (
                "Deep rumble",
                brown(Noise {
                    high_cut_hz: 240,
                    width: 28,
                    ..Noise::default()
                }),
            ),
            (
                "Cabin",
                brown(Noise {
                    colour: Some(80),
                    low_cut_hz: 70,
                    high_cut_hz: 700,
                    width: 60,
                    ..Noise::default()
                }),
            ),
            (
                "Slow tide",
                brown(Noise {
                    colour: Some(89),
                    modulation: 65,
                    period: 18,
                    ..Noise::default()
                }),
            ),
        ],
    );
    group(
        "ocean",
        3,
        [
            (
                "Gentle shore",
                ocean(Ocean {
                    strength: 26,
                    interval: 7,
                    duration: 7,
                    foam: 24,
                    undertow: 18,
                    irregularity: 20,
                    ..Ocean::default()
                }),
            ),
            (
                "Breaking surf",
                ocean(Ocean {
                    interval: 6,
                    duration: 10,
                    strength: 88,
                    irregularity: 62,
                    foam: 92,
                    undertow: 75,
                    distance: 5,
                    movement: 71,
                }),
            ),
            (
                "Distant breakers",
                ocean(Ocean {
                    interval: 13,
                    duration: 15,
                    strength: 67,
                    distance: 87,
                    foam: 25,
                    movement: 12,
                    ..Ocean::default()
                }),
            ),
        ],
    );
    group(
        "rain",
        4,
        [
            (
                "Drizzle on leaves",
                rain(Rain {
                    intensity: 19,
                    drop_size: 22,
                    surface: Surface::Leaves,
                    drips: 28,
                    drip_interval: 6,
                    ..Rain::default()
                }),
            ),
            (
                "Rain on glass",
                rain(Rain {
                    surface: Surface::Window,
                    droplets: 78,
                    drips: 56,
                    drip_interval: 4,
                    distance: 9,
                    ..Rain::default()
                }),
            ),
            (
                "Summer storm",
                rain(Rain {
                    intensity: 89,
                    drop_size: 86,
                    surface: Surface::Roof,
                    variation: 66,
                    thunder: 40,
                    ..Rain::default()
                }),
            ),
        ],
    );
    group(
        "wind",
        5,
        [
            (
                "Breeze in trees",
                wind(Wind {
                    strength: 23,
                    gust_strength: 26,
                    environment: Environment::Trees,
                    turbulence: 48,
                    ..Wind::default()
                }),
            ),
            (
                "Mountain pass",
                wind(Wind {
                    environment: Environment::Mountain,
                    interval: 13,
                    duration: 11,
                    whistling: 24,
                    swell: 82,
                    movement: 68,
                    ..Wind::default()
                }),
            ),
            (
                "City gusts",
                wind(Wind {
                    environment: Environment::Buildings,
                    strength: 55,
                    gust_strength: 88,
                    interval: 5,
                    duration: 4,
                    swell: 30,
                    turbulence: 72,
                    whistling: 50,
                    ..Wind::default()
                }),
            ),
        ],
    );
    list
}
