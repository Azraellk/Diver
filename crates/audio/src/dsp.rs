//! Signal processing: sample-rate conversion, the 10-band EQ and a soft limiter.

use std::f64::consts::PI;

pub type Frame = [f32; 2];

pub const BANDS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

const PHASES: usize = 256;

/// Windowed-sinc resampler. It adds no delay, so songs still join exactly.
pub struct Resampler {
    /// Input frames per output frame.
    step: f64,
    half: usize,
    /// `PHASES + 1` rows of `2 * half` filter weights.
    table: Vec<f32>,
    input: Vec<Frame>,
    pos: f64,
    end: Option<f64>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let step = f64::from(from.max(1)) / f64::from(to.max(1));
        // When lowering the rate, remove what the new rate can't represent.
        let ratio = (1.0 / step).min(1.0);
        let cutoff = 0.95 * ratio;
        let half = (32.0 / ratio).ceil() as usize;
        let mut table = Vec::with_capacity((PHASES + 1) * half * 2);
        for phase in 0..=PHASES {
            let frac = phase as f64 / PHASES as f64;
            let row: Vec<f64> = (0..half * 2)
                .map(|i| {
                    let x = i as f64 - (half as f64 - 1.0) - frac;
                    let y = PI * cutoff * x;
                    let sinc = if y.abs() < 1e-9 { 1.0 } else { y.sin() / y };
                    let w = (x / half as f64).clamp(-1.0, 1.0);
                    sinc * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|v| (v / sum) as f32));
        }
        Resampler {
            step,
            half,
            table,
            input: vec![[0.0; 2]; half],
            pos: half as f64,
            end: None,
        }
    }

    pub fn push(&mut self, frames: &[Frame]) {
        self.input.extend_from_slice(frames);
    }

    /// Marks the end of the song so its last few milliseconds come out too.
    pub fn finish(&mut self) {
        if self.end.is_none() {
            self.end = Some(self.input.len() as f64);
            let padded = self.input.len() + self.half + 1;
            self.input.resize(padded, [0.0; 2]);
        }
    }

    pub fn pull(&mut self, out: &mut impl Extend<Frame>) {
        let width = self.half * 2;
        while self.end.is_none_or(|e| self.pos < e - 1e-6) {
            let index = self.pos as usize;
            let first = index + 1 - self.half;
            let Some(window) = self.input.get(first..first + width) else {
                break;
            };
            let phase = (self.pos - index as f64) * PHASES as f64;
            let row = (phase as usize).min(PHASES - 1);
            let mix = (phase - row as f64) as f32;
            let (a, b) = (row * width, (row + 1) * width);
            let (Some(ra), Some(rb)) = (self.table.get(a..b), self.table.get(b..b + width)) else {
                break;
            };
            let mut sum = [0.0f32; 2];
            for ((s, wa), wb) in window.iter().zip(ra).zip(rb) {
                let w = wa + (wb - wa) * mix;
                sum[0] += s[0] * w;
                sum[1] += s[1] * w;
            }
            out.extend([sum]);
            self.pos += self.step;
        }
        // Drop input that no later output needs.
        let keep_from = (self.pos as usize).saturating_sub(self.half);
        if keep_from > 8192 {
            let cut = keep_from.min(self.input.len());
            self.input.drain(..cut);
            self.pos -= cut as f64;
            self.end = self.end.map(|e| e - cut as f64);
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Band {
    /// b0, b1, b2, a1, a2
    c: [f32; 5],
    z: [[f32; 2]; 2],
}

/// Ten peaking filters, one octave apart.
pub struct Equalizer {
    rate: f32,
    on: bool,
    preamp: f32,
    bands: [Band; 10],
}

impl Equalizer {
    pub fn new(rate: u32) -> Self {
        Equalizer {
            rate: rate as f32,
            on: false,
            preamp: 1.0,
            bands: [Band::default(); 10],
        }
    }

    /// Sets band gains in decibels.
    pub fn set(&mut self, on: bool, gains: &[f32; 10]) {
        let was_on = self.on;
        self.on = on && gains.iter().any(|g| g.abs() > 0.05);
        // Lower everything by the largest boost, so boosting can't distort.
        let boost = gains.iter().fold(0.0f32, |m, g| m.max(*g)).min(12.0);
        self.preamp = 10f32.powf(-boost / 20.0);
        for ((band, gain), freq) in self.bands.iter_mut().zip(gains).zip(BANDS) {
            band.c = if freq < self.rate * 0.45 {
                let a = 10f32.powf(gain.clamp(-12.0, 12.0) / 40.0);
                let w = 2.0 * std::f32::consts::PI * freq / self.rate;
                let alpha = w.sin() / (2.0 * std::f32::consts::SQRT_2);
                let a0 = 1.0 + alpha / a;
                [
                    (1.0 + alpha * a) / a0,
                    -2.0 * w.cos() / a0,
                    (1.0 - alpha * a) / a0,
                    -2.0 * w.cos() / a0,
                    (1.0 - alpha / a) / a0,
                ]
            } else {
                [1.0, 0.0, 0.0, 0.0, 0.0]
            };
            if !was_on {
                band.z = Default::default();
            }
        }
    }

    pub fn process(&mut self, frames: &mut [Frame]) {
        if !self.on {
            return;
        }
        for frame in frames {
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * self.preamp;
                for band in &mut self.bands {
                    let [b0, b1, b2, a1, a2] = band.c;
                    let Some(z) = band.z.get_mut(ch) else { break };
                    let y = b0 * x + z[0];
                    z[0] = b1 * x - a1 * y + z[1];
                    z[1] = b2 * x - a2 * y;
                    x = y;
                }
                *sample = x;
            }
        }
    }
}

/// Leaves normal levels untouched and rounds off anything that would clip.
pub fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.95;
    let level = x.abs();
    if level <= KNEE {
        x
    } else if level.is_finite() {
        x.signum() * (KNEE + (1.0 - KNEE) * ((level - KNEE) / (1.0 - KNEE)).tanh())
    } else {
        0.0
    }
}

