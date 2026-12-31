use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Type, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutAction {
    PlayPause,
    Next,
    Previous,
    Mute,
    VolumeUp,
    VolumeDown,
    SeekForward,
    SeekBackward,
    ToggleMini,
    OpenFiles,
    History,
    Settings,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutBinding {
    pub action: ShortcutAction,
    pub chord: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DesktopPreferences {
    pub restore_position: bool,
    pub track_notifications: bool,
    #[serde(default)]
    pub minimize_to_tray: bool,
    pub mini_always_on_top: bool,
    pub shortcuts: Vec<ShortcutBinding>,
}

impl Default for DesktopPreferences {
    fn default() -> Self {
        use ShortcutAction::*;
        Self {
            restore_position: true,
            track_notifications: false,
            mini_always_on_top: false,
            minimize_to_tray: false,
            shortcuts: [
                (PlayPause, "Space"),
                (Next, "Ctrl+ArrowRight"),
                (Previous, "Ctrl+ArrowLeft"),
                (Mute, "Ctrl+KeyM"),
                (VolumeUp, "Ctrl+ArrowUp"),
                (VolumeDown, "Ctrl+ArrowDown"),
                (SeekForward, "Ctrl+Shift+ArrowRight"),
                (SeekBackward, "Ctrl+Shift+ArrowLeft"),
                (ToggleMini, "Ctrl+Shift+KeyM"),
                (OpenFiles, "Ctrl+KeyO"),
                (History, "Ctrl+KeyH"),
                (Settings, "Ctrl+Comma"),
            ]
            .into_iter()
            .map(|(action, chord)| ShortcutBinding {
                action,
                chord: chord.into(),
            })
            .collect(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "desktop://changed")]
pub struct DesktopState {
    pub system_controls_available: bool,
    pub preferences: DesktopPreferences,
    pub mini: bool,
    pub sleep_deadline_ms: Option<f64>,
    pub pending_open: bool,
    pub open_request_version: u32,
    pub error: Option<String>,
}

pub const MAX_OPEN_TRACKS: usize = 200;

#[derive(Debug, Clone, Default, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpenFilesReview {
    pub tracks: Vec<super::query::TrackDto>,
    pub unavailable: Vec<String>,
    pub limit_exceeded: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TrackDestinations {
    pub album_key: Option<Uuid>,
    pub artist_key: Option<Uuid>,
    pub artists: Vec<(String, Uuid)>,
    pub folder: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FileRegistration {
    pub supported: bool,
    pub registered: bool,
}
