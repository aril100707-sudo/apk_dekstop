use crate::models::{HomeFeed, HomeSection, Track};
use crate::storage;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct CatalogState {
    pub client: Client,
    home_cache: Arc<RwLock<Option<(Instant, HomeFeed)>>>,
    visitor_cache: Arc<RwLock<Option<(Instant, String)>>>,
    yt_match_cache: Arc<RwLock<std::collections::HashMap<String, Vec<Track>>>>,
}

impl Default for CatalogState {
    fn default() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(9))
            .connect_timeout(Duration::from_secs(5))
            .pool_max_idle_per_host(8)
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36")
            .build()
            .unwrap_or_default();
        Self {
            client,
            home_cache: Arc::new(RwLock::new(None)),
            visitor_cache: Arc::new(RwLock::new(None)),
            yt_match_cache: Arc::new(RwLock::new(std::collections::HashMap::new())),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DirectAudioFormat {
    pub url: String,
    pub content_type: String,
    pub duration: f64,
    pub user_agent: Option<String>,
    pub engine: String,
}

fn normalize_key(artist: &str, title: &str) -> String {
    let clean = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!("{}|{}", clean(artist), clean(title))
}

fn upscale_apple_artwork(url: &str) -> String {
    if url.contains("100x100") {
        url.replace("100x100", "400x400")
    } else if url.contains("60x60") {
        url.replace("60x60", "400x400")
    } else {
        url.to_string()
    }
}

fn parse_deezer_tracks(json: &Value, source_label: &str) -> Vec<Track> {
    let mut out = Vec::new();
    let Some(arr) = json.get("data").and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        let Some(id_val) = item.get("id") else {
            continue;
        };
        let id_str = if let Some(n) = id_val.as_u64() {
            n.to_string()
        } else if let Some(s) = id_val.as_str() {
            s.to_string()
        } else {
            continue;
        };
        let title = item
            .get("title")
            .or_else(|| item.get("title_short"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let artist = item
            .get("artist")
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .trim()
            .to_string();
        let album = item
            .get("album")
            .and_then(|a| a.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("Single")
            .trim()
            .to_string();
        let thumb = item
            .get("album")
            .and_then(|a| a.get("cover_big").or_else(|| a.get("cover_medium")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let duration = item.get("duration").and_then(Value::as_f64).unwrap_or(0.0);
        let link = item
            .get("link")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.push(Track {
            id: format!("dz_{id_str}"),
            title,
            artist,
            album,
            duration,
            thumbnail: thumb,
            source_url: link,
            source: source_label.to_string(),
            added_at: storage::now_unix(),
        });
    }
    out
}

fn parse_apple_rss_tracks(json: &Value) -> Vec<Track> {
    let mut out = Vec::new();
    let Some(arr) = json
        .get("feed")
        .and_then(|f| f.get("results"))
        .and_then(Value::as_array)
    else {
        return out;
    };
    for item in arr {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let title = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let artist = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .trim()
            .to_string();
        let thumb = item
            .get("artworkUrl100")
            .and_then(Value::as_str)
            .map(upscale_apple_artwork)
            .unwrap_or_default();
        let genre = item
            .get("genres")
            .and_then(Value::as_array)
            .and_then(|g| g.first())
            .and_then(|g| g.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("Chart Indonesia")
            .to_string();
        let url = item
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.push(Track {
            id: format!("am_{id}"),
            title,
            artist,
            album: genre,
            duration: 0.0,
            thumbnail: thumb,
            source_url: url,
            source: "catalog".to_string(),
            added_at: storage::now_unix(),
        });
    }
    out
}

fn parse_itunes_tracks(json: &Value) -> Vec<Track> {
    let mut out = Vec::new();
    let Some(arr) = json.get("results").and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        let id_num = item.get("trackId").and_then(Value::as_u64);
        let Some(id_num) = id_num else { continue };
        let title = item
            .get("trackName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let artist = item
            .get("artistName")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Artist")
            .trim()
            .to_string();
        let album = item
            .get("collectionName")
            .and_then(Value::as_str)
            .unwrap_or("Single")
            .trim()
            .to_string();
        let duration = item
            .get("trackTimeMillis")
            .and_then(Value::as_f64)
            .map(|ms| ms / 1000.0)
            .unwrap_or(0.0);
        let thumb = item
            .get("artworkUrl100")
            .and_then(Value::as_str)
            .map(upscale_apple_artwork)
            .unwrap_or_default();
        let url = item
            .get("trackViewUrl")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        out.push(Track {
            id: format!("it_{id_num}"),
            title,
            artist,
            album,
            duration,
            thumbnail: thumb,
            source_url: url,
            source: "catalog".to_string(),
            added_at: storage::now_unix(),
        });
    }
    out
}

fn dedupe_tracks(tracks: Vec<Track>, max_len: usize) -> Vec<Track> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in tracks {
        let key = normalize_key(&t.artist, &t.title);
        if key != "|" && seen.insert(key) {
            out.push(t);
            if out.len() >= max_len {
                break;
            }
        }
    }
    out
}

async fn fetch_json(client: &Client, url: &str) -> Option<Value> {
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

pub async fn fetch_deezer_search(client: &Client, query: &str, limit: usize) -> Vec<Track> {
    let url = format!(
        "https://api.deezer.com/search?q={}&limit={limit}",
        urlencoding::encode(query)
    );
    match fetch_json(client, &url).await {
        Some(v) => parse_deezer_tracks(&v, "catalog"),
        None => Vec::new(),
    }
}

pub async fn fetch_itunes_search(client: &Client, query: &str, limit: usize) -> Vec<Track> {
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&country=id&limit={limit}",
        urlencoding::encode(query)
    );
    match fetch_json(client, &url).await {
        Some(v) => parse_itunes_tracks(&v),
        None => Vec::new(),
    }
}

pub async fn fast_catalog_search(client: &Client, query: &str) -> Vec<Track> {
    let (dz, it) = tokio::join!(
        fetch_deezer_search(client, query, 16),
        fetch_itunes_search(client, query, 14),
    );
    let mut merged = dz;
    merged.extend(it);
    dedupe_tracks(merged, 20)
}

fn fallback_curated_indie() -> Vec<Track> {
    let seeds = [
        ("seed_hindia_eval", "Evaluasi", "Hindia", "Menari Dengan Bayangan"),
        ("seed_hindia_secukup", "Secukupnya", "Hindia", "Menari Dengan Bayangan"),
        ("seed_feast_peradaban", "Peradaban", ".Feast", "Beberapa Orang Memaafkan"),
        ("seed_reality_anything", "Anything You Want", "Reality Club", "Reality Club Presents..."),
        ("seed_nadin_bertaut", "Bertaut", "Nadin Amizah", "Selamat Ulang Tahun"),
        ("seed_bernadya_satu", "Satu Bulan", "Bernadya", "Sialnya, Hidup Harus Tetap Berjalan"),
        ("seed_lomba_mhati", "Mhati", "Lomba Sihir", "Selamat Datang di Ujung Dunia"),
        ("seed_sal_gala", "Gala Bunga Matahari", "Sal Priadi", "MARKERS AND SUCH PENS FLASHDISKS"),
    ];
    seeds
        .into_iter()
        .map(|(id, title, artist, album)| Track {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration: 0.0,
            thumbnail: String::new(),
            source_url: String::new(),
            source: "catalog".to_string(),
            added_at: storage::now_unix(),
        })
        .collect()
}

pub async fn fetch_home_feed(state: &CatalogState, force_refresh: bool) -> HomeFeed {
    if !force_refresh {
        let cache = state.home_cache.read().await;
        if let Some((at, feed)) = cache.as_ref() {
            if at.elapsed() < Duration::from_secs(20 * 60) {
                return feed.clone();
            }
        }
    }

    let c = &state.client;
    let apple_id_url =
        "https://rss.marketingtools.apple.com/api/v2/id/music/most-played/20/songs.json";
    let deezer_global_url = "https://api.deezer.com/chart/0/tracks?limit=24";

    let (am_id_json, dz_global_json, indie_a, indie_b, chill_a, chill_b) = tokio::join!(
        fetch_json(c, apple_id_url),
        fetch_json(c, deezer_global_url),
        fetch_deezer_search(c, "Hindia", 6),
        fetch_deezer_search(c, "Bernadya Nadin Amizah Reality Club", 10),
        fetch_deezer_search(c, "Tulus Sal Priadi", 8),
        fetch_itunes_search(c, "lofi chill acoustic indonesia", 10),
    );

    let mut trending_id = am_id_json
        .as_ref()
        .map(parse_apple_rss_tracks)
        .unwrap_or_default();
    if trending_id.len() < 6 {
        let dz_id = fetch_deezer_search(c, "Indonesia Top Hits", 14).await;
        trending_id.extend(dz_id);
    }
    trending_id = dedupe_tracks(trending_id, 16);

    let mut top_global = dz_global_json
        .as_ref()
        .map(|v| parse_deezer_tracks(v, "catalog"))
        .unwrap_or_default();
    if top_global.len() < 6 {
        top_global = fetch_itunes_search(c, "top hits pop 2026", 16).await;
    }
    top_global = dedupe_tracks(top_global, 16);

    let mut indie_mix = indie_a;
    indie_mix.extend(indie_b);
    indie_mix = dedupe_tracks(indie_mix, 14);
    if indie_mix.is_empty() {
        indie_mix = fallback_curated_indie();
    }

    let mut chill_mix = chill_a;
    chill_mix.extend(chill_b);
    chill_mix = dedupe_tracks(chill_mix, 14);

    let mut sections = Vec::new();
    if !trending_id.is_empty() {
        sections.push(HomeSection {
            id: "trending_id".to_string(),
            title: "Trending di Indonesia".to_string(),
            subtitle: "Chart real-time Apple Music ID & Deezer".to_string(),
            tracks: trending_id.clone(),
        });
    }
    if !top_global.is_empty() {
        sections.push(HomeSection {
            id: "top_global".to_string(),
            title: "Top Hits Global".to_string(),
            subtitle: "Lagu populer dunia hari ini".to_string(),
            tracks: top_global.clone(),
        });
    }
    if !indie_mix.is_empty() {
        sections.push(HomeSection {
            id: "indie_id".to_string(),
            title: "Indie & Alternatif Indonesia".to_string(),
            subtitle: "Hindia, Nadin Amizah, Reality Club & lainnya".to_string(),
            tracks: indie_mix.clone(),
        });
    }
    if !chill_mix.is_empty() {
        sections.push(HomeSection {
            id: "chill".to_string(),
            title: "Santai & Late Night Chill".to_string(),
            subtitle: "Akustik, pop lembut, dan teman fokus".to_string(),
            tracks: chill_mix,
        });
    }

    let mut quick = Vec::new();
    quick.extend(trending_id.into_iter().take(3));
    quick.extend(indie_mix.into_iter().take(2));
    quick.extend(top_global.into_iter().take(2));
    let quick_picks = dedupe_tracks(quick, 6);

    let feed = HomeFeed {
        quick_picks,
        sections,
        source_note: "Katalog real-time open API (Apple Music Charts + Deezer) · Audio multi-engine Innertube + yt-dlp".to_string(),
        fetched_at: storage::now_unix(),
    };

    if !feed.sections.is_empty() {
        let mut cache = state.home_cache.write().await;
        *cache = Some((Instant::now(), feed.clone()));
    }

    feed
}

// =========================================================================
// Pure-Rust YouTube Innertube Search & Direct Audio Stream Resolver
// =========================================================================

fn parse_duration_text(text: &str) -> f64 {
    let parts: Vec<&str> = text.trim().split(':').collect();
    match parts.as_slice() {
        [m, s] => {
            m.parse::<f64>().unwrap_or(0.0) * 60.0 + s.parse::<f64>().unwrap_or(0.0)
        }
        [h, m, s] => {
            h.parse::<f64>().unwrap_or(0.0) * 3600.0
                + m.parse::<f64>().unwrap_or(0.0) * 60.0
                + s.parse::<f64>().unwrap_or(0.0)
        }
        _ => 0.0,
    }
}

fn score_music_candidate(title: &str, channel: &str, duration: f64, expected_title: &str) -> i32 {
    let t = title.to_lowercase();
    let ch = channel.to_lowercase();
    let mut score = 0;

    if ch.ends_with("- topic") {
        score += 45;
    }
    if ch.contains("vevo") || ch.contains("official") {
        score += 18;
    }
    if t.contains("official audio") || t.contains("audio)") || t.contains("lyrics") || t.contains("lirik") {
        score += 22;
    }
    if t.contains("official music video") || t.contains("official video") {
        score += 8;
    }
    if t.contains("cover") || t.contains("karaoke") || t.contains("instrumental") || t.contains("reaction") || t.contains("sped up") || t.contains("slowed") || t.contains("remix") || t.contains("live") {
        if !expected_title.to_lowercase().contains("live")
            && !expected_title.to_lowercase().contains("remix")
            && !expected_title.to_lowercase().contains("cover")
            && !expected_title.to_lowercase().contains("acoustic")
        {
            score -= 28;
        }
    }
    if t.contains("#shorts") || (duration > 0.0 && duration < 55.0) {
        score -= 60;
    }
    if duration > 660.0 {
        score -= 40;
    }
    if !expected_title.is_empty() && t.contains(&expected_title.to_lowercase()) {
        score += 20;
    }
    score
}

fn extract_video_renderers(value: &Value, out: &mut Vec<Track>, seen: &mut HashSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(vr) = map.get("videoRenderer") {
                if let Some(id) = vr.get("videoId").and_then(Value::as_str) {
                    if id.len() == 11 && seen.insert(id.to_string()) {
                        let title = vr
                            .get("title")
                            .and_then(|t| t.get("runs"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(|r| r.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_string();

                        let artist = vr
                            .get("ownerText")
                            .or_else(|| vr.get("longBylineText"))
                            .and_then(|o| o.get("runs"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.first())
                            .and_then(|r| r.get("text"))
                            .and_then(Value::as_str)
                            .unwrap_or("YouTube")
                            .trim()
                            .to_string();

                        let dur_text = vr
                            .get("lengthText")
                            .and_then(|l| l.get("simpleText"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let duration = parse_duration_text(dur_text);

                        let thumb = vr
                            .get("thumbnail")
                            .and_then(|t| t.get("thumbnails"))
                            .and_then(Value::as_array)
                            .and_then(|a| a.last())
                            .and_then(|t| t.get("url"))
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                            .unwrap_or_else(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"));

                        if !title.is_empty() {
                            out.push(Track {
                                id: id.to_string(),
                                title,
                                artist,
                                album: "YouTube Audio".to_string(),
                                duration,
                                thumbnail: thumb,
                                source_url: format!("https://www.youtube.com/watch?v={id}"),
                                source: "youtube".to_string(),
                                added_at: storage::now_unix(),
                            });
                        }
                    }
                }
            }
            for v in map.values() {
                extract_video_renderers(v, out, seen);
            }
        }
        Value::Array(arr) => {
            for v in arr {
                extract_video_renderers(v, out, seen);
            }
        }
        _ => {}
    }
}

pub async fn innertube_search_videos(
    state: &CatalogState,
    query: &str,
    expected_title: &str,
    limit: usize,
) -> Vec<Track> {
    let cache_key = query.trim().to_lowercase();
    {
        let cache = state.yt_match_cache.read().await;
        if let Some(hit) = cache.get(&cache_key) {
            return hit.iter().take(limit).cloned().collect();
        }
    }

    let body = json!({
        "context": {
            "client": {
                "clientName": "WEB",
                "clientVersion": "2.20250101.01.00",
                "hl": "id",
                "gl": "ID"
            }
        },
        "query": query,
        "params": "EgIQAQ=="
    });

    let Ok(resp) = state
        .client
        .post("https://www.youtube.com/youtubei/v1/search?prettyPrint=false")
        .header("Content-Type", "application/json")
        .json(&body)
        .timeout(Duration::from_secs(7))
        .send()
        .await
    else {
        return Vec::new();
    };

    if !resp.status().is_success() {
        return Vec::new();
    }
    let Ok(json) = resp.json::<Value>().await else {
        return Vec::new();
    };

    let mut raw = Vec::new();
    let mut seen = HashSet::new();
    extract_video_renderers(&json, &mut raw, &mut seen);

    raw.sort_by_key(|t| -score_music_candidate(&t.title, &t.artist, t.duration, expected_title));
    // Clean "- Topic" display suffix after scoring
    for t in &mut raw {
        t.artist = t.artist.replace(" - Topic", "").trim().to_string();
    }

    if !raw.is_empty() {
        let mut cache = state.yt_match_cache.write().await;
        if cache.len() > 200 {
            cache.clear();
        }
        cache.insert(cache_key, raw.clone());
    }

    raw.into_iter().take(limit).collect()
}

fn generate_cpn() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(123456789);
    let mut x = seed as u64 ^ 0x9e37_79b9_7f4a_7c15;
    let mut out = String::with_capacity(16);
    for _ in 0..16 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        out.push(CHARS[(x as usize) % CHARS.len()] as char);
    }
    out
}

async fn get_visitor_data(state: &CatalogState) -> Option<String> {
    {
        let cache = state.visitor_cache.read().await;
        if let Some((at, tok)) = cache.as_ref() {
            if at.elapsed() < Duration::from_secs(12 * 3600) {
                return Some(tok.clone());
            }
        }
    }

    let body = json!({
        "context": {
            "client": {
                "clientName": "VISIONOS",
                "clientVersion": "1.02",
                "hl": "id",
                "gl": "ID"
            }
        }
    });
    let resp = state
        .client
        .post("https://youtubei.googleapis.com/youtubei/v1/visitor_id?prettyPrint=false")
        .header("Content-Type", "application/json")
        .json(&body)
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .ok()?;
    let json = resp.json::<Value>().await.ok()?;
    let tok = json
        .get("responseContext")
        .and_then(|r| r.get("visitorData"))
        .and_then(Value::as_str)?
        .to_string();
    if !tok.is_empty() {
        let mut cache = state.visitor_cache.write().await;
        *cache = Some((Instant::now(), tok.clone()));
        return Some(tok);
    }
    None
}

fn pick_best_audio_format(json: &Value, prefer_saver: bool) -> Option<(String, String, f64)> {
    let status = json
        .get("playabilityStatus")
        .and_then(|p| p.get("status"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if status != "OK" {
        return None;
    }

    let duration = json
        .get("videoDetails")
        .and_then(|d| d.get("lengthSeconds"))
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);

    let formats = json
        .get("streamingData")
        .and_then(|s| s.get("adaptiveFormats"))
        .and_then(Value::as_array)?;

    let mut best_score = i64::MIN;
    let mut best: Option<(String, String)> = None;

    for f in formats {
        let Some(url) = f.get("url").and_then(Value::as_str) else {
            // Skip ciphered/SABR formats with no plain URL
            continue;
        };
        if url.is_empty() {
            continue;
        }
        let mime = f.get("mimeType").and_then(Value::as_str).unwrap_or("");
        if !mime.starts_with("audio/") {
            continue;
        }

        let bitrate = f.get("bitrate").and_then(Value::as_i64).unwrap_or(0);
        let itag = f.get("itag").and_then(Value::as_i64).unwrap_or(0);

        // Prefer original/default audio track over AI-dubbed tracks
        let is_original = match f.get("audioTrack") {
            None => true,
            Some(at) => {
                at.get("audioIsDefault").and_then(Value::as_bool).unwrap_or(false)
                    || at
                        .get("displayName")
                        .and_then(Value::as_str)
                        .map(|n| n.to_lowercase().contains("original"))
                        .unwrap_or(false)
            }
        };

        let is_mp4 = mime.contains("audio/mp4");
        let is_webm = mime.contains("audio/webm");

        let mut score: i64 = 0;
        if is_original {
            score += 1_000_000;
        }
        // WebView2 natively hardware-decodes AAC/MP4 cleanly and seeks instantaneously
        if is_mp4 {
            score += 200_000;
        } else if is_webm {
            score += 120_000;
        }
        if itag == 140 {
            score += 50_000;
        } else if itag == 251 {
            score += 35_000;
        }

        if prefer_saver {
            if bitrate > 0 && bitrate <= 100_000 {
                score += 80_000;
            }
            score -= bitrate / 100;
        } else {
            score += (bitrate.min(200_000)) / 10;
        }

        if score > best_score {
            best_score = score;
            let content_type = if is_mp4 {
                "audio/mp4"
            } else if is_webm {
                "audio/webm"
            } else {
                "audio/mp4"
            };
            best = Some((url.to_string(), content_type.to_string()));
        }
    }

    best.map(|(url, ct)| (url, ct, duration))
}

pub async fn innertube_resolve_audio(
    state: &CatalogState,
    video_id: &str,
    quality: &str,
) -> Option<DirectAudioFormat> {
    if video_id.len() != 11 {
        return None;
    }

    let prefer_saver = quality == "saver";
    let visitor_data = get_visitor_data(state).await;

    let clients: [(&str, Value, &str, &str, bool); 3] = [
        (
            "innertube:VISIONOS",
            json!({
                "clientName": "VISIONOS",
                "clientVersion": "1.02",
                "hl": "id",
                "gl": "ID"
            }),
            "https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
            true,
        ),
        (
            "innertube:IOS",
            json!({
                "clientName": "IOS",
                "clientVersion": "21.03.2",
                "deviceMake": "Apple",
                "deviceModel": "iPhone16,2",
                "osName": "iPhone",
                "osVersion": "18.7.2.22H124",
                "hl": "id",
                "gl": "ID"
            }),
            "https://youtubei.googleapis.com/youtubei/v1/player?prettyPrint=false",
            "com.google.ios.youtube/21.03.2 (iPhone16,2; U; CPU iOS 18_7_2 like Mac OS X;)",
            true,
        ),
        (
            "innertube:ANDROID_VR",
            json!({
                "clientName": "ANDROID_VR",
                "clientVersion": "1.65.10",
                "deviceMake": "Oculus",
                "deviceModel": "Quest 3",
                "osName": "Android",
                "osVersion": "12L",
                "androidSdkVersion": 32,
                "hl": "id",
                "gl": "ID"
            }),
            "https://www.youtube.com/youtubei/v1/player?prettyPrint=false",
            "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
            false,
        ),
    ];

    for (engine, client_ctx, endpoint, ua, add_cpn) in clients {
        let mut ctx = client_ctx;
        if let Some(ref vd) = visitor_data {
            if let Some(obj) = ctx.as_object_mut() {
                obj.insert("visitorData".to_string(), Value::String(vd.clone()));
            }
        }
        let body = json!({
            "context": { "client": ctx },
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true
        });

        let mut req = state
            .client
            .post(endpoint)
            .header("Content-Type", "application/json")
            .header("User-Agent", ua)
            .json(&body)
            .timeout(Duration::from_secs(5));
        if let Some(ref vd) = visitor_data {
            req = req.header("X-Goog-Visitor-Id", vd);
        }

        let Ok(resp) = req.send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(json) = resp.json::<Value>().await else {
            continue;
        };

        if let Some((mut url, content_type, duration)) = pick_best_audio_format(&json, prefer_saver) {
            if add_cpn && !url.contains("cpn=") {
                let sep = if url.contains('?') { '&' } else { '?' };
                url.push_str(&format!("{sep}cpn={}", generate_cpn()));
            }
            return Some(DirectAudioFormat {
                url,
                content_type,
                duration,
                user_agent: Some(ua.to_string()),
                engine: engine.to_string(),
            });
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apple_rss_and_upscales_art() {
        let sample = json!({
            "feed": {
                "results": [{
                    "id": "12345",
                    "name": "Evaluasi",
                    "artistName": "Hindia",
                    "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/100x100bb.jpg",
                    "genres": [{ "name": "Indie" }]
                }]
            }
        });
        let tracks = parse_apple_rss_tracks(&sample);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].title, "Evaluasi");
        assert!(tracks[0].thumbnail.contains("400x400"));
    }

    #[test]
    fn parses_deezer_chart_tracks() {
        let sample = json!({
            "data": [{
                "id": 999,
                "title": "Satu Bulan",
                "duration": 200,
                "artist": { "name": "Bernadya" },
                "album": { "title": "Album X", "cover_big": "https://cdn.deezer.com/big.jpg" }
            }]
        });
        let tracks = parse_deezer_tracks(&sample, "catalog");
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "dz_999");
        assert_eq!(tracks[0].artist, "Bernadya");
    }

    #[test]
    fn ranks_original_mp4_audio_highest() {
        let sample = json!({
            "playabilityStatus": { "status": "OK" },
            "videoDetails": { "lengthSeconds": "195" },
            "streamingData": {
                "adaptiveFormats": [
                    {
                        "itag": 251,
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 130000,
                        "url": "https://example.com/dub.webm",
                        "audioTrack": { "displayName": "English", "audioIsDefault": false }
                    },
                    {
                        "itag": 140,
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 128000,
                        "url": "https://example.com/orig.m4a",
                        "audioTrack": { "displayName": "Indonesian original", "audioIsDefault": true }
                    }
                ]
            }
        });
        let picked = pick_best_audio_format(&sample, false).unwrap();
        assert_eq!(picked.0, "https://example.com/orig.m4a");
        assert_eq!(picked.1, "audio/mp4");
        assert!((picked.2 - 195.0).abs() < 0.01);
    }

    #[test]
    fn scores_official_topic_above_cover() {
        let topic = score_music_candidate("Evaluasi", "Hindia - Topic", 195.0, "Evaluasi");
        let cover = score_music_candidate("Evaluasi (Acoustic Cover)", "Random", 195.0, "Evaluasi");
        assert!(topic > cover);
    }
}
