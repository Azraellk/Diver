//! Playlist transfer: reads playlists exported from other apps, and matches
//! their songs to files in the library.

use crate::library::{Entry, Playlist, Track, is_online};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const FILE_TYPES: &[&str] = &[
    "csv", "tsv", "txt", "json", "m3u", "m3u8", "pls", "xspf", "xml",
];

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("The file could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("This isn't a valid table: {0}")]
    Table(#[from] csv::Error),
    #[error("This isn't valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("This isn't valid XML: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("Unzip this file first, then choose the files inside it.")]
    Zipped,
    #[error("This file type isn't supported.")]
    FileType,
    #[error("No songs were found in this file.")]
    Empty,
    #[error("No song title column was found in this file.")]
    NoTitles,
    #[error("This isn't an iTunes or Apple Music file.")]
    NotItunes,
    #[error("This YouTube file only lists video IDs, not song names. Export the playlist as CSV with a playlist transfer service instead.")]
    VideoIdsOnly,
}

pub fn read_file(path: &Path) -> Result<Vec<Playlist>, TransferError> {
    let bytes = std::fs::read(path)?;
    parse(path, &bytes)
}

pub fn parse(path: &Path, bytes: &[u8]) -> Result<Vec<Playlist>, TransferError> {
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().replace('_', " ").trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Imported playlist".into());
    let base = path.parent().unwrap_or(Path::new(""));
    let text = decode_text(bytes);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut lists = match ext.as_str() {
        "csv" | "tsv" => parse_table(&text, &name)?,
        "txt" if looks_like_table(&text) => parse_table(&text, &name)?,
        "txt" => parse_lines(&text, name),
        "json" => parse_json(&text, &name)?,
        "m3u" | "m3u8" => parse_m3u(&text, name, base),
        "pls" => parse_pls(&text, name, base),
        "xspf" => parse_xspf(&text, name, base)?,
        "xml" => parse_itunes(&text)?,
        "zip" => return Err(TransferError::Zipped),
        _ => return Err(TransferError::FileType),
    };
    for list in &mut lists {
        list.entries
            .retain(|e| !e.title.trim().is_empty() || e.path.is_some());
    }
    lists.retain(|l| !l.entries.is_empty());
    if lists.is_empty() {
        return Err(TransferError::Empty);
    }
    Ok(lists)
}

/// Decodes UTF-8, UTF-16 (used by iTunes text exports) or older Latin-1 text.
pub fn decode_text(bytes: &[u8]) -> String {
    let wide = |f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| f([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    };
    if bytes.starts_with(&[0xff, 0xfe]) {
        return wide(u16::from_le_bytes);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        return wide(u16::from_be_bytes);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

// ---- Tables: Exportify, TuneMyMusic, Soundiiz, YouTube Music, iTunes text ----

const TITLE: &[&str] = &["track name", "song title", "title", "track", "song", "name"];
const ARTIST: &[&str] = &[
    "artist name s",
    "artist names",
    "artist name",
    "artist name 1",
    "artists",
    "artist",
    "creator",
];
const ALBUM: &[&str] = &["album name", "album title", "album"];
const PLAYLIST: &[&str] = &["playlist name", "playlist"];
const ISRC: &[&str] = &["isrc"];
const MILLIS: &[&str] = &["track duration ms", "duration ms"];
const LENGTH: &[&str] = &["duration", "length", "time", "total time"];

fn header_key(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn delimiter(text: &str) -> u8 {
    let first = text.lines().next().unwrap_or_default();
    let count = |c| first.matches(c).count();
    [('\t', count('\t')), (';', count(';')), (',', count(','))]
        .into_iter()
        .rev()
        .max_by_key(|(_, n)| *n)
        .map_or(b',', |(c, _)| c as u8)
}

fn column(headers: &[String], names: &[&str]) -> Option<usize> {
    names
        .iter()
        .find_map(|n| headers.iter().position(|h| h == n))
}

fn looks_like_table(text: &str) -> bool {
    let first = text.lines().next().unwrap_or_default();
    let headers: Vec<String> = first
        .split(delimiter(text) as char)
        .map(header_key)
        .collect();
    column(&headers, TITLE).is_some() && column(&headers, ARTIST).is_some()
}

fn parse_table(text: &str, name: &str) -> Result<Vec<Playlist>, TransferError> {
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter(text))
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()?
        .iter()
        .map(header_key)
        .collect();
    let Some(title) = column(&headers, TITLE) else {
        if headers.iter().any(|h| h == "video id") {
            return Err(TransferError::VideoIdsOnly);
        }
        return Err(TransferError::NoTitles);
    };
    let artist = column(&headers, ARTIST);
    let album = column(&headers, ALBUM);
    let playlist = column(&headers, PLAYLIST);
    let isrc = column(&headers, ISRC);
    let millis = column(&headers, MILLIS);
    let length = column(&headers, LENGTH);
    let kind = column(&headers, &["type"]);

    let mut lists: Vec<Playlist> = Vec::new();
    for record in reader.records() {
        let record = record?;
        let get = |c: Option<usize>| {
            c.and_then(|c| record.get(c))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        // Some exports also list followed artists and saved albums.
        if matches!(get(kind).to_lowercase().as_str(), "artist" | "album") {
            continue;
        }
        let list = Some(get(playlist))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| name.to_string());
        let seconds = match get(millis).parse::<f32>() {
            Ok(ms) => ms / 1000.0,
            Err(_) => parse_length(&get(length)),
        };
        push(
            &mut lists,
            &list,
            Entry {
                title: get(Some(title)),
                artist: get(artist),
                album: get(album),
                isrc: get(isrc),
                seconds,
                path: None,
            },
        );
    }
    Ok(lists)
}

/// Reads `215`, `3:35` or `1:02:03`. Large bare numbers are milliseconds.
fn parse_length(s: &str) -> f32 {
    let mut total = 0.0;
    for part in s.split(':') {
        match part.trim().parse::<f32>() {
            Ok(n) => total = total * 60.0 + n,
            Err(_) => return 0.0,
        }
    }
    if !s.contains(':') && total > 20_000.0 {
        total / 1000.0
    } else {
        total
    }
}

fn push(lists: &mut Vec<Playlist>, name: &str, entry: Entry) {
    match lists.iter_mut().find(|l| l.name == name) {
        Some(l) => l.entries.push(entry),
        None => lists.push(Playlist {
            name: name.to_string(),
            entries: vec![entry],
        }),
    }
}

/// Plain text with one "Artist - Title" per line.
fn parse_lines(text: &str, name: String) -> Vec<Playlist> {
    let entries = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(artist_dash_title)
        .collect();
    vec![Playlist { name, entries }]
}

fn artist_dash_title(line: &str) -> Entry {
    let (artist, title) = [" - ", " – ", " — "]
        .iter()
        .find_map(|d| line.split_once(d))
        .unwrap_or(("", line));
    Entry {
        artist: artist.trim().into(),
        title: title.trim().into(),
        ..Default::default()
    }
}

// ---- JSON: the data download Spotify gives its users ----

fn parse_json(text: &str, name: &str) -> Result<Vec<Playlist>, TransferError> {
    let root: Value = serde_json::from_str(text)?;
    let text_of = |v: &Value, keys: &[&str]| {
        keys.iter()
            .find_map(|k| v[*k].as_str())
            .unwrap_or_default()
            .to_string()
    };
    let song = |v: &Value| Entry {
        title: text_of(v, &["trackName", "track", "title", "name"]),
        artist: text_of(v, &["artistName", "artist"]),
        album: text_of(v, &["albumName", "album"]),
        isrc: text_of(v, &["isrc"]),
        ..Default::default()
    };
    let mut lists = Vec::new();
    for p in root["playlists"].as_array().into_iter().flatten() {
        let songs = p["items"].as_array().or_else(|| p["tracks"].as_array());
        lists.push(Playlist {
            name: Some(text_of(p, &["name", "title"]))
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| name.to_string()),
            entries: songs
                .into_iter()
                .flatten()
                .map(|i| song(if i["track"].is_object() { &i["track"] } else { i }))
                .collect(),
        });
    }
    if let Some(songs) = root["tracks"].as_array().or_else(|| root.as_array()) {
        let name = if name.eq_ignore_ascii_case("YourLibrary") {
            "Liked songs"
        } else {
            name
        };
        lists.push(Playlist {
            name: name.to_string(),
            entries: songs.iter().map(song).collect(),
        });
    }
    Ok(lists)
}

// ---- Playlist files from desktop players ----

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Turns a playlist location into a file path. Web addresses return `None`, and
/// so do network shares, so importing a file never contacts another computer.
fn local_path(location: &str, base: &Path) -> Option<PathBuf> {
    let location = location.trim();
    let is_uri = location.to_lowercase().starts_with("file:");
    let plain = if is_uri {
        let rest = percent_decode(&location[5..]);
        let rest = rest
            .strip_prefix("//localhost/")
            .or_else(|| rest.strip_prefix("///"))
            .or_else(|| rest.strip_prefix('/').filter(|r| !r.starts_with('/')))?;
        rest.to_string()
    } else if location.contains("://") {
        return None;
    } else {
        location.to_string()
    };
    if plain.is_empty() || plain.starts_with("\\\\") || plain.starts_with("//") {
        return None;
    }
    let path = PathBuf::from(&plain);
    Some(if path.is_absolute() {
        path
    } else {
        base.join(path)
    })
}

/// Fills in a title from the file name when the playlist gives none.
fn finish(mut entry: Entry, location: &str, base: &Path) -> Entry {
    entry.path = local_path(location, base);
    if entry.title.is_empty() {
        let file = location.rsplit(['/', '\\']).next().unwrap_or(location);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        let guess = artist_dash_title(&percent_decode(stem));
        entry.title = guess.title;
        if entry.artist.is_empty() {
            entry.artist = guess.artist;
        }
    }
    entry
}

fn parse_m3u(text: &str, mut name: String, base: &Path) -> Vec<Playlist> {
    let mut entries = Vec::new();
    let mut next = Entry::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let (length, label) = info.split_once(',').unwrap_or((info, ""));
            next = artist_dash_title(label.trim());
            next.seconds = length
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<f32>().ok())
                .unwrap_or(0.0)
                .max(0.0);
        } else if let Some(title) = line.strip_prefix("#PLAYLIST:") {
            name = title.trim().to_string();
        } else if !line.starts_with('#') {
            entries.push(finish(std::mem::take(&mut next), line, base));
        }
    }
    vec![Playlist { name, entries }]
}

