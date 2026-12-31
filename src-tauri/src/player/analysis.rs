//! On-demand output analysis. Never run FFTs on the audio callback.
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::sync::{Arc, OnceLock};

const SIZE: usize = 4096;

#[derive(Default, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AudioFrame {
    pub peaks: Vec<f32>,
    pub rms: f32,
    pub width: f32,
    pub centroid_hz: f32,
    // Sub, bass, low mid, mid, presence, air. Linear RMS per band.
    pub bands: [f32; 6],
}

pub fn analyze(samples: &[f32], channels: usize, rate: u32) -> AudioFrame {
    static PLAN: OnceLock<Arc<dyn Fft<f32>>> = OnceLock::new();
    let mut out = AudioFrame::default();
    if channels == 0 || rate == 0 {
        return out;
    }
    let n = (samples.len() / channels).min(SIZE);
    if n < 8 {
        return out;
    }
    let samples = &samples[samples.len() - n * channels..];
    let clean = |x: f32| if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
    out.peaks = samples
        .chunks(samples.len().div_ceil(64))
        .map(|part| part.iter().fold(0f32, |p, x| p.max(clean(*x).abs())))
        .collect();
    let mut input = vec![Complex32::default(); SIZE];
    let (mut power, mut side) = (0., 0.);
    for (i, s) in samples.chunks_exact(channels).enumerate() {
        // Pack left and right into a single complex transform. Summing the
        // mirrored powers retains out-of-phase material without downmixing.
        let left = clean(s[0]);
        let right = clean(s[1.min(channels - 1)]);
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos();
        input[i] = Complex32::new(left * w, right * w);
        power += left * left + right * right;
        side += (left - right).powi(2);
    }
    out.rms = (power / (2. * n as f32)).sqrt();
    if out.rms < 0.00001 {
        return out;
    }
    out.width = (side / (2. * power)).sqrt().min(1.);
    PLAN.get_or_init(|| FftPlanner::new().plan_fft_forward(SIZE))
        .process(&mut input);
    let mut total = 0.;
    for i in 1..SIZE / 2 {
        let hz = i as f32 * rate as f32 / SIZE as f32;
        if !(18.0..=20000.).contains(&hz) {
            continue;
        }
        let bin = [45., 140., 400., 2000., 6000.].partition_point(|edge| *edge <= hz);
        let energy = input[i].norm_sqr() + input[SIZE - i].norm_sqr();
        out.bands[bin] += energy;
        out.centroid_hz += energy * hz;
        total += energy;
    }
    out.centroid_hz /= total.max(f32::EPSILON);
    for band in &mut out.bands {
        *band = (*band / (0.75 * n as f32 * SIZE as f32)).sqrt().min(1.);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_kick_and_treble_at_device_rate() {
        for rate in [44100, 48000, 96000] {
            for (hz, index) in [(85., 1), (7500., 5)] {
                let samples: Vec<_> = (0..SIZE)
                    .flat_map(|i| {
                        let v = (std::f32::consts::TAU * i as f32 * hz / rate as f32).sin();
                        [v, -v]
                    })
                    .collect();
                let frame = analyze(&samples, 2, rate);
                assert!(frame.bands[index] > 0.62 && frame.width > 0.99);
                assert!((frame.centroid_hz - hz).abs() < 10.);
                assert_eq!(frame.peaks.len(), 64);
            }
        }
        assert_eq!(analyze(&[f32::NAN; 256], 1, 48000).bands, [0.; 6]);
    }
}
