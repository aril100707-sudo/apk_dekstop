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
    pub url: String,
    pub content_type: String,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub duration: f64,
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
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self {
            port,
            client,
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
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

pub async fn search_or_resolve(query: String, custom_path: &str) -> Result<SearchResponse, String> {
    let trimmed = query.trim().to_string();
    if trimmed.is_empty() {
        return Ok(SearchResponse {
            query: trimmed,
            kind: "empty".to_string(),
            label: "Kosong".to_string(),
            tracks: Vec::new(),
        });
    }

    let bin = require_ytdlp(custom_path)?;
    let kind = classify_input(&trimmed);

    match kind {
        InputKind::SpotifyTrack => {
            let (title, artist, sp_thumb) = resolve_spotify_metadata(&trimmed).await?;
            let yt_query = format!("{artist} {title} official audio").trim().to_string();
            let args = vec![
                "--flat-playlist".to_string(),
                "--dump-single-json".to_string(),
                format!("ytsearch6:{yt_query}"),
            ];
            let vals = run_ytdlp_json(&bin, &args).await?;
            let mut tracks = flatten_entries(vals, "spotify");
            if let Some(first) = tracks.first_mut() {
                if let Some(th) = sp_thumb {
                    if first.thumbnail.is_empty() {
                        first.thumbnail = th;
                    }
                }
                if !artist.is_empty() && first.artist.to_lowercase().contains("topic") {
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
            let yt_query = if artist.is_empty() {
                format!("{title} playlist music")
            } else {
                format!("{artist} {title} full album mix")
            };
            let args = vec![
                "--flat-playlist".to_string(),
                "--dump-single-json".to_string(),
                format!("ytsearch12:{yt_query}"),
            ];
            let vals = run_ytdlp_json(&bin, &args).await?;
            let tracks = flatten_entries(vals, "spotify");
            Ok(SearchResponse {
                query: trimmed,
                kind: "spotify_collection".to_string(),
                label: format!("Hasil Spotify: {title}"),
                tracks,
            })
        }
        InputKind::YouTubeVideo => {
            let args = vec![
                "--no-playlist".to_string(),
                "--dump-json".to_string(),
                trimmed.clone(),
            ];
            let vals = run_ytdlp_json(&bin, &args).await?;
            let tracks = flatten_entries(vals, "youtube");
            let label = tracks
                .first()
                .map(|t| format!("Tautan YouTube: {}", t.title))
                .unwrap_or_else(|| "Tautan YouTube".to_string());
            Ok(SearchResponse {
                query: trimmed,
                kind: "youtube_video".to_string(),
                label,
                tracks,
            })
        }
        InputKind::YouTubePlaylist => {
            let args = vec![
                "--flat-playlist".to_string(),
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
            let args = vec![
                "--flat-playlist".to_string(),
                "--dump-single-json".to_string(),
                format!("ytsearch15:{trimmed}"),
            ];
            let vals = run_ytdlp_json(&bin, &args).await?;
            let tracks = flatten_entries(vals, "youtube");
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
    seed_id: Option<String>,
    seed_artist: String,
    seed_title: String,
    exclude_ids: Vec<String>,
    custom_path: &str,
) -> Result<Vec<Track>, String> {
    let bin = require_ytdlp(custom_path)?;
    let excluded: HashSet<String> = exclude_ids.into_iter().collect();
    let mut collected: Vec<Track> = Vec::new();
    let mut seen: HashSet<String> = excluded.clone();

    // 1. Best source: YouTube Music / Mix Radio playlist (list=RD<id>)
    if let Some(id) = seed_id.as_deref() {
        let id = id.trim();
        if id.len() == 11 {
            let mix_url = format!("https://www.youtube.com/watch?v={id}&list=RD{id}");
            let args = vec![
                "--flat-playlist".to_string(),
                "--playlist-end".to_string(),
                "20".to_string(),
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

    // 2. Fallback / supplement: related genre/vibe query
    if collected.len() < 4 {
        let query = if !seed_artist.trim().is_empty() {
            format!("{} radio mix lagu mirip", seed_artist.trim())
        } else {
            format!("{} lagu mirip", seed_title.trim())
        };
        let args = vec![
            "--flat-playlist".to_string(),
            "--dump-single-json".to_string(),
            format!("ytsearch15:{query}"),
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

    collected.truncate(12);
    Ok(collected)
}

pub async fn resolve_audio_stream(
    proxy: &AudioProxyState,
    track_id: &str,
    source_url: &str,
    quality: &str,
    custom_path: &str,
) -> Result<AudioStreamResponse, String> {
    // Check fresh cache (< 45 min)
    {
        let cache = proxy.cache.read().await;
        if let Some(entry) = cache.get(track_id) {
            if entry.cached_at.elapsed() < Duration::from_secs(45 * 60) {
                return Ok(AudioStreamResponse {
                    track_id: track_id.to_string(),
                    stream_url: format!("http://127.0.0.1:{}/stream/{}", proxy.port, track_id),
                    duration: entry.duration,
                    content_type: entry.content_type.clone(),
                });
            }
        }
    }

    let bin = require_ytdlp(custom_path)?;
    let fmt = match quality {
        "saver" => "bestaudio[abr<=96][ext=m4a]/bestaudio[abr<=128]/worstaudio",
        "high" => "bestaudio[ext=m4a]/bestaudio[ext=webm]/bestaudio",
        _ => "bestaudio[ext=m4a]/bestaudio[acodec=opus]/bestaudio",
    };

    let target_url = if source_url.trim().starts_with("http") {
        source_url.trim().to_string()
    } else {
        format!("https://www.youtube.com/watch?v={track_id}")
    };

    let args = vec![
        "--no-playlist".to_string(),
        "-f".to_string(),
        fmt.to_string(),
        "--dump-json".to_string(),
        target_url,
    ];

    let vals = run_ytdlp_json(&bin, &args).await?;
    let v = vals
        .into_iter()
        .next()
        .ok_or_else(|| "Gagal mengekstrak stream audio.".to_string())?;

    let stream_url = v
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| "Stream audio tidak tersedia untuk lagu ini.".to_string())?
        .to_string();

    let ext = v.get("ext").and_then(Value::as_str).unwrap_or("m4a");
    let content_type = match ext {
        "webm" => "audio/webm",
        "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        _ => "audio/mp4",
    }
    .to_string();

    let duration = v.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
    let headers = v.get("http_headers");
    let user_agent = headers
        .and_then(|h| h.get("User-Agent"))
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let referer = headers
        .and_then(|h| h.get("Referer"))
        .and_then(Value::as_str)
        .map(ToString::to_string);

    {
        let mut cache = proxy.cache.write().await;
        cache.insert(
            track_id.to_string(),
            CachedStream {
                url: stream_url,
                content_type: content_type.clone(),
                user_agent,
                referer,
                duration,
                cached_at: Instant::now(),
            },
        );
    }

    Ok(AudioStreamResponse {
        track_id: track_id.to_string(),
        stream_url: format!("http://127.0.0.1:{}/stream/{}", proxy.port, track_id),
        duration,
        content_type,
    })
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