fn parse_pls(text: &str, name: String, base: &Path) -> Vec<Playlist> {
    let mut rows: std::collections::BTreeMap<u32, (Entry, String)> = Default::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_lowercase();
        let value = value.trim();
        for field in ["file", "title", "length"] {
            let Some(n) = key.strip_prefix(field).and_then(|n| n.parse().ok()) else {
                continue;
            };
            let row = rows.entry(n).or_default();
            match field {
                "file" => row.1 = value.into(),
                "title" => {
                    let e = artist_dash_title(value);
                    (row.0.title, row.0.artist) = (e.title, e.artist);
                }
                _ => row.0.seconds = value.parse::<f32>().unwrap_or(0.0).max(0.0),
            }
        }
    }
    let entries = rows
        .into_values()
        .map(|(e, location)| finish(e, &location, base))
        .collect();
    vec![Playlist { name, entries }]
}

fn parse_xml(text: &str) -> Result<roxmltree::Document<'_>, TransferError> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true, // iTunes files declare one.
        ..Default::default()
    };
    Ok(roxmltree::Document::parse_with_options(text, options)?)
}

fn parse_xspf(text: &str, name: String, base: &Path) -> Result<Vec<Playlist>, TransferError> {
    let doc = parse_xml(text)?;
    let child = |node: roxmltree::Node, tag: &str| {
        node.children()
            .find(|c| c.tag_name().name() == tag)
            .and_then(|c| c.text())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let title = child(doc.root_element(), "title");
    let entries = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "track")
        .map(|t| {
            let entry = Entry {
                title: child(t, "title"),
                artist: child(t, "creator"),
                album: child(t, "album"),
                seconds: child(t, "duration").parse::<f32>().unwrap_or(0.0) / 1000.0,
                ..Default::default()
            };
            // XSPF locations are web-style addresses, so spaces are "%20".
            finish(entry, &percent_decode(&child(t, "location")), base)
        })
        .collect();
    Ok(vec![Playlist {
        name: if title.is_empty() { name } else { title },
        entries,
    }])
}

