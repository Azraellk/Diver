//! Songs that may be streamed in full: Audius, which needs no key, and Jamendo,
//! once the user has added their free Client ID.

use crate::Failure;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use crate::vault;
use diver_api::{List, Song, Stream};

pub struct Music {
    http: reqwest::Client,
    audius: String,
    jamendo: String,
    client_id: Mutex<Option<String>>,
}

/// A song together with the place it plays from.
#[derive(Clone)]
struct Offer {
    song: Song,
    stream: Stream,
}

#[derive(Deserialize)]
struct Audius<T> {
    data: Option<T>,
}

#[derive(Deserialize)]
struct Upload {
    id: String,
    title: String,
    #[serde(default)]
    duration: f32,
    user: User,
    artwork: Option<HashMap<String, serde::de::IgnoredAny>>,
    #[serde(default)]
    permalink: String,
    is_streamable: Option<bool>,
    is_stream_gated: Option<bool>,
    is_available: Option<bool>,
    is_delete: Option<bool>,
    allowed_api_keys: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Jamendo {
    headers: Headers,
    #[serde(default)]
    results: Vec<Work>,
}

#[derive(Deserialize)]
struct Headers {
    #[serde(default)]
    status: String,
}

#[derive(Deserialize)]
struct Work {
    id: String,
    name: String,
    #[serde(default)]
    duration: f32,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    album_name: String,
    #[serde(default)]
    image: String,
    #[serde(default)]
    audio: String,
    #[serde(default)]
    shareurl: String,
}

/// The Client ID's name in the system's credential store.
const CLIENT_ID: &str = "jamendo-client-id";

/// A name without its featured artists, marks and capitals.
fn plain(name: &str) -> String {
    let name = name.to_lowercase();
    let end = ["(feat", "[feat", " feat.", "(ft", "[ft", " ft."]
        .iter()
        .filter_map(|m| name.find(m))
        .min()
        .unwrap_or(name.len());
    name.get(..end).unwrap_or(&name).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether an offer is the wanted recording, put up by the artist. Anything
/// less certain, such as a remix or somebody else's upload, doesn't count.
fn is_same(want: &Song, have: &Song) -> bool {
    let near = want.seconds <= 0.0 || have.seconds <= 0.0 || (want.seconds - have.seconds).abs() <= 6.0;
    let artist = plain(&want.artist);
    let title = plain(&have.title);
    let own = plain(&want.title);
    near && !artist.is_empty()
        && !own.is_empty()
        && artist == plain(&have.artist)
        && (title == own || title == artist + &own)
}

impl Music {
    pub fn new(http: reqwest::Client) -> Self {
        // Tests point these at a stand-in.
        let base = |name: &str, or: &str| std::env::var(name).unwrap_or_else(|_| or.to_string());
        Music {
            http,
            audius: base("DIVER_AUDIUS", "https://api.audius.co/v1"),
            jamendo: base("DIVER_JAMENDO", "https://api.jamendo.com/v3.0"),
            client_id: Mutex::new(vault::read(CLIENT_ID)),
        }
    }

    fn client_id(&self) -> Option<String> {
        self.client_id.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn has_key(&self) -> bool {
        self.client_id().is_some()
    }

    /// Tries a Client ID and keeps it if it works. An empty one removes it.
    pub async fn set_key(&self, id: &str) -> Result<(), Failure> {
        let id = id.trim();
        if id.is_empty() {
            vault::write(CLIENT_ID, None).ok_or(Failure::Vault)?;
        } else {
            self.works(id, &[("limit", "1")]).await?;
            vault::write(CLIENT_ID, Some(id)).ok_or(Failure::Vault)?;
        }
        *self.client_id.lock().unwrap_or_else(PoisonError::into_inner) = (!id.is_empty()).then(|| id.to_string());
        Ok(())
    }

    async fn ask<T: DeserializeOwned>(&self, url: &str, query: &[(&str, &str)]) -> Result<T, Failure> {
        let request = self.http.get(url).query(query);
        let reply = request.send().await.map_err(|_| Failure::Offline)?;
        let status = reply.status();
        if status == 429 {
            return Err(Failure::Busy);
        }
        if status.is_server_error() {
            return Err(Failure::Unexpected);
        }
        reply.json().await.map_err(|_| Failure::Unexpected)
    }

    async fn uploads(&self, path: &str, query: &[(&str, &str)]) -> Result<Vec<Offer>, Failure> {
        let mut all = vec![("app_name", "Diver")];
        all.extend(query);
        let found: Audius<Vec<Upload>> = self.ask(&format!("{}{path}", self.audius), &all).await?;
        Ok(found.data.unwrap_or_default().into_iter().filter_map(|u| self.offer(u)).collect())
    }

    /// Leaves out songs that are paid, private, removed or only for other apps.
    fn offer(&self, u: Upload) -> Option<Offer> {
        let open = u.is_streamable.unwrap_or(true)
            && u.is_available.unwrap_or(true)
            && !u.is_stream_gated.unwrap_or(false)
            && !u.is_delete.unwrap_or(false)
            && u.allowed_api_keys.is_none_or(|k| k.is_empty());
        if !open {
            return None;
        }
        // Looked up again when it is shown, since these addresses move around.
        let cover = if u.artwork.is_some_and(|a| a.contains_key("480x480")) {
            format!("audius:{}", u.id)
        } else {
            String::new()
        };
        Some(Offer {
            stream: Stream {
                url: format!("{}/tracks/{}/stream?app_name=Diver", self.audius, u.id),
                source: "Audius".into(),
                link: format!("https://audius.co{}", u.permalink),
                seconds: u.duration,
            },
            song: Song {
                key: format!("audius:{}", u.id),
                title: u.title,
                artist: u.user.name,
                album: String::new(),
                cover,
                seconds: u.duration,
            },
        })
    }

    async fn works(&self, id: &str, query: &[(&str, &str)]) -> Result<Vec<Offer>, Failure> {
        let mut all = vec![("client_id", id), ("format", "json"), ("audioformat", "mp32")];
        all.extend(query);
        let found: Jamendo = self.ask(&format!("{}/tracks/", self.jamendo), &all).await?;
        if found.headers.status != "success" {
            return Err(Failure::BadKey);
        }
        let offer = |w: Work| Offer {
            stream: Stream {
                url: w.audio,
                source: "Jamendo".into(),
                link: w.shareurl,
                seconds: w.duration,
            },
            song: Song {
                key: format!("jamendo:{}", w.id),
                title: w.name,
                artist: w.artist_name,
                album: w.album_name,
                cover: w.image,
                seconds: w.duration,
            },
        };
        Ok(found.results.into_iter().filter(|w| !w.audio.is_empty()).map(offer).collect())
    }

    /// Jamendo is an extra, so nothing is missing while it isn't set up.
    async fn jamendo(&self, query: &[(&str, &str)]) -> Result<Vec<Offer>, Failure> {
        match self.client_id() {
            Some(id) => self.works(&id, query).await,
            None => Ok(Vec::new()),
        }
    }

    /// Full songs for a search, or what's popular when it's empty.
    pub async fn free(&self, q: &str) -> Result<Vec<Song>, Failure> {
        let (audius, jamendo) = if q.is_empty() {
            tokio::join!(
                self.uploads("/tracks/trending", &[("limit", "24")]),
                self.jamendo(&[("limit", "12"), ("order", "popularity_week")]),
            )
        } else {
            let (first, second) = ([("query", q), ("limit", "12")], [("search", q), ("limit", "8")]);
            tokio::join!(self.uploads("/tracks/search", &first), self.jamendo(&second))
        };
        let offers = match (audius, jamendo) {
            (Ok(mut a), b) => {
                a.extend(b.unwrap_or_default());
                a
            }
            (Err(_), Ok(b)) if !b.is_empty() => b,
            (Err(e), _) => return Err(e),
        };
        Ok(offers.into_iter().map(|o| o.song).collect())
    }

    /// What's popular in a genre this month.
    pub async fn mix(&self, genre: &str) -> Result<List, Failure> {
        const LONGEST: f32 = 15.0 * 60.0;
        let query = [("genre", genre), ("time", "month"), ("limit", "100")];
        let mut songs: Vec<Song> = Vec::new();
        for o in self.uploads("/tracks/trending", &query).await? {
            // One busy artist doesn't take over, and whole DJ sets stay out.
            let same = songs.iter().filter(|s| s.artist == o.song.artist).count();
            if same < 2 && o.song.seconds <= LONGEST {
                songs.push(o.song);
            }
        }
        let mut names: Vec<&str> = songs.iter().map(|s| s.artist.trim()).collect();
        names.dedup();
        names.truncate(3);
        Ok(List {
            name: genre.to_string(),
            note: names.join(", "),
            cover: String::new(),
            songs,
        })
    }

    /// Finds where a song can be streamed in full.
    pub async fn stream(&self, want: &Song) -> Result<Stream, Failure> {
        let exact = |id: &str| id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric());
        if let Some(id) = want.key.strip_prefix("audius:").filter(|id| exact(id)) {
            let url = format!("{}/tracks/{id}", self.audius);
            let found: Audius<Upload> = self.ask(&url, &[("app_name", "Diver")]).await?;
            let offer = found.data.and_then(|u| self.offer(u));
            return offer.map(|o| o.stream).ok_or(Failure::Unavailable);
        }
        if let Some(id) = want.key.strip_prefix("jamendo:").filter(|id| exact(id)) {
            let found = self.jamendo(&[("id", id)]).await?;
            return found.into_iter().next().map(|o| o.stream).ok_or(Failure::Unavailable);
        }
        let q = format!("{} {}", want.artist, want.title);
        let first = [("query", q.as_str()), ("limit", "20")];
        let second = [
            ("namesearch", want.title.as_str()),
            ("artist_name", want.artist.as_str()),
            ("limit", "10"),
        ];
        let (audius, jamendo) = tokio::join!(self.uploads("/tracks/search", &first), self.jamendo(&second));
        if let (Err(e), true) = (&audius, jamendo.as_ref().map_or(true, Vec::is_empty)) {
            return Err(e.clone());
        }
        audius
            .into_iter()
            .chain(jamendo)
            .flatten()
            .find(|o| is_same(want, &o.song))
            .map(|o| o.stream)
            .ok_or(Failure::Unavailable)
    }

    /// The addresses of an Audius song's artwork. Each of them has the picture,
    /// but any one server may be down.
    pub async fn artwork(&self, id: &str) -> Result<Vec<String>, Failure> {
        #[derive(Deserialize)]
        struct Art {
            artwork: Option<Sizes>,
        }
        #[derive(Deserialize)]
        struct Sizes {
            #[serde(rename = "480x480")]
            medium: Option<String>,
            #[serde(default)]
            mirrors: Vec<String>,
        }
        if id.len() > 40 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(Failure::Invalid);
        }
        let url = format!("{}/tracks/{id}", self.audius);
        let found: Audius<Art> = self.ask(&url, &[("app_name", "Diver")]).await?;
        let sizes = found.data.and_then(|a| a.artwork).ok_or(Failure::Unavailable)?;
        let first = sizes.medium.ok_or(Failure::Unavailable)?;
        let path = reqwest::Url::parse(&first).map_err(|_| Failure::Unexpected)?.path().to_string();
        let others = sizes.mirrors.iter().map(|m| format!("{}{path}", m.trim_end_matches('/')));
        Ok(std::iter::once(first).chain(others).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_artists_own_recording_matches() {
        let song = |title: &str, artist: &str, seconds: f32| Song {
            title: title.into(),
            artist: artist.into(),
            seconds,
            ..Default::default()
        };
        let want = song("Next To You (feat. Emerson Leif)", "RAC", 200.0);
        assert!(is_same(&want, &song("Next To You (ft. Emerson Leif)", "RAC", 200.0)));
        assert!(is_same(&want, &song("RAC - Next to you", "Rac", 203.0)));
        for (title, artist, seconds) in [
            ("Next To You (Someone Remix)", "RAC", 200.0),
            ("Next To You", "RADAR", 200.0),
            ("Next To You", "RAC", 240.0),
            ("", "RAC", 200.0),
        ] {
            assert!(!is_same(&want, &song(title, artist, seconds)), "{title} {artist}");
        }
        assert!(!is_same(&song("", "", 0.0), &song("", "", 0.0)));
    }
}
