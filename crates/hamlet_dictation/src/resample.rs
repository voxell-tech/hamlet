//! Sample-rate conversion by a windowed sinc (Blackman, 16 taps each
//! side at the lower rate), low-passed a little under the lower of
//! the two Nyquists so downsampling does not alias. The kernel is
//! tabled at 512 fractional offsets.

use std::f64::consts::PI;

/// Fractional offsets the kernel is tabled at.
const PHASES: usize = 512;
/// Taps on each side of the centre, at the lower of the two rates.
const TAPS: f64 = 16.0;

/// A resampler fed block by block. The output lags its input by the
/// kernel's reach; [`resample`] pads for it.
pub struct Resampler {
    /// Input samples per output sample.
    step: f64,
    /// Where the next output sample falls, in input samples from
    /// `src[0]`.
    pos: f64,
    /// Input samples still in the kernel's reach.
    src: Vec<f32>,
    /// Taps on each side of the centre, in input samples.
    half: usize,
    /// The kernel at `PHASES + 1` offsets, `2 * half` weights each
    /// for the input samples `floor(x) - half + 1 ..= floor(x) +
    /// half`, normalized to sum to one.
    table: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = from as f64 / to.max(1) as f64;
        // At the same rate the kernel lands on whole samples and they
        // pass as they are.
        let cut = if (step - 1.0).abs() < 1e-12 {
            1.0
        } else {
            (1.0 / step).min(1.0) * 0.94
        };
        let half = (TAPS / cut).ceil() as usize;
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * half);
        for phase in 0..=PHASES {
            let fraction = phase as f64 / PHASES as f64;
            let weights = (0..2 * half)
                .map(|k| {
                    let distance =
                        fraction - (k as f64 - half as f64 + 1.0);
                    sinc(distance * cut)
                        * blackman(distance / half as f64)
                })
                .collect::<Vec<_>>();
            let sum = weights.iter().sum::<f64>();
            table.extend(weights.iter().map(|w| (w / sum) as f32));
        }
        // Silence before the first sample, so the kernel has a past.
        Resampler {
            step,
            pos: half as f64,
            src: vec![0.0; half],
            half,
            table,
        }
    }

    /// Appends the resampled `input` to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        self.src.extend_from_slice(input);
        let taps = 2 * self.half;
        while (self.pos.floor() as usize) + self.half < self.src.len()
        {
            let whole = self.pos.floor();
            let phase =
                ((self.pos - whole) * PHASES as f64).round() as usize;
            let weights =
                &self.table[phase * taps..(phase + 1) * taps];
            let first = whole as usize + 1 - self.half;
            out.push(
                self.src[first..first + taps]
                    .iter()
                    .zip(weights)
                    .map(|(s, w)| s * w)
                    .sum(),
            );
            self.pos += self.step;
        }
        let passed = ((self.pos.floor() as usize + 1)
            .saturating_sub(self.half))
        .min(self.src.len());
        self.src.drain(..passed);
        self.pos -= passed as f64;
    }
}

/// A whole clip at another rate, with the same duration.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    let mut resampler = Resampler::new(from, to);
    let mut out = vec![];
    resampler.process(input, &mut out);
    // The kernel's reach past the end.
    resampler.process(&vec![0.0; resampler.half + 1], &mut out);
    out.truncate(
        (input.len() as f64 * to as f64 / from as f64).round()
            as usize,
    );
    out
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-9 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Blackman, over -1..1.
fn blackman(t: f64) -> f64 {
    if t.abs() >= 1.0 {
        return 0.0;
    }
    let u = (t + 1.0) / 2.0;
    0.42 - 0.5 * (2.0 * PI * u).cos() + 0.08 * (4.0 * PI * u).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, rate: u32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                (2.0 * PI * hz * i as f64 / rate as f64).sin() as f32
                    * 0.5
            })
            .collect()
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|s| (*s as f64).powi(2)).sum::<f64>()
            / x.len() as f64)
            .sqrt()
    }

    fn error_rms(got: &[f32], want: &[f32]) -> f64 {
        let diff = got
            .iter()
            .zip(want)
            .map(|(a, b)| a - b)
            .collect::<Vec<_>>();
        rms(&diff)
    }

    #[test]
    fn length_and_identity() {
        assert_eq!(
            resample(&[0.0; 2400], 24_000, 16_000).len(),
            1600
        );
        assert_eq!(
            resample(&[0.0; 1600], 16_000, 48_000).len(),
            4800
        );
        assert_eq!(
            resample(&[0.0; 4410], 44_100, 16_000).len(),
            1600
        );
        let x = tone(440.0, 24_000, 100);
        assert_eq!(resample(&x, 24_000, 24_000), x);
    }

    #[test]
    fn keeps_a_tone_in_band() {
        for rate in [48_000, 44_100, 24_000] {
            let x = tone(1000.0, rate, rate as usize);
            let y = resample(&x, rate, 16_000);
            let want = tone(1000.0, 16_000, 16_000);
            let (got, want) = (&y[1000..15_000], &want[1000..15_000]);
            assert!(error_rms(got, want) < 0.01, "{rate} Hz");
        }
    }

    #[test]
    fn removes_what_would_alias() {
        // 10 kHz cannot exist at 16 kHz; it must not fold back to 6
        // kHz.
        let x = tone(10_000.0, 24_000, 24_000);
        let y = resample(&x, 24_000, 16_000);
        assert!(rms(&y[1000..15_000]) < 0.01);
    }

    #[test]
    fn upsamples_cleanly() {
        let x = tone(440.0, 16_000, 16_000);
        let y = resample(&x, 16_000, 48_000);
        let want = tone(440.0, 48_000, 48_000);
        assert!(
            error_rms(&y[3000..45_000], &want[3000..45_000]) < 0.01
        );
    }

    #[test]
    fn blocks_give_the_same_samples_as_a_whole_clip() {
        let x = tone(700.0, 44_100, 20_000);
        let whole = {
            let mut r = Resampler::new(44_100, 16_000);
            let mut out = vec![];
            r.process(&x, &mut out);
            out
        };
        let mut r = Resampler::new(44_100, 16_000);
        let mut blocks = vec![];
        for block in x.chunks(441) {
            r.process(block, &mut blocks);
        }
        assert_eq!(blocks, whole);
    }
}
