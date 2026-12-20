//! AC-3 forward transforms. Fold the windowed samples into one DCT-IV
//! (two for switched blocks) and compute each with a half-length FFT.
//! The direct 512x256 dot products miss real-time on 32-bit Android TV.
use rustfft::{Fft, FftDirection, algorithm::Radix4, num_complex::Complex32};
use std::sync::OnceLock;

// N complex bins cover 2N real DCT-IV coefficients. The phase of the
// even/even term is 2πpk/N + π(p + k + 1/4)/(2N). Split the extra phase
// equally before and after the FFT. The odd coefficients emerge reversed.
struct Dct<const N: usize> {
    fft: Radix4<f32>,
    rotation: [Complex32; N],
}

impl<const N: usize> Dct<N> {
    fn new() -> Self {
        let step =
            -std::f32::consts::PI / f32::from(u16::try_from(2 * N).expect("AC-3 transform size"));
        Self {
            fft: Radix4::new(N, FftDirection::Forward),
            rotation: std::array::from_fn(|p| {
                Complex32::from_polar(
                    1.0,
                    step * (f32::from(u16::try_from(p).expect("AC-3 bin")) + 0.125),
                )
            }),
        }
    }

    fn forward(&self, fold: impl Fn(usize) -> f32, out: &mut [f32], stride: usize) {
        let mut data: [Complex32; N] = std::array::from_fn(|p| {
            Complex32::new(fold(2 * p), fold(2 * N - 1 - 2 * p)) * self.rotation[p]
        });
        self.fft
            .process_with_scratch(&mut data, &mut [Complex32::default(); N]);
        let scale = -1.0 / f32::from(u16::try_from(2 * N).expect("AC-3 transform size"));
        for (k, (bin, phase)) in data.iter().zip(&self.rotation).enumerate() {
            let v = bin * phase;
            out[stride * (2 * k)] = scale * v.re;
            out[stride * (2 * N - 1 - 2 * k)] = -scale * v.im;
        }
    }
}

pub fn mdct_512(input: &[f32; 512], output: &mut [f32; 256]) {
    static LONG: OnceLock<Dct<128>> = OnceLock::new();
    LONG.get_or_init(Dct::new).forward(
        |i| {
            if i < 128 {
                -input[383 - i] - input[384 + i]
            } else {
                input[i - 128] - input[383 - i]
            }
        },
        output,
        1,
    );
}

// AC-3 short blocks have different phase offsets (α = -1 and +1).
// Interleave their coefficients instead of concatenating them.
pub fn mdct_256_pair(input: &[f32; 512], output: &mut [f32; 256]) {
    static SHORT: OnceLock<Dct<64>> = OnceLock::new();
    let dct = SHORT.get_or_init(Dct::new);
    dct.forward(|i| input[i] - input[255 - i], output, 2);
    dct.forward(|i| -input[383 - i] - input[384 + i], &mut output[1..], 2);
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compare against the direct cosine sum, independent of the FFT and folding.
    fn reference(input: &[f32], bin: usize, alpha: f64) -> f64 {
        let n = f64::from(u16::try_from(input.len()).unwrap());
        let k = f64::from(u16::try_from(bin).unwrap());
        let frequency = (2.0 * k + 1.0) * std::f64::consts::PI / (2.0 * n);
        let mut sum = 0.0;
        for (i, &x) in input.iter().enumerate() {
            let time = 2.0 * f64::from(u16::try_from(i).unwrap()) + 1.0 + n * (1.0 + alpha) / 2.0;
            sum += f64::from(x) * (time * frequency).cos();
        }
        -2.0 * sum / n
    }

    #[test]
    fn both_block_sizes_match_the_ac3_definition() {
        let mut seed = 12345_u32;
        let signal = std::array::from_fn(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from((seed >> 16) as u16) / 32768.0 - 1.0
        });
        let mut long = [0.0; 256];
        let mut short = [0.0; 256];
        mdct_512(&signal, &mut long);
        mdct_256_pair(&signal, &mut short);
        for k in 0..256 {
            let second = k % 2 == 1;
            let (half, alpha) = if second {
                (&signal[256..], 1.0)
            } else {
                (&signal[..256], -1.0)
            };
            assert!((f64::from(long[k]) - reference(&signal, k, 0.0)).abs() < 1e-6);
            assert!((f64::from(short[k]) - reference(half, k / 2, alpha)).abs() < 1e-6);
        }
    }
}
