//! Song details, covers and charts from Deezer's public catalogue. It only
//! describes songs; none of them play from there.

use crate::Failure;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use diver_api::{Card, Found, List, Song};

pub struct Catalog {
    http: reqwest::Client,
    base: String,
}

#[derive(Deserialize)]
struct Page<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}

#[derive(Deserialize)]
struct Track {
    id: u64,
    title: String,
    #[serde(default)]
    duration: u32,
    artist: Named,
    album: Option<Album>,
}

#[derive(Deserialize, Default)]
struct Named {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Album {
    #[serde(default)]
    title: String,
    cover_medium: Option<String>,
}

/// Artists, albums and playlists share most of their fields.
#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    id: u64,
    name: Option<String>,
    title: Option<String>,
    artist: Option<Named>,
    nb_tracks: Option<u32>,
    nb_fan: Option<u64>,
    cover_medium: Option<String>,
    picture_medium: Option<String>,
    tracks: Option<Page<Track>>,
}

fn song(t: Track, album: &str, cover: &str) -> Song {
    let own = t.album.unwrap_or(Album {
        title: String::new(),
        cover_medium: None,
    });
    Song {
        key: format!("deezer:{}", t.id),
        title: t.title,
        artist: t.artist.name,
        album: if own.title.is_empty() { album.to_string() } else { own.title },
        cover: own.cover_medium.unwrap_or_else(|| cover.to_string()),
        seconds: t.duration as f32,
    }
}

fn card(i: Item) -> Card {
    let note = match (&i.artist, i.nb_tracks, i.nb_fan) {
        (Some(a), _, _) => a.name.clone(),
        (_, Some(n), _) => format!("{n} songs"),
        (_, _, Some(n)) => format!("{n} fans"),
        _ => String::new(),
    };
    Card {
        id: i.id.to_string(),
        name: i.name.or(i.title).unwrap_or_default(),
        note,
        cover: i.cover_medium.or(i.picture_medium).unwrap_or_default(),
    }
}

/// Songs matter most, so the other groups may be missing.
fn cards(r: Result<Page<Item>, Failure>) -> Vec<Card> {
    r.map(|p| p.data.into_iter().map(card).collect()).unwrap_or_default()
}

impl Catalog {
    pub fn new(http: reqwest::Client) -> Self {
        // Tests point this at a stand-in.
        let base = std::env::var("DIVER_CATALOG").unwrap_or_else(|_| "https://api.deezer.com".into());
        Catalog { http, base }
    }

    async fn ask<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T, Failure> {
        let reply = self
            .http
            .get(format!("{}{path}", self.base))
            .query(query)
            .send()
            .await
            .map_err(|_| Failure::Offline)?;
        reply.json().await.map_err(|_| Failure::Unexpected)
    }

    pub async fn search(&self, q: &str) -> Result<Found, Failure> {
        let few = [("q", q), ("limit", "8")];
        let many = [("q", q), ("limit", "30")];
        let (songs, artists, albums, playlists) = tokio::join!(
            self.ask::<Page<Track>>("/search", &many),
            self.ask::<Page<Item>>("/search/artist", &few),
            self.ask::<Page<Item>>("/search/album", &few),
            self.ask::<Page<Item>>("/search/playlist", &few),
        );
        Ok(Found {
            songs: songs?.data.into_iter().map(|t| song(t, "", "")).collect(),
            free: Vec::new(),
            artists: cards(artists),
            albums: cards(albums),
            playlists: cards(playlists),
        })
    }

    /// What's popular now, for the home page.
    pub async fn popular(&self) -> Result<Found, Failure> {
        let few = [("limit", "14")];
        let (songs, artists, albums, playlists) = tokio::join!(
            self.ask::<Page<Track>>("/chart/0/tracks", &[("limit", "24")]),
            self.ask::<Page<Item>>("/chart/0/artists", &few),
            self.ask::<Page<Item>>("/chart/0/albums", &few),
            self.ask::<Page<Item>>("/chart/0/playlists", &few),
        );
        Ok(Found {
            songs: songs?.data.into_iter().map(|t| song(t, "", "")).collect(),
            free: Vec::new(),
            artists: cards(artists),
            albums: cards(albums),
            playlists: cards(playlists),
        })
    }

    pub async fn list(&self, kind: &str, id: u64) -> Result<List, Failure> {
        if kind == "chart" {
            let top: Page<Track> = self.ask("/chart/0/tracks", &[("limit", "24")]).await?;
            return Ok(List {
                name: "Popular now".into(),
                songs: top.data.into_iter().map(|t| song(t, "", "")).collect(),
                ..Default::default()
            });
        }
        let mut item: Item = self.ask(&format!("/{kind}/{id}"), &[]).await?;
        let tracks = match item.tracks.take() {
            Some(t) => t,
            None => self.ask(&format!("/{kind}/{id}/top"), &[("limit", "50")]).await?,
        };
        let head = card(item);
        let album = if kind == "album" { head.name.as_str() } else { "" };
        Ok(List {
            songs: tracks.data.into_iter().map(|t| song(t, album, &head.cover)).collect(),
            name: head.name.clone(),
            note: head.note,
            cover: head.cover.clone(),
        })
    }
}