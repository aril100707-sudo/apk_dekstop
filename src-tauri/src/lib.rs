mod catalog;
mod lyrics;
mod models;
mod overlay_win;
mod storage;
mod updater;
mod ytdlp;

use catalog::CatalogState;
use models::{
    AppSettings, AudioStreamResponse, HomeFeed, LibraryData, LyricsData, OverlayRect, Playlist,
    SearchResponse, Track, UpdateInfo, YtDlpStatus,
};
use overlay_win::OverlayController;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
use ytdlp::AudioProxyState;

struct AppState {
    library: Arc<Mutex<LibraryData>>,
    proxy: AudioProxyState,
    catalog: CatalogState,
    prefetching: Arc<tokio::sync::Mutex<HashSet<String>>>,
    overlay: OverlayController,
}

#[tauri::command]
fn get_library(state: State<'_, AppState>) -> LibraryData {
    state
        .library
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let clean = storage::sanitize_settings(settings);
    {
        let mut lib = state.library.lock().map_err(|_| "State lock error")?;
        lib.settings = clean.clone();
        storage::save_library(&lib)?;
    }
    state.overlay.update_config(
        &app,
        clean.overlay_enabled,
        clean.overlay_click_through,
        clean.topmost_guard_enabled,
        clean.topmost_guard_ms,
    );
    let _ = app.emit("settings://updated", &clean);
    Ok(clean)
}

#[tauri::command]
fn set_volume(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: f64,
    muted: bool,
) -> Result<AppSettings, String> {
    let clean_vol = volume.clamp(0.0, 1.0);
    let updated = {
        let mut lib = state.library.lock().map_err(|_| "State lock error")?;
        lib.settings.volume = clean_vol;
        lib.settings.muted = muted;
        storage::save_library(&lib)?;
        lib.settings.clone()
    };
    let _ = app.emit(
        "player://volume",
        serde_json::json!({ "volume": clean_vol, "muted": muted }),
    );
    Ok(updated)
}

#[tauri::command]
fn record_recent(state: State<'_, AppState>, track: Track) -> Result<Vec<Track>, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    storage::add_recent(&mut lib, track);
    storage::save_library(&lib)?;
    Ok(lib.recently_added.clone())
}

#[tauri::command]
fn toggle_like_track(state: State<'_, AppState>, track: Track) -> Result<(bool, Vec<Track>), String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let liked = storage::toggle_like(&mut lib, track);
    storage::save_library(&lib)?;
    Ok((liked, lib.liked_songs.clone()))
}

#[tauri::command]
fn create_playlist(
    state: State<'_, AppState>,
    name: String,
    description: String,
) -> Result<Playlist, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let pl = storage::create_playlist(&mut lib, name, description);
    storage::save_library(&lib)?;
    Ok(pl)
}

#[tauri::command]
fn rename_playlist(
    state: State<'_, AppState>,
    playlist_id: String,
    new_name: String,
    new_description: Option<String>,
) -> Result<Playlist, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let pl = storage::rename_playlist(&mut lib, &playlist_id, new_name, new_description)?;
    storage::save_library(&lib)?;
    Ok(pl)
}

#[tauri::command]
fn delete_playlist(state: State<'_, AppState>, playlist_id: String) -> Result<bool, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let removed = storage::delete_playlist(&mut lib, &playlist_id);
    storage::save_library(&lib)?;
    Ok(removed)
}

#[tauri::command]
fn add_track_to_playlist(
    state: State<'_, AppState>,
    playlist_id: String,
    track: Track,
) -> Result<Playlist, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let pl = storage::add_track_to_playlist(&mut lib, &playlist_id, track)?;
    storage::save_library(&lib)?;
    Ok(pl)
}

#[tauri::command]
fn remove_track_from_playlist(
    state: State<'_, AppState>,
    playlist_id: String,
    track_id: String,
) -> Result<Playlist, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    let pl = storage::remove_track_from_playlist(&mut lib, &playlist_id, &track_id)?;
    storage::save_library(&lib)?;
    Ok(pl)
}

#[tauri::command]
fn reset_local_session(state: State<'_, AppState>, clear_recent: bool) -> Result<LibraryData, String> {
    let mut lib = state.library.lock().map_err(|_| "State lock error")?;
    if clear_recent {
        lib.recently_added.clear();
    }
    lib.last_query.clear();
    storage::save_library(&lib)?;
    Ok(lib.clone())
}

#[tauri::command]
async fn check_ytdlp(state: State<'_, AppState>) -> Result<YtDlpStatus, String> {
    let custom = state
        .library
        .lock()
        .map(|g| g.settings.custom_ytdlp_path.clone())
        .unwrap_or_default();
    Ok(ytdlp::check_ytdlp_status(&custom).await)
}