/// An iTunes / Apple Music library or playlist exported as XML.
fn parse_itunes(text: &str) -> Result<Vec<Playlist>, TransferError> {
    type Node<'a> = roxmltree::Node<'a, 'a>;
    fn dict<'a>(node: Node<'a>) -> HashMap<&'a str, Node<'a>> {
        let items: Vec<Node> = node.children().filter(Node::is_element).collect();
        items
            .chunks_exact(2)
            .filter_map(|p| Some((p[0].text()?, p[1])))
            .collect()
    }
    let doc = parse_xml(text)?;
    let root = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("dict"))
        .map(dict)
        .ok_or(TransferError::NotItunes)?;
    let value = |d: &HashMap<&str, Node>, k: &str| {
        d.get(k)
            .and_then(|n| n.text())
            .unwrap_or_default()
            .to_string()
    };
    let mut songs = HashMap::new();
    for (id, node) in root.get("Tracks").map(|n| dict(*n)).unwrap_or_default() {
        let d = dict(node);
        songs.insert(
            id.to_string(),
            Entry {
                title: value(&d, "Name"),
                artist: value(&d, "Artist"),
                album: value(&d, "Album"),
                seconds: value(&d, "Total Time").parse::<f32>().unwrap_or(0.0) / 1000.0,
                isrc: String::new(),
                path: local_path(&value(&d, "Location"), Path::new("")),
            },
        );
    }
    let mut lists = Vec::new();
    let playlists = root.get("Playlists").into_iter().flat_map(|n| n.children());
    for node in playlists.filter(|n| n.has_tag_name("dict")) {
        let d = dict(node);
        // Skip the built-in lists that just repeat the whole library, and folders.
        if ["Master", "Distinguished Kind", "Folder"]
            .iter()
            .any(|k| d.contains_key(k))
        {
            continue;
        }
        let items = d.get("Playlist Items").into_iter();
        lists.push(Playlist {
            name: value(&d, "Name"),
            entries: items
                .flat_map(|n| n.children())
                .filter(|n| n.has_tag_name("dict"))
                .filter_map(|n| songs.get(&value(&dict(n), "Track ID")).cloned())
                .collect(),
        });
    }
    Ok(lists)
}

