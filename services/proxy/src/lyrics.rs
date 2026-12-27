//! Lyrics from LRCLIB, a free and open collection that needs no key.

use crate::Failure;
use serde::Deserialize;

const PLACE: &str = "https://lrclib.net/api/search";
/// Lyrics for a longer or shorter version would run out of step.
const CLOSE: f32 = 4.0;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    duration: Option<f32>,
    plain_lyrics: Option<String>,
    synced_lyrics: Option<String>,
}

/// The best lyrics for a song, as LRC or plain text. Empty if there are none.
pub async fn find(http: &reqwest::Client, title: &str, artist: &str, seconds: f32) -> Result<String, Failure> {
    let reply = http
        .get(PLACE)
        .header("user-agent", concat!("Diver/", env!("CARGO_PKG_VERSION")))
        .query(&[("track_name", title), ("artist_name", artist)])
        .send()
        .await
        .map_err(|_| Failure::Offline)?;
    if !reply.status().is_success() {
        return Err(Failure::Unexpected);
    }
    let found: Vec<Entry> = reply.json().await.map_err(|_| Failure::Unexpected)?;
    Ok(best(found, seconds))
}

fn best(found: Vec<Entry>, seconds: f32) -> String {
    let gap = |e: &Entry| e.duration.map_or(f32::MAX, |d| (d - seconds).abs());
    let some = |t: &Option<String>| t.clone().filter(|t| !t.trim().is_empty());
    found
        .iter()
        .filter(|e| gap(e) <= CLOSE && some(&e.synced_lyrics).is_some())
        .min_by(|a, b| gap(a).total_cmp(&gap(b)))
        .and_then(|e| some(&e.synced_lyrics))
        // Without times, the words fit any version.
        .or_else(|| found.iter().find_map(|e| some(&e.plain_lyrics)))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(duration: Option<f32>, plain: &str, synced: &str) -> Entry {
        Entry {
            duration,
            plain_lyrics: Some(plain.into()),
            synced_lyrics: Some(synced.into()),
        }
    }

    #[test]
    fn picks_the_version_that_fits() {
        let all = || vec![
            entry(Some(67.0), "words", "short"),
            entry(None, "words", "unknown"),
            entry(Some(121.0), "words", "near"),
            entry(Some(119.0), "words", "exact"),
        ];
        assert_eq!(best(all(), 119.0), "exact");
        assert_eq!(best(all(), 300.0), "words");
        assert_eq!(best(vec![entry(Some(119.0), "", " ")], 119.0), "");
    }
}
