use crate::models::{AppSettings, LibraryData, Playlist, Track};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RECENT: usize = 80;

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn app_data_dir() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("YTBG Player");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn bin_dir() -> PathBuf {
    let dir = app_data_dir().join("bin");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn library_path() -> PathBuf {
    app_data_dir().join("library.json")
}

pub fn load_library() -> LibraryData {
    let path = library_path();
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str::<LibraryData>(&raw).unwrap_or_default(),
        Err(_) => LibraryData::default(),
    }
}

pub fn save_library(data: &LibraryData) -> Result<(), String> {
    let path = library_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Gagal membuat folder AppData: {e}"))?;
    }
    let tmp_path = path.with_extension("json.tmp");
    let payload =
        serde_json::to_string_pretty(data).map_err(|e| format!("Gagal serialize JSON: {e}"))?;
    fs::write(&tmp_path, payload).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp_path, &path).map_err(|e| format!("Gagal menyimpan library.json: {e}"))?;
    Ok(())
}

pub fn add_recent(data: &mut LibraryData, mut track: Track) {
    track.added_at = now_unix();
    data.recently_added.retain(|t| t.id != track.id);
    data.recently_added.insert(0, track);
    if data.recently_added.len() > MAX_RECENT {
        data.recently_added.truncate(MAX_RECENT);
    }
}

pub fn toggle_like(data: &mut LibraryData, mut track: Track) -> bool {
    if let Some(pos) = data.liked_songs.iter().position(|t| t.id == track.id) {
        data.liked_songs.remove(pos);
        false
    } else {
        track.added_at = now_unix();
        data.liked_songs.insert(0, track);
        true
    }
}

pub fn create_playlist(data: &mut LibraryData, name: String, description: String) -> Playlist {
    let now = now_unix();
    let trimmed = name.trim();
    let playlist = Playlist {
        id: format!("pl_{now}_{}", data.playlists.len() + 1),
        name: if trimmed.is_empty() {
            "Playlist Baru".to_string()
        } else {
            trimmed.to_string()
        },
        description: description.trim().to_string(),
        tracks: Vec::new(),
        created_at: now,
        updated_at: now,
    };
    data.playlists.insert(0, playlist.clone());
    playlist
}

pub fn rename_playlist(
    data: &mut LibraryData,
    playlist_id: &str,
    new_name: String,
    new_desc: Option<String>,
) -> Result<Playlist, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("Nama playlist tidak boleh kosong".to_string());
    }
    let pl = data
        .playlists
        .iter_mut()
        .find(|p| p.id == playlist_id)
        .ok_or_else(|| "Playlist tidak ditemukan".to_string())?;
    pl.name = trimmed.to_string();
    if let Some(desc) = new_desc {
        pl.description = desc.trim().to_string();
    }
    pl.updated_at = now_unix();
    Ok(pl.clone())
}

pub fn delete_playlist(data: &mut LibraryData, playlist_id: &str) -> bool {
    let before = data.playlists.len();
    data.playlists.retain(|p| p.id != playlist_id);
    data.playlists.len() != before
}

pub fn add_track_to_playlist(
    data: &mut LibraryData,
    playlist_id: &str,
    mut track: Track,
) -> Result<Playlist, String> {
    let pl = data
        .playlists
        .iter_mut()
        .find(|p| p.id == playlist_id)
        .ok_or_else(|| "Playlist tidak ditemukan".to_string())?;
    if !pl.tracks.iter().any(|t| t.id == track.id) {
        track.added_at = now_unix();
        pl.tracks.push(track);
        pl.updated_at = now_unix();
    }
    Ok(pl.clone())
}

pub fn remove_track_from_playlist(
    data: &mut LibraryData,
    playlist_id: &str,
    track_id: &str,
) -> Result<Playlist, String> {
    let pl = data
        .playlists
        .iter_mut()
        .find(|p| p.id == playlist_id)
        .ok_or_else(|| "Playlist tidak ditemukan".to_string())?;
    pl.tracks.retain(|t| t.id != track_id);
    pl.updated_at = now_unix();
    Ok(pl.clone())
}

pub fn sanitize_settings(mut s: AppSettings) -> AppSettings {
    s.volume = s.volume.clamp(0.0, 1.0);
    s.overlay_opacity = s.overlay_opacity.clamp(0.45, 1.0);
    s.topmost_guard_ms = s.topmost_guard_ms.clamp(400, 10_000);
    if s.profile_name.trim().is_empty() {
        s.profile_name = "Local Listener".to_string();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(id: &str) -> Track {
        Track {
            id: id.to_string(),
            title: format!("Song {id}"),
            artist: "Hindia".to_string(),
            album: "Menari Dengan Bayangan".to_string(),
            duration: 210.0,
            thumbnail: String::new(),
            source_url: format!("https://www.youtube.com/watch?v={id}"),
            source: "youtube".to_string(),
            added_at: 0,
        }
    }

    #[test]
    fn like_and_playlist_crud() {
        let mut lib = LibraryData::default();
        assert!(toggle_like(&mut lib, sample_track("t1")));
        assert_eq!(lib.liked_songs.len(), 1);
        assert!(!toggle_like(&mut lib, sample_track("t1")));
        assert!(lib.liked_songs.is_empty());

        let pl = create_playlist(&mut lib, "Malam".into(), "Chill".into());
        add_track_to_playlist(&mut lib, &pl.id, sample_track("t2")).unwrap();
        add_track_to_playlist(&mut lib, &pl.id, sample_track("t2")).unwrap(); // no dup
        assert_eq!(lib.playlists[0].tracks.len(), 1);

        rename_playlist(&mut lib, &pl.id, "Santai Malam".into(), None).unwrap();
        assert_eq!(lib.playlists[0].name, "Santai Malam");

        remove_track_from_playlist(&mut lib, &pl.id, "t2").unwrap();
        assert!(lib.playlists[0].tracks.is_empty());

        assert!(delete_playlist(&mut lib, &pl.id));
        assert!(lib.playlists.is_empty());
    }
}