// ---- Matching ----

fn fold(c: char) -> char {
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ś' | 'š' | 'ş' | 'ș' => 's',
        'ź' | 'ż' | 'ž' => 'z',
        'ł' => 'l',
        'ğ' => 'g',
        'ř' => 'r',
        'ť' | 'ț' => 't',
        c => c,
    }
}

fn words(s: &str) -> String {
    let clean: String = s
        .to_lowercase()
        .chars()
        .map(fold)
        .filter(|c| !matches!(c, '\'' | '’' | '`'))
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalises a title. Credits and "remastered" notes are dropped, but words
/// like "live" or "remix" stay because they mean a different recording.
fn title_key(title: &str) -> String {
    let extra = |s: &str| {
        let w = words(s);
        w.split(' ').any(|p| {
            matches!(
                p,
                "feat" | "ft" | "featuring" | "remaster" | "remastered" | "explicit"
            )
        }) || w.starts_with("with ")
            || w == "official audio"
            || w == "official video"
            || w == "official music video"
    };
    let mut kept = String::new();
    let mut rest = title;
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest[open..].starts_with('(') { ')' } else { ']' };
        let Some(len) = rest[open..].find(close) else {
            break;
        };
        kept.push_str(&rest[..open]);
        let inside = &rest[open + 1..open + len];
        if !extra(inside) {
            kept.push(' ');
            kept.push_str(inside);
            kept.push(' ');
        }
        rest = &rest[open + len + 1..];
    }
    kept.push_str(rest);
    if let Some((main, note)) = kept.rsplit_once(" - ")
        && extra(note)
    {
        kept = main.to_string();
    }
    let lower = kept.to_lowercase();
    for mark in [" feat. ", " ft. ", " featuring "] {
        // Only cut when lowercasing kept byte positions the same.
        if let Some(at) = lower.find(mark)
            && lower.len() == kept.len()
            && kept.is_char_boundary(at)
        {
            kept.truncate(at);
            break;
        }
    }
    words(&kept)
}

/// True if either artist credit contains the other as whole words.
fn same_artist(a: &str, b: &str) -> bool {
    let (a, b) = (words(a), words(b));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (a, b) = (format!(" {a} "), format!(" {b} "));
    a.contains(&b) || b.contains(&a)
}

