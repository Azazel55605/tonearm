//! Interleaved Android PCM comes directly from the engine's sign-extended samples.

use tonearm_engine::Samples;

pub fn pack(bytes: &mut Vec<i8>, bits: u8, container: u8, samples: Samples<'_>) {
    bytes.clear();
    match samples {
        Samples::Int(values) => {
            let width = usize::from(container / 8);
            let padding = container - bits;
            bytes.reserve(values.len() * width);
            for value in values {
                bytes.extend_from_slice(
                    &(value << padding)
                        .to_le_bytes()
                        .map(|b| i8::from_ne_bytes([b]))[..width],
                );
            }
        }
        Samples::Float(values) => {
            bytes.reserve(values.len() * 4);
            for value in values {
                bytes.extend_from_slice(&value.to_le_bytes().map(|b| i8::from_ne_bytes([b])));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_samples_keep_every_significant_bit() {
        let mut bytes = vec![];
        for (bits, container) in [
            (8, 16),
            (16, 16),
            (16, 24),
            (20, 24),
            (24, 24),
            (24, 32),
            (32, 32),
        ] {
            let samples = tonearm_engine::testing::signal(4096, 2, bits, 7);
            pack(&mut bytes, bits, container, Samples::Int(&samples));
            let unsigned: Vec<u8> = bytes.iter().map(|b| b.to_ne_bytes()[0]).collect();
            let decoded: Vec<_> = unsigned
                .chunks_exact(usize::from(container / 8))
                .map(|b| {
                    let mut value = [if b[b.len() - 1] & 0x80 == 0 { 0 } else { 0xff }; 4];
                    value[..b.len()].copy_from_slice(b);
                    i32::from_le_bytes(value) >> (container - bits)
                })
                .collect();
            assert_eq!(decoded, samples);
        }
        pack(
            &mut bytes,
            32,
            32,
            Samples::Float(&[-1.0, -0.0, 0.125, 1.0]),
        );
        assert_eq!(
            bytes.iter().map(|b| b.to_ne_bytes()[0]).collect::<Vec<_>>(),
            [-1.0_f32, -0.0, 0.125, 1.0].map(f32::to_le_bytes).concat()
        );
    }
}
