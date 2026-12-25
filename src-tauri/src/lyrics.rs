use crate::models::{LyricLine, LyricsData};
use reqwest::Client;
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibRecord {
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    synced_lyrics: Option<String>,
    #[serde(default)]
    plain_lyrics: Option<String>,
    #[serde(default)]
    instrumental: bool,
}

pub fn clean_music_title(raw: &str) -> String {
    let mut s = raw.to_string();
    // Strip common YouTube noise in brackets/parentheses
    let noise_tokens = [
        "official music video",
        "official video",
        "official audio",
        "official lyric video",
        "lyric video",
        "lyrics",
        "lirik",
        "audio",
        "mv",
        "visualizer",
        "hd",
        "4k",
        "remastered",
        "live session",
        "video klip",
        "music video",
    ];
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut out = String::with_capacity(s.len());
        let mut chars = s.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == open {
                let mut inner = String::new();
                let mut closed = false;
                for c in chars.by_ref() {
                    if c == close {
                        closed = true;
                        break;
                    }
                    inner.push(c);
                }
                let lower = inner.to_lowercase();
                if closed && noise_tokens.iter().any(|tok| lower.contains(tok)) {
                    continue;
                }
                out.push(open);
                out.push_str(&inner);
                if closed {
                    out.push(close);
                }
            } else {
                out.push(ch);
            }
        }
        s = out;
    }
    for marker in [" | ", " // ", " ft. ", " feat. "] {
        if let Some(idx) = s.to_lowercase().find(marker) {
            s = s[..idx].to_string();
        }
    }
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn clean_artist_name(raw: &str) -> String {
    let s = raw
        .replace(" - Topic", "")
        .replace("VEVO", "")
        .replace("Official", "");
    s.trim().to_string()
}