fn artists_overlap(wanted: &str, track: &Track) -> bool {
    // Credits are split on the separators that exports use for several artists.
    let parts = wanted.split([',', ';', '&', '/']).chain([wanted]);
    parts
        .into_iter()
        .any(|p| same_artist(p, &track.artist) || same_artist(p, &track.album_artist))
}

pub struct Matcher<'a> {
    tracks: &'a [Track],
    by_title: HashMap<String, Vec<usize>>,
    by_isrc: HashMap<String, usize>,
    by_path: HashMap<String, usize>,
}

fn path_key(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn isrc_key(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_uppercase()
}

impl<'a> Matcher<'a> {
    pub fn new(tracks: &'a [Track]) -> Self {
        let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_isrc = HashMap::new();
        let mut by_path = HashMap::new();
        for (i, t) in tracks.iter().enumerate() {
            by_title.entry(title_key(&t.title)).or_default().push(i);
            let isrc = isrc_key(&t.isrc);
            if !isrc.is_empty() {
                by_isrc.insert(isrc, i);
            }
            by_path.insert(path_key(&t.path), i);
        }
        Matcher {
            tracks,
            by_title,
            by_isrc,
            by_path,
        }
    }

    pub fn find(&self, e: &Entry) -> Option<&'a Track> {
        if let Some(&i) = e.path.as_ref().and_then(|p| self.by_path.get(&path_key(p))) {
            return Some(&self.tracks[i]);
        }
        if let Some(&i) = self.by_isrc.get(&isrc_key(&e.isrc)) {
            return Some(&self.tracks[i]);
        }
        let key = title_key(&e.title);
        if key.is_empty() {
            return None;
        }
        let candidates = self.by_title.get(&key)?;
        candidates
            .iter()
            .filter_map(|&i| {
                let t = &self.tracks[i];
                let mut score = 0;
                if words(&e.artist).is_empty() {
                    // With no artist to check, only accept an unambiguous title.
                    if candidates.len() > 1 {
                        return None;
                    }
                } else if words(&e.artist) == words(&t.artist) {
                    score += 4;
                } else if artists_overlap(&e.artist, t) {
                    score += 3;
                } else {
                    return None;
                }
                if !e.album.is_empty() && words(&e.album) == words(&t.album) {
                    score += 2;
                }
                if e.seconds > 0.0 && t.seconds > 0.0 {
                    let gap = (e.seconds - t.seconds).abs();
                    if gap > 20.0 {
                        return None;
                    }
                    score += i32::from(gap < 4.0) * 2;
                }
                Some((score, std::cmp::Reverse(i)))
            })
            .max()
            .map(|(_, std::cmp::Reverse(i))| &self.tracks[i])
    }

    /// Links entries to library files. Returns how many are linked.
    pub fn link(&self, entries: &mut [Entry]) -> usize {
        let mut linked = 0;
        for e in entries {
            // An online song was chosen on purpose, so it stays.
            if e.path.as_deref().is_some_and(is_online) {
                linked += 1;
                continue;
            }
            if let Some(t) = self.find(e) {
                e.path = Some(t.path.clone());
                linked += 1;
            }
        }
        linked
    }

    pub fn has(&self, e: &Entry) -> bool {
        e.path
            .as_ref()
            .is_some_and(|p| is_online(p) || self.by_path.contains_key(&path_key(p)))
    }
}

