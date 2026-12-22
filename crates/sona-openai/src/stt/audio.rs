//! 16 kHz session audio to the 24 kHz PCM16 the Realtime API expects.

/// Linear interpolation, two samples in, three out. Keeps its state across frames,
/// so frame boundaries leave no trace in the output.
#[derive(Default)]
pub(super) struct Resampler {
    last: Option<i16>,
    odd: bool,
}

impl Resampler {
    pub(super) fn encode(&mut self, samples: &[i16]) -> Vec<u8> {
        let mut out = Vec::with_capacity(samples.len() * 3 + 4);
        for &next in samples {
            if let Some(last) = self.last.replace(next) {
                let (a, step) = (i32::from(last), i32::from(next) - i32::from(last));
                let mut put = |v: i32| out.extend_from_slice(&(v as i16).to_le_bytes());
                if self.odd {
                    put(a + step / 3);
                } else {
                    put(a);
                    put(a + step * 2 / 3);
                }
                self.odd = !self.odd;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(bytes: Vec<u8>) -> Vec<i16> {
        bytes
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect()
    }

    #[test]
    fn interpolates_at_three_halves_the_rate() {
        let out = samples(Resampler::default().encode(&[0, 300, 600, 900, 1200]));
        assert_eq!(out, [0, 200, 400, 600, 800, 1000]);
        let extremes = samples(Resampler::default().encode(&[i16::MIN, i16::MAX, i16::MIN]));
        assert_eq!(extremes, [-32768, 10922, 10922]);
    }

    #[test]
    fn frame_boundaries_leave_no_trace() {
        let input: Vec<i16> = (0..1000).map(|n| (n * 7919 % 20011) as i16).collect();
        let whole = Resampler::default().encode(&input);
        for size in [1, 7, 320] {
            let mut resampler = Resampler::default();
            let parts: Vec<u8> = input
                .chunks(size)
                .flat_map(|c| resampler.encode(c))
                .collect();
            assert_eq!(parts, whole);
        }
    }
}
