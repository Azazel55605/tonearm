//! One loudness for every sound. Each has its own natural level, so a
//! measured gain brings its starting settings to about -23 LUFS. Sounds made
//! of sharp details or long silences sit up to 3 dB lower, to keep their peaks.

/// Gain for each sound in dB, from its loudness at the starting settings over
/// five variations. Measure again after changing how a sound is made.
fn trim_db(id: &str) -> f64 {
    match id {
        "library" => 18.0,
        "coffeeShop" => 17.5,
        "vinyl" => 16.0,
        "summerNight" => 11.5,
        "cave" | "forest" => 10.5,
        "cabin" | "underwater" => 9.5,
        "city" | "fireplace" => 8.5,
        "car" => 7.5,
        "chimes" | "fan" | "space" | "spaceship" => 6.5,
        "mountain" => 6.0,
        "airplane" | "rain" | "river" | "thunderstorm" | "wind" => 5.0,
        "bowls" | "brown" | "ocean" | "train" => 4.5,
        "snowstorm" => 2.5,
        "drone" => 0.5,
        "waterfall" => -0.5,
        "green" => -2.5,
        "binaural" => -3.0,
        "pink" => -4.0,
        "blue" | "violet" => -6.5,
        "white" => -8.5,
        // Part of another sound, like the thunder behind the rain.
        _ => 0.,
    }
}

pub(super) fn trim(id: &str) -> f64 {
    10_f64.powf(trim_db(id) / 20.)
}

/// Round off rare peaks instead of cutting them. Nothing below three
/// quarters of full scale changes, and there's no state to lose on a seek.
pub(super) fn limit(x: f64) -> f64 {
    const KNEE: f64 = 0.75;
    let over = x.abs() - KNEE;
    if over <= 0. {
        x
    } else {
        (KNEE + (1. - KNEE) * (over / (1. - KNEE)).tanh()).copysign(x)
    }
}
