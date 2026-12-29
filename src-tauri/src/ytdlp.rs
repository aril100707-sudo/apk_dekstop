use crate::catalog::{self, CatalogState};
use crate::models::{AudioStreamResponse, SearchResponse, Track, YtDlpStatus};
use crate::storage;
use futures_util::StreamExt;
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::RwLock;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct CachedStream {
    pub resolved_id: String,
    pub url: String,
    pub content_type: String,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub duration: f64,
    pub engine: String,
    pub cached_at: Instant,
}

#[derive(Clone)]
pub struct AudioProxyState {
    pub port: u16,
    pub client: Client,
    pub cache: Arc<RwLock<HashMap<String, CachedStream>>>,
}

impl AudioProxyState {
    pub fn new(port: u16) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .connect_timeout(Duration::from_secs(8))
            .pool_max_idle_per_host(8)
            .tcp_nodelay(true)
            .build()
            .unwrap_or_default();
        Self {
            port,
            client,
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub async fn evict(&self, track_id: &str) {
        let mut cache = self.cache.write().await;
        cache.remove(track_id);
    }
}

fn configure_cmd(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

pub fn binary_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

pub fn find_ytdlp(custom_path: &str) -> (Option<PathBuf>, String) {
    let custom = custom_path.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return (Some(p), "custom".to_string());
        }
    }

    let bin_name = binary_filename();

    // 1. Alongside executable (portable / sidecar mode)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return (Some(candidate), "sidecar".to_string());
            }
            let sidecar_sub = dir.join("binaries").join(bin_name);
            if sidecar_sub.is_file() {
                return (Some(sidecar_sub), "sidecar".to_string());
            }
        }
    }

    // 2. AppData/YTBG Player/bin/yt-dlp(.exe)
    let appdata_candidate = storage::bin_dir().join(bin_name);
    if appdata_candidate.is_file() {
        return (Some(appdata_candidate), "appdata".to_string());
    }

    // 3. System PATH
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return (Some(candidate), "system".to_string());
            }
        }
    }

    (None, "missing".to_string())
}

pub async fn check_ytdlp_status(custom_path: &str) -> YtDlpStatus {
    let (path, source) = find_ytdlp(custom_path);
    let Some(bin_path) = path else {
        return YtDlpStatus {
            installed: false,
            path: None,
            version: None,
            source,
        };
    };

    let mut cmd = Command::new(&bin_path);
    cmd.arg("--version");
    configure_cmd(&mut cmd);

    let version = match tokio::time::timeout(Duration::from_secs(6), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => {
            let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        }
        _ => None,
    };

    YtDlpStatus {
        installed: version.is_some() || bin_path.is_file(),
        path: Some(bin_path.to_string_lossy().to_string()),
        version,
        source,
    }
}

