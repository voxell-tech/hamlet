//! Loudness of the microphone for a level display: RMS to dB to 0..1,
//! smoothed with a fast attack and a slower release.

/// Milliseconds between reports.
pub const EVERY_MS: u64 = 33;
/// Smoothing per report, rising and falling.
const ATTACK: f32 = 0.6;
const RELEASE: f32 = 0.15;

/// RMS to 0..1: -60 dBFS and below is 0, 0 dBFS is 1.
pub fn perceptual(rms: f32) -> f32 {
    if rms <= 0.0 {
        return 0.0;
    }
    ((20.0 * rms.log10() + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// Sums the squares of the samples between reports.
#[derive(Default)]
pub struct Meter {
    sum_squares: f64,
    samples: u64,
    level: f32,
}

impl Meter {
    pub fn add(&mut self, block: &[f32]) {
        self.sum_squares += block
            .iter()
            .map(|s| (*s as f64) * (*s as f64))
            .sum::<f64>();
        self.samples += block.len() as u64;
    }

    /// The smoothed level of the samples since the last report; with
    /// none, it falls as for silence.
    pub fn report(&mut self) -> f32 {
        let rms = if self.samples == 0 {
            0.0
        } else {
            (self.sum_squares / self.samples as f64).sqrt() as f32
        };
        self.sum_squares = 0.0;
        self.samples = 0;
        let x = perceptual(rms);
        let k = if x > self.level { ATTACK } else { RELEASE };
        self.level += k * (x - self.level);
        if self.level < 1e-3 {
            self.level = 0.0;
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decibels_map_to_zero_one() {
        assert_eq!(perceptual(0.0), 0.0);
        assert_eq!(perceptual(1.0), 1.0);
        assert!((perceptual(0.0316) - 0.5).abs() < 0.01);
    }

    #[test]
    fn rises_fast_and_falls_slower() {
        let mut meter = Meter::default();
        meter.add(&[0.1; 100]);
        let up = meter.report();
        assert!(up > 0.6 * perceptual(0.1) - 1e-6);
        let down = meter.report();
        assert!(down > up * 0.8 && down < up);
        for _ in 0..100 {
            meter.report();
        }
        assert_eq!(meter.report(), 0.0);
    }
}
