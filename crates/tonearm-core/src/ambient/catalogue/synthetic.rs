use super::{AMOUNT, Control, Deserialize, Kind, Serialize, Values, Variation, slider};

choices!(Chord { Fifth => "fifth", Minor => "minor", Major => "major" });
choices!(Material { Bamboo => "bamboo", Glass => "glass", Metal => "metal" });
choices!(SpaceStyle { Hybrid => "hybrid", Cinematic => "cinematic", Dark => "dark" });

impl SpaceStyle {
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "Serde passes a field reference to skip_serializing_if"
    )]
    fn is_hybrid(&self) -> bool {
        *self == Self::Hybrid
    }
}

sound!(Green, "Green noise", 69, {
    centre: u16 = 500, "Centre frequency", slider(200, 1500, "Hz");
    spread: u8 = 46, "Bandwidth", AMOUNT;
    width: u8 = 80, "Stereo width", AMOUNT;
} [
    "Low mids" { centre: 320, spread: 54 },
    "Narrow band" { centre: 520, spread: 12 },
    "Wide band" { centre: 830, spread: 92, width: 100 },
]);

sound!(Blue, "Blue noise", 50, {
    width: u8 = 96, "Stereo width", AMOUNT;
    movement: u8 = 0, "Slow modulation", AMOUNT;
} [
    "Centred" { width: 0 },
    "Drifting" { width: 87, movement: 75 },
    "Soft stereo" { width: 45, movement: 26 },
]);

sound!(Violet, "Violet noise", 42, {
    width: u8 = 86, "Stereo width", AMOUNT;
    movement: u8 = 0, "Slow modulation", AMOUNT;
} [
    "Mono" { width: 0 },
    "Wide" { width: 100 },
    "Slow pulse" { width: 63, movement: 68 },
]);

sound!(Binaural, "Binaural beats", 49, {
    carrier: u16 = 220, "Left ear frequency", slider(80, 800, "Hz");
    beat: u8 = 6, "Frequency difference", slider(1, 40, "Hz");
} [
    "Slow beat" { carrier: 160, beat: 3 },
    "Even beat" { carrier: 240, beat: 8 },
    "Fast beat" { carrier: 300, beat: 16 },
]);

sound!(Drone, "Ambient drone", 61, {
    root: u16 = 110, "Root note", slider(45, 440, "Hz");
    chord: Chord = Chord::Fifth, "Chord", Chord::CONTROL;
    warmth: u8 = 57, "Warmth", AMOUNT;
    movement: u8 = 47, "Movement", AMOUNT;
} [
    "Open fifth" { root: 73, warmth: 78 },
    "Minor haze" { root: 131, chord: Chord::Minor, movement: 66 },
    "Sunrise" { root: 165, chord: Chord::Major, warmth: 30 },
]);

sound!(Bowls, "Singing bowls", 64, {
    pitch: u16 = 196, "Pitch", slider(90, 520, "Hz");
    interval: u8 = 9, "Strike interval", slider(3, 45, "s");
    sustain: u8 = 80, "Sustain", AMOUNT;
    brightness: u8 = 42, "Brightness", AMOUNT;
} [
    "Bronze" { pitch: 122, sustain: 96, brightness: 29 },
    "Crystal" { pitch: 356, interval: 13, brightness: 85 },
    "Small bowl" { pitch: 264, interval: 5, sustain: 35 },
]);

sound!(Chimes, "Wind chimes", 60, {
    material: Material = Material::Metal, "Material", Material::CONTROL;
    pitch: u16 = 440, "Base pitch", slider(140, 880, "Hz");
    activity: u8 = 50, "Activity", AMOUNT;
    sustain: u8 = 52, "Sustain", AMOUNT;
} [
    "Bamboo" { material: Material::Bamboo, pitch: 196, sustain: 22 },
    "Glass drops" { material: Material::Glass, pitch: 659, activity: 35 },
    "Brass tubes" { pitch: 294, sustain: 82, activity: 64 },
]);

sound!(Space, "Deep space", 68, {
    #[serde(skip_serializing_if = "SpaceStyle::is_hybrid")]
    style: SpaceStyle = SpaceStyle::Hybrid, "Style", SpaceStyle::CONTROL;
    depth: u8 = 70, "Depth", AMOUNT;
    shimmer: u8 = 44, "Shimmer", AMOUNT;
    drift: u8 = 58, "Drift", AMOUNT;
} [
    "Dark matter" { style: SpaceStyle::Dark, depth: 93, shimmer: 29 },
    "Nebula" { style: SpaceStyle::Cinematic, depth: 52, shimmer: 81, drift: 68 },
    "Slow orbit" { drift: 15, depth: 62 },
]);
