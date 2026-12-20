use super::{AMOUNT, Control, Deserialize, Kind, Serialize, Values, Variation, slider};

choices!(Wood { Oak => "oak", Pine => "pine", Birch => "birch" });
choices!(Daylight { Dawn => "dawn", Day => "day", Dusk => "dusk" });

sound!(Fireplace, "Fireplace", 70, {
    intensity: u8 = 58, "Fire intensity", AMOUNT;
    crackle: u8 = 65, "Crackling", AMOUNT;
    pops: u8 = 40, "Pop frequency", AMOUNT;
    wood: Wood = Wood::Oak, "Wood", Wood::CONTROL;
    embers: u8 = 54, "Embers", AMOUNT;
} [
    "Dying embers" { intensity: 22, crackle: 23, pops: 6, embers: 80 },
    "Birch logs" { wood: Wood::Birch, crackle: 48, pops: 26 },
    "Roaring pine" { wood: Wood::Pine, intensity: 89, crackle: 88, pops: 72 },
]);

sound!(Forest, "Forest", 76, {
    density: u8 = 66, "Tree density", AMOUNT;
    leaves: u8 = 58, "Rustling leaves", AMOUNT;
    birds: u8 = 47, "Birdsong", AMOUNT;
    insects: u8 = 28, "Insects", AMOUNT;
    distance: u8 = 35, "Distance", AMOUNT;
    time: Daylight = Daylight::Day, "Time of day", Daylight::CONTROL;
} [
    "Dawn chorus" { time: Daylight::Dawn, birds: 88, leaves: 24 },
    "Deep woods" { density: 94, distance: 72, birds: 18, leaves: 77 },
    "At dusk" { time: Daylight::Dusk, insects: 76, birds: 22 },
]);

sound!(River, "River", 69, {
    flow: u8 = 55, "Flow", AMOUNT;
    depth: u8 = 45, "Depth", AMOUNT;
    turbulence: u8 = 51, "Turbulence", AMOUNT;
    bubbles: u8 = 56, "Bubbles", AMOUNT;
    rocks: u8 = 45, "Water over rocks", AMOUNT;
} [
    "Gentle stream" { flow: 22, depth: 12, turbulence: 8, bubbles: 14, rocks: 24 },
    "Rocky rapids" { flow: 88, rocks: 90, turbulence: 88 },
    "Wide river" { depth: 94, rocks: 10, bubbles: 12, turbulence: 24 },
]);

sound!(Waterfall, "Waterfall", 62, {
    height: u8 = 63, "Height", AMOUNT;
    strength: u8 = 60, "Strength", AMOUNT;
    spray: u8 = 58, "Spray", AMOUNT;
    distance: u8 = 38, "Distance", AMOUNT;
} [
    "Garden cascade" { height: 12, strength: 26, distance: 8 },
    "Plunge pool" { height: 86, strength: 90, spray: 92, distance: 12 },
    "Across the valley" { height: 94, distance: 91, spray: 18 },
]);

sound!(Thunderstorm, "Thunderstorm", 67, {
    intensity: u8 = 60, "Storm intensity", AMOUNT;
    rain: u8 = 51, "Rain", AMOUNT;
    interval: u8 = 24, "Thunder interval", slider(5, 90, "s");
    distance: u8 = 46, "Distance", AMOUNT;
    roll: u8 = 65, "Rolling thunder", AMOUNT;
} [
    "Far off" { distance: 96, interval: 47, rain: 15 },
    "Overhead" { interval: 13, distance: 9, intensity: 85, roll: 87 },
    "Dry thunder" { rain: 0, distance: 66, roll: 96 },
]);

sound!(SummerNight, "Summer night", 65, {
    crickets: u8 = 62, "Crickets", AMOUNT;
    cicadas: u8 = 32, "Cicadas", AMOUNT;
    frogs: u8 = 36, "Frogs", AMOUNT;
    owls: u8 = 19, "Owls", AMOUNT;
    breeze: u8 = 20, "Warm summer breeze", AMOUNT;
} [
    "Meadow" { crickets: 83, cicadas: 14, frogs: 0, owls: 0 },
    "Pond" { crickets: 26, frogs: 79, cicadas: 11, breeze: 12 },
    "Warm evening" { cicadas: 74, frogs: 8, owls: 43, breeze: 32 },
]);

sound!(Snowstorm, "Snowstorm", 74, {
    wind: u8 = 57, "Wind", AMOUNT;
    snow: u8 = 59, "Snow hiss", AMOUNT;
    gusts: u8 = 67, "Gusts", AMOUNT;
    shelter: u8 = 35, "Shelter", AMOUNT;
} [
    "Light snowfall" { wind: 18, snow: 48, gusts: 9 },
    "Whiteout" { wind: 91, snow: 84, gusts: 90, shelter: 4 },
    "Behind glass" { shelter: 94, wind: 78, snow: 25 },
]);

sound!(Mountain, "Mountain", 72, {
    wind: u8 = 55, "Wind", AMOUNT;
    echo: u8 = 68, "Valley echo", AMOUNT;
    wildlife: u8 = 35, "Wildlife", AMOUNT;
} [
    "High pass" { wind: 85, wildlife: 6 },
    "Alpine valley" { echo: 92, wildlife: 74, wind: 30 },
    "Above the clouds" { wind: 37, wildlife: 0, echo: 34 },
]);

sound!(Underwater, "Underwater", 75, {
    depth: u8 = 64, "Depth", AMOUNT;
    bubbles: u8 = 46, "Bubbles", AMOUNT;
    current: u8 = 50, "Current", AMOUNT;
    waves: u8 = 41, "Distant waves", AMOUNT;
} [
    "Near the surface" { depth: 11, waves: 82, bubbles: 52 },
    "Diving" { depth: 55, bubbles: 91, current: 64 },
    "Deep ocean" { depth: 97, waves: 10, bubbles: 5, current: 70 },
]);

sound!(Cave, "Cave", 76, {
    drips: u8 = 63, "Dripping water", AMOUNT;
    interval: u8 = 4, "Drip interval", slider(1, 45, "s");
    resonance: u8 = 72, "Resonance", AMOUNT;
    stream: u8 = 36, "Underground stream", AMOUNT;
} [
    "Limestone" { drips: 82, interval: 2, stream: 7 },
    "Grotto" { resonance: 54, stream: 83, interval: 6 },
    "Vast chamber" { resonance: 98, interval: 10, stream: 15 },
]);
