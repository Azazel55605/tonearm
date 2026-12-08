//! Test signals and exact encoders for golden tests.
//!
//! The FLAC writer stores samples in verbatim subframes: valid FLAC that any
//! decoder must reproduce exactly, without needing an encoder dependency.
//! Tests that need real LPC-compressed FLAC or ALAC use the `flac` and
//! `ffmpeg` tools when they are installed.

use std::path::Path;

/// A deterministic test signal: noise across the full range of `bits`,
/// with the extreme values and zero crossings in the first frames.
///
/// # Panics
/// Panics if `bits` is not between 8 and 32.
#[must_use]
pub fn signal(frames: usize, channels: usize, bits: u8, seed: u32) -> Vec<i32> {
    assert!((8..=32).contains(&bits), "bits must be 8–32");
    let max = if bits == 32 {
        i64::from(i32::MAX)
    } else {
        (1i64 << (bits - 1)) - 1
    };
    let min = -max - 1;
    let mut state = u64::from(seed) | 1;
    let mut out = Vec::with_capacity(frames * channels);
    for i in 0..frames * channels {
        let v = match i {
            0 => max,
            1 => min,
            2 => 0,
            3 => -1,
            _ => {
                // xorshift64*
                state ^= state >> 12;
                state ^= state << 25;
                state ^= state >> 27;
                let r = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
                // Spread over the full range of `bits`.
                let span = u64::try_from(max - min + 1).unwrap_or(u64::MAX);
                min + i64::try_from(r % span).unwrap_or(0)
            }
        };
        out.push(i32::try_from(v).expect("in range"));
    }
    out
}

/// Writes interleaved integer samples as a PCM WAV file.
///
/// # Panics
/// Panics on I/O errors or a bit depth other than 16, 24 or 32.
pub fn write_wav(path: &Path, sample_rate: u32, bits: u8, channels: u16, samples: &[i32]) {
    assert!(matches!(bits, 16 | 24 | 32), "16, 24 or 32 bits");
    let bytes = usize::from(bits / 8);
    let block_align = channels * u16::from(bits / 8);
    let data_len = u32::try_from(samples.len() * bytes).expect("fits in a WAV");
    let mut out = Vec::with_capacity(44 + samples.len() * bytes);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&u16::from(bits).to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes()[..bytes]);
    }
    std::fs::write(path, out).expect("write WAV");
}

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            acc: 0,
            n: 0,
        }
    }

    /// Appends the low `count` bits of `value`, most significant first.
    fn put(&mut self, value: u64, count: u32) {
        for i in (0..count).rev() {
            self.acc = (self.acc << 1) | ((value >> i) & 1);
            self.n += 1;
            if self.n == 8 {
                self.out.push(u8::try_from(self.acc & 0xFF).expect("byte"));
                self.acc = 0;
                self.n = 0;
            }
        }
    }

    fn align(&mut self) {
        while self.n != 0 {
            self.put(0, 1);
        }
    }
}

fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// FLAC's UTF-8-like coding of the frame number.
fn utf8_number(n: u32) -> Vec<u8> {
    let c = char::from_u32(n).expect("frame numbers in tests stay small");
    let mut buf = [0u8; 4];
    c.encode_utf8(&mut buf).as_bytes().to_vec()
}

/// Writes interleaved integer samples as FLAC with verbatim subframes.
///
/// # Panics
/// Panics on I/O errors, more than 8 channels, or an unsupported bit depth.
pub fn write_flac(path: &Path, sample_rate: u32, bits: u8, channels: u16, samples: &[i32]) {
    const BLOCK: usize = 4096;
    assert!((1..=8).contains(&channels), "1–8 channels");
    let size_code: u64 = match bits {
        8 => 0b001,
        12 => 0b010,
        16 => 0b100,
        20 => 0b101,
        24 => 0b110,
        32 => 0b111,
        _ => panic!("unsupported bit depth {bits}"),
    };
    let ch = usize::from(channels);
    let frames = samples.len() / ch;

    let mut out = b"fLaC".to_vec();
    // STREAMINFO, the only (and so last) metadata block.
    let mut si = Bits::new();
    si.put(BLOCK as u64, 16);
    si.put(BLOCK as u64, 16);
    si.put(0, 24);
    si.put(0, 24);
    si.put(u64::from(sample_rate), 20);
    si.put(u64::from(channels - 1), 3);
    si.put(u64::from(bits - 1), 5);
    si.put(frames as u64, 36);
    si.put(0, 64);
    si.put(0, 64); // MD5 unknown
    out.push(0x80);
    out.extend_from_slice(&u32::try_from(si.out.len()).expect("len").to_be_bytes()[1..]);
    out.extend_from_slice(&si.out);

    for (index, chunk) in samples.chunks(BLOCK * ch).enumerate() {
        let n = chunk.len() / ch;
        let mut f = Bits::new();
        f.put(0b1111_1111_1111_1000, 16); // sync, fixed block size
        f.put(0b0111, 4); // block size: 16 bits at the end of the header
        f.put(0b0000, 4); // sample rate from STREAMINFO
        f.put(u64::from(channels - 1), 4); // independent channels
        f.put(size_code, 3);
        f.put(0, 1);
        for b in utf8_number(u32::try_from(index).expect("frame number")) {
            f.put(u64::from(b), 8);
        }
        f.put((n - 1) as u64, 16);
        let header_crc = crc8(&f.out);
        f.put(u64::from(header_crc), 8);
        for c in 0..ch {
            f.put(0b0000_0010, 8); // VERBATIM, no wasted bits
            for frame in 0..n {
                let s = chunk[frame * ch + c];
                let mask = if bits == 32 {
                    u64::from(u32::MAX)
                } else {
                    (1u64 << bits) - 1
                };
                #[allow(clippy::cast_sign_loss)]
                let raw = (i64::from(s) as u64) & mask;
                f.put(raw, u32::from(bits));
            }
        }
        f.align();
        let crc = crc16(&f.out);
        f.put(u64::from(crc), 16);
        out.extend_from_slice(&f.out);
    }
    std::fs::write(path, out).expect("write FLAC");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_covers_the_range() {
        let s = signal(1000, 2, 24, 7);
        assert_eq!(s[..4], [(1 << 23) - 1, -(1 << 23), 0, -1]);
        assert!(s.iter().all(|v| (-(1 << 23)..(1 << 23)).contains(v)));
        assert_eq!(s, signal(1000, 2, 24, 7), "deterministic");
    }

    #[test]
    fn crcs_match_known_values() {
        // Check values for "123456789".
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }
}
