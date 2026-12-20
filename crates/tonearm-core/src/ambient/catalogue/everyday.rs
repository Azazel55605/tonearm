use super::{AMOUNT, Control, Deserialize, Kind, Serialize, Values, Variation, slider};

choices!(Road { Asphalt => "asphalt", Gravel => "gravel", Wet => "wet" });
choices!(Speed { Lp => "33" as "33⅓", Single => "45" as "45", Shellac => "78" as "78" });

sound!(CoffeeShop, "Coffee shop", 66, {
    crowd: u8 = 46, "Crowd density", AMOUNT;
    chatter: u8 = 48, "Distant conversation", AMOUNT;
    dishes: u8 = 42, "Dishes", AMOUNT;
    machine: u8 = 50, "Espresso machine", AMOUNT;
} [
    "Opening time" { crowd: 10, dishes: 26, machine: 73 },
    "Lunch rush" { crowd: 92, chatter: 75, dishes: 80 },
    "Corner table" { crowd: 53, chatter: 24, dishes: 12, machine: 9 },
]);

sound!(Train, "Train carriage", 69, {
    speed: u8 = 92, "Speed", slider(15, 250, "km/h");
    joints: u8 = 58, "Rail joints", AMOUNT;
    vibration: u8 = 55, "Carriage vibration", AMOUNT;
    tunnels: u8 = 32, "Tunnels", AMOUNT;
} [
    "Local service" { speed: 43, joints: 80, tunnels: 5 },
    "Night train" { speed: 81, joints: 37, vibration: 34 },
    "Express" { speed: 210, joints: 15, tunnels: 72 },
]);

sound!(Airplane, "Airplane cabin", 65, {
    engine: u8 = 58, "Engine", AMOUNT;
    air: u8 = 53, "Air conditioning", AMOUNT;
    turbulence: u8 = 24, "Turbulence", AMOUNT;
} [
    "Front row" { engine: 25, air: 72 },
    "Over the wing" { engine: 81, turbulence: 43 },
    "Night flight" { engine: 44, air: 28, turbulence: 3 },
]);

sound!(Car, "Car interior", 66, {
    speed: u8 = 75, "Speed", slider(5, 160, "km/h");
    surface: Road = Road::Asphalt, "Road surface", Road::CONTROL;
    engine: u8 = 42, "Engine", AMOUNT;
    rain: u8 = 23, "Rain on windshield", AMOUNT;
} [
    "Motorway" { speed: 115, rain: 0 },
    "Country road" { speed: 41, surface: Road::Gravel, rain: 0 },
    "Wet streets" { speed: 52, surface: Road::Wet, rain: 86 },
]);

sound!(City, "City at night", 72, {
    traffic: u8 = 48, "Traffic density", AMOUNT;
    vehicles: u8 = 53, "Passing vehicles", AMOUNT;
    activity: u8 = 28, "Distant activity", AMOUNT;
    distance: u8 = 54, "Distance", AMOUNT;
} [
    "Rooftop" { distance: 94, traffic: 66 },
    "Side street" { traffic: 16, activity: 18, distance: 12 },
    "Main road" { traffic: 91, vehicles: 80, distance: 23 },
]);

sound!(Library, "Library", 71, {
    pages: u8 = 54, "Page turns", AMOUNT;
    typing: u8 = 36, "Typing", AMOUNT;
    room: u8 = 50, "Room tone", AMOUNT;
} [
    "Reading room" { pages: 72, typing: 0 },
    "Study hall" { typing: 79, room: 60 },
    "Quiet stacks" { pages: 18, typing: 0, room: 26 },
]);

sound!(Fan, "Electric fan", 68, {
    speed: u16 = 960, "Speed", slider(240, 2400, "rpm");
    blades: u8 = 4, "Blades", slider(2, 9, "");
    oscillation: u8 = 34, "Oscillation", AMOUNT;
    motor: u8 = 47, "Motor hum", AMOUNT;
} [
    "Desk fan" { speed: 1240, blades: 3, oscillation: 77 },
    "Ceiling fan" { speed: 310, blades: 5, oscillation: 0, motor: 22 },
    "Box fan" { speed: 1540, blades: 6, oscillation: 0, motor: 65 },
]);

sound!(Cabin, "Wooden cabin", 71, {
    creaks: u8 = 43, "Wood creaks", AMOUNT;
    fire: u8 = 47, "Hearth", AMOUNT;
    weather: u8 = 52, "Weather outside", AMOUNT;
} [
    "By the fire" { fire: 84, weather: 16 },
    "In the rafters" { fire: 6, creaks: 83 },
    "Weathered boards" { creaks: 55, weather: 90, fire: 12 },
]);

sound!(Vinyl, "Vinyl", 66, {
    surface: u8 = 57, "Surface noise", AMOUNT;
    crackle: u8 = 50, "Crackle", AMOUNT;
    dust: u8 = 32, "Dust pops", AMOUNT;
    hum: u8 = 26, "Turntable hum", AMOUNT;
    speed: Speed = Speed::Lp, "Record speed (rpm)", Speed::CONTROL;
} [
    "Fresh pressing" { surface: 24, crackle: 10, dust: 4 },
    "Old single" { speed: Speed::Single, crackle: 72, dust: 54 },
    "Shellac" { speed: Speed::Shellac, surface: 78, crackle: 87, hum: 56 },
]);

sound!(Spaceship, "Spaceship", 69, {
    engine: u8 = 59, "Engine hum", AMOUNT;
    air: u8 = 46, "Ventilation", AMOUNT;
    machinery: u8 = 45, "Machinery", AMOUNT;
    pulses: u8 = 36, "Electronic pulses", AMOUNT;
} [
    "Bridge" { engine: 22, pulses: 87, air: 63, machinery: 19 },
    "Engine room" { engine: 88, machinery: 94, air: 21, pulses: 7 },
    "Sleep pod" { engine: 12, air: 88, machinery: 0, pulses: 0 },
]);
