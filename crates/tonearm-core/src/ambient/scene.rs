//! Scene controls are optional additions to v2 recipes. A neutral scene
//! serializes to nothing so existing preset and track identities survive.
use super::{Mix, Positions, Preset};
use serde::{Deserialize, Serialize};

pub use crate::sound::SpeakerLayout as Layout;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Room {
    #[default]
    Dry,
    Studio,
    Hall,
    Cavern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Position {
    /// Degrees clockwise from the listener's forward direction.
    pub azimuth: i16,
    pub distance: u8,
    pub motion: u8,
}

impl Position {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "Serde passes a field reference"
    )]
    pub(super) fn is_centre(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn valid(self) -> bool {
        (-180..=180).contains(&self.azimuth) && self.distance <= 100 && self.motion <= 100
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Soundscape {
    pub layout: Layout,
    pub room: Room,
    pub reverb: u8,
    pub evolution: u8,
    /// Approximate swell and motion cycle in seconds.
    pub period: u16,
    pub positions: Positions,
}

impl Default for Soundscape {
    fn default() -> Self {
        Self {
            layout: Layout::Stereo,
            room: Room::Dry,
            reverb: 30,
            evolution: 0,
            period: 120,
            positions: Positions::default(),
        }
    }
}

impl Soundscape {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.reverb > 100 || self.evolution > 100 || !(15..=600).contains(&self.period) {
            return Err("Use 0–100% for reverb and evolution and 15–600 seconds for the cycle.");
        }
        if !self.positions.valid() {
            return Err(
                "Use −180° to 180° and 0–100% for distance and motion. Leave binaural beats centred.",
            );
        }
        Ok(())
    }
}

impl Mix {
    /// Requested channel count. Stereo-only transports can still ask the
    /// renderer to position this same scene for two speakers.
    #[must_use]
    pub fn channels(&self) -> u8 {
        let solo = |m: &Self| {
            m.settings.layers.binaural.is_some_and(|s| s.level > 0) && m.active_layers() == 1
        };
        if solo(self) && self.timeline.iter().all(|k| solo(&k.mix)) {
            return 2;
        }
        self.settings.scene.layout.limit()
    }
}

fn place(azimuth: i16, distance: u8, motion: u8) -> Position {
    Position {
        azimuth,
        distance,
        motion,
    }
}

/// Editable combinations for the Soundscapes category.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn soundscapes() -> Vec<Preset> {
    use super::Surface;
    use super::catalogue::{Daylight, SpaceStyle};

    // Keep each sound's settings and its location together. These are
    // ordinary editable recipes, with no special cases in the renderer.
    macro_rules! layers {
        ($mix:ident, $($field:ident: $ty:ident($a:expr, $d:expr, $m:expr) { $($key:ident: $v:expr),+ }),+ $(,)?) => {
            $(
                $mix.settings.layers.$field = Some(super::catalogue::$ty {
                    $($key: $v,)+ ..super::catalogue::$ty::default()
                });
                $mix.settings.scene.positions.$field = place($a, $d, $m);
            )+
        };
    }

    let mut list = Vec::new();
    let mut add = |name: &str, room, reverb, evolution, period, build: fn(&mut Mix)| {
        let mut mix = Mix::default();
        mix.settings.scene = Soundscape {
            layout: Layout::Auto,
            room,
            reverb,
            evolution,
            period,
            ..Soundscape::default()
        };
        build(&mut mix);
        list.push(Preset {
            name: name.into(),
            mix,
        });
    };
    add("Forest at daybreak", Room::Dry, 30, 62, 155, |m| {
        layers!(m,
            forest: Forest(18, 8, 24) { level: 58, time: Daylight::Dawn, birds: 76, leaves: 27 },
            river: River(-64, 15, 0) { level: 34, flow: 25, turbulence: 18, bubbles: 12 },
        );
        m.wind = 15;
        m.settings.scene.positions.wind = place(145, 38, 67);
    });
    add("Rain at the window", Room::Studio, 27, 38, 95, |m| {
        m.rain = 50;
        m.settings.rain.surface = Surface::Window;
        m.settings.scene.positions.rain = place(-48, 12, 0);
        layers!(m,
            fireplace: Fireplace(32, 0, 0) { level: 46, pops: 22 },
            thunderstorm: Thunderstorm(143, 35, 40) { level: 23, distance: 79, rain: 0, interval: 51 },
        );
    });
    add("Low tide", Room::Dry, 30, 52, 180, |m| {
        m.ocean = 72;
        m.settings.ocean.interval = 14;
        m.settings.scene.positions.ocean = place(0, 5, 28);
        m.wind = 22;
        m.settings.scene.positions.wind = place(-125, 12, 62);
        layers!(m, chimes: Chimes(113, 56, 9) { level: 17, activity: 9, pitch: 294 });
    });
    add("Night train", Room::Studio, 19, 36, 76, |m| {
        m.rain = 24;
        m.settings.rain.surface = Surface::Window;
        m.settings.scene.positions.rain = place(73, 16, 0);
        layers!(m,
            train: Train(-14, 2, 0) { level: 70, speed: 73, tunnels: 46 },
            city: City(-118, 54, 70) { level: 32, activity: 17 },
        );
    });
    add("Last table", Room::Studio, 36, 46, 130, |m| {
        layers!(m,
            coffee_shop: CoffeeShop(-41, 18, 4) { level: 56, crowd: 35, machine: 30 },
            vinyl: Vinyl(37, 5, 0) { level: 27, crackle: 23 },
            city: City(161, 52, 16) { level: 29, traffic: 16 },
        );
    });
    add("Lanterns by the pond", Room::Dry, 30, 71, 240, |m| {
        layers!(m,
            summer_night: SummerNight(-26, 6, 32) { level: 63, frogs: 42, owls: 17 },
            fireplace: Fireplace(49, 8, 0) { level: 30, intensity: 30, pops: 8 },
            river: River(-121, 31, 0) { level: 24, flow: 25, bubbles: 15 },
        );
    });
    add("Hidden chamber", Room::Cavern, 56, 53, 144, |m| {
        layers!(m,
            cave: Cave(-65, 16, 22) { level: 47, resonance: 22, interval: 7 },
            bowls: Bowls(18, 18, 8) { level: 32, interval: 19, pitch: 147 },
            waterfall: Waterfall(135, 47, 0) { level: 28, height: 24 },
        );
    });
    add("Beyond the airlock", Room::Hall, 42, 68, 96, |m| {
        layers!(m,
            space: Space(6, 0, 26) { level: 67, style: SpaceStyle::Cinematic, shimmer: 76 },
            spaceship: Spaceship(-136, 8, 0) { level: 37, pulses: 14, engine: 40 },
            chimes: Chimes(96, 50, 87) { level: 12, activity: 5, pitch: 440 },
        );
    });
    add("Snowed in", Room::Studio, 18, 30, 170, |m| {
        layers!(m,
            cabin: Cabin(23, 4, 0) { level: 62, fire: 72, weather: 10 },
            snowstorm: Snowstorm(-120, 35, 38) { level: 40, shelter: 66, gusts: 49 },
        );
    });
    add("Ridge above the falls", Room::Dry, 30, 47, 205, |m| {
        layers!(m,
            waterfall: Waterfall(-42, 44, 0) { level: 46, distance: 83, spray: 11 },
            mountain: Mountain(125, 10, 52) { level: 52, echo: 57, wildlife: 24 },
            forest: Forest(34, 24, 11) { level: 26, leaves: 31, birds: 38 },
        );
    });
    add("Beneath the ice", Room::Hall, 28, 54, 185, |m| {
        layers!(m,
            underwater: Underwater(-9, 2, 34) { level: 66, depth: 81, bubbles: 12, waves: 26 },
            drone: Drone(148, 29, 15) { level: 29, root: 73, warmth: 85, movement: 33 },
        );
    });
    add("Coastal drive", Room::Dry, 30, 43, 74, |m| {
        layers!(m, car: Car(0, 0, 0) { level: 68, speed: 51, rain: 0, engine: 27 });
        m.ocean = 37;
        m.settings.ocean.interval = 11;
        m.settings.scene.positions.ocean = place(92, 24, 21);
        m.wind = 14;
        m.settings.scene.positions.wind = place(-138, 30, 41);
    });
    add("Sunday reading", Room::Studio, 20, 33, 158, |m| {
        layers!(m,
            library: Library(9, 0, 0) { level: 60, typing: 0, pages: 54 },
            fireplace: Fireplace(-83, 21, 0) { level: 39, crackle: 48, pops: 12 },
            vinyl: Vinyl(136, 25, 0) { level: 16, surface: 35, crackle: 18 },
        );
    });
    add("Red-eye flight", Room::Studio, 12, 24, 224, |m| {
        layers!(m,
            airplane: Airplane(-97, 16, 5) { level: 69, air: 31, turbulence: 10 },
            drone: Drone(96, 42, 19) { level: 21, root: 98, warmth: 72 },
        );
    });
    add("Storm over the harbour", Room::Dry, 30, 40, 100, |m| {
        m.ocean = 55;
        m.settings.scene.positions.ocean = place(-21, 6, 22);
        layers!(m,
            thunderstorm: Thunderstorm(119, 18, 46) { level: 43, interval: 36, rain: 27, roll: 87 },
            city: City(-114, 55, 17) { level: 23, traffic: 11 },
        );
    });
    add("Garden bells", Room::Hall, 29, 59, 195, |m| {
        layers!(m,
            bowls: Bowls(18, 8, 0) { level: 36, pitch: 196, interval: 27, brightness: 29 },
            chimes: Chimes(-94, 31, 31) { level: 21, pitch: 392, activity: 17 },
            summer_night: SummerNight(154, 26, 22) { level: 40, breeze: 35, frogs: 9, owls: 12 },
        );
    });
    list
}
