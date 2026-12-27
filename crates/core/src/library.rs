//! Music library: scanning folders and reading tags.

use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Accessor, ItemKey};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "m4a", "mp4", "ogg", "oga", "wav", "aiff", "aif",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album_artist: String,
    pub album: String,
    pub disc: u32,
    pub number: u32,
    pub seconds: f32,
    pub isrc: String,
    /// ReplayGain volume change in decibels, and the loudest sample.
    pub gain: Option<f32>,
    pub peak: Option<f32>,
    /// Used to skip re-reading tags of files that have not changed.
    pub modified: u64,
    pub size: u64,
}

impl Track {
    /// Volume multiplier that evens out loudness without clipping.
    pub fn replay_gain(&self) -> f32 {
        let Some(db) = self.gain.filter(|g| g.is_finite()) else {
            return 1.0;
        };
        let gain = 10f32.powf(db.clamp(-24.0, 12.0) / 20.0);
        match self.peak {
            Some(p) if p > 0.0 => gain.min(1.0 / p),
            _ => gain.min(1.0),
        }
    }

    pub fn grouping_artist(&self) -> &str {
        if self.album_artist.is_empty() {
            &self.artist
        } else {
            &self.album_artist
        }
    }
}

/// One line of a playlist. Songs that are not in the library yet keep their
/// details, so they can be matched later when the file is added.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub seconds: f32,
    pub isrc: String,
    pub path: Option<PathBuf>,
}

impl From<&Track> for Entry {
    fn from(t: &Track) -> Self {
        Entry {
            title: t.title.clone(),
            artist: t.artist.clone(),
            album: t.album.clone(),
            seconds: t.seconds,
            isrc: t.isrc.clone(),
            path: Some(t.path.clone()),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub name: String,
    pub entries: Vec<Entry>,
}

/// Whether a path stands for an online song, such as `deezer:123`. Older
/// libraries may hold `youtube:` songs, which are found elsewhere by name.
pub fn is_online(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|p| ["deezer:", "audius:", "jamendo:", "youtube:"].iter().any(|s| p.starts_with(s)))
}

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub struct ScanResult {
    pub tracks: Vec<Track>,
    /// Folders that could not be opened (an unplugged drive, for example).
    pub missing: Vec<PathBuf>,
}

/// Scans folders for audio. Unchanged files are taken from `known`, and songs in
/// a folder that is currently unavailable are kept.
pub fn scan(folders: &[PathBuf], known: &[Track], mut progress: impl FnMut(usize)) -> ScanResult {
    let cache: HashMap<&Path, &Track> = known.iter().map(|t| (t.path.as_path(), t)).collect();
    let mut found: HashMap<PathBuf, Track> = HashMap::new();
    let mut missing = Vec::new();
    for folder in folders {
        if fs::read_dir(folder).is_err() {
            missing.push(folder.clone());
            for t in known.iter().filter(|t| t.path.starts_with(folder)) {
                found.insert(t.path.clone(), t.clone());
            }
            continue;
        }
        for item in walkdir::WalkDir::new(folder).into_iter().flatten() {
            let path = item.path();
            if !item.file_type().is_file() || !is_audio(path) || found.contains_key(path) {
                continue;
            }
            let (modified, size) = item.metadata().map_or((0, 0), |m| {
                let time = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                (time, m.len())
            });
            let track = match cache.get(path) {
                Some(t) if t.modified == modified && t.size == size => (*t).clone(),
                _ => Track {
                    modified,
                    size,
                    ..read_track(path)
                },
            };
            found.insert(path.to_path_buf(), track);
            progress(found.len());
        }
    }
    let mut tracks: Vec<Track> = found.into_values().collect();
    tracks.sort_by_cached_key(|t| {
        (
            t.grouping_artist().to_lowercase(),
            t.album.to_lowercase(),
            t.disc,
            t.number,
            t.title.to_lowercase(),
            t.path.clone(),
        )
    });
    ScanResult { tracks, missing }
}

/// Reads a file's tags. Untagged files fall back to "Artist - Title" file names.
pub fn read_track(path: &Path) -> Track {
    let mut track = Track {
        path: path.to_path_buf(),
        ..Default::default()
    };
    if let Ok(file) = lofty::read_from_path(path) {
        track.seconds = file.properties().duration().as_secs_f32();
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            let text = |key| tag.get_string(key).unwrap_or_default().trim().to_string();
            track.title = text(ItemKey::TrackTitle);
            track.artist = text(ItemKey::TrackArtist);
            track.album = text(ItemKey::AlbumTitle);
            track.album_artist = text(ItemKey::AlbumArtist);
            track.isrc = text(ItemKey::Isrc);
            let number = |key| {
                let v = text(key);
                v.split_whitespace().next()?.parse::<f32>().ok()
            };
            track.gain = number(ItemKey::ReplayGainTrackGain);
            track.peak = number(ItemKey::ReplayGainTrackPeak);
            track.number = tag.track().unwrap_or(0);
            track.disc = tag.disk().unwrap_or(0);
        }
    }
    if track.title.is_empty() {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        match stem.split_once(" - ") {
            Some((artist, title)) if track.artist.is_empty() => {
                track.artist = artist.trim().into();
                track.title = title.trim().into();
            }
            _ => track.title = stem,
        }
    }
    track
}

/// Raw bytes of a song's cover: embedded art first, then an image in its folder.
pub fn cover_bytes(path: &Path) -> Option<Vec<u8>> {
    if let Ok(file) = lofty::read_from_path(path) {
        let picture = file.tags().iter().flat_map(|t| t.pictures()).next();
        if let Some(p) = picture {
            return Some(p.data().to_vec());
        }
    }
    let dir = path.parent()?;
    ["cover", "folder", "front", "album"]
        .iter()
        .flat_map(|n| ["jpg", "jpeg", "png"].map(|e| dir.join(format!("{n}.{e}"))))
        .find_map(|p| fs::read(p).ok())
}
