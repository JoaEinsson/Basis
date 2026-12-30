use crate::portable::workspace::{read_json, write_bounded_json};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

#[derive(Clone, Serialize, Deserialize, Type, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EqCurve {
    pub key: String,
    pub bands: [i8; 10],
}

fn valid_key(key: &str, max: usize) -> bool {
    !key.is_empty() && key.len() <= max && !key.chars().any(char::is_control)
}

fn valid_curves(curves: &[EqCurve], devices: bool) -> bool {
    let mut seen = std::collections::HashSet::new();
    curves.len() <= 64
        && curves.iter().all(|curve| {
            let key = &curve.key;
            valid_key(key, if devices { 4096 } else { 256 })
                && (devices || (key.trim() == key && key.chars().count() <= 64))
                && seen.insert(if devices {
                    key.clone()
                } else {
                    key.to_lowercase()
                })
                && curve.bands.iter().all(|v| (-12..=12).contains(v))
        })
}

const LIMIT: u64 = 1024 * 1024;
#[derive(Clone, Copy, Default, Serialize, Deserialize, Type, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    #[default]
    Off,
    Track,
    Album,
}
#[derive(Clone, Serialize, Deserialize, Type, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Sound {
    pub output: Option<String>,
    pub replay_gain: Level,
    pub equalizer: [i8; 10],
    #[serde(default)]
    pub presets: Vec<EqCurve>,
    #[serde(default)]
    pub device_curves: Vec<EqCurve>,
    pub speed: u32,
    pub crossfade_ms: u32,
    pub fade_ms: u32,
    pub bypass: bool,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            output: None,
            replay_gain: Level::Off,
            equalizer: [0; 10],
            presets: Vec::new(),
            device_curves: Vec::new(),
            speed: 100,
            crossfade_ms: 0,
            fade_ms: 0,
            bypass: false,
        }
    }
}
impl Sound {
    pub fn effective(&self) -> Self {
        if self.bypass {
            Self {
                output: self.output.clone(),
                ..Default::default()
            }
        } else {
            let mut active = self.clone();
            if let Some(curve) = self
                .device_curves
                .iter()
                .find(|c| Some(&c.key) == self.output.as_ref())
            {
                active.equalizer = curve.bands;
            }
            active
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(50..=200).contains(&self.speed)
            || !self.speed.is_multiple_of(5)
            || self.crossfade_ms > 10000
            || self.fade_ms > 100
            || self.equalizer.iter().any(|v| !(-12..=12).contains(v))
            || !valid_curves(&self.presets, false)
            || !valid_curves(&self.device_curves, true)
            || self.output.as_ref().is_some_and(|id| !valid_key(id, 4096))
        {
            return Err("Invalid audio settings".into());
        }
        Ok(())
    }
    pub fn read(path: &Path) -> Result<Self, String> {
        if !path.try_exists().map_err(|e| e.to_string())? {
            if path.file_name().is_some_and(|name| name == "sound-v2.json") {
                return Self::read(&path.with_file_name("sound-v1.json"));
            }
            return Ok(Self::default());
        }
        let s = read_json::<Self>(path, "Audio settings", LIMIT)?;
        s.validate()?;
        Ok(s)
    }
    pub fn write(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        Self::read(path)?;
        write_bounded_json(path, self, LIMIT)
    }
}
#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackDetails {
    pub device: String,
    pub sample_rate: u32,
    pub channels: u32,
    pub gain_db: Option<f32>,
    pub speed: u32,
    pub equalizer: bool,
    pub bypass: bool,
}

#[derive(Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SoundState {
    pub settings: Sound,
    pub outputs: Vec<(String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_curves_survive_restart_and_restore_shared_eq_after_unplug() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("sound-v2.json");
        let old = d.path().join("sound-v1.json");
        let legacy = r#"{"output":"DAC","replayGain":"track","equalizer":[2,2,2,2,2,2,2,2,2,2],"speed":100,"crossfadeMs":0,"fadeMs":0,"bypass":false}"#;
        std::fs::write(&old, legacy).unwrap();
        let mut s = Sound::read(&path).unwrap();
        assert_eq!(s.effective().equalizer, [2; 10]);
        s.presets.push(EqCurve {
            key: "Night".into(),
            bands: [-3; 10],
        });
        s.device_curves.push(EqCurve {
            key: "DAC".into(),
            bands: s.presets[0].bands,
        });
        s.write(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), legacy);
        let mut s = Sound::read(&path).unwrap();
        assert_eq!(s.presets.len(), 1);
        s.presets.clear();
        assert_eq!(s.effective().equalizer, [-3; 10]);
        s.bypass = true;
        assert_eq!(s.effective().equalizer, [0; 10]);
        s.output = None;
        s.bypass = false;
        assert_eq!(s.effective().equalizer, [2; 10]);
        s.output = Some("DAC".into());
        assert_eq!(s.effective().equalizer, [-3; 10]);
        s.device_curves.push(s.device_curves[0].clone());
        assert!(s.write(&path).is_err());
        s.device_curves.clear();
        s.presets.push(EqCurve {
            key: "Bad".into(),
            bands: [13; 10],
        });
        assert!(s.write(&path).is_err());
        s.presets[0].bands = [0; 10];
        s.presets.push(EqCurve {
            key: "bad".into(),
            bands: [1; 10],
        });
        assert!(s.write(&path).is_err());
        assert_eq!(Sound::read(&path).unwrap().device_curves.len(), 1);
    }

    #[test]
    fn processing_bypass_and_limits_round_trip() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sound");
        let mut s = Sound {
            output: Some("headphones".into()),
            replay_gain: Level::Album,
            speed: 125,
            equalizer: [4; 10],
            crossfade_ms: 3000,
            fade_ms: 65,
            bypass: true,
            ..Default::default()
        };
        s.write(&p).unwrap();
        assert_eq!(s, Sound::read(&p).unwrap());
        assert_eq!(
            s.effective(),
            Sound {
                output: s.output.clone(),
                ..Default::default()
            }
        );
        s.speed = 0;
        assert!(s.write(&p).is_err());
        s.speed = 100;
        s.equalizer[2] = 100;
        assert!(s.write(&p).is_err());
        std::fs::write(&p, "new format").unwrap();
        assert!(Sound::default().write(&p).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "new format");
    }
}
