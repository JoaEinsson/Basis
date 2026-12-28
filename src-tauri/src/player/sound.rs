use crate::portable::workspace::{read_json, write_bounded_json};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;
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
            self.clone()
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if !(50..=200).contains(&self.speed)
            || self.speed % 5 != 0
            || self.crossfade_ms > 10000
            || self.fade_ms > 100
            || self.equalizer.iter().any(|v| !(-12..=12).contains(v))
            || self.output.as_ref().is_some_and(|id| {
                id.is_empty() || id.len() > 4096 || id.chars().any(char::is_control)
            })
        {
            return Err("Invalid audio settings".into());
        }
        Ok(())
    }
    pub fn read(path: &Path) -> Result<Self, String> {
        if !path.try_exists().map_err(|e| e.to_string())? {
            return Ok(Self::default());
        }
        let s = read_json::<Self>(path, "Audio settings", 16384)?;
        s.validate()?;
        Ok(s)
    }
    pub fn write(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        Self::read(path)?;
        write_bounded_json(path, self, 16384)
    }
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