#[tauri::command]
async fn download_ytdlp_binary() -> Result<YtDlpStatus, String> {
    ytdlp::download_ytdlp().await
}

#[tauri::command]
async fn get_home_feed(state: State<'_, AppState>, force_refresh: Option<bool>) -> Result<HomeFeed, String> {
    let feed = catalog::fetch_home_feed(&state.catalog, force_refresh.unwrap_or(false)).await;
    Ok(feed)
}

#[tauri::command]
async fn fast_search(state: State<'_, AppState>, query: String) -> Result<Vec<Track>, String> {
    let trimmed = query.trim();
    if trimmed.len() < 2 {
        return Ok(Vec::new());
    }
    Ok(catalog::fast_catalog_search(&state.catalog.client, trimmed).await)
}

#[tauri::command]
async fn search_music(state: State<'_, AppState>, query: String) -> Result<SearchResponse, String> {
    let custom = state
        .library
        .lock()
        .map(|g| g.settings.custom_ytdlp_path.clone())
        .unwrap_or_default();
    let res = ytdlp::search_or_resolve(&state.catalog, query.clone(), &custom).await?;
    if let Ok(mut lib) = state.library.lock() {
        lib.last_query = query;
        let _ = storage::save_library(&lib);
    }
    Ok(res)
}

#[tauri::command]
async fn get_audio_stream(
    state: State<'_, AppState>,
    track_id: String,
    title: Option<String>,
    artist: Option<String>,
    source_url: String,
    force_refresh: Option<bool>,
) -> Result<AudioStreamResponse, String> {
    let (quality, custom) = state
        .library
        .lock()
        .map(|g| {
            (
                g.settings.audio_quality.clone(),
                g.settings.custom_ytdlp_path.clone(),
            )
        })
        .unwrap_or_else(|_| ("best".to_string(), String::new()));

    ytdlp::resolve_audio_stream(
        &state.proxy,
        &state.catalog,
        &track_id,
        title.as_deref().unwrap_or(""),
        artist.as_deref().unwrap_or(""),
        &source_url,
        &quality,
        &custom,
        force_refresh.unwrap_or(false),
    )
    .await
}

#[tauri::command]
async fn prefetch_track(
    state: State<'_, AppState>,
    track_id: String,
    title: Option<String>,
    artist: Option<String>,
    source_url: String,
) -> Result<(), String> {
    // Skip if already freshly cached
    {
        let cache = state.proxy.cache.read().await;
        if let Some(entry) = cache.get(&track_id) {
            if entry.cached_at.elapsed() < std::time::Duration::from_secs(60 * 60) {
                return Ok(());
            }
        }
    }
    // Skip duplicate in-flight prefetch
    {
        let mut inflight = state.prefetching.lock().await;
        if inflight.len() >= 4 || !inflight.insert(track_id.clone()) {
            return Ok(());
        }
    }

    let (quality, custom) = state
        .library
        .lock()
        .map(|g| {
            (
                g.settings.audio_quality.clone(),
                g.settings.custom_ytdlp_path.clone(),
            )
        })
        .unwrap_or_else(|_| ("best".to_string(), String::new()));

    let proxy = state.proxy.clone();
    let catalog = state.catalog.clone();
    let inflight = state.prefetching.clone();
    let t_title = title.unwrap_or_default();
    let t_artist = artist.unwrap_or_default();

    tauri::async_runtime::spawn(async move {
        let _ = ytdlp::resolve_audio_stream(
            &proxy,
            &catalog,
            &track_id,
            &t_title,
            &t_artist,
            &source_url,
            &quality,
            &custom,
            false,
        )
        .await;
        let mut set = inflight.lock().await;
        set.remove(&track_id);
    });

    Ok(())
}

#[tauri::command]
async fn fetch_radio_tracks(
    state: State<'_, AppState>,
    seed_id: Option<String>,
    seed_artist: String,
    seed_title: String,
    exclude_ids: Vec<String>,
) -> Result<Vec<Track>, String> {
    let custom = state
        .library
        .lock()
        .map(|g| g.settings.custom_ytdlp_path.clone())
        .unwrap_or_default();
    ytdlp::get_radio_recommendations(
        &state.catalog,
        seed_id,
        seed_artist,
        seed_title,
        exclude_ids,
        &custom,
    )
    .await
}

#[tauri::command]
async fn get_lyrics(
    track_id: String,
    title: String,
    artist: String,
    duration: f64,
) -> LyricsData {
    lyrics::fetch_lyrics(track_id, title, artist, duration).await
}

#[tauri::command]
async fn check_update() -> UpdateInfo {
    updater::check_github_update().await
}