pub fn parse_lrc(lrc: &str) -> Vec<LyricLine> {
    let mut lines = Vec::new();
    for raw_line in lrc.lines() {
        let mut rest = raw_line.trim();
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            if let Some(end) = rest.find(']') {
                let tag = &rest[1..end];
                if let Some(ts) = parse_lrc_timestamp(tag) {
                    timestamps.push(ts);
                    rest = &rest[end + 1..];
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        let text = rest.trim().to_string();
        if text.is_empty() || timestamps.is_empty() {
            continue;
        }
        for time in timestamps {
            lines.push(LyricLine {
                time,
                text: text.clone(),
            });
        }
    }
    lines.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

fn parse_lrc_timestamp(tag: &str) -> Option<f64> {
    let mut parts = tag.split(':');
    let mins: f64 = parts.next()?.trim().parse().ok()?;
    let secs_str = parts.next()?.trim();
    if parts.next().is_some() {
        return None;
    }
    let secs: f64 = secs_str.parse().ok()?;
    if mins < 0.0 || secs < 0.0 {
        return None;
    }
    Some(mins * 60.0 + secs)
}

pub async fn fetch_lyrics(
    track_id: String,
    title: String,
    artist: String,
    duration: f64,
) -> LyricsData {
    let clean_title = clean_music_title(&title);
    let clean_artist = clean_artist_name(&artist);

    // If YouTube title contains "Artist - Title", split for higher LRCLIB hit rate
    let (search_artist, search_title) = if clean_title.contains(" - ") {
        let mut sp = clean_title.splitn(2, " - ");
        let a = sp.next().unwrap_or("").trim().to_string();
        let t = sp.next().unwrap_or("").trim().to_string();
        if !a.is_empty() && !t.is_empty() {
            (a, t)
        } else {
            (clean_artist.clone(), clean_title.clone())
        }
    } else {
        (clean_artist.clone(), clean_title.clone())
    };

    let client = match Client::builder()
        .timeout(Duration::from_secs(7))
        .user_agent("YTBG-Player/0.1.0 (https://github.com/aril100707-sudo/apk_dekstop)")
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return LyricsData {
                track_id,
                title,
                artist,
                source: "fallback".to_string(),
                ..Default::default()
            }
        }
    };

    // 1. Exact match via /api/get
    if !search_title.is_empty() && !search_artist.is_empty() {
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            urlencoding::encode(&search_title),
            urlencoding::encode(&search_artist)
        );
        if duration > 10.0 {
            url.push_str(&format!("&duration={}", duration.round() as u64));
        }
        if let Ok(resp) = client.get(&url).send().await {
            if resp.status().is_success() {
                if let Ok(rec) = resp.json::<LrcLibRecord>().await {
                    if let Some(data) = record_to_lyrics(&track_id, &title, &artist, rec) {
                        return data;
                    }
                }
            }
        }
    }

    // 2. Fuzzy search via /api/search
    let query = format!("{search_artist} {search_title}").trim().to_string();
    let search_url = format!(
        "https://lrclib.net/api/search?q={}",
        urlencoding::encode(&query)
    );
    if let Ok(resp) = client.get(&search_url).send().await {
        if resp.status().is_success() {
            if let Ok(records) = resp.json::<Vec<LrcLibRecord>>().await {
                // Prefer synced lyrics first
                if let Some(rec) = records
                    .iter()
                    .find(|r| r.synced_lyrics.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false))
                {
                    let synced = parse_lrc(rec.synced_lyrics.as_deref().unwrap_or(""));
                    if !synced.is_empty() {
                        return LyricsData {
                            track_id,
                            title: if rec.track_name.is_empty() { title } else { rec.track_name.clone() },
                            artist: if rec.artist_name.is_empty() { artist } else { rec.artist_name.clone() },
                            synced,
                            plain: rec.plain_lyrics.clone(),
                            instrumental: rec.instrumental,
                            source: "lrclib".to_string(),
                        };
                    }
                }
                if let Some(rec) = records.into_iter().next() {
                    if let Some(data) = record_to_lyrics(&track_id, &title, &artist, rec) {
                        return data;
                    }
                }
            }
        }
    }

    LyricsData {
        track_id,
        title,
        artist,
        synced: Vec::new(),
        plain: None,
        instrumental: false,
        source: "fallback".to_string(),
    }
}

fn record_to_lyrics(
    track_id: &str,
    fallback_title: &str,
    fallback_artist: &str,
    rec: LrcLibRecord,
) -> Option<LyricsData> {
    let synced = rec
        .synced_lyrics
        .as_deref()
        .map(parse_lrc)
        .unwrap_or_default();
    let plain = rec.plain_lyrics.filter(|s| !s.trim().is_empty());
    if synced.is_empty() && plain.is_none() && !rec.instrumental {
        return None;
    }
    Some(LyricsData {
        track_id: track_id.to_string(),
        title: if rec.track_name.is_empty() {
            fallback_title.to_string()
        } else {
            rec.track_name
        },
        artist: if rec.artist_name.is_empty() {
            fallback_artist.to_string()
        } else {
            rec.artist_name
        },
        synced,
        plain,
        instrumental: rec.instrumental,
        source: "lrclib".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_lines_and_sorts() {
        let sample = "[ti:Test]\n[00:12.50]Halo dunia\n[00:05.00][00:25.10]Baris ulang\n";
        let lines = parse_lrc(sample);
        assert_eq!(lines.len(), 3);
        assert!((lines[0].time - 5.0).abs() < 0.01);
        assert_eq!(lines[0].text, "Baris ulang");
        assert!((lines[1].time - 12.5).abs() < 0.01);
        assert!((lines[2].time - 25.1).abs() < 0.01);
    }

    #[test]
    fn cleans_youtube_noise_tokens() {
        assert_eq!(
            clean_music_title("Hindia - Evaluasi (Official Music Video) [HD]"),
            "Hindia - Evaluasi"
        );
        assert_eq!(clean_artist_name("Hindia - Topic"), "Hindia");
    }
}