/// Writes a playlist other players can open. Songs without a file are left out.
pub fn to_m3u8(list: &Playlist) -> String {
    let line = |s: &str| s.replace(['\r', '\n'], " ");
    let mut out = format!("#EXTM3U\n#PLAYLIST:{}\n", line(&list.name));
    for e in &list.entries {
        if let Some(p) = e.path.as_ref().filter(|p| !is_online(p)) {
            out += &format!(
                "#EXTINF:{},{} - {}\n{}\n",
                e.seconds.round() as i64,
                line(&e.artist),
                line(&e.title),
                p.display()
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(name: &str, text: &str) -> Vec<Playlist> {
        parse(Path::new(name), text.as_bytes()).unwrap()
    }

    fn track(title: &str, artist: &str, album: &str, seconds: f32) -> Track {
        Track {
            path: PathBuf::from(format!("C:\\m\\{artist}-{title}-{album}.mp3")),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            seconds,
            ..Default::default()
        }
    }

    fn wanted(title: &str, artist: &str) -> Entry {
        Entry {
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        }
    }

    #[test]
    fn spotify_csv_from_exportify() {
        let l = read(
            "road_trip.csv",
            "\u{feff}\"Track URI\",\"Track Name\",\"Artist Name(s)\",\"Album Name\",\"Track Duration (ms)\",\"ISRC\"\n\
             \"spotify:track:1\",\"Hello, World\",\"Ann,Bob\",\"First\",\"215000\",\"USAB12345678\"\n",
        );
        assert_eq!(l[0].name, "road trip");
        let e = &l[0].entries[0];
        assert_eq!((e.title.as_str(), e.artist.as_str()), ("Hello, World", "Ann,Bob"));
        assert_eq!((e.seconds, e.isrc.as_str()), (215.0, "USAB12345678"));
    }

    #[test]
    fn combined_csv_is_split_into_playlists() {
        let l = read(
            "all.csv",
            "Track name,Artist name,Album,Playlist name,Type,ISRC\n\
             A,X,,Gym,Playlist,\nB,Y,,Chill,Playlist,\nC,Z,,Gym,Playlist,\n,Someone,,,Artist,\n",
        );
        let names: Vec<_> = l.iter().map(|p| (p.name.as_str(), p.entries.len())).collect();
        assert_eq!(names, [("Gym", 2), ("Chill", 1)]);
    }

    #[test]
    fn youtube_music_and_semicolon_files() {
        let l = read(
            "music library songs.csv",
            "Video ID,Song URL,Song Title,Album Title,Artist Name 1\nabc,http://x,Song,Alb,Art\n",
        );
        assert_eq!(l[0].entries[0].artist, "Art");
        let l = read("s.csv", "title;artist;album;isrc\nSong, one;Art;Alb;\n");
        assert_eq!(l[0].entries[0].title, "Song, one");
        let ids = parse(Path::new("p.csv"), b"Video ID,Playlist Video Creation Timestamp\na,b\n");
        assert!(matches!(ids, Err(TransferError::VideoIdsOnly)));
    }

    #[test]
    fn itunes_utf16_text() {
        let text = "Name\tArtist\tAlbum\tTime\r\nSöng\tArt\tAlb\t201\r\n";
        let mut bytes = vec![0xff, 0xfe];
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        let l = parse(Path::new("Mix.txt"), &bytes).unwrap();
        assert_eq!(l[0].entries[0].title, "Söng");
        assert_eq!(l[0].entries[0].seconds, 201.0);
    }

    #[test]
    fn spotify_account_data() {
        let l = read(
            "Playlist1.json",
            r#"{"playlists":[{"name":"P","items":[
                {"track":{"trackName":"T","artistName":"A","albumName":"B"},"episode":null},
                {"track":null,"episode":{"episodeName":"x"}}]}]}"#,
        );
        assert_eq!(l[0].entries.len(), 1);
        assert_eq!(l[0].entries[0].title, "T");
        let l = read("YourLibrary.json", r#"{"tracks":[{"artist":"A","album":"B","track":"T"}]}"#);
        assert_eq!((l[0].name.as_str(), l[0].entries[0].title.as_str()), ("Liked songs", "T"));
    }

    #[test]
    fn player_files() {
        let l = read(
            "C:\\lists\\x.m3u8",
            "#EXTM3U\n#PLAYLIST:Mine\n#EXTINF:123,Art - Song\nsub\\a.mp3\nD:\\b\\Art2 - Two.mp3\nhttp://x/y.mp3\n",
        );
        assert_eq!(l[0].name, "Mine");
        let e = &l[0].entries;
        assert_eq!(e[0].path, Some(PathBuf::from("C:\\lists\\sub\\a.mp3")));
        assert_eq!((e[0].seconds, e[0].title.as_str()), (123.0, "Song"));
        assert_eq!((e[1].artist.as_str(), e[1].title.as_str()), ("Art2", "Two"));
        assert_eq!(e[2].path, None);
        let l = read("x.pls", "[playlist]\nFile1=C:\\a.mp3\nTitle1=Art - Song\nLength1=-1\n");
        assert_eq!(l[0].entries[0].title, "Song");
        let l = read(
            "x.xspf",
            r#"<playlist xmlns="http://xspf.org/ns/0/"><title>Q</title><trackList><track>
               <location>file:///C:/My%20Music/a.mp3</location><title>S</title><creator>A</creator>
               <duration>90000</duration></track></trackList></playlist>"#,
        );
        assert_eq!(l[0].entries[0].path, Some(PathBuf::from("C:/My Music/a.mp3")));
        assert_eq!(l[0].entries[0].seconds, 90.0);
    }

    #[test]
    fn network_locations_are_ignored() {
        for l in ["\\\\server\\a.mp3", "file://server/a.mp3", "//server/a.mp3", "https://x/a"] {
            assert_eq!(local_path(l, Path::new("C:\\")), None, "{l}");
        }
    }

    #[test]
    fn apple_music_xml() {
        let l = read(
            "Library.xml",
            r#"<?xml version="1.0"?><!DOCTYPE plist PUBLIC "-//Apple Computer//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
            <plist version="1.0"><dict><key>Tracks</key><dict><key>7</key><dict>
            <key>Track ID</key><integer>7</integer><key>Name</key><string>S &amp; T</string>
            <key>Artist</key><string>A</string><key>Total Time</key><integer>60000</integer></dict></dict>
            <key>Playlists</key><array><dict><key>Name</key><string>Library</string><key>Master</key><true/>
            <key>Playlist Items</key><array><dict><key>Track ID</key><integer>7</integer></dict></array></dict>
            <dict><key>Name</key><string>Mine</string><key>Playlist Items</key><array>
            <dict><key>Track ID</key><integer>7</integer></dict></array></dict></array></dict></plist>"#,
        );
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name, "Mine");
        assert_eq!(l[0].entries[0].title, "S & T");
    }

    #[test]
    fn matching_handles_small_differences() {
        let tracks = [
            track("Déjà Vu", "Beyoncé", "B'Day", 240.0),
            track("Song (Live)", "Band", "Tour", 300.0),
            track("Don't Stop", "The Group", "One", 200.0),
            track("Same", "First", "", 100.0),
            track("Same", "Second", "", 100.0),
        ];
        let m = Matcher::new(&tracks);
        let found = |t: &str, a: &str| m.find(&wanted(t, a)).map(|t| t.title.as_str());
        assert_eq!(found("Deja Vu (feat. Jay-Z)", "Beyoncé, JAY-Z"), Some("Déjà Vu"));
        assert_eq!(found("Don’t Stop - Remastered 2011", "The Group"), Some("Don't Stop"));
        assert_eq!(found("Song", "Band"), None, "a live take is another recording");
        assert_eq!(found("Don't Stop", "Other"), None);
        assert_eq!(found("Same", ""), None, "two songs share the title");
        assert_eq!(m.find(&wanted("Same", "Second")).unwrap().artist, "Second");
        let mut long = wanted("Don't Stop", "The Group");
        long.seconds = 400.0;
        assert!(m.find(&long).is_none());
    }

    #[test]
    fn matching_prefers_album_and_isrc() {
        let mut tracks = vec![track("S", "A", "Best of", 100.0), track("S", "A", "Debut", 100.0)];
        tracks[0].isrc = "US-AB1-23-45678".into();
        let m = Matcher::new(&tracks);
        let mut e = wanted("S", "A");
        e.album = "Debut".into();
        assert_eq!(m.find(&e).unwrap().album, "Debut");
        e.isrc = "USAB12345678".into();
        assert_eq!(m.find(&e).unwrap().album, "Best of");
    }

    #[test]
    fn unmatched_songs_link_later() {
        let mut list = [wanted("S", "A"), wanted("Gone", "A")];
        assert_eq!(Matcher::new(&[]).link(&mut list), 0);
        let tracks = [track("S", "A", "", 1.0)];
        let m = Matcher::new(&tracks);
        assert_eq!(m.link(&mut list), 1);
        assert!(m.has(&list[0]) && !m.has(&list[1]));
    }

    #[test]
    fn exported_playlist_reads_back() {
        let tracks = [track("S", "A", "", 61.0)];
        let list = Playlist {
            name: "Mine".into(),
            entries: vec![Entry::from(&tracks[0]), wanted("No file", "A")],
        };
        let l = read("C:\\x.m3u8", &to_m3u8(&list));
        assert_eq!(l[0].name, "Mine");
        assert_eq!(l[0].entries.len(), 1);
        assert_eq!(l[0].entries[0].path, list.entries[0].path);
    }
}