/// Follows how strong the bass is, from 0 to 1. Cheap enough for the callback.
pub struct BassMeter {
    smoothing: f32,
    release: f32,
    low: [f32; 2],
    level: f32,
    /// The song's recent loudest bass, so quiet songs show their beat too.
    loudest: f32,
    forget: f32,
}

impl BassMeter {
    pub fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        BassMeter {
            smoothing: 1.0 - (-2.0 * std::f32::consts::PI * 120.0 / rate).exp(),
            release: (-1.0 / (0.18 * rate)).exp(),
            low: [0.0; 2],
            level: 0.0,
            loudest: 0.0,
            forget: (-1.0 / (6.0 * rate)).exp(),
        }
    }

    pub fn push(&mut self, mono: f32) {
        // Two gentle low-pass filters in a row leave mostly bass.
        self.low[0] += (mono - self.low[0]) * self.smoothing;
        self.low[1] += (self.low[0] - self.low[1]) * self.smoothing;
        self.level = (self.level * self.release).max(self.low[1].abs());
        self.loudest = (self.loudest * self.forget).max(self.level);
    }

    pub fn level(&self) -> f32 {
        // The minimum keeps faint rumble from counting as bass.
        (self.level / self.loudest.max(0.03)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32, rate: u32, n: usize) -> Vec<Frame> {
        (0..n)
            .map(|i| {
                let t = i as f64 / f64::from(rate);
                [(2.0 * PI * f64::from(freq) * t).sin() as f32 * 0.5; 2]
            })
            .collect()
    }

    fn rms(frames: &[Frame]) -> f32 {
        (frames.iter().map(|f| f[0] * f[0]).sum::<f32>() / frames.len() as f32).sqrt()
    }

    #[test]
    fn resampling_keeps_length_pitch_and_level() {
        for (from, to) in [(44100, 48000), (96000, 48000), (22050, 44100)] {
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            for part in sine(1000.0, from, from as usize).chunks(1000) {
                r.push(part);
                r.pull(&mut out);
            }
            r.finish();
            r.pull(&mut out);
            assert!(out.len().abs_diff(to as usize) <= 1, "{from}->{to}: {}", out.len());
            let ideal = sine(1000.0, to, out.len());
            for i in 500..out.len() - 500 {
                assert!((out[i][0] - ideal[i][0]).abs() < 0.002, "{from}->{to} at {i}");
            }
        }
    }

    #[test]
    fn resampling_removes_sounds_that_would_alias() {
        let mut r = Resampler::new(96000, 44100);
        let mut out = Vec::new();
        r.push(&sine(30000.0, 96000, 96000));
        r.pull(&mut out);
        assert!(rms(&out[500..]) < 0.001);
    }

    #[test]
    fn eq_changes_only_its_band() {
        let measure = |freq| {
            let mut eq = Equalizer::new(48000);
            let mut gains = [0.0; 10];
            gains[5] = -12.0;
            eq.set(true, &gains);
            let mut s = sine(freq, 48000, 48000);
            let before = rms(&s);
            eq.process(&mut s);
            20.0 * (rms(&s[4800..]) / before).log10()
        };
        assert!((measure(1000.0) + 12.0).abs() < 0.3);
        assert!(measure(60.0).abs() < 0.3);
    }

    #[test]
    fn eq_boost_never_exceeds_full_scale() {
        let mut eq = Equalizer::new(48000);
        eq.set(true, &[12.0; 10]);
        let mut s = sine(1000.0, 48000, 9600);
        eq.process(&mut s);
        assert!(s.iter().all(|f| f[0].is_finite() && limit(f[0]).abs() <= 1.0));
    }

    #[test]
    fn limiter() {
        assert_eq!(limit(0.5), 0.5);
        assert!(limit(4.0) <= 1.0 && limit(-4.0) >= -1.0);
        assert_eq!(limit(f32::NAN), 0.0);
    }

    #[test]
    fn bass_meter_reacts_to_bass_and_settles() {
        let level = |freq| {
            let mut m = BassMeter::new(48000);
            sine(freq, 48000, 48000).iter().for_each(|f| m.push(f[0]));
            m.level()
        };
        assert!(level(60.0) > 0.5, "{}", level(60.0));
        assert!(level(3000.0) < 0.05, "{}", level(3000.0));
        let mut m = BassMeter::new(48000);
        sine(60.0, 48000, 4800).iter().for_each(|f| m.push(f[0]));
        (0..96000).for_each(|_| m.push(0.0));
        assert!(m.level() < 0.01);
        // A song mastered at a tenth of the volume still moves the meter.
        let mut m = BassMeter::new(48000);
        sine(60.0, 48000, 4800).iter().for_each(|f| m.push(f[0] * 0.1));
        assert!(m.level() > 0.5, "{}", m.level());
    }
}
