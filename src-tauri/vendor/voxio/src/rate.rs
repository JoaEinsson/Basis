//! Decoder-side rate conversion. The output callback only consumes ready PCM.
use crate::{
    error::{Result, VoxError},
    resampler::VoxResampler,
};
use std::num::{NonZeroU16, NonZeroU32};
use wsola::TimeStretch;

pub(crate) struct PlaybackRate {
    converter: Option<VoxResampler>,
    tempo: Option<Tempo>,
    input_rate: u32,
}

impl PlaybackRate {
    pub fn new(
        input_rate: u32,
        output_rate: u32,
        channels: usize,
        speed: u32,
    ) -> Result<Option<Self>> {
        let converter = VoxResampler::new(input_rate, output_rate, channels)?;
        let tempo = if speed == 100 {
            None
        } else {
            Some(Tempo::new(output_rate, channels, speed)?)
        };
        if converter.is_none() && tempo.is_none() {
            return Ok(None);
        }
        Ok(Some(Self {
            converter,
            tempo,
            input_rate,
        }))
    }
    pub fn input_rate(&self) -> u32 {
        self.converter
            .as_ref()
            .map_or(self.input_rate, VoxResampler::input_rate)
    }
    pub fn reset(&mut self) {
        if let Some(r) = &mut self.converter {
            r.reset()
        }
        if let Some(t) = &mut self.tempo {
            t.reset()
        }
    }
    pub fn process(
        &mut self,
        pending: &mut Vec<f32>,
        mut output: impl FnMut(&[f32]),
    ) -> Result<()> {
        if let Some(r) = &mut self.converter {
            if let Some(t) = &mut self.tempo {
                let mut result = Ok(());
                r.process(pending, |pcm| {
                    if result.is_ok() {
                        result = t.feed(pcm, &mut output)
                    }
                })?;
                result
            } else {
                r.process(pending, output)
            }
        } else {
            if let Some(t) = &mut self.tempo {
                t.feed(pending, &mut output)?
            }
            pending.clear();
            Ok(())
        }
    }
    pub fn flush(&mut self, pending: &mut Vec<f32>, mut output: impl FnMut(&[f32])) -> Result<()> {
        self.process(pending, &mut output)?;
        if let Some(r) = &mut self.converter {
            if let Some(t) = &mut self.tempo {
                let mut result = Ok(());
                r.flush(pending, |pcm| {
                    if result.is_ok() {
                        result = t.feed(pcm, &mut output)
                    }
                })?;
                result?;
            } else {
                r.flush(pending, &mut output)?
            }
        }
        if let Some(t) = &mut self.tempo {
            t.finish(&mut output)?
        }
        Ok(())
    }
}

// Correlate all channels at the same offset to keep the stereo image intact.
// One reusable synthesis hop, independent of playback duration.
struct Tempo {
    engine: TimeStretch,
    block: Vec<f32>,
    speed: u64,
    channels: usize,
    input: u64,
    emitted: u64,
}
impl Tempo {
    fn new(rate: u32, channels: usize, speed: u32) -> Result<Self> {
        let invalid = || VoxError::Resampler("Unsupported tempo format".into());
        if !(50..=200).contains(&speed) || rate > 384000 || channels > 32 {
            return Err(invalid());
        }
        let mut engine = TimeStretch::new(
            NonZeroU32::new(rate).ok_or_else(invalid)?,
            NonZeroU16::new(channels as u16).ok_or_else(invalid)?,
        )
        .map_err(|_| invalid())?;
        engine.set_tempo(speed as f32 / 100.);
        let block = vec![0.; engine.min_output_buff_size()];
        Ok(Self {
            engine,
            block,
            speed: speed.into(),
            channels,
            input: 0,
            emitted: 0,
        })
    }
    fn reset(&mut self) {
        self.input = 0;
        self.emitted = 0;
        self.engine.reset();
    }
    fn feed(&mut self, pcm: &[f32], output: &mut impl FnMut(&[f32])) -> Result<()> {
        self.engine.push(pcm);
        self.input += (pcm.len() / self.channels) as u64;
        self.pull(output)
    }
    fn pull(&mut self, output: &mut impl FnMut(&[f32])) -> Result<()> {
        let target = (self.input * 100 + self.speed / 2) / self.speed;
        while self.emitted < target {
            let count = match self.engine.pull(&mut self.block) {
                Ok(n) => n,
                Err(wsola::Error::NotEnoughInput) => break,
                Err(e) => return Err(VoxError::Resampler(e.to_string())),
            };
            let remaining = target - self.emitted;
            let frames = (count / self.channels).min(remaining as usize);
            if frames == 0 {
                break;
            }
            output(&self.block[..frames * self.channels]);
            self.emitted += frames as u64;
        }
        Ok(())
    }
    fn finish(&mut self, output: &mut impl FnMut(&[f32])) -> Result<()> {
        // Complete partial windows at EOF, trimming synthetic padding to the
        // exact remaining source time. This also handles clips under one hop.
        if self.input > 0 {
            self.block.fill(0.);
            for _ in 0..4 {
                self.engine.push(&self.block)
            }
            self.engine.set_draining();
            self.pull(output)?;
        }
        self.reset();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn measure(speed: u32, source: u32, rate: u32) {
        let mut stage = PlaybackRate::new(source, rate, 2, speed).unwrap().unwrap();
        let mut data = Vec::new();
        let mut pending = Vec::new();
        // Start with discarded input, then seek before measuring a stereo tone.
        pending.resize(2500, 0.9);
        stage.process(&mut pending, |_| {}).unwrap();
        stage.reset();
        pending.clear();
        let mut capture = |pcm: &[f32]| {
            for pair in pcm.chunks_exact(2) {
                assert!((pair[0] + pair[1]).abs() < 0.0001);
                data.push(pair[0]);
            }
        };
        let n = source as usize * 2;
        for offset in (0..n).step_by(977) {
            for i in offset..n.min(offset + 977) {
                let x = (std::f32::consts::TAU * 440. * i as f32 / source as f32).sin() * 0.3;
                pending.extend([x, -x]);
            }
            stage.process(&mut pending, &mut capture).unwrap();
        }
        stage.flush(&mut pending, &mut capture).unwrap();
        let seconds = data.len() as f64 / rate as f64;
        let clean = &data[data.len() / 8..data.len() * 7 / 8];
        let hz = clean
            .windows(2)
            .filter(|pair| pair[0] < 0. && pair[1] >= 0.)
            .count() as f64
            * rate as f64
            / clean.len() as f64;
        eprintln!("{source} -> {rate} at {speed}%: {seconds:.5}s {hz:.2} Hz");
        assert!((seconds - 200. / speed as f64).abs() < 0.002);
        assert!((hz - 440.).abs() < 3.);
    }
    #[test]
    fn tempo_preserves_pitch_across_seek_and_rate_change() {
        assert!(PlaybackRate::new(48000, 48000, 2, 100).unwrap().is_none());
        measure(50, 16000, 16000);
        measure(125, 44100, 48000);
        measure(200, 48000, 48000);
    }
    #[test]
    fn short_tail_is_bounded_and_drains_once() {
        let mut stage = PlaybackRate::new(48000, 48000, 1, 125).unwrap().unwrap();
        let mut data = vec![0.5; 125];
        let mut out = Vec::new();
        for _ in 0..2 {
            stage
                .flush(&mut data, |pcm| out.extend_from_slice(pcm))
                .unwrap();
        }
        assert_eq!(out.len(), 100);
        assert!(out.iter().any(|x| *x > 0.));
    }
}
