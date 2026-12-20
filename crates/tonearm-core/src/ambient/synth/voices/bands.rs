//! Seekable noise bands shared by natural and everyday sounds.
use super::noise;

/// Short noisy details, such as a wing beat or contact between leaves.
pub(super) fn noise_band(key: u64, rate: f64) -> impl FnMut(f64) -> f64 {
    spline(rate, move |index| {
        let base = key.wrapping_add(index);
        let knots: [f64; 5] = std::array::from_fn(|i| noise(base.wrapping_add(i as u64)));
        std::array::from_fn(|i| knots[i + 1] - knots[i])
    })
}

/// For exposed, sustained sounds the changing variance between random
/// knots can be audible as a buzz at the knot rate. Excite the band at
/// ten times its centre frequency and smooth *before* interpolation.
pub(super) fn pressure_band(key: u64, centre: f64) -> impl FnMut(f64) -> f64 {
    // First difference of the order-eight binomial filter. Antisymmetric
    // taps remove DC. The scale matches the RMS of the other noise bands.
    let seed = key.wrapping_mul(0x632b_e59b_d9b4_e019);
    spline(10. * centre, move |index| {
        let base = seed.wrapping_add(index);
        let x: [f64; 13] = std::array::from_fn(|i| noise(base.wrapping_add(i as u64)));
        std::array::from_fn(|i| {
            ((x[i + 9] - x[i])
                + 7. * (x[i + 8] - x[i + 1])
                + 20. * (x[i + 7] - x[i + 2])
                + 28. * (x[i + 6] - x[i + 3])
                + 14. * (x[i + 5] - x[i + 4]))
                / 80.
        })
    })
}

/// Cache one cubic B-spline segment. Deriving its knots from absolute
/// indices also reconstructs the filter history after any range seek.
fn spline(rate: f64, knots: impl Fn(u64) -> [f64; 4]) -> impl FnMut(f64) -> f64 {
    let mut last = u64::MAX;
    let mut coefficients = [0.; 4];
    move |time| {
        let position = time * rate;
        let index = position as u64;
        if index != last {
            last = index;
            let [w, x, y, z] = knots(index);
            coefficients = [
                w + 4. * x + y,
                3. * (y - w),
                3. * (w - 2. * x + y),
                z - w + 3. * (x - y),
            ];
        }
        let [a, b, c, d] = coefficients;
        let fraction = position.fract();
        (a + fraction * (b + fraction * (c + fraction * d))) / 6.
    }
}

#[test]
fn pressure_brightness_stays_even_across_interpolation_phases() {
    // Measure brightness at 16 phases of the noise clock. With unsmoothed
    // knots the signal gets brighter at the same point in every interval.
    let mut band = pressure_band(0x71a1, 50.);
    let mut energy = [0.; 16];
    let mut last = band(0.);
    for interval in 0..4096 {
        for (phase, power) in energy.iter_mut().enumerate() {
            let t = (f64::from(interval) + (phase + 1) as f64 / 16.) / 500.;
            let sample = band(t);
            *power += (sample - last).powi(2);
            last = sample;
        }
    }
    let mean = energy.iter().sum::<f64>() / 16.;
    assert!(energy.iter().all(|e| (e - mean).abs() < 0.06 * mean));
}
