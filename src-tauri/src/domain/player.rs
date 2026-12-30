use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;
use uuid::Uuid;

use super::query::TrackDto;

#[derive(Debug, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CollectionStart {
    pub track_id: Uuid,
    pub index: Option<u32>,
    pub chapters: Option<Vec<Option<Chapter>>>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub start_ms: u32,
    pub end_ms: Option<u32>,
    pub title: Option<String>,
}

impl Chapter {
    pub fn validate(&self, duration: Option<f64>) -> Result<(), String> {
        if self.end_ms.is_some_and(|end| end <= self.start_ms)
            || self
                .title
                .as_ref()
                .is_some_and(|s| s.len() > 16384 || s.contains('\0'))
            || duration.is_some_and(|n| {
                n > 0.
                    && (n <= f64::from(self.start_ms)
                        || self.end_ms.is_some_and(|end| f64::from(end) > n + 1.))
            })
        {
            return Err("Invalid chapter position".into());
        }
        Ok(())
    }
    pub fn apply(&self, track: &mut TrackDto) {
        if let Some(title) = self.title.as_ref().filter(|t| !t.trim().is_empty()) {
            track.title = Some(title.clone());
        }
        track.duration_ms = self
            .end_ms
            .map(f64::from)
            .or(track.duration_ms)
            .map(|n| (n - f64::from(self.start_ms)).max(0.));
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackStatus {
    Idle,
    Loading,
    Playing,
    Paused,
    Error,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RepeatMode {
    Off,
    Track,
    Queue,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum QueueInsertMode {
    Replace,
    Next,
    Append,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayerQueueItem {
    pub queue_id: Uuid,
    pub track: TrackDto,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub chapter: Option<Chapter>,
}

impl PlayerQueueItem {
    pub fn bounds(&self) -> Option<(u32, Option<u32>)> {
        self.chapter.as_ref().map(|c| (c.start_ms, c.end_ms))
    }
    pub fn update_track(&mut self, mut track: TrackDto) -> Result<(), String> {
        if let Some(c) = &self.chapter {
            c.validate(track.duration_ms)?;
            c.apply(&mut track);
        }
        self.track = track;
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    #[serde(default)]
    #[specta(optional)]
    pub autoplay: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub stop_after: Option<Uuid>,
    #[serde(default)]
    #[specta(optional)]
    pub can_undo: Option<bool>,
    pub status: PlaybackStatus,
    pub queue: Vec<PlayerQueueItem>,
    pub play_order: Vec<Uuid>,
    pub current_index: Option<u32>,
    pub current_track: Option<PlayerQueueItem>,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub volume: u8,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub error: Option<String>,
    pub output_device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_range: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "player://state")]
pub struct PlayerStateEvent {
    #[serde(default)]
    #[specta(optional)]
    pub autoplay: bool,
    #[serde(default)]
    #[specta(optional)]
    pub stop_after: Option<Uuid>,
    #[serde(default)]
    #[specta(optional)]
    pub can_undo: Option<bool>,
    pub status: PlaybackStatus,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub volume: u8,
    pub muted: bool,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub error: Option<String>,
    pub output_device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loop_range: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "player://track-changed")]
pub struct PlayerTrackChangedEvent {
    pub current_track: Option<PlayerQueueItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "player://queue-changed")]
pub struct PlayerQueueChangedEvent {
    pub queue: Vec<PlayerQueueItem>,
    pub play_order: Vec<Uuid>,
    pub current_index: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "player://error")]
pub struct PlayerErrorEvent {
    pub message: String,
    pub recoverable: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[tauri_specta(event_name = "player://output-changed")]
pub struct OutputChangedEvent {
    pub available: bool,
}
