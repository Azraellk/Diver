//! What the app and the proxy say to each other.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Song {
    /// Where the song comes from, such as `deezer:123` or `audius:abc`.
    pub key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    /// Zero when the length isn't known yet.
    pub seconds: f32,
}

/// An artist, album or playlist in search results.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub note: String,
    pub cover: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Found {
    pub songs: Vec<Song>,
    /// Songs that can be streamed in full.
    #[serde(default)]
    pub free: Vec<Song>,
    pub artists: Vec<Card>,
    pub albums: Vec<Card>,
    pub playlists: Vec<Card>,
}

/// The songs of an artist, album, playlist or chart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct List {
    pub name: String,
    pub note: String,
    pub cover: String,
    pub songs: Vec<Song>,
}

/// Lyrics as LRC or plain text. Empty when there are none.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Words {
    pub text: String,
}

/// Where a song can be streamed from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stream {
    pub url: String,
    /// The service's name, and its page about the song.
    pub source: String,
    pub link: String,
    pub seconds: f32,
}

/// A version newer than this one. Empty when there is none.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Update {
    pub version: String,
}

/// YouTube videos of one song, best match first.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Videos {
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Key {
    /// Only ever sent to the proxy, never back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(default)]
    pub set: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Problem {
    pub code: String,
    pub message: String,
}