pub async fn download_ytdlp() -> Result<YtDlpStatus, String> {
    let url = if cfg!(target_os = "windows") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"
    } else if cfg!(target_os = "macos") {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos"
    } else {
        "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("YTBG-Player/0.1")
        .build()
        .map_err(|e| format!("Gagal membuat HTTP client: {e}"))?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Gagal mengunduh yt-dlp: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Unduhan yt-dlp gagal (HTTP {})",
            resp.status().as_u16()
        ));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Gagal membaca file yt-dlp: {e}"))?;

    let target = storage::bin_dir().join(binary_filename());
    tokio::fs::write(&target, &bytes)
        .await
        .map_err(|e| format!("Gagal menyimpan yt-dlp ke AppData: {e}"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        let _ = std::fs::set_permissions(&target, perms);
    }

    Ok(check_ytdlp_status("").await)
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputKind {
    YouTubeVideo,
    YouTubePlaylist,
    SpotifyTrack,
    SpotifyCollection,
    SearchQuery,
}

pub fn classify_input(raw: &str) -> InputKind {
    let trimmed = raw.trim().to_lowercase();
    if trimmed.starts_with("spotify:track:") {
        return InputKind::SpotifyTrack;
    }
    if trimmed.starts_with("spotify:playlist:") || trimmed.starts_with("spotify:album:") {
        return InputKind::SpotifyCollection;
    }
    if trimmed.contains("open.spotify.com/") {
        if trimmed.contains("/track/") {
            return InputKind::SpotifyTrack;
        }
        if trimmed.contains("/playlist/") || trimmed.contains("/album/") {
            return InputKind::SpotifyCollection;
        }
    }
    if trimmed.contains("youtube.com/")
        || trimmed.contains("youtu.be/")
        || trimmed.contains("music.youtube.com/")
    {
        if trimmed.contains("/playlist?") || (trimmed.contains("list=") && !trimmed.contains("v="))
        {
            return InputKind::YouTubePlaylist;
        }
        return InputKind::YouTubeVideo;
    }
    InputKind::SearchQuery
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#x2019;", "'")
}

fn extract_meta_content(html: &str, property: &str) -> Option<String> {
    let patterns = [
        format!("property=\"{property}\" content=\""),
        format!("name=\"{property}\" content=\""),
    ];
    for pat in &patterns {
        if let Some(pos) = html.find(pat) {
            let start = pos + pat.len();
            if let Some(end) = html[start..].find('"') {
                let val = decode_html_entities(&html[start..start + end]);
                if !val.trim().is_empty() {
                    return Some(val.trim().to_string());
                }
            }
        }
    }
    None
}

async fn resolve_spotify_metadata(url: &str) -> Result<(String, String, Option<String>), String> {
    let normalized = if let Some(rest) = url.trim().strip_prefix("spotify:") {
        let parts: Vec<&str> = rest.split(':').collect();
        if parts.len() >= 2 {
            format!("https://open.spotify.com/{}/{}", parts[0], parts[1])
        } else {
            url.trim().to_string()
        }
    } else {
        url.trim().to_string()
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut title = String::new();
    let mut artist = String::new();
    let mut thumb: Option<String> = None;

    // 1. Official public Spotify oEmbed endpoint (no API key needed)
    let oembed_url = format!(
        "https://open.spotify.com/oembed?url={}",
        urlencoding::encode(&normalized)
    );
    if let Ok(resp) = client.get(&oembed_url).send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<Value>().await {
                if let Some(t) = json.get("title").and_then(Value::as_str) {
                    title = t.trim().to_string();
                }
                if let Some(th) = json.get("thumbnail_url").and_then(Value::as_str) {
                    thumb = Some(th.to_string());
                }
            }
        }
    }

    // 2. HTML meta fallback for artist name
    if let Ok(resp) = client.get(&normalized).send().await {
        if resp.status().is_success() {
            if let Ok(html) = resp.text().await {
                if title.is_empty() {
                    if let Some(t) = extract_meta_content(&html, "og:title") {
                        title = t;
                    }
                }
                if thumb.is_none() {
                    thumb = extract_meta_content(&html, "og:image");
                }
                if let Some(desc) = extract_meta_content(&html, "og:description") {
                    // Format is usually "Artist · Album · Song · Year" or "Artist - Song"
                    if let Some(first) = desc.split(" · ").next() {
                        let candidate = first.trim();
                        if !candidate.is_empty()
                            && !candidate.to_lowercase().contains("listen to")
                            && !candidate.eq_ignore_ascii_case(&title)
                        {
                            artist = candidate.to_string();
                        }
                    }
                }
                if artist.is_empty() {
                    if let Some(tag_start) = html.find("<title>") {
                        let s = tag_start + 7;
                        if let Some(tag_end) = html[s..].find("</title>") {
                            let page_title = decode_html_entities(&html[s..s + tag_end]);
                            // e.g. "Evaluasi - song and lyrics by Hindia | Spotify"
                            if let Some(by_idx) = page_title.to_lowercase().find(" by ") {
                                let after = &page_title[by_idx + 4..];
                                let a = after.split(" | ").next().unwrap_or(after).trim();
                                if !a.is_empty() {
                                    artist = a.to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if title.is_empty() {
        return Err(
            "Tidak dapat membaca metadata dari tautan Spotify. Pastikan tautan bersifat publik."
                .to_string(),
        );
    }

    Ok((title, artist, thumb))
}

fn require_ytdlp(custom_path: &str) -> Result<PathBuf, String> {
    let (path, _) = find_ytdlp(custom_path);
    path.ok_or_else(|| {
        "yt-dlp belum ditemukan. Klik tombol 'Unduh yt-dlp' di atas atau pasang yt-dlp di PATH."
            .to_string()
    })
}

async fn run_ytdlp_json(bin: &Path, args: &[String]) -> Result<Vec<Value>, String> {
    let mut cmd = Command::new(bin);
    cmd.args(args);
    cmd.arg("--no-warnings");
    cmd.arg("--encoding");
    cmd.arg("utf-8");
    configure_cmd(&mut cmd);

    let out = tokio::time::timeout(Duration::from_secs(35), cmd.output())
        .await
        .map_err(|_| "yt-dlp timeout saat mengambil data.".to_string())?
        .map_err(|e| format!("Gagal menjalankan yt-dlp: {e}"))?;

    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut values = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
            values.push(v);
        }
    }

    if values.is_empty() && !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = stderr.lines().last().unwrap_or("Unknown yt-dlp error");
        return Err(format!("yt-dlp error: {msg}"));
    }

    Ok(values)
}

fn pick_thumbnail(v: &Value, id: &str) -> String {
    if let Some(t) = v.get("thumbnail").and_then(Value::as_str) {
        if !t.is_empty() {
            return t.to_string();
        }
    }
    if let Some(arr) = v.get("thumbnails").and_then(Value::as_array) {
        if let Some(best) = arr.last().and_then(|o| o.get("url")).and_then(Value::as_str) {
            if !best.is_empty() {
                return best.to_string();
            }
        }
    }
    if !id.is_empty() && id.len() == 11 {
        return format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
    }
    String::new()
}

fn parse_track_value(v: &Value, source_hint: &str) -> Option<Track> {
    let id = v.get("id").and_then(Value::as_str)?.trim().to_string();
    if id.is_empty() {
        return None;
    }
    let raw_title = v
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("Unknown Track")
        .trim()
        .to_string();
    if raw_title == "[Deleted video]" || raw_title == "[Private video]" {
        return None;
    }

    let raw_artist = v
        .get("artist")
        .or_else(|| v.get("channel"))
        .or_else(|| v.get("uploader"))
        .and_then(Value::as_str)
        .unwrap_or("Unknown Artist")
        .replace(" - Topic", "")
        .trim()
        .to_string();

    let album = v
        .get("album")
        .and_then(Value::as_str)
        .unwrap_or("Single")
        .trim()
        .to_string();

    let duration = v
        .get("duration")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);

    let url = v
        .get("webpage_url")
        .or_else(|| v.get("url"))
        .and_then(Value::as_str)
        .map(|s| {
            if s.starts_with("http") {
                s.to_string()
            } else {
                format!("https://www.youtube.com/watch?v={id}")
            }
        })
        .unwrap_or_else(|| format!("https://www.youtube.com/watch?v={id}"));

    let thumbnail = pick_thumbnail(v, &id);

    Some(Track {
        id,
        title: raw_title,
        artist: if raw_artist.is_empty() {
            "Unknown Artist".to_string()
        } else {
            raw_artist
        },
        album: if album.is_empty() {
            "Single".to_string()
        } else {
            album
        },
        duration,
        thumbnail,
        source_url: url,
        source: source_hint.to_string(),
        added_at: storage::now_unix(),
    })
}

fn flatten_entries(values: Vec<Value>, source_hint: &str) -> Vec<Track> {
    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    for val in values {
        if let Some(entries) = val.get("entries").and_then(Value::as_array) {
            for e in entries {
                if let Some(t) = parse_track_value(e, source_hint) {
                    if seen.insert(t.id.clone()) {
                        tracks.push(t);
                    }
                }
            }
        } else if let Some(t) = parse_track_value(&val, source_hint) {
            if seen.insert(t.id.clone()) {
                tracks.push(t);
            }
        }
    }
    tracks
}

pub async fn search_or_resolve(
    catalog: &CatalogState,
    query: String,
    custom_path: &str,
) -> Result<SearchResponse, String> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(SearchResponse {
            query: trimmed,
            kind: "empty".to_string(),
            label: "Kosong".to_string(),
            tracks: Vec::new(),
        });
    }

    let kind = classify_input(&trimmed);

    match kind {
        InputKind::SpotifyTrack => {
            let (title, artist, sp_thumb) = resolve_spotify_metadata(&trimmed).await?;
            let yt_query = format!("{artist} {title} official audio").trim().to_string();
            // Fast path: pure-Rust Innertube search (~250ms, no Python startup)
            let mut tracks = catalog::innertube_search_videos(catalog, &yt_query, &title, 6).await;
            if tracks.is_empty() {
                if let Ok(bin) = require_ytdlp(custom_path) {
                    let args = vec![
                        "--flat-playlist".to_string(),
                        "--dump-single-json".to_string(),
                        format!("ytsearch6:{yt_query}"),
                    ];
                    if let Ok(vals) = run_ytdlp_json(&bin, &args).await {
                        tracks = flatten_entries(vals, "spotify");
                    }
                }
            }
            for t in &mut tracks {
                t.source = "spotify".to_string();
            }
            if let Some(first) = tracks.first_mut() {
                if let Some(th) = sp_thumb {
                    first.thumbnail = th;
                }
                if !artist.is_empty() {
                    first.artist = artist.clone();
                }
            }
            let label = if artist.is_empty() {
                format!("Padanan Spotify: {title}")
            } else {
                format!("Padanan Spotify: {title} — {artist}")
            };
            Ok(SearchResponse {
                query: trimmed,
                kind: "spotify_track".to_string(),
                label,
                tracks,
            })
        }
        InputKind::SpotifyCollection => {
            let (title, artist, _) = resolve_spotify_metadata(&trimmed).await?;
            let q = if artist.is_empty() {
                title.clone()
            } else {
                format!("{artist} {title}")
            };
            let mut tracks = catalog::fast_catalog_search(&catalog.client, &q).await;
            if tracks.is_empty() {
                tracks = catalog::innertube_search_videos(catalog, &format!("{q} mix"), &title, 12).await;
            }
            for t in &mut tracks {
                t.source = "spotify".to_string();
            }
            Ok(SearchResponse {
                query: trimmed,
                kind: "spotify_collection".to_string(),
                label: format!("Hasil Spotify: {title}"),
                tracks,
            })
        }
        InputKind::YouTubeVideo => {
            // Try fast single-video via Innertube search/metadata first if yt-dlp missing
            if let Ok(bin) = require_ytdlp(custom_path) {
                let args = vec![
                    "--no-playlist".to_string(),
                    "--ignore-config".to_string(),
                    "--dump-json".to_string(),
                    trimmed.clone(),
                ];
                if let Ok(vals) = run_ytdlp_json(&bin, &args).await {
                    let tracks = flatten_entries(vals, "youtube");
                    if !tracks.is_empty() {
                        let label = format!("Tautan YouTube: {}", tracks[0].title);
                        return Ok(SearchResponse {
                            query: trimmed,
                            kind: "youtube_video".to_string(),
                            label,
                            tracks,
                        });
                    }
                }
            }
            let tracks = catalog::innertube_search_videos(catalog, &trimmed, "", 5).await;
            if tracks.is_empty() {
                return Err("Gagal membaca tautan YouTube. Pastikan tautan publik atau yt-dlp terpasang.".to_string());
            }
            Ok(SearchResponse {
                query: trimmed,
                kind: "youtube_video".to_string(),
                label: format!("Tautan YouTube: {}", tracks[0].title),
                tracks,
            })
        }
        InputKind::YouTubePlaylist => {
            let bin = require_ytdlp(custom_path)?;
            let args = vec![
                "--flat-playlist".to_string(),
                "--ignore-config".to_string(),
                "--playlist-end".to_string(),
                "40".to_string(),
                "--dump-single-json".to_string(),
                trimmed.clone(),
            ];
            let vals = run_ytdlp_json(&bin, &args).await?;
            let tracks = flatten_entries(vals, "youtube");
            Ok(SearchResponse {
                query: trimmed,
                kind: "youtube_playlist".to_string(),
                label: format!("Playlist YouTube ({} lagu)", tracks.len()),
                tracks,
            })
        }
        InputKind::SearchQuery => {
            // Fast path: Deezer + iTunes open APIs (~200-350ms, HD covers, zero subprocess)
            let mut tracks = catalog::fast_catalog_search(&catalog.client, &trimmed).await;
            if tracks.is_empty() {
                // Fast fallback: pure-Rust YouTube Innertube search (~300ms)
                tracks = catalog::innertube_search_videos(catalog, &trimmed, &trimmed, 15).await;
            }
            if tracks.is_empty() {
                if let Ok(bin) = require_ytdlp(custom_path) {
                    let args = vec![
                        "--flat-playlist".to_string(),
                        "--dump-single-json".to_string(),
                        format!("ytsearch15:{trimmed}"),
                    ];
                    if let Ok(vals) = run_ytdlp_json(&bin, &args).await {
                        tracks = flatten_entries(vals, "youtube");
                    }
                }
            }
            Ok(SearchResponse {
                query: trimmed.clone(),
                kind: "search".to_string(),
                label: format!("Hasil pencarian untuk \"{trimmed}\""),
                tracks,
            })
        }
    }
}

pub async fn get_radio_recommendations(
    catalog: &CatalogState,
    seed_id: Option<String>,
    seed_artist: String,
    seed_title: String,
    exclude_ids: Vec<String>,
    custom_path: &str,
) -> Result<Vec<Track>, String> {
    let excluded: HashSet<String> = exclude_ids.into_iter().collect();
    let mut collected: Vec<Track> = Vec::new();
    let mut seen: HashSet<String> = excluded.clone();

    // 1. Fast catalog-based radio recommendations (Deezer/iTunes ~250ms, works for all seed types)
    let seed_query = if !seed_artist.trim().is_empty() {
        format!("{}", seed_artist.trim())
    } else {
        seed_title.trim().to_string()
    };
    if !seed_query.is_empty() {
        let fast = catalog::fast_catalog_search(&catalog.client, &seed_query).await;
        for mut t in fast {
            if seen.insert(t.id.clone()) {
                t.source = "radio".to_string();
                collected.push(t);
            }
        }
    }

    // 2. If seed_id is a real 11-char YT ID & yt-dlp is present, also pull genuine YT Mix (RD<id>)
    if collected.len() < 6 {
        if let (Some(id), Ok(bin)) = (seed_id.as_deref(), require_ytdlp(custom_path)) {
            let id = id.trim();
            if id.len() == 11 {
                let mix_url = format!("https://www.youtube.com/watch?v={id}&list=RD{id}");
                let args = vec![
                    "--flat-playlist".to_string(),
                    "--ignore-config".to_string(),
                    "--playlist-end".to_string(),
                    "18".to_string(),
                    "--dump-single-json".to_string(),
                    mix_url,
                ];
                if let Ok(vals) = run_ytdlp_json(&bin, &args).await {
                    for t in flatten_entries(vals, "radio") {
                        if t.duration > 0.0 && !(40.0..=900.0).contains(&t.duration) {
                            continue;
                        }
                        if seen.insert(t.id.clone()) {
                            collected.push(t);
                        }
                    }
                }
            }
        }
    }

    // 3. Final fallback: pure-Rust Innertube search
    if collected.len() < 4 {
        let q = format!("{seed_query} lagu mirip mix");
        for mut t in catalog::innertube_search_videos(catalog, &q, "", 12).await {
            if t.duration > 0.0 && !(40.0..=900.0).contains(&t.duration) {
                continue;
            }
            if seen.insert(t.id.clone()) {
                t.source = "radio".to_string();
                collected.push(t);
            }
        }
    }

    collected.truncate(14);
    Ok(collected)
}

async fn ytdlp_extract_single_fast(
    bin: &Path,
    video_id: &str,
    quality: &str,
) -> Option<catalog::DirectAudioFormat> {
    let fmt = match quality {
        "saver" => "bestaudio[abr<=96][ext=m4a]/bestaudio[abr<=128]/worstaudio",
        "high" => "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio",
        _ => "bestaudio[ext=m4a]/bestaudio[acodec=opus]/bestaudio",
    };
    let target_url = format!("https://www.youtube.com/watch?v={video_id}");

    // Try default smart extractor first, then mobile/VR fallback clients if 403/unplayable
    let client_profiles: [Option<&str>; 2] = [
        None,
        Some("youtube:player_client=android_vr,ios,tv,mweb"),
    ];

    for profile in client_profiles {
        let mut cmd = Command::new(bin);
        cmd.args([
            "--no-playlist",
            "--no-warnings",
            "--ignore-config",
            "--no-check-certificates",
            "--socket-timeout",
            "8",
            "--encoding",
            "utf-8",
            "-f",
            fmt,
            "--print",
            "%(url)s\n%(ext)s\n%(duration)s",
        ]);
        if let Some(ext_arg) = profile {
            cmd.args(["--extractor-args", ext_arg]);
        }
        cmd.arg(&target_url);
        configure_cmd(&mut cmd);

        let Ok(Ok(out)) = tokio::time::timeout(Duration::from_secs(16), cmd.output()).await else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let mut lines = text.lines();
        let url = lines.next().unwrap_or("").trim().to_string();
        if !url.starts_with("http") {
            continue;
        }
        let ext = lines.next().unwrap_or("m4a").trim();
        let duration = lines
            .next()
            .unwrap_or("0")
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0);

        let content_type = match ext {
            "webm" => "audio/webm",
            "opus" => "audio/ogg",
            "mp3" => "audio/mpeg",
            "ogg" => "audio/ogg",
            _ => "audio/mp4",
        }
        .to_string();

        return Some(catalog::DirectAudioFormat {
            url,
            content_type,
            duration,
            user_agent: None,
            engine: if profile.is_some() {
                "yt-dlp:fallback".to_string()
            } else {
                "yt-dlp".to_string()
            },
        });
    }

    None
}

pub async fn resolve_audio_stream(
    proxy: &AudioProxyState,
    catalog: &CatalogState,
    track_id: &str,
    title: &str,
    artist: &str,
    source_url: &str,
    quality: &str,
    custom_path: &str,
    force_refresh: bool,
) -> Result<AudioStreamResponse, String> {
    // 1. Check fresh in-memory cache (< 90 min) unless force_refresh requested
    if !force_refresh {
        let cache = proxy.cache.read().await;
        if let Some(entry) = cache.get(track_id) {
            if entry.cached_at.elapsed() < Duration::from_secs(90 * 60) {
                return Ok(AudioStreamResponse {
                    track_id: track_id.to_string(),
                    resolved_id: entry.resolved_id.clone(),
                    stream_url: format!("http://127.0.0.1:{}/stream/{}", proxy.port, track_id),
                    duration: entry.duration,
                    content_type: entry.content_type.clone(),
                    engine: format!("cache:{}", entry.engine),
                });
            }
        }
    } else {
        proxy.evict(track_id).await;
    }

    // 2. Build ordered list of playable YouTube video ID candidates
    let mut candidates: Vec<String> = Vec::new();
    let is_yt_id = track_id.len() == 11
        && track_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');

    if is_yt_id {
        candidates.push(track_id.to_string());
    }

    // Extract 11-char ID if source_url is a YouTube link
    if !is_yt_id && (source_url.contains("youtube.com/") || source_url.contains("youtu.be/")) {
        if let Some(idx) = source_url.find("v=") {
            let slice = &source_url[idx + 2..];
            let id: String = slice.chars().take(11).collect();
            if id.len() == 11 && !candidates.contains(&id) {
                candidates.push(id);
            }
        }
    }

    // If catalog track (Deezer / Apple Music / iTunes / Spotify) OR force refresh for alternate match,
    // search YouTube directly via pure-Rust Innertube (~250ms, ZERO subprocess!)
    if candidates.is_empty() || (force_refresh && !title.trim().is_empty()) {
        let search_q = format!("{} {} official audio", artist.trim(), title.trim())
            .trim()
            .to_string();
        let matches = catalog::innertube_search_videos(catalog, &search_q, title, 5).await;
        for m in matches {
            if !candidates.contains(&m.id) {
                candidates.push(m.id);
            }
        }
        // Extra relaxed query if nothing found yet
        if candidates.is_empty() {
            let fallback_q = format!("{} {}", artist.trim(), title.trim())
                .trim()
                .to_string();
            for m in catalog::innertube_search_videos(catalog, &fallback_q, title, 4).await {
                if !candidates.contains(&m.id) {
                    candidates.push(m.id);
                }
            }
        }
    }

    // Fallback to yt-dlp search if Innertube search gave zero candidates
    let ytdlp_bin = find_ytdlp(custom_path).0;
    if candidates.is_empty() {
        if let Some(ref bin) = ytdlp_bin {
            let q = format!("{} {}", artist.trim(), title.trim()).trim().to_string();
            if !q.is_empty() {
                let args = vec![
                    "--flat-playlist".to_string(),
                    "--ignore-config".to_string(),
                    "--dump-single-json".to_string(),
                    format!("ytsearch4:{q}"),
                ];
                if let Ok(vals) = run_ytdlp_json(bin, &args).await {
                    for t in flatten_entries(vals, "youtube") {
                        if !candidates.contains(&t.id) {
                            candidates.push(t.id);
                        }
                    }
                }
            }
        }
    }

    if candidates.is_empty() {
        return Err("Audio padanan tidak ditemukan untuk lagu ini.".to_string());
    }

    // 3. Try pure-Rust Innertube direct audio across top candidates FIRST (super fast ~300-600ms!)
    for vid in candidates.iter().take(4) {
        if let Some(direct) = catalog::innertube_resolve_audio(catalog, vid, quality).await {
            let entry = CachedStream {
                resolved_id: vid.clone(),
                url: direct.url,
                content_type: direct.content_type.clone(),
                user_agent: direct.user_agent,
                referer: None,
                duration: direct.duration,
                engine: direct.engine.clone(),
                cached_at: Instant::now(),
            };
            {
                let mut cache = proxy.cache.write().await;
                cache.insert(track_id.to_string(), entry.clone());
                if vid != track_id {
                    cache.insert(vid.clone(), entry);
                }
            }
            return Ok(AudioStreamResponse {
                track_id: track_id.to_string(),
                resolved_id: vid.clone(),
                stream_url: format!("http://127.0.0.1:{}/stream/{}", proxy.port, track_id),
                duration: direct.duration,
                content_type: direct.content_type,
                engine: direct.engine,
            });
        }
    }

    // 4. Fallback: fast yt-dlp multi-client extraction across top candidates (handles ciphered/SABR)
    if let Some(ref bin) = ytdlp_bin {
        for vid in candidates.iter().take(3) {
            if let Some(direct) = ytdlp_extract_single_fast(bin, vid, quality).await {
                let entry = CachedStream {
                    resolved_id: vid.clone(),
                    url: direct.url,
                    content_type: direct.content_type.clone(),
                    user_agent: direct.user_agent,
                    referer: None,
                    duration: direct.duration,
                    engine: direct.engine.clone(),
                    cached_at: Instant::now(),
                };
                {
                    let mut cache = proxy.cache.write().await;
                    cache.insert(track_id.to_string(), entry.clone());
                    if vid != track_id {
                        cache.insert(vid.clone(), entry);
                    }
                }
                return Ok(AudioStreamResponse {
                    track_id: track_id.to_string(),
                    resolved_id: vid.clone(),
                    stream_url: format!("http://127.0.0.1:{}/stream/{}", proxy.port, track_id),
                    duration: direct.duration,
                    content_type: direct.content_type,
                    engine: direct.engine,
                });
            }
        }
    }

    Err("Semua sumber audio sedang menolak atau lagu dibatasi wilayah. Coba lagu lain atau perbarui yt-dlp.".to_string())
}

pub async fn start_audio_proxy() -> AudioProxyState {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind localhost audio proxy");
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let state = AudioProxyState::new(port);

    let loop_state = state.clone();
    tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                continue;
            };
            let st = loop_state.clone();
            tokio::spawn(async move {
                let _ = handle_proxy_client(socket, st).await;
            });
        }
    });

    state
}

async fn handle_proxy_client(
    mut socket: TcpStream,
    state: AudioProxyState,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = vec![0u8; 4096];
    let n = socket.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let req_text = String::from_utf8_lossy(&buf[..n]);
    let mut lines = req_text.lines();
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Range\r\nAccess-Control-Allow-Methods: GET, HEAD, OPTIONS\r\n\r\n";
        socket.write_all(resp.as_bytes()).await?;
        return Ok(());
    }

    let Some(track_id) = path.strip_prefix("/stream/").map(|s| s.split('?').next().unwrap_or(s))
    else {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
            .await?;
        return Ok(());
    };

    let mut range_header: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("range") {
                range_header = Some(v.trim().to_string());
            }
        }
    }

    let cached = {
        let cache = state.cache.read().await;
        cache.get(track_id).cloned()
    };

    let Some(entry) = cached else {
        socket
            .write_all(b"HTTP/1.1 404 Not Found\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\n\r\n")
            .await?;
        return Ok(());
    };

    let mut upstream_req = state.client.get(&entry.url);
    if let Some(ua) = &entry.user_agent {
        upstream_req = upstream_req.header("User-Agent", ua);
    }
    if let Some(rf) = &entry.referer {
        upstream_req = upstream_req.header("Referer", rf);
    }
    if let Some(range) = &range_header {
        upstream_req = upstream_req.header("Range", range);
    }

    let upstream = upstream_req.send().await?;
    let status = upstream.status();

    // Evict expired/blocked URLs immediately so frontend auto-retry grabs a fresh stream/candidate
    if status.as_u16() == 403 || status.as_u16() == 410 {
        state.evict(track_id).await;
        let gone = "HTTP/1.1 410 Gone\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        socket.write_all(gone.as_bytes()).await?;
        return Ok(());
    }

    let status_line = if status.as_u16() == 206 {
        "HTTP/1.1 206 Partial Content"
    } else if status.is_success() {
        "HTTP/1.1 200 OK"
    } else {
        "HTTP/1.1 502 Bad Gateway"
    };

    let mut header_out = format!(
        "{status_line}\r\nAccess-Control-Allow-Origin: *\r\nAccept-Ranges: bytes\r\nConnection: close\r\n"
    );

    let ct = upstream
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or(&entry.content_type);
    header_out.push_str(&format!("Content-Type: {ct}\r\n"));

    if let Some(cl) = upstream
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
    {
        header_out.push_str(&format!("Content-Length: {cl}\r\n"));
    }
    if let Some(cr) = upstream
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
    {
        header_out.push_str(&format!("Content-Range: {cr}\r\n"));
    }
    header_out.push_str("\r\n");
    socket.write_all(header_out.as_bytes()).await?;

    if method == "HEAD" || !status.is_success() {
        return Ok(());
    }

    let mut byte_stream = upstream.bytes_stream();
    while let Some(chunk_res) = byte_stream.next().await {
        let Ok(chunk) = chunk_res else {
            break;
        };
        if socket.write_all(&chunk).await.is_err() {
            break;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_links_and_queries() {
        assert_eq!(
            classify_input("https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT?si=123"),
            InputKind::SpotifyTrack
        );
        assert_eq!(
            classify_input("spotify:track:abc"),
            InputKind::SpotifyTrack
        );
        assert_eq!(
            classify_input("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"),
            InputKind::SpotifyCollection
        );
        assert_eq!(
            classify_input("https://music.youtube.com/watch?v=dQw4w9WgXcQ"),
            InputKind::YouTubeVideo
        );
        assert_eq!(
            classify_input("https://www.youtube.com/playlist?list=PL12345"),
            InputKind::YouTubePlaylist
        );
        assert_eq!(classify_input("Hindia Evaluasi"), InputKind::SearchQuery);
    }

    #[test]
    fn decodes_html_entities_cleanly() {
        assert_eq!(
            decode_html_entities("Rock &amp; Roll &#39;99"),
            "Rock & Roll '99"
        );
    }
}
