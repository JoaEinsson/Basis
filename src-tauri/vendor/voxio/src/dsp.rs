//! Basis output processing. Allocate filter history before starting the device.
//! The render callback never takes a lock or sends commands.
use std::sync::atomic::{AtomicI8, AtomicU32, Ordering};
const CENTERS: [f32; 10] = [
    31.25, 62.5, 125., 250., 500., 1000., 2000., 4000., 8000., 16000.,
];
#[derive(Default)]
pub(crate) struct Settings {
    revision: AtomicU32,
    bands: [AtomicI8; 10],
    fade: AtomicU32,
    speed: AtomicU32,
}
impl Settings {
    pub fn configure(&self, bands: [i8; 10], fade: u32) {
        for (target, value) in self.bands.iter().zip(bands) {
            target.store(value.clamp(-12, 12), Ordering::Relaxed)
        }
        self.fade.store(fade.min(100), Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn speed(&self) -> u32 {
        match self.speed.load(Ordering::Acquire) {
            0 => 100,
            s => s,
        }
    }
    pub fn set_speed(&self, speed: u32) {
        self.speed.store(speed, Ordering::Release)
    }
}
#[derive(Clone, Copy, Default)]
struct Peak {
    b0: f32,
    b1: f32,
    b2: f32,
    a2: f32,
}
impl Peak {
    fn new(db: i8, freq: f32, rate: u32) -> Self {
        let a = 10f32.powf(db as f32 / 40.);
        let (s, c) = (std::f32::consts::TAU * freq / rate as f32).sin_cos();
        let alpha = s / (2. * 1.414);
        let scale = 1. / (1. + alpha / a);
        Self {
            b0: (1. + alpha * a) * scale,
            b1: -2. * c * scale,
            b2: (1. - alpha * a) * scale,
            a2: (1. - alpha / a) * scale,
        }
    }
    #[inline]
    fn filter(self, x: f32, state: &mut [f32; 2]) -> f32 {
        let y = self.b0 * x + state[0];
        state[0] = self.b1 * (x - y) + state[1];
        state[1] = self.b2 * x - self.a2 * y;
        y
    }
}
pub(crate) struct Processor {
    rate: u32,
    history: Vec<[[f32; 2]; 10]>,
    coeff: [Peak; 10],
    used: usize,
    revision: u32,
    headroom: f32,
    gain: f32,
    remaining: usize,
    step: f32,
    paused: bool,
}
impl Processor {
    pub fn new(rate: u32, channels: usize) -> Self {
        Self {
            rate,
            history: vec![[[0.; 2]; 10]; channels],
            coeff: Default::default(),
            used: 0,
            revision: 0,
            headroom: 1.,
            gain: 1.,
            remaining: 0,
            step: 0.,
            paused: false,
        }
    }
    pub fn begin(&mut self, settings: &Settings, cut: bool, paused: bool) {
        let rev = settings.revision.load(Ordering::Acquire);
        if self.revision != rev {
            self.revision = rev;
            self.used = 0;
            let mut boost = 0;
            for (freq, db) in CENTERS.into_iter().zip(&settings.bands) {
                let db = db.load(Ordering::Relaxed);
                if db == 0 || freq >= self.rate as f32 * 0.49 {
                    continue;
                }
                boost = boost.max(db);
                self.coeff[self.used] = Peak::new(db, freq, self.rate);
                self.used += 1;
            }
            self.headroom = 10f32.powf(-(boost as f32) / 20.);
            self.history.fill([[0.; 2]; 10]);
        }
        if cut {
            self.history.fill([[0.; 2]; 10]);
            self.gain = if paused { 0. } else { 1. };
            self.remaining = 0;
            self.paused = paused;
        }
        if self.paused != paused {
            self.paused = paused;
            let target = if paused { 0. } else { 1. };
            self.remaining = (settings.fade.load(Ordering::Relaxed) * self.rate / 1000) as usize
                * self.history.len();
            if self.remaining == 0 {
                self.gain = target
            } else {
                self.step = (target - self.gain) / self.remaining as f32
            }
        }
    }
    pub fn silent(&self) -> bool {
        self.gain == 0. && self.remaining == 0
    }
    pub fn limit(&self) -> usize {
        if self.paused {
            self.remaining
        } else {
            usize::MAX
        }
    }
    #[inline]
    pub fn process(&mut self, i: usize, mut value: f32) -> f32 {
        if self.remaining != 0 {
            self.remaining -= 1;
            self.gain += self.step;
            if self.remaining == 0 {
                self.gain = if self.paused { 0. } else { 1. };
            }
        }
        if !value.is_finite() {
            return 0.;
        }
        if self.used > 0 {
            let ch = i % self.history.len();
            value *= self.headroom;
            for n in 0..self.used {
                value = self.coeff[n].filter(value, &mut self.history[ch][n]);
            }
            if !value.is_finite() {
                self.history[ch] = [[0.; 2]; 10];
                return 0.;
            }
        }
        value * self.gain
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bypass_stereo_isolation_fades_and_finite_output() {
        let cfg = Settings::default();
        let mut p = Processor::new(48000, 2);
        assert_eq!(p.process(0, -0.125), -0.125);
        cfg.configure([12; 10], 50);
        p.begin(&cfg, false, false);
        assert!(p.process(0, 1.).is_finite());
        assert_eq!(p.process(1, 0.), 0.);
        assert_eq!(p.process(0, f32::NAN), 0.);
        p.begin(&cfg, false, true);
        assert_eq!(p.limit(), 4800);
        for i in 0..4800 {
            assert!(p.process(i, 0.1).is_finite())
        }
        assert!(p.silent());
        cfg.configure([0; 10], 0);
        p.begin(&cfg, false, false);
        assert_eq!(p.process(0, 0.4), 0.4);
    }
}
