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
    fn details(
        &self,
        config: &super::sound::Sound,
    ) -> Result<Option<super::sound::PlaybackDetails>, String>;
    fn levels(&self) -> Result<super::analysis::AudioFrame, String>;
    #[cfg(test)]
    fn load_and_play(&self, path: &Path, seconds: f64) -> Result<(), String> {
        self.load_range(path, seconds, None)
    }
    #[cfg(test)]
    fn prime_next(&self, path: Option<&Path>) -> Result<(), String> {
        self.prime_range(path, None)
    }
    fn load_range(
        &self,
        path: &Path,
        seconds: f64,
        range: Option<(u32, Option<u32>)>,
    ) -> Result<(), String>;
    fn prime_range(
        &self,
        path: Option<&Path>,
        range: Option<(u32, Option<u32>)>,
    ) -> Result<(), String>;
    fn play(&self) -> Result<(), String>;
    fn continue_after_end(&self, path: &Path) -> Result<(), String>;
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
        Self::with_sound(&super::sound::Sound::default(), None)
    }
    pub fn outputs() -> Result<Vec<(String, String)>, String> {
        voxio::output_devices().map_err(|e| e.to_string())
    }
    pub fn with_sound(
        config: &super::sound::Sound,
        gain_lookup: Option<voxio::GainLookup>,
    ) -> Result<Self, String> {
        let (mut vox, events) = voxio::Vox::new_with_config(voxio::VoxConfig {
            endpoint: config.output.clone(),
            gain_lookup,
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
    fn details(
        &self,
        config: &super::sound::Sound,
    ) -> Result<Option<super::sound::PlaybackDetails>, String> {
        let vox = self.vox()?;
        let Some(device) = vox.output_name().filter(|_| vox.is_active()) else {
            return Ok(None);
        };
        let c = config.effective();
        let gain = vox.track_gain();
        Ok(Some(super::sound::PlaybackDetails {
            device,
            sample_rate: vox.sample_rate(),
            channels: vox.channels() as u32,
            gain_db: (c.replay_gain != super::sound::Level::Off && gain.is_finite() && gain > 0.)
                .then(|| 20. * gain.log10()),
            speed: c.speed,
            equalizer: c.equalizer.iter().any(|value| *value != 0),
            bypass: config.bypass,
        }))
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
    fn levels(&self) -> Result<super::analysis::AudioFrame, String> {
        let mut tap = self.tap.lock().map_err(|_| "Visualizer unavailable")?;
        let tap = tap.as_mut().ok_or("Visualizer unavailable")?;
        let channels = tap.channels();
        let rate = tap.sample_rate();
        Ok(super::analysis::analyze(
            tap.latest(4096 * channels),
            channels,
            rate,
        ))
    }
    fn load_range(
        &self,
        path: &Path,
        seconds: f64,
        range: Option<(u32, Option<u32>)>,
    ) -> Result<(), String> {
        let path = path
            .to_str()
            .ok_or_else(|| "The audio path cannot be represented for playback".to_owned())?;
        let vox = self.vox()?;
        if vox.output_name().is_none() {
            return Err("Output unavailable".into());
        }
        vox.play_range(path, seconds, range)
            .map_err(|error| format!("Could not play the selected track: {error}"))
    }

    fn prime_range(
        &self,
        path: Option<&Path>,
        range: Option<(u32, Option<u32>)>,
    ) -> Result<(), String> {
        let vox = self.vox()?;
        if let Some(path) = path {
            let path = path.to_str().ok_or_else(|| {
                "The next audio path cannot be represented for playback".to_owned()
            })?;
            match vox.set_next_range(path, range) {
                // The worker can complete playout between the active check and
                // this call. Its Stopped event settles the pending continuation.
                Ok(()) | Err(voxio::VoxError::NotActive) => Ok(()),
                Err(error) => Err(format!("Could not prime the next track: {error}")),
            }
        } else {
            vox.clear_next();
            Ok(())
        }
    }

    fn play(&self) -> Result<(), String> {
        let vox = self.vox()?;
        if vox.output_name().is_none() {
            return Err("Output unavailable".into());
        }
        vox.resume();
        Ok(())
    }

    fn continue_after_end(&self, path: &Path) -> Result<(), String> {
        let path = path.to_str().ok_or("Invalid audio path")?;
        self.vox()?
            .continue_after_end(path)
            .map_err(|e| e.to_string())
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

    // A one-second, single silent APE frame. No third-party recordings.
    fn silent_ape() -> Vec<u8> {
        let mut data = b"MAC ".to_vec();
        data.extend(3990u16.to_le_bytes());
        data.extend(0u16.to_le_bytes());
        for v in [52u32, 24, 4, 0, 32, 0, 0] {
            data.extend(v.to_le_bytes())
        }
        data.extend([0; 16]);
        data.extend(2000u16.to_le_bytes());
        data.extend(32u16.to_le_bytes());
        for v in [73728u32, 44100, 1] {
            data.extend(v.to_le_bytes())
        }
        data.extend(16u16.to_le_bytes());
        data.extend(1u16.to_le_bytes());
        data.extend(44100u32.to_le_bytes());
        data.extend(80u32.to_le_bytes());
        let mut crc = u32::MAX;
        for _ in 0..44100 * 16 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
        data.extend(((!crc >> 1) | 0x80000000).to_le_bytes());
        data.extend(1u32.to_le_bytes());
        data.resize(112, 0);
        data
    }

    #[test]
    fn ape_silence_is_streamed_and_corruption_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("silence.ape");
        std::fs::write(&p, silent_ape()).unwrap();
        let mut stream = voxio::AnalysisDecoder::open(p.to_str().unwrap()).unwrap();
        assert_eq!(stream.duration(), Some(1.));
        let mut n = 0;
        while let Some(chunk) = stream.next_packet().unwrap() {
            assert!(chunk.len() <= 1024 && chunk.iter().all(|x| *x == 0.));
            n += chunk.len();
        }
        assert_eq!(n, 44100);
        for file in ["bad.ape", "bad.wv", "bad.aif"] {
            let p = dir.path().join(file);
            std::fs::write(&p, b"invalid header").unwrap();
            assert!(voxio::AnalysisDecoder::open(p.to_str().unwrap()).is_err());
        }
    }

    #[test]
    #[ignore = "requires FFmpeg and the three synthetic ape-decoder 0.3.2 test signals under target/tmp"]
    fn ape_matches_ffmpeg_for_non_silent_and_multiframe_pcm() {
        for name in [
            "chirp_16s_c5000.ape",
            "impulse_16s_c2000.ape",
            "multiframe_16s_c2000.ape",
        ] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("target/tmp")
                .join(name);
            let expected = std::process::Command::new("ffmpeg")
                .args(["-nostdin", "-loglevel", "error", "-i"])
                .arg(&path)
                .args(["-f", "s16le", "-"])
                .output()
                .unwrap();
            assert!(expected.status.success(), "{name}");
            let mut decoder = voxio::AnalysisDecoder::open(path.to_str().unwrap()).unwrap();
            let mut pos = 0;
            let mut audible = false;
            while let Some(chunk) = decoder.next_packet().unwrap() {
                for sample in chunk {
                    let reference =
                        i16::from_le_bytes(expected.stdout[pos..pos + 2].try_into().unwrap());
                    assert_eq!(*sample, reference as f32 / 32768., "{name} at byte {pos}");
                    audible |= reference != 0;
                    pos += 2;
                }
            }
            assert!(audible);
            assert_eq!(pos, expected.stdout.len(), "{name}");
            let wave = voxio::Waveform::generate_range(
                path.to_str().unwrap(),
                &Default::default(),
                Some((179, Some(859))),
            )
            .unwrap();
            assert_eq!(wave.duration.as_millis(), 680);
        }
    }

    #[test]
    #[ignore = "needs FFmpeg and a physical output"]
    fn real_lossless_scan_seek_and_playback() {
        use crate::{
            index::db::IndexDatabase, library::scanner::scan_library,
            portable::manifest::ensure_layout,
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("silence.ape"), silent_ape()).unwrap();
        for (name, codec) in [
            ("test.aif", "pcm_s16be"),
            ("test.AIFF", "pcm_s24be"),
            ("test.wv", "wavpack"),
        ] {
            let status = std::process::Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-nostdin",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=2:sample_rate=44100",
                    "-ac",
                    "2",
                    "-codec:a",
                    codec,
                ])
                .arg(root.join(name))
                .status()
                .unwrap();
            assert!(status.success());
        }
        let db = IndexDatabase::open(root.join("test.db")).unwrap();
        let progress = scan_library(
            root,
            ensure_layout(root).unwrap().library_id,
            &db,
            &root.join("art"),
            |_| {},
        )
        .unwrap();
        assert_eq!(progress.indexed, 4, "{progress:?}");
        let engine = VoxioEngine::open().unwrap();
        engine.set_volume(0.005).unwrap();
        for name in ["test.aif", "test.AIFF", "test.wv", "silence.ape"] {
            let path = root.join(name);
            let p = path.to_str().unwrap();
            let mut decoder = voxio::AnalysisDecoder::open(p).unwrap();
            let mut frames = 0;
            let mut peak = 0f32;
            while let Some(pcm) = decoder.next_packet().unwrap() {
                frames += pcm.len();
                peak = pcm.iter().map(|v| v.abs()).fold(peak, f32::max);
            }
            eprintln!("{name}: {frames} samples, peak {peak}");
            if name.ends_with("ape") {
                assert_eq!(frames, 44100);
            } else {
                assert_eq!(frames, 2 * 2 * 44100);
                assert!((0.08..0.1).contains(&peak));
            }
            let waveform = voxio::Waveform::generate(p, &Default::default()).unwrap();
            assert!(!waveform.bins.is_empty());
            engine.load_and_play(&path, 0.45).unwrap();
            wait_until_started(&engine, name);
            std::thread::sleep(Duration::from_millis(65));
            let state = engine.state().unwrap();
            assert!(
                state.active && state.position_ms >= 440.,
                "{name}: {state:?}"
            );
            let info = engine.details(&Default::default()).unwrap().unwrap();
            assert!(info.channels > 0 && info.sample_rate > 0 && !info.device.is_empty());
            engine.seek(0.125).unwrap();
            std::thread::sleep(Duration::from_millis(75));
            let state = engine.state().unwrap();
            assert!(
                state.active && state.position_ms < 440.,
                "{name}: {state:?}"
            );
            engine.stop().unwrap();
        }
    }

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
            let frame = engine.levels().unwrap();
            assert!(frame.bands.iter().all(|v| v.is_finite()));
            let levels = frame.peaks;
            assert!(levels.len() <= 64 && levels.iter().all(|x| (0.0..=1.0).contains(x)));
            if levels.iter().any(|x| *x > 0.0) && frame.bands.iter().any(|b| *b > 0.) {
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
        let engine = VoxioEngine::with_sound(&settings, None).unwrap();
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
