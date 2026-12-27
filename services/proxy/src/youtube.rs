//! Finds a song's video with YouTube's official Data API.

use crate::Failure;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::sync::{Mutex, PoisonError};
use crate::vault;
use diver_api::Song;

pub struct YouTube {
    http: reqwest::Client,
    api: String,
    key: Mutex<Option<String>>,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    items: Vec<T>,
}

#[derive(Deserialize)]
struct Hit {
    id: HitId,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HitId {
    video_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Video {
    id: String,
    snippet: Snippet,
    content_details: Details,
    status: Option<Status>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Snippet {
    title: String,
    channel_title: String,
}

#[derive(Deserialize)]
struct Details {
    #[serde(default)]
    duration: String,
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    embeddable: bool,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorInfo,
}

#[derive(Deserialize)]
struct ErrorInfo {
    #[serde(default)]
    errors: Vec<Reason>,
}

#[derive(Deserialize)]
struct Reason {
    #[serde(default)]
    reason: String,
}

/// The key's name in the system's credential store.
const API_KEY: &str = "youtube-api-key";

impl YouTube {
    pub fn new(http: reqwest::Client) -> Self {
        // Tests point these at a stand-in.
        let base = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
        let saved = || vault::read(API_KEY);
        YouTube {
            http,
            api: base("DIVER_YOUTUBE_API", "https://www.googleapis.com/youtube/v3"),
            key: Mutex::new(std::env::var("YOUTUBE_API_KEY").ok().or_else(saved)),
        }
    }

    fn key(&self) -> Option<String> {
        self.key.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn has_key(&self) -> bool {
        self.key().is_some()
    }

    /// Tries a key and keeps it if it works. An empty one removes the old key.
    pub async fn set_key(&self, key: &str) -> Result<(), Failure> {
        let key = key.trim();
        if key.is_empty() {
            vault::write(API_KEY, None).ok_or(Failure::Vault)?;
        } else {
            let test = [("part", "id"), ("id", "dQw4w9WgXcQ")];
            let _: Page<serde::de::IgnoredAny> = self.ask_with(key, "videos", &test).await?;
            vault::write(API_KEY, Some(key)).ok_or(Failure::Vault)?;
        }
        *self.key.lock().unwrap_or_else(PoisonError::into_inner) = (!key.is_empty()).then(|| key.to_string());
        Ok(())
    }

    async fn ask<T: DeserializeOwned>(&self, what: &str, query: &[(&str, &str)]) -> Result<T, Failure> {
        let key = self.key().ok_or(Failure::NoKey)?;
        self.ask_with(&key, what, query).await
    }

    async fn ask_with<T: DeserializeOwned>(
        &self,
        key: &str,
        what: &str,
        query: &[(&str, &str)],
    ) -> Result<T, Failure> {
        // A header, unlike the address, doesn't end up in logs.
        let reply = self
            .http
            .get(format!("{}/{what}", self.api))
            .query(query)
            .header("x-goog-api-key", key)
            .send()
            .await
            .map_err(|e| if e.is_builder() { Failure::BadYouTubeKey } else { Failure::Offline })?;
        let status = reply.status().as_u16();
        if reply.status().is_success() {
            return reply.json().await.map_err(|_| Failure::Unexpected);
        }
        let reasons = match reply.json::<ErrorBody>().await {
            Ok(body) => body.error.errors,
            Err(_) => Vec::new(),
        };
        Err(match reasons.first().map(|r| r.reason.as_str()) {
            Some("quotaExceeded" | "dailyLimitExceeded" | "rateLimitExceeded") => Failure::Quota,
            _ if status == 429 => Failure::Quota,
            _ if matches!(status, 400 | 401 | 403) => Failure::BadYouTubeKey,
            _ => Failure::Unexpected,
        })
    }

    /// Videos of a song, best match first.
    pub async fn find(&self, want: &Song) -> Result<Vec<String>, Failure> {
        let q = format!("{} {}", want.artist, want.title);
        let hits: Page<Hit> = self
            .ask(
                "search",
                &[
                    ("part", "id"),
                    ("type", "video"),
                    ("videoCategoryId", "10"),
                    ("videoEmbeddable", "true"),
                    ("videoSyndicated", "true"),
                    ("maxResults", "12"),
                    ("q", &q),
                ],
            )
            .await?;
        let ids: Vec<String> = hits.items.into_iter().filter_map(|h| h.id.video_id).collect();
        if ids.is_empty() {
            return Err(Failure::NoVideo);
        }
        let videos: Page<Video> = self
            .ask("videos", &[("part", "snippet,contentDetails,status"), ("id", &ids.join(","))])
            .await?;
        let mut ranked: Vec<(i32, String)> = videos
            .items
            .into_iter()
            .filter(|v| v.status.as_ref().is_none_or(|s| s.embeddable))
            .map(|v| {
                let length = seconds(&v.content_details.duration);
                (score(want, &v.snippet.title, &v.snippet.channel_title, length), v.id)
            })
            .filter(|(score, _)| *score > 0)
            .collect();
        // Stable, so YouTube's own order decides between equals.
        ranked.sort_by_key(|(score, _)| -score);
        let best: Vec<String> = ranked.into_iter().take(4).map(|(_, id)| id).collect();
        if best.is_empty() { Err(Failure::NoVideo) } else { Ok(best) }
    }
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// How likely a video is to be the wanted recording.
fn score(want: &Song, title: &str, channel: &str, length: f32) -> i32 {
    let (wanted, title) = (words(&want.title), words(title));
    let artist = words(&want.artist);
    let channel_words = words(channel);
    let mut score = 0;
    // Bracketed extras like "(feat. X)" are often left out, so most is enough.
    let hits = wanted.iter().filter(|w| title.contains(w)).count();
    if hits * 2 < wanted.len() {
        return 0;
    }
    score += if hits == wanted.len() { 3 } else { 1 };
    if artist.iter().any(|w| channel_words.contains(w) || title.contains(w)) {
        score += 3;
    }
    if channel.ends_with(" - Topic") {
        score += 2;
    }
    if want.seconds > 0.0 && length > 0.0 {
        score += match (want.seconds - length).abs() {
            d if d <= 3.0 => 4,
            d if d <= 12.0 => 2,
            d if d > 60.0 => -4,
            _ => 0,
        };
    }
    for other in ["live", "cover", "remix", "karaoke", "instrumental", "slowed", "sped", "nightcore", "reaction", "8d"] {
        let other = other.to_string();
        if title.contains(&other) && !wanted.contains(&other) {
            score -= 4;
        }
    }
    score
}

/// Reads lengths written like PT1H2M3S.
fn seconds(text: &str) -> f32 {
    let (mut total, mut number) = (0u32, 0u32);
    for c in text.chars() {
        if let Some(d) = c.to_digit(10) {
            number = number.saturating_mul(10).saturating_add(d);
            continue;
        }
        let unit = match c {
            'D' => 86400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => 0,
        };
        total = total.saturating_add(number.saturating_mul(unit));
        number = 0;
    }
    total as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths() {
        for (text, want) in [("PT3M21S", 201.0), ("PT1H2M3S", 3723.0), ("P1DT1S", 86401.0), ("P0D", 0.0), ("", 0.0)] {
            assert_eq!(seconds(text), want, "{text}");
        }
    }

    #[test]
    fn picks_the_right_recording() {
        let want = Song {
            title: "ski slopes".into(),
            artist: "Lex Amarni".into(),
            seconds: 119.0,
            ..Default::default()
        };
        let original = score(&want, "ski slopes", "Lex Amarni - Topic", 119.0);
        let video = score(&want, "Lex Amarni - Ski Slopes (Official Video)", "Lex Amarni", 128.0);
        let slowed = score(&want, "Lex Amarni - ski slopes (slowed)", "edits", 140.0);
        let vlog = score(&want, "Best ski slopes in the Alps", "Travel", 900.0);
        assert!(original > video && video > slowed && slowed > vlog, "{original} {video} {slowed} {vlog}");
        assert!(vlog <= 0);
        assert_eq!(score(&want, "Another Song", "Lex Amarni - Topic", 119.0), 0);
    }
}