//! Optional layers. The wire keys, controls, validation and single-sound
//! presets share one definition. Rendering only visits enabled layers.
use super::{Mix, Position, Settings};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub struct Sound {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub headphones: bool,
    defaults: Values,
    controls: &'static [Control],
    presets: [Variation; 3],
}

#[derive(Debug, Serialize)]
struct Variation {
    name: &'static str,
    values: Values,
}

#[derive(Debug, Serialize)]
struct Control {
    key: &'static str,
    label: &'static str,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Kind {
    Amount {
        min: u16,
        max: u16,
        unit: &'static str,
    },
    Choice {
        options: &'static [(&'static str, &'static str)],
    },
}

const fn slider(min: u16, max: u16, unit: &'static str) -> Kind {
    Kind::Amount { min, max, unit }
}
const AMOUNT: Kind = slider(0, 100, "%");

impl Kind {
    fn accepts(&self, n: u16) -> bool {
        match self {
            Self::Amount { min, max, .. } => (*min..=*max).contains(&n),
            Self::Choice { options } => usize::from(n) < options.len(),
        }
    }
}

macro_rules! choices {
    (@label $variant:ident, $label:literal) => { $label };
    (@label $variant:ident) => { stringify!($variant) };
    ($name:ident { $($variant:ident => $key:literal $(as $label:literal)?),+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $key)] $variant),+ }
        impl $name {
            const CONTROL: Kind = Kind::Choice { options: &[$(($key, choices!(@label $variant $(, $label)?))),+] };
        }
        impl From<$name> for u16 {
            fn from(value: $name) -> Self { value as Self }
        }
    };
}

macro_rules! sound {
    ($name:ident, $title:literal, $level:literal,
        { $($(#[$attr:meta])* $field:ident : $ty:ty = $default:expr, $label:literal, $kind:expr;)+ }
        [ $($preset:literal { $($key:ident : $value:expr),+ }),+ $(,)? ]
    ) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name {
            pub level: u8,
            $($(#[$attr])* pub $field: $ty,)+
        }
        impl Default for $name {
            fn default() -> Self {
                Self { level: $level, $($field: $default,)+ }
            }
        }
        impl $name {
            pub(super) const TITLE: &'static str = $title;
            pub(super) const CONTROLS: &'static [Control] = &[
                $(Control { key: stringify!($field), label: $label, kind: $kind },)+
            ];
            // The editor needs every value, including defaults omitted
            // from saved recipes to preserve existing snapshot IDs.
            pub(super) fn catalogue_values<S: serde::Serializer>(self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeStruct;
                let mut values = serializer.serialize_struct(stringify!($name), Self::CONTROLS.len() + 1)?;
                values.serialize_field("level", &self.level)?;
                $(values.serialize_field(stringify!($field), &self.$field)?;)+
                values.end()
            }
            pub(super) fn valid(&self) -> bool {
                self.level <= 100 $(&& $kind.accepts(u16::from(self.$field)))+
            }
            pub(super) fn presets() -> [Variation; 3] {
                [$(Variation {
                    name: $preset,
                    values: Values::$name(Self { $($key: $value,)+ ..Self::default() }),
                }),+]
            }
        }
    };
}

mod everyday;
mod nature;
mod synthetic;
#[cfg(test)]
mod tests;
pub use everyday::*;
pub use nature::*;
pub use synthetic::*;

// Keep the set of position keys identical to the mixer. Fixed slots keep
// recipes Copy and avoid map allocations while rendering or previewing.
macro_rules! positions {
    ($($field:ident = $id:literal,)+) => {
        #[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Positions {
            $(#[serde(rename = $id, skip_serializing_if = "Position::is_centre")]
            pub $field: Position,)+
        }

        impl Positions {
            pub(super) fn get(&self, id: &str) -> Position {
                match id {
                    $($id => self.$field,)+
                    _ => Position::default(),
                }
            }

            pub(super) fn valid(&self) -> bool {
                $(self.$field.valid() &&)+ self.binaural.is_centre()
            }
        }
    };
}

macro_rules! register {
    ($($category:literal { $($field:ident: $name:ident = $id:literal,)+ })+) => {
        positions! {
            white = "white", pink = "pink", brown = "brown",
            ocean = "ocean", rain = "rain", wind = "wind",
            $($($field = $id,)+)+
        }

        #[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct Layers {
            $($(#[serde(rename = $id, skip_serializing_if="Option::is_none")]
            pub $field: Option<$name>,)+)+
        }

        #[derive(Debug, Clone, Copy)]
        pub(super) enum Values {
            $($($name($name),)+)+
        }

        impl Serialize for Values {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                match *self {
                    $($(Self::$name(values) => values.catalogue_values(serializer),)+)+
                }
            }
        }

        impl Layers {
            #[must_use]
            pub fn is_empty(&self) -> bool {
                true $($(&& self.$field.is_none())+)+
            }

            pub(super) fn validate(&self) -> Result<(), &'static str> {
                $($(if self.$field.is_some_and(|s| !s.valid()) {
                    return Err(concat!("Check the level and controls for ", $id, "."));
                })+)+
                Ok(())
            }

            #[must_use]
            pub fn total(&self) -> u16 {
                0 $($(+ self.$field.map_or(0, |s| u16::from(s.level)))+)+
            }

            pub(super) fn visit(&self, mut f: impl FnMut(&'static str, u8, Values)) {
                $($(if let Some(s) = self.$field.filter(|s| s.level > 0) {
                    f($id, s.level, Values::$name(s));
                })+)+
            }
        }

        /// Additional sounds for the picker. The six original controls
        /// keep their existing keys and native defaults.
        #[must_use]
        pub fn sounds() -> Vec<Sound> {
            vec![$($(Sound {
                id: $id, name: $name::TITLE, category: $category,
                headphones: $id == "binaural",
                defaults: Values::$name($name::default()),
                controls: $name::CONTROLS,
                presets: $name::presets(),
            },)+)+]
        }

        /// A single-source recipe suitable for browse, search and playback.
        #[must_use]
        pub fn starters() -> impl Iterator<Item=(&'static str, Mix)> {
            [$($(($name::TITLE, Mix {
                settings: Settings { layers: Layers {
                    $field: Some($name::default()), ..Layers::default()
                }, ..Settings::default() },
                ..Mix::default()
            }),)+)+].into_iter()
        }
    };
}

register! {
    "nature" {
        fireplace: Fireplace = "fireplace",
        forest: Forest = "forest",
        river: River = "river",
        waterfall: Waterfall = "waterfall",
        thunderstorm: Thunderstorm = "thunderstorm",
        summer_night: SummerNight = "summerNight",
        snowstorm: Snowstorm = "snowstorm",
        mountain: Mountain = "mountain",
        underwater: Underwater = "underwater",
        cave: Cave = "cave",
    }
    "everyday" {
        coffee_shop: CoffeeShop = "coffeeShop",
        train: Train = "train",
        airplane: Airplane = "airplane",
        car: Car = "car",
        city: City = "city",
        library: Library = "library",
        fan: Fan = "fan",
        cabin: Cabin = "cabin",
        vinyl: Vinyl = "vinyl",
        spaceship: Spaceship = "spaceship",
    }
    "synthetic" {
        green: Green = "green",
        blue: Blue = "blue",
        violet: Violet = "violet",
        binaural: Binaural = "binaural",
        drone: Drone = "drone",
        bowls: Bowls = "bowls",
        chimes: Chimes = "chimes",
        space: Space = "space",
    }
}
