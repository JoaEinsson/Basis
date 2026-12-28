use std::{path::Path, sync::Mutex, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineStartReason {
    Play,
    Gapless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineEndReason {
    EndOfStream,
    Interrupted,
    Failed,
}

#[derive(Debug, Clone)]
pub enum AudioEngineEvent {
    TrackStarted {
        duration_ms: f64,
        reason: EngineStartReason,
    },
    TrackEnded {
        reason: EngineEndReason,
    },
    Stopped,
    DurationResolved {
        duration_ms: f64,
    },
    Error {
        message: String,
        recoverable: bool,
    },
    DeviceChanged {
        name: String,
    },
    DeviceLost {
        name: String,
        error: String,
    },
    StateChanged {
        paused: bool,
    },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AudioEngineState {
    pub active: bool,
    pub paused: bool,
    pub position_ms: f64,
    pub duration_ms: f64,
}

pub trait AudioEngine: Send + Sync {
    fn configure(&self, config: &super::sound::Sound) -> Result<(), String>;
    fn endpoint(&self) -> Option<String>;
    fn levels(&self) -> Result<Vec<f32>, String>;
    fn load_and_play(&self, path: &Path, seconds: f64) -> Result<(), String>;
    fn prime_next(&self, path: Option<&Path>) -> Result<(), String>;
    fn play(&self) -> Result<(), String>;
    fn pause(&self) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
    fn seek(&self, seconds: f64) -> Result<(), String>;
    fn set_volume(&self, linear: f32) -> Result<(), String>;
    fn state(&self) -> Result<AudioEngineState, String>;
    fn receive_event(&self, timeout: Duration) -> Option<AudioEngineEvent>;
}

pub struct VoxioEngine {
    vox: Mutex<voxio::Vox>,
    events: voxio::VoxEvents,
    tap: Mutex<Option<voxio::TapHandle>>,
}

impl VoxioEngine {
    #[cfg(test)]
    pub fn open() -> Result<Self, String> {
        Self::with_sound(&super::sound::Sound::default())
    }
    pub fn outputs() -> Result<Vec<(String, String)>, String> {
        voxio::output_devices().map_err(|e| e.to_string())
    }
    pub fn with_sound(config: &super::sound::Sound) -> Result<Self, String> {
        let (mut vox, events) = voxio::Vox::new_with_config(voxio::VoxConfig {
            endpoint: config.output.clone(),
            ..Default::default()
        })
        .map_err(|error| format!("Could not initialize the audio device: {error}"))?;
        let engine = Self {
            tap: Mutex::new(vox.take_tap()),
            vox: Mutex::new(vox),
            events,
        };
        engine.configure(config)?;
        Ok(engine)
    }

    fn vox(&self) -> Result<std::sync::MutexGuard<'_, voxio::Vox>, String> {
        self.vox
            .lock()
            .map_err(|_| "The audio engine is unavailable after an internal failure".to_owned())
    }
}

impl AudioEngine for VoxioEngine {
    fn endpoint(&self) -> Option<String> {
        self.vox().ok()?.selected_output()
    }
    fn configure(&self, config: &super::sound::Sound) -> Result<(), String> {
        use super::sound::Level;
        let c = config.effective();
        let vox = self.vox()?;
        vox.set_replaygain(match c.replay_gain {
            Level::Off => voxio::ReplayGainMode::Off,
            Level::Track => voxio::ReplayGainMode::Track,
            Level::Album => voxio::ReplayGainMode::Album,
        });
        vox.processing(c.equalizer, c.speed, c.crossfade_ms, c.fade_ms)
            .map_err(|e| e.to_string())
    }
    fn levels(&self) -> Result<Vec<f32>, String> {
        let mut tap = self.tap.lock().map_err(|_| "Visualizer unavailable")?;
        let tap = tap.as_mut().ok_or("Visualizer unavailable")?;
        let samples = tap.latest(2048);
        // A small peak envelope sampled on demand, off the output callback.
        Ok(samples
            .chunks(32)
            .map(|chunk| chunk.iter().fold(0.0_f32, |a, x| a.max(x.abs())).min(1.))
            .collect())
    }
    fn load_and_play(&self, path: &Path, seconds: f64) -> Result<(), String> {
        let path = path
            .to_str()
            .ok_or_else(|| "The audio path cannot be represented for playback".to_owned())?;
        self.vox()?
            .play_at(path, seconds)
            .map_err(|error| format!("Could not play the selected track: {error}"))
    }

    fn prime_next(&self, path: Option<&Path>) -> Result<(), String> {
        let vox = self.vox()?;
        if let Some(path) = path {
            let path = path.to_str().ok_or_else(|| {
                "The next audio path cannot be represented for playback".to_owned()
            })?;
            vox.set_next(path)
                .map_err(|error| format!("Could not prime the next track: {error}"))
        } else {
            vox.clear_next();
            Ok(())
        }
    }

    fn play(&self) -> Result<(), String> {
        self.vox()?.resume();
        Ok(())
    }

    fn pause(&self) -> Result<(), String> {
        self.vox()?.pause();
        Ok(())
    }

    fn stop(&self) -> Result<(), String> {
        self.vox()?.stop();
        Ok(())
    }

    fn seek(&self, seconds: f64) -> Result<(), String> {
        if !seconds.is_finite() {
            return Err("Playback position must be finite".to_owned());
        }
        self.vox()?.seek_to(seconds.max(0.0));
        Ok(())
    }

    fn set_volume(&self, linear: f32) -> Result<(), String> {
        if !linear.is_finite() {
            return Err("Playback volume must be finite".to_owned());
        }
        // Voxio exposes a perceptual control and applies its own square-law taper.
        // Convert the domain-level linear gain back to that input so D43 has one
        // perceptual curve rather than two stacked curves.
        self.vox()?.set_volume(linear.clamp(0.0, 1.0).sqrt());
        Ok(())
    }

    fn state(&self) -> Result<AudioEngineState, String> {
        let vox = self.vox()?;
        Ok(AudioEngineState {
            active: vox.is_active(),
            paused: vox.is_paused(),
            position_ms: vox.position().as_secs_f64() * 1000.0,
            duration_ms: vox.duration().as_secs_f64() * 1000.0,
        })
    }

    fn receive_event(&self, timeout: Duration) -> Option<AudioEngineEvent> {
        self.events.recv_timeout(timeout).and_then(map_event)
    }
}

fn map_event(event: voxio::VoxEvent) -> Option<AudioEngineEvent> {
    match event {
        voxio::VoxEvent::TrackStarted {
            duration, reason, ..
        } => Some(AudioEngineEvent::TrackStarted {
            duration_ms: duration.as_secs_f64() * 1000.0,
            reason: match reason {
                voxio::StartReason::Play => EngineStartReason::Play,
                voxio::StartReason::Gapless => EngineStartReason::Gapless,
            },
        }),
        voxio::VoxEvent::TrackEnded { reason, .. } => Some(AudioEngineEvent::TrackEnded {
            reason: match reason {
                voxio::EndReason::EndOfStream => EngineEndReason::EndOfStream,
                voxio::EndReason::Interrupted => EngineEndReason::Interrupted,
                voxio::EndReason::Failed => EngineEndReason::Failed,
            },
        }),
        voxio::VoxEvent::Stopped => Some(AudioEngineEvent::Stopped),
        voxio::VoxEvent::DurationResolved { duration, .. } => {
            Some(AudioEngineEvent::DurationResolved {
                duration_ms: duration.as_secs_f64() * 1000.0,
            })
        }
        voxio::VoxEvent::Error { error, recoverable } => Some(AudioEngineEvent::Error {
            message: error.to_string(),
            recoverable,
        }),
        voxio::VoxEvent::DeviceChanged { name, .. } => {
            Some(AudioEngineEvent::DeviceChanged { name })
        }
        voxio::VoxEvent::DeviceLost { name, error } => {
            Some(AudioEngineEvent::DeviceLost { name, error })
        }
        voxio::VoxEvent::StateChanged { paused } => Some(AudioEngineEvent::StateChanged { paused }),
        // NextReady is acknowledged synchronously by `set_next`; no domain
        // transition is required. Future non-exhaustive events are ignored
        // until the adapter assigns them explicit semantics.
        voxio::VoxEvent::NextReady { .. } | _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::{path::Path, time::Duration};

    use super::{AudioEngine, AudioEngineEvent, EngineStartReason, VoxioEngine};

    #[test]
    #[ignore = "requires a real system default audio output; run explicitly for the M4 smoke test"]
    fn real_default_device_starts_every_target_codec_fixture() {
        let engine = VoxioEngine::open().expect("the system default audio device must open");
        engine.set_volume(0.04).unwrap();
        let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the Tauri crate must have a repository parent")
            .join("fixtures/library-a");
        let fixtures = [
            "Loose/one.mp3",
            "Odd Structure/two.flac",
            "Compilation/three.m4a",
            "Codecs/five-alac.m4a",
            "Codecs/six-vorbis.ogg",
            "Café/four.wav",
            "Codecs/seven-opus.opus",
        ];

        for relative_path in fixtures {
            engine
                .load_and_play(&fixture_root.join(relative_path), 0.0)
                .unwrap_or_else(|error| panic!("{relative_path} could not be submitted: {error}"));
            wait_until_started(&engine, relative_path);
            engine
                .stop()
                .unwrap_or_else(|error| panic!("{relative_path} could not stop: {error}"));
        }
    }

    #[test]
    #[ignore = "requires a real system default audio output; run explicitly for the M4 smoke test"]
    fn real_transport_controls_and_gapless_advance_work() {
        let engine = VoxioEngine::open().expect("the system default audio device must open");
        engine.set_volume(0.04).unwrap();
        let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("the Tauri crate must have a repository parent")
            .join("fixtures/library-a");
        engine
            .load_and_play(&fixture_root.join("Loose/one.mp3"), 0.0)
            .unwrap();
        wait_until_started(&engine, "Loose/one.mp3");
        let mut received_audio = false;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(10));
            let levels = engine.levels().unwrap();
            assert!(levels.len() <= 64 && levels.iter().all(|x| (0.0..=1.0).contains(x)));
            if levels.iter().any(|x| *x > 0.0) {
                received_audio = true;
                break;
            }
        }
        assert!(
            received_audio,
            "the output tap must receive the fixture tone"
        );
        engine.set_volume(0.03).unwrap();
        engine.pause().unwrap();
        for _ in 0..10 {
            if engine.state().unwrap().paused {
                break;
            }
            let _ = engine.receive_event(Duration::from_millis(50));
        }
        assert!(engine.state().unwrap().paused, "pause did not settle");
        engine.seek(0.5).unwrap();
        engine
            .prime_next(Some(&fixture_root.join("Odd Structure/two.flac")))
            .unwrap();
        engine.play().unwrap();

        for _ in 0..20 {
            match engine.receive_event(Duration::from_millis(250)) {
                Some(AudioEngineEvent::TrackStarted {
                    reason: EngineStartReason::Gapless,
                    ..
                }) => {
                    engine.stop().unwrap();
                    return;
                }
                Some(AudioEngineEvent::Error { message, .. }) => {
                    panic!("transport/gapless smoke produced an error: {message}")
                }
                Some(_) | None => {}
            }
        }
        panic!("the primed FLAC did not start gaplessly within the smoke-test timeout");
    }

    #[test]
    #[ignore = "requires the desktop audio output"]
    fn real_processing_advances_source_time_and_overlaps() {
        use crate::player::sound::{Level, Sound};
        let settings = Sound {
            replay_gain: Level::Track,
            equalizer: [-2; 10],
            speed: 125,
            crossfade_ms: 375,
            fade_ms: 35,
            ..Default::default()
        };
        let devices = VoxioEngine::outputs().unwrap();
        assert!(!devices.is_empty());
        let settings = Sound {
            output: Some(voxio::default_output_id().unwrap()),
            ..settings
        };
        let engine = VoxioEngine::with_sound(&settings).unwrap();
        assert_eq!(engine.endpoint(), settings.output);
        engine.set_volume(0.005).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("fixtures/library-a");
        engine
            .load_and_play(&root.join("Odd Structure/two.flac"), 0.0)
            .unwrap();
        wait_until_started(&engine, "two.flac");
        engine
            .prime_next(Some(&root.join("Café/four.wav")))
            .unwrap();
        for _ in 0..40 {
            match engine.receive_event(Duration::from_millis(100)) {
                Some(AudioEngineEvent::TrackStarted {
                    reason: EngineStartReason::Gapless,
                    ..
                }) => {
                    let state = engine.state().unwrap();
                    assert!(
                        state.position_ms >= 100.0 && state.position_ms <= 650.0,
                        "handoff at {} ms",
                        state.position_ms
                    );
                    engine
                        .configure(&Sound {
                            bypass: true,
                            ..settings
                        })
                        .unwrap();
                    engine.stop().unwrap();
                    return;
                }
                Some(AudioEngineEvent::Error { message, .. }) => panic!("{message}"),
                _ => {}
            }
        }
        panic!("no overlap handoff");
    }
    #[test]
    #[ignore = "requires a real system default audio output"]
    fn chapter_start_uses_the_requested_offset() {
        let engine = VoxioEngine::open().unwrap();
        engine.set_volume(0.01).unwrap();
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/library-a/Café/four.wav");
        engine.load_and_play(&path, 0.45).unwrap();
        wait_until_started(&engine, "chapter");
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(10));
            if engine.state().unwrap().position_ms >= 445.0 {
                engine.stop().unwrap();
                return;
            }
        }
        panic!("Chapter did not start at its offset");
    }

    fn wait_until_started(engine: &VoxioEngine, relative_path: &str) {
        for _ in 0..20 {
            match engine.receive_event(Duration::from_millis(250)) {
                Some(AudioEngineEvent::TrackStarted { .. }) => return,
                Some(AudioEngineEvent::Error { message, .. }) => {
                    panic!("{relative_path} produced a decoder/device error: {message}")
                }
                Some(_) | None => {}
            }
        }
        panic!("{relative_path} did not start within the smoke-test timeout");
    }
}
