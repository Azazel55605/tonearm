/// Maximum fbw channels (3/2 mode).
pub const MAX_FBW: usize = 5;
/// Total channel slots: fbw (5) + coupling pseudo-channel (1) + lfe (1) = 7.
pub const MAX_CHANNELS: usize = 7;
/// Number of transform coefficients per block.
pub const N_COEFFS: usize = 256;
/// Audio blocks per syncframe.
pub const BLOCKS_PER_FRAME: usize = 6;
/// New samples per block per channel after overlap-add.
pub const SAMPLES_PER_BLOCK: usize = 256;
/// Number of rematrix bands (Table 5.15).
//
// reason: the two `4` arms are spec-faithful — Table 5.15 lists nrematbnd=4
// for both "coupling not in use" and "cplbegf > 2". Collapsing them would
// obscure the table structure for future audits.
#[allow(clippy::if_same_then_else)]
pub(crate) fn remat_band_count(cplinu: bool, cplbegf: u8) -> usize {
    if !cplinu {
        4
    } else if cplbegf > 2 {
        4
    } else if cplbegf > 0 {
        3
    } else {
        2
    }
}
