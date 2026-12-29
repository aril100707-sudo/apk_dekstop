use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub thumbnail: String,
    pub source_url: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub added_at: u64,
}

fn default_source() -> String {
    "youtube".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default)]
    pub muted: bool,
    #[serde(default = "default_true")]
    pub autoplay_radio: bool,
    #[serde(default = "default_true")]
    pub overlay_enabled: bool,
    #[serde(default = "default_true")]
    pub overlay_lyrics: bool,
    #[serde(default = "default_true")]
    pub overlay_click_through: bool,
    #[serde(default = "default_true")]
    pub topmost_guard_enabled: bool,
    #[serde(default = "default_guard_ms")]
    pub topmost_guard_ms: u64,
    #[serde(default = "default_opacity")]
    pub overlay_opacity: f64,
    #[serde(default = "default_quality")]
    pub audio_quality: String,
    #[serde(default = "default_profile")]
    pub profile_name: String,
    #[serde(default = "default_true")]
    pub check_updates_on_start: bool,
    #[serde(default)]
    pub custom_ytdlp_path: String,
}

fn default_volume() -> f64 {
    0.72
}
fn default_true() -> bool {
    true
}
fn default_guard_ms() -> u64 {
    1500
}
fn default_opacity() -> f64 {
    0.94
}
fn default_quality() -> String {
    "best".to_string()
}
fn default_profile() -> String {
    "Local Listener".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            volume: default_volume(),
            muted: false,
            autoplay_radio: true,
            overlay_enabled: true,
            overlay_lyrics: true,
            overlay_click_through: true,
            topmost_guard_enabled: true,
            topmost_guard_ms: default_guard_ms(),
            overlay_opacity: default_opacity(),
            audio_quality: default_quality(),
            profile_name: default_profile(),
            check_updates_on_start: true,
            custom_ytdlp_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LibraryData {
    #[serde(default)]
    pub liked_songs: Vec<Track>,
    #[serde(default)]
    pub recently_added: Vec<Track>,
    #[serde(default)]
    pub playlists: Vec<Playlist>,
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub last_query: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub query: String,
    pub kind: String,
    pub label: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioStreamResponse {
    pub track_id: String,
    pub resolved_id: String,
    pub stream_url: String,
    pub duration: f64,
    pub content_type: String,
    pub engine: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeSection {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeFeed {
    pub quick_picks: Vec<Track>,
    pub sections: Vec<HomeSection>,
    pub source_note: String,
    pub fetched_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LyricsData {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub synced: Vec<LyricLine>,
    pub plain: Option<String>,
    pub instrumental: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_name: String,
    pub release_notes: String,
    pub published_at: String,
    pub checked: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YtDlpStatus {
    pub installed: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}
