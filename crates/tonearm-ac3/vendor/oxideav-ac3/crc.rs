//! AC-3 / E-AC-3 frame error-detection — CRC-16 (poly 0x8005).
//!
//! ATSC A/52:2018 §7.10.1 specifies a 16-bit CRC computed by a linear
//! feedback shift register over the generator polynomial
//! `x^16 + x^15 + x^2 + 1`, i.e. binary `1_1000_0000_0000_0101` (the
//! leading `1` is the implicit `x^16`, so the feedback mask is
//! `0x8005`). Two CRC fields appear in every AC-3 syncframe:
//!
//! * **`crc1`** — second 16-bit word, covers the first 5/8 of the
//!   syncframe (excluding the syncword). §5.4.1.2 + §7.10.1.
//! * **`crc2`** — last 16-bit word, covers the entire syncframe
//!   excluding the syncword. §5.4.5.2 + §7.10.1.
//!
//! E-AC-3 (Annex E) syncframes carry only `crc2`; the spec elides
//! `crc1` because the variable-length frame body removes the
//! 5/8-checkpoint utility (§E.1.2 / Table E1.2).
//!
//! Per §7.10.1 the spec's reference check is **residue-based**:
//! shift the post-syncword data through the LFSR (with the stored
//! CRC bytes included), and the register must read zero at the
//! end. Validated empirically against the FFmpeg-produced
//! `tests/fixtures/sine440_stereo.ac3` corpus — every syncframe
//! satisfies `residue([2..frame_end]) == 0` AND
//! `residue([2..crc1_end]) == 0`. The verifier below implements
//! that residue check.
//!
//! Our own AC-3 and E-AC-3 encoders emit both CRC words in the
//! spec's reference form: `crc1` is solved via
//! `ac3_crc_solve_prefix` (gauss-elimination over GF(2)) so the
//! LFSR reaches zero at the 5/8 boundary, and `crc2` is computed
//! in **augmented** form (`ac3_crc_update(0, body || [0, 0])`) so
//! the LFSR reaches zero at frame end. The augmented form follows
//! the standard CRC codeword property `data·x^16 + r(x) ≡ 0 mod
//! g(x)` — see encoder `emit_*_packet` for the placement.
//!
//! Both checks are bit-exact CRC-16 over poly 0x8005, MSB-first.

/// The CRC-16 LFSR feedback mask `1000_0000_0000_0101` (without the
/// implicit `x^16` term) — see §7.10.1.
pub(crate) const AC3_CRC_POLY: u16 = 0x8005;

/// Plain MSB-first CRC-16 over a byte slice using `AC3_CRC_POLY`.
///
/// The register is updated one bit at a time by shifting left and
/// XORing the feedback mask whenever the outgoing MSB is `1`. The
/// bit order of each byte is MSB-first to match the AC-3 bitstream
/// orientation (§5.3 transmission rule).
///
/// `init` lets callers chain partial updates — most call-sites use
/// `init = 0` so the LFSR starts cleared per §7.10.1.
pub(crate) fn ac3_crc_update(init: u16, data: &[u8]) -> u16 {
    let mut crc = init;
    let (words, tail) = data.as_chunks::<4>();
    for w in words {
        // Four register steps at once: the register's two bytes and
        // the first two message bytes each pass through the feedback
        // 4, 3 and 2 byte-steps deep (tabulated); the last two message
        // bytes are still inside the register, untouched.
        crc = CRC_STEP4[usize::from(crc >> 8)]
            ^ CRC_STEP3[usize::from(crc & 0xFF)]
            ^ CRC_STEP2[usize::from(w[0])]
            ^ CRC_STEP1[usize::from(w[1])]
            ^ (u16::from(w[2]) << 8)
            ^ u16::from(w[3]);
    }
    for &b in tail {
        crc = crc_step(crc) ^ u16::from(b);
    }
    crc
}

/// The register after one zero byte has been shifted through it:
/// the low byte moves up, the high byte leaves through the feedback.
const fn crc_step(crc: u16) -> u16 {
    CRC_STEP1[(crc >> 8) as usize] ^ (crc << 8)
}

/// `CRC_STEP1[h]`: the register `h << 8` after eight zero bits — what
/// a byte leaving the register feeds back into it.
const CRC_STEP1: [u16; 256] = {
    let mut table = [0u16; 256];
    let mut h = 0usize;
    while h < 256 {
        let mut reg = (h as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            let top = reg & 0x8000 != 0;
            reg <<= 1;
            if top {
                reg ^= AC3_CRC_POLY;
            }
            bit += 1;
        }
        table[h] = reg;
        h += 1;
    }
    table
};

/// `CRC_STEPn[h]`: the register `h << 8` after `n` zero bytes.
const fn crc_step_table(prev: &[u16; 256]) -> [u16; 256] {
    let mut table = [0u16; 256];
    let mut h = 0usize;
    while h < 256 {
        table[h] = crc_step(prev[h]);
        h += 1;
    }
    table
}
const CRC_STEP2: [u16; 256] = crc_step_table(&CRC_STEP1);
const CRC_STEP3: [u16; 256] = crc_step_table(&CRC_STEP2);
const CRC_STEP4: [u16; 256] = crc_step_table(&CRC_STEP3);