#[tauri::command]
fn set_overlay_interactive_rect(state: State<'_, AppState>, rect: OverlayRect) {
    state.overlay.set_interactive_rect(rect);
}

#[tauri::command]
fn toggle_overlay(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    let settings = {
        let mut lib = state.library.lock().map_err(|_| "State lock error")?;
        lib.settings.overlay_enabled = enabled;
        storage::save_library(&lib)?;
        lib.settings.clone()
    };
    state.overlay.update_config(
        &app,
        enabled,
        settings.overlay_click_through,
        settings.topmost_guard_enabled,
        settings.topmost_guard_ms,
    );
    let _ = app.emit("settings://updated", &settings);
    Ok(enabled)
}

#[tauri::command]
fn send_overlay_command(app: AppHandle, action: String, value: Option<f64>) {
    let _ = app.emit(
        "player://control",
        serde_json::json!({ "action": action, "value": value }),
    );
}

#[tauri::command]
fn show_main_window(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[tauri::command]
fn open_external_url(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Hanya URL http/https yang diizinkan.".to_string());
    }
    app.opener()
        .open_url(trimmed, None::<&str>)
        .map_err(|e| format!("Gagal membuka tautan: {e}"))
}

#[tauri::command]
fn get_app_info() -> serde_json::Value {
    serde_json::json!({
        "name": "YTBG Player",
        "version": env!("CARGO_PKG_VERSION"),
        "repo": "https://github.com/aril100707-sudo/apk_dekstop",
        "appdata_path": storage::library_path().to_string_lossy().to_string(),
        "os": std::env::consts::OS,
    })
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Tampilkan YTBG Player", true, None::<&str>)?;
    let toggle_play = MenuItem::with_id(app, "play_pause", "Play / Pause", true, None::<&str>)?;
    let next_item = MenuItem::with_id(app, "next", "Lagu Berikutnya", true, None::<&str>)?;
    let overlay_item =
        MenuItem::with_id(app, "toggle_overlay", "Toggle Dynamic Island", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Keluar", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&show_item, &toggle_play, &next_item, &overlay_item, &quit_item],
    )?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("YTBG Player")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app.clone()),
            "play_pause" => {
                let _ = app.emit(
                    "player://control",
                    serde_json::json!({ "action": "toggle_play" }),
                );
            }
            "next" => {
                let _ = app.emit(
                    "player://control",
                    serde_json::json!({ "action": "next" }),
                );
            }
            "toggle_overlay" => {
                if let Some(st) = app.try_state::<AppState>() {
                    let current = st
                        .library
                        .lock()
                        .map(|g| g.settings.overlay_enabled)
                        .unwrap_or(true);
                    let _ = toggle_overlay(app.clone(), st, !current);
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle().clone());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let initial_library = storage::load_library();
    let initial_settings = initial_library.settings.clone();
    let check_on_start = initial_settings.check_updates_on_start;

    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
    let proxy = rt.block_on(ytdlp::start_audio_proxy());
    // Keep runtime alive on a background thread for the proxy accept loop
    std::thread::spawn(move || {
        let _rt = rt;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });

    let overlay = OverlayController::default();
    let state = AppState {
        library: Arc::new(Mutex::new(initial_library)),
        proxy,
        catalog: CatalogState::default(),
        prefetching: Arc::new(tokio::sync::Mutex::new(HashSet::new())),
        overlay: overlay.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(move |app| {
            let handle = app.handle().clone();
            overlay.update_config(
                &handle,
                initial_settings.overlay_enabled,
                initial_settings.overlay_click_through,
                initial_settings.topmost_guard_enabled,
                initial_settings.topmost_guard_ms,
            );
            overlay.init_overlay(&handle);
            let _ = setup_tray(&handle);

            // Non-blocking startup update check (once)
            if check_on_start {
                let upd_handle = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let info = updater::check_github_update().await;
                    let _ = upd_handle.emit("updater://result", &info);
                });
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the main window exits cleanly so the overlay doesn't linger
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_library,
            save_settings,
            set_volume,
            record_recent,
            toggle_like_track,
            create_playlist,
            rename_playlist,
            delete_playlist,
            add_track_to_playlist,
            remove_track_from_playlist,
            reset_local_session,
            check_ytdlp,
            download_ytdlp_binary,
            get_home_feed,
            fast_search,
            search_music,
            get_audio_stream,
            prefetch_track,
            fetch_radio_tracks,
            get_lyrics,
            check_update,
            set_overlay_interactive_rect,
            toggle_overlay,
            send_overlay_command,
            show_main_window,
            open_external_url,
            get_app_info,
        ])
        .run(tauri::generate_context!())
        .expect("error while running YTBG Player");
}
