//! Signed mono Linear16 at the session rate. The core validates frame sizes.
use sona_core::SAMPLE_RATE;

/// Half a second of silence, two bytes per sample.
pub(super) const PADDING: usize = SAMPLE_RATE;

pub(super) fn encode(samples: Vec<i16>) -> Vec<u8> {
    samples.into_iter().flat_map(i16::to_le_bytes).collect()
}