/// The §7.10.1 shift register one bit at a time — the definition the
/// tabulated [`ac3_crc_update`] is checked against.
#[cfg(test)]
fn ac3_crc_update_bitwise(init: u16, data: &[u8]) -> u16 {
    let mut crc: u32 = init as u32;
    for &b in data {
        for i in (0..8).rev() {
            let bit = ((b >> i) & 1) as u32;
            let top = (crc >> 15) & 1;
            crc = ((crc << 1) & 0xFFFF) | bit;
            if top != 0 {
                crc ^= AC3_CRC_POLY as u32;
            }
        }
    }
    crc as u16
}

/// Find a 16-bit value for the *first* 2 bytes of `region` such that
/// the running CRC of the entire region ends at zero. Used by the
/// encoder for `crc1`, where the CRC field sits at the *start* of
/// the covered area and must therefore be solved for rather than
/// derived from a trailing residue (§7.10.1 last paragraph: "crc1
/// is generated by encoders such that the CRC calculation will
/// produce zero at the 5/8 point in the syncframe").
///
/// Linear-algebra approach: the CRC is linear over GF(2), so we
/// build a 16×16 matrix whose columns are the CRC contributions of
/// each basis bit set in the first two bytes (vs. an all-zero
/// prefix), compute the residue of the region with the prefix
/// zeroed, then Gaussian-eliminate for the prefix bits that cancel
/// the residue.
///
/// The region must be at least 2 bytes (the 16-bit CRC field).
pub(crate) fn ac3_crc_solve_prefix(region: &[u8]) -> u16 {
    assert!(region.len() >= 2);
    // R = CRC(zeroed-prefix || rest-of-region).
    let mut zeroed = region.to_vec();
    zeroed[0] = 0;
    zeroed[1] = 0;
    let r = ac3_crc_update(0, &zeroed);

    // Build 16 columns of E: column i is CRC(prefix-has-bit-i-set, rest=0).
    // CRC over the zero-tail is 0, so each column reduces to the LFSR
    // state after a single one-bit perturbation of the 2-byte prefix.
    let mut cols = [0u16; 16];
    for i in 0..16 {
        let prefix_val: u16 = 1 << (15 - i); // bit i MSB-first in first 2 bytes
        let mut buf = vec![0u8; region.len()];
        buf[0] = (prefix_val >> 8) as u8;
        buf[1] = (prefix_val & 0xFF) as u8;
        cols[i] = ac3_crc_update(0, &buf);
    }
    // Solve cols * X = R over GF(2) for 16-bit X.
    gauss_gf2_16(&cols, r)
}

/// Solve `A · x = b` over GF(2) where `A` is a 16×16 matrix
/// represented as 16 column vectors (each a `u16` with bit `j` =
/// row `j`), and `b` and `x` are 16-bit vectors. The matrix is
/// expected to be invertible (it is, for AC-3 CRC-16 over any
/// region ≥ 2 bytes).
///
/// Post-solve, the column index `i` in `x` maps to prefix bit
/// `15 - i` (MSB-first), because `ac3_crc_solve_prefix` builds
/// column `i` from `prefix_val = 1 << (15 - i)`. The returned
/// `u16` is the reassembled prefix word.
fn gauss_gf2_16(cols: &[u16; 16], b: u16) -> u16 {
    // Build an augmented matrix as rows: each row is 17 bits (16 cols + 1 b).
    let mut rows = [0u32; 16];
    for row in 0..16 {
        let bit = 1u16 << row;
        let mut r = 0u32;
        for c in 0..16 {
            if cols[c] & bit != 0 {
                r |= 1 << c;
            }
        }
        if b & bit != 0 {
            r |= 1 << 16;
        }
        rows[row] = r;
    }
    // Forward elimination.
    for col in 0..16 {
        let mut pivot = None;
        for r in col..16 {
            if rows[r] & (1 << col) != 0 {
                pivot = Some(r);
                break;
            }
        }
        let pivot = match pivot {
            Some(p) => p,
            None => continue, // singular column, leave as-is
        };
        rows.swap(col, pivot);
        for r in 0..16 {
            if r != col && rows[r] & (1 << col) != 0 {
                rows[r] ^= rows[col];
            }
        }
    }
    // Read x from the augment column (LSB-first across columns).
    let mut x = 0u16;
    for r in 0..16 {
        if rows[r] & (1 << 16) != 0 {
            x |= 1 << r;
        }
    }
    // Re-order from column-index space to prefix-bit space (MSB-first).
    let mut prefix = 0u16;
    for i in 0..16 {
        if x & (1 << i) != 0 {
            prefix |= 1 << (15 - i);
        }
    }
    prefix
}
