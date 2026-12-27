//! Saves the library, playlists, play history and settings in SQLite.

use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
use serde::{Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use diver_core::library::{Entry, Playlist, Track};
use diver_core::taste::Listen;

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("the library database had a problem: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("the data folder could not be created: {0}")]
    Folder(#[from] std::io::Error),
    #[error("a setting could not be saved: {0}")]
    Setting(#[from] serde_json::Error),
    #[error("the library was made by a newer version of Diver")]
    TooNew,
    #[error("that playlist no longer exists")]
    NoPlaylist,
    #[error("that file isn't a Diver backup")]
    NotBackup,
}

type Result<T> = std::result::Result<T, StorageError>;

const VERSION: i64 = 5;
/// YouTube's rules ask apps to look details up again within 30 days.
const VIDEOS_KEPT_FOR: i64 = 28 * 24 * 60 * 60 * 1000;
/// Version 5: a picture for the user's profile. YouTube is only a last choice
/// from here on, so what was found there before is looked up again.
const PORTRAIT: &str = "
CREATE TABLE portrait (id INTEGER PRIMARY KEY CHECK (id = 1), at INTEGER NOT NULL, data BLOB NOT NULL) STRICT;
UPDATE online SET videos = '', found = 0,
    cover = CASE WHEN path LIKE 'youtube:%' THEN '' ELSE cover END;
";
/// Added in version 4: pictures the user chose for playlists.
const PICTURES: &str = "
CREATE TABLE pictures (
    playlist INTEGER PRIMARY KEY REFERENCES playlists(id) ON DELETE CASCADE,
    at INTEGER NOT NULL, data BLOB NOT NULL
) STRICT;
";
/// Added in version 3: how much of each song was heard. Older plays didn't
/// record that, so they count as a little over half.
const LISTENS: &str = "
CREATE TABLE listens (
    path TEXT NOT NULL, artist TEXT NOT NULL, part REAL NOT NULL, at INTEGER NOT NULL
) STRICT;
CREATE INDEX listens_at ON listens(at);
INSERT INTO listens SELECT p.path, COALESCE(t.artist, o.artist), 0.55, p.at FROM plays p
    LEFT JOIN tracks t ON t.path = p.path LEFT JOIN online o ON o.path = p.path
    WHERE COALESCE(t.artist, o.artist) IS NOT NULL;
";
/// Added in version 2: online songs and likes.
const ONLINE: &str = "
CREATE TABLE online (
    path TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL,
    album TEXT NOT NULL, seconds REAL NOT NULL, cover TEXT NOT NULL,
    videos TEXT NOT NULL, found INTEGER NOT NULL
) STRICT;
CREATE TABLE likes (path TEXT PRIMARY KEY, at INTEGER NOT NULL) STRICT;
";
const SCHEMA: &str = "
CREATE TABLE tracks (
    path TEXT PRIMARY KEY, title TEXT NOT NULL, artist TEXT NOT NULL,
    album_artist TEXT NOT NULL, album TEXT NOT NULL, disc INTEGER NOT NULL,
    number INTEGER NOT NULL, seconds REAL NOT NULL, isrc TEXT NOT NULL,
    gain REAL, peak REAL, modified INTEGER NOT NULL, size INTEGER NOT NULL,
    sort INTEGER NOT NULL
) STRICT;
CREATE TABLE playlists (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL) STRICT;
CREATE TABLE entries (
    playlist INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    sort INTEGER NOT NULL, title TEXT NOT NULL, artist TEXT NOT NULL,
    album TEXT NOT NULL, seconds REAL NOT NULL, isrc TEXT NOT NULL, path TEXT,
    PRIMARY KEY (playlist, sort)
) STRICT;
CREATE TABLE plays (path TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
CREATE INDEX plays_at ON plays(at);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE peaks (path TEXT PRIMARY KEY, modified INTEGER NOT NULL, data BLOB NOT NULL) STRICT;
";

#[derive(Clone, Debug, Serialize)]
pub struct Saved {
    pub id: i64,
    /// When the user last chose a picture for it, if they did.
    pub picture: Option<i64>,
    #[serde(flatten)]
    pub list: Playlist,
}

/// A song from the online library.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Online {
    #[serde(flatten)]
    pub track: Track,
    pub cover: String,
}

pub struct Db {
    conn: Connection,
}

fn millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

fn text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn unsigned(row: &Row, i: usize) -> rusqlite::Result<u64> {
    Ok(u64::try_from(row.get::<_, i64>(i)?).unwrap_or(0))
}

fn signed(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

/// Copies the library from the app's earlier name, unless there is one already.
/// The earlier one stays as it was.
pub fn bring_over(old: &Path, new: &Path) -> Result<()> {
    if new.exists() || !old.exists() {
        return Ok(());
    }
    if let Some(dir) = new.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Copied under another name first, so half a copy is never opened.
    let part = new.with_extension("part");
    if part.exists() {
        std::fs::remove_file(&part)?;
    }
    Connection::open(old)?.execute("VACUUM INTO ?1", [text(&part)])?;
    Ok(std::fs::rename(&part, new)?)
}

impl Db {
    pub fn open(file: &Path) -> Result<Self> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::prepare(Connection::open(file)?)
    }

    /// A database that is forgotten on exit, for when the real one won't open.
    pub fn temporary() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> Result<Self> {
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON;",
        )?;
        Self::upgrade(&mut conn)?;
        Ok(Db { conn })
    }

    fn upgrade(conn: &mut Connection) -> Result<()> {
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version > VERSION {
            return Err(StorageError::TooNew);
        }
        if version < VERSION {
            let tx = conn.transaction()?;
            if version < 1 {
                tx.execute_batch(SCHEMA)?;
            }
            if version < 2 {
                tx.execute_batch(ONLINE)?;
            }
            if version < 3 {
                tx.execute_batch(LISTENS)?;
            }
            if version < 4 {
                tx.execute_batch(PICTURES)?;
            }
            tx.execute_batch(PORTRAIT)?;
            tx.pragma_update(None, "user_version", VERSION)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Saves a complete copy of the library, playlists and settings.
    pub fn backup(&self, file: &Path) -> Result<()> {
        // Written next to the target first, so a failure can't spoil an older backup.
        let part = file.with_extension("part");
        if part.exists() {
            std::fs::remove_file(&part)?;
        }
        self.conn.execute("VACUUM INTO ?1", [text(&part)])?;
        std::fs::rename(&part, file)?;
        Ok(())
    }

    /// Replaces everything with a backup. What was there is kept in a file
    /// next to the library.
    pub fn restore(&mut self, file: &Path) -> Result<()> {
        let other = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let version: i64 = other
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| StorageError::NotBackup)?;
        if version > VERSION {
            return Err(StorageError::TooNew);
        }
        for table in ["tracks", "playlists", "entries", "settings"] {
            other
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |_| Ok(()))
                .map_err(|_| StorageError::NotBackup)?;
        }
        if let Some(here) = self.conn.path().filter(|p| !p.is_empty()).map(PathBuf::from) {
            self.backup(&here.with_file_name("library-before-restore.sqlite"))?;
        }
        rusqlite::backup::Backup::new(&other, &mut self.conn)?.run_to_completion(
            500,
            std::time::Duration::ZERO,
            None,
        )?;
        Self::upgrade(&mut self.conn)
    }

    pub fn tracks(&self) -> Result<Vec<Track>> {
        let mut q = self.conn.prepare(
            "SELECT path, title, artist, album_artist, album, disc, number, seconds, isrc,
                    gain, peak, modified, size FROM tracks ORDER BY sort",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Track {
                path: PathBuf::from(r.get::<_, String>(0)?),
                title: r.get(1)?,
                artist: r.get(2)?,
                album_artist: r.get(3)?,
                album: r.get(4)?,
                disc: r.get(5)?,
                number: r.get(6)?,
                seconds: r.get::<_, f64>(7)? as f32,
                isrc: r.get(8)?,
                gain: r.get::<_, Option<f64>>(9)?.map(|v| v as f32),
                peak: r.get::<_, Option<f64>>(10)?.map(|v| v as f32),
                modified: unsigned(r, 11)?,
                size: unsigned(r, 12)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_tracks(&mut self, tracks: &[Track]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM tracks", [])?;
        {
            let mut q = tx.prepare(
                "INSERT OR REPLACE INTO tracks VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            )?;
            for (i, t) in tracks.iter().enumerate() {
                q.execute(params![
                    text(&t.path),
                    t.title,
                    t.artist,
                    t.album_artist,
                    t.album,
                    t.disc,
                    t.number,
                    f64::from(t.seconds),
                    t.isrc,
                    t.gain.map(f64::from),
                    t.peak.map(f64::from),
                    signed(t.modified),
                    signed(t.size),
                    i as i64
                ])?;
            }
        }
        Ok(tx.commit()?)
    }

    pub fn online(&self) -> Result<Vec<Online>> {
        let mut q = self
            .conn
            .prepare("SELECT path, title, artist, album, seconds, cover FROM online")?;
        let rows = q.query_map([], |r| {
            Ok(Online {
                track: Track {
                    path: PathBuf::from(r.get::<_, String>(0)?),
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    album: r.get(3)?,
                    seconds: r.get::<_, f64>(4)? as f32,
                    ..Default::default()
                },
                cover: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn save_online(&mut self, songs: &[Online]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for o in songs {
            tx.execute(
                "INSERT INTO online VALUES (?1,?2,?3,?4,?5,?6,'',0) ON CONFLICT(path) DO UPDATE SET
                 title=excluded.title, artist=excluded.artist, album=excluded.album,
                 seconds=excluded.seconds, cover=excluded.cover",
                params![
                    text(&o.track.path),
                    o.track.title,
                    o.track.artist,
                    o.track.album,
                    f64::from(o.track.seconds),
                    o.cover
                ],
            )?;
        }
        Ok(tx.commit()?)
    }

    /// The YouTube videos found for a song, unless that was too long ago.
    pub fn videos(&self, path: &Path) -> Result<Vec<String>> {
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT videos FROM online WHERE path = ?1 AND found > ?2",
                params![text(path), millis() - VIDEOS_KEPT_FOR],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.unwrap_or_default().split_whitespace().map(str::to_string).collect())
    }

    /// Only kept for songs that were saved with `save_online`.
    pub fn set_videos(&self, path: &Path, ids: &[String]) -> Result<()> {
        self.conn.execute(
            "UPDATE online SET videos = ?2, found = ?3 WHERE path = ?1",
            params![text(path), ids.join(" "), millis()],
        )?;
        Ok(())
    }

    pub fn like(&self, path: &Path, on: bool) -> Result<()> {
        if on {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            self.conn.execute(
                "INSERT OR IGNORE INTO likes VALUES (?1, ?2)",
                params![text(path), signed(now)],
            )?;
        } else {
            self.conn.execute("DELETE FROM likes WHERE path = ?1", [text(path)])?;
        }
        Ok(())
    }

    /// Liked songs, newest first.
    pub fn liked(&self) -> Result<Vec<PathBuf>> {
        let mut q = self
            .conn
            .prepare("SELECT path FROM likes ORDER BY at DESC, rowid DESC")?;
        let rows = q.query_map([], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn playlists(&self) -> Result<Vec<Saved>> {
        let mut q = self
            .conn
            .prepare(
                "SELECT id, name, at FROM playlists LEFT JOIN pictures ON playlist = id
                 ORDER BY name COLLATE NOCASE, id",
            )?;
        let heads = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<(i64, String, Option<i64>)>>>()?;
        heads
            .into_iter()
            .map(|(id, name, picture)| {
                Ok(Saved {
                    id,
                    picture,
                    list: Playlist {
                        name,
                        entries: self.entries(id)?,
                    },
                })
            })
            .collect()
    }

    fn entries(&self, id: i64) -> Result<Vec<Entry>> {
        let mut q = self.conn.prepare_cached(
            "SELECT title, artist, album, seconds, isrc, path FROM entries
             WHERE playlist = ?1 ORDER BY sort",
        )?;
        let rows = q.query_map([id], |r| {
            Ok(Entry {
                title: r.get(0)?,
                artist: r.get(1)?,
                album: r.get(2)?,
                seconds: r.get::<_, f64>(3)? as f32,
                isrc: r.get(4)?,
                path: r.get::<_, Option<String>>(5)?.map(PathBuf::from),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves several new playlists. Either all of them are saved or none are.
    pub fn add_playlists(&mut self, lists: &[Playlist]) -> Result<Vec<i64>> {
        let tx = self.conn.transaction()?;
        let mut ids = Vec::new();
        for list in lists {
            tx.execute("INSERT INTO playlists (name) VALUES (?1)", [&list.name])?;
            let id = tx.last_insert_rowid();
            write_entries(&tx, id, &list.entries)?;
            ids.push(id);
        }
        tx.commit()?;
        Ok(ids)
    }

    pub fn update_playlist(&mut self, saved: &Saved) -> Result<()> {
        let tx = self.conn.transaction()?;
        let changed = tx.execute(
            "UPDATE playlists SET name = ?2 WHERE id = ?1",
            params![saved.id, saved.list.name],
        )?;
        if changed == 0 {
            return Err(StorageError::NoPlaylist);
        }
        tx.execute("DELETE FROM entries WHERE playlist = ?1", [saved.id])?;
        write_entries(&tx, saved.id, &saved.list.entries)?;
        Ok(tx.commit()?)
    }

    /// When the picture on the user's profile was chosen, if there is one.
    pub fn portrait_at(&self) -> Result<Option<i64>> {
        Ok(self.conn.query_row("SELECT at FROM portrait", [], |r| r.get(0)).optional()?)
    }

    pub fn portrait(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.conn.query_row("SELECT data FROM portrait", [], |r| r.get(0)).optional()?)
    }

    pub fn set_portrait(&self, data: Option<&[u8]>) -> Result<()> {
        match data {
            Some(d) => self.conn.execute("INSERT OR REPLACE INTO portrait VALUES (1, ?1, ?2)", params![millis(), d])?,
            None => self.conn.execute("DELETE FROM portrait", [])?,
        };
        Ok(())
    }

    pub fn picture(&self, playlist: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT data FROM pictures WHERE playlist = ?1", [playlist], |r| r.get(0))
            .optional()?)
    }

    /// Saves a playlist's picture, or removes it.
    pub fn set_picture(&self, playlist: i64, data: Option<&[u8]>) -> Result<()> {
        let Some(data) = data else {
            self.conn.execute("DELETE FROM pictures WHERE playlist = ?1", [playlist])?;
            return Ok(());
        };
        let now = millis();
        let saved = self.conn.execute(
            "INSERT OR REPLACE INTO pictures SELECT id, ?2, ?3 FROM playlists WHERE id = ?1",
            params![playlist, now, data],
        )?;
        if saved == 0 { Err(StorageError::NoPlaylist) } else { Ok(()) }
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn record_play(&self, path: &Path) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.conn.execute(
            "INSERT INTO plays VALUES (?1, ?2)",
            params![text(path), signed(now)],
        )?;
        Ok(())
    }

    /// Remembers how much of a song was heard, from 0 to 1.
    pub fn record_listen(&self, path: &Path, artist: &str, part: f32) -> Result<()> {
        self.conn.execute(
            "INSERT INTO listens VALUES (?1, ?2, ?3, unixepoch())",
            params![text(path), artist, f64::from(part.clamp(0.0, 1.0))],
        )?;
        Ok(())
    }

    /// The newest listens. Older ones hardly count, so there is a limit.
    pub fn listens(&self) -> Result<Vec<Listen>> {
        let mut q = self.conn.prepare(
            "SELECT path, artist, part, (unixepoch() - at) / 86400.0 FROM listens
             ORDER BY at DESC LIMIT 5000",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Listen {
                path: PathBuf::from(r.get::<_, String>(0)?),
                artist: r.get(1)?,
                part: r.get::<_, f64>(2)? as f32,
                days_ago: r.get::<_, f64>(3)? as f32,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn forget_listens(&self) -> Result<()> {
        self.conn.execute("DELETE FROM listens", [])?;
        Ok(())
    }

    /// Most recently played songs, newest first, each listed once.
    pub fn recent(&self, limit: u32) -> Result<Vec<PathBuf>> {
        let mut q = self.conn.prepare(
            "SELECT path FROM plays GROUP BY path ORDER BY MAX(at) DESC, MAX(rowid) DESC LIMIT ?1",
        )?;
        let rows = q.query_map([limit], |r| Ok(PathBuf::from(r.get::<_, String>(0)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A saved setting, or the default if it is missing or unreadable.
    pub fn setting<T: DeserializeOwned + Default>(&self, key: &str) -> Result<T> {
        let value: Option<String> = self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()?;
        Ok(value
            .and_then(|v| serde_json::from_str(&v).ok())
            .unwrap_or_default())
    }

    pub fn set_setting(&self, key: &str, value: &impl Serialize) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO settings VALUES (?1, ?2)",
            params![key, serde_json::to_string(value)?],
        )?;
        Ok(())
    }

    pub fn peaks(&self, t: &Track) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row(
                "SELECT data FROM peaks WHERE path = ?1 AND modified = ?2",
                params![text(&t.path), signed(t.modified)],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn save_peaks(&self, t: &Track, data: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO peaks VALUES (?1, ?2, ?3)",
            params![text(&t.path), signed(t.modified), data],
        )?;
        Ok(())
    }
}

fn write_entries(conn: &Connection, id: i64, entries: &[Entry]) -> Result<()> {
    let mut q = conn.prepare_cached("INSERT INTO entries VALUES (?1,?2,?3,?4,?5,?6,?7,?8)")?;
    for (i, e) in entries.iter().enumerate() {
        q.execute(params![
            id,
            i as i64,
            e.title,
            e.artist,
            e.album,
            f64::from(e.seconds),
            e.isrc,
            e.path.as_deref().map(text)
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::temporary().unwrap()
    }

    fn track(name: &str) -> Track {
        Track {
            path: PathBuf::from(format!("C:\\music\\{name}.mp3")),
            title: name.into(),
            seconds: 61.5,
            gain: Some(-6.5),
            modified: 7,
            ..Default::default()
        }
    }

    #[test]
    fn tracks_survive_in_order() {
        let mut db = db();
        let tracks = [track("b"), track("a")];
        db.save_tracks(&tracks).unwrap();
        db.save_tracks(&tracks).unwrap();
        assert_eq!(db.tracks().unwrap(), tracks);
    }

    #[test]
    fn playlists_can_be_saved_changed_and_deleted() {
        let mut db = db();
        let missing = Entry {
            title: "O'Brien; DROP TABLE tracks".into(),
            ..Default::default()
        };
        let list = Playlist {
            name: "Mix".into(),
            entries: vec![Entry::from(&track("a")), missing],
        };
        let ids = db.add_playlists(&[list.clone(), list.clone()]).unwrap();
        let mut saved = db.playlists().unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].list, list);
        saved[0].list.name = "Renamed".into();
        saved[0].list.entries.remove(0);
        db.update_playlist(&saved[0]).unwrap();
        db.delete_playlist(ids[1]).unwrap();
        let after = db.playlists().unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].list, saved[0].list);
        assert!(db.entries(ids[1]).unwrap().is_empty());
        saved[0].id = 999;
        assert!(matches!(db.update_playlist(&saved[0]), Err(StorageError::NoPlaylist)));
    }

    #[test]
    fn playlists_can_have_pictures() {
        let mut db = db();
        let ids = db.add_playlists(&[Playlist::default(), Playlist::default()]).unwrap();
        db.set_picture(ids[0], Some(&[1, 2])).unwrap();
        db.set_picture(ids[0], Some(&[3])).unwrap();
        db.set_picture(ids[1], Some(&[4])).unwrap();
        let mut saved = db.playlists().unwrap();
        assert!(saved[0].picture.is_some());
        saved[0].list.name = "Renamed".into();
        db.update_playlist(&saved[0]).unwrap();
        assert_eq!(db.picture(ids[0]).unwrap(), Some(vec![3]), "renaming keeps it");
        db.set_picture(ids[0], None).unwrap();
        assert_eq!(db.picture(ids[0]).unwrap(), None);
        db.delete_playlist(ids[1]).unwrap();
        assert_eq!(db.picture(ids[1]).unwrap(), None, "deleting takes it along");
        assert!(matches!(db.set_picture(99, Some(&[1])), Err(StorageError::NoPlaylist)));
    }

    #[test]
    fn version_3_libraries_are_upgraded() {
        let mut conn = Connection::open_in_memory().unwrap();
        for part in [SCHEMA, ONLINE, LISTENS] {
            conn.execute_batch(part).unwrap();
        }
        conn.execute("INSERT INTO playlists (name) VALUES ('Kept')", []).unwrap();
        conn.pragma_update(None, "user_version", 3).unwrap();
        Db::upgrade(&mut conn).unwrap();
        let db = Db { conn };
        assert_eq!(db.playlists().unwrap()[0].picture, None);
        db.set_picture(1, Some(&[1])).unwrap();
    }

    #[test]
    fn version_4_libraries_forget_videos_but_keep_songs() {
        let mut conn = Connection::open_in_memory().unwrap();
        for part in [SCHEMA, ONLINE, LISTENS, PICTURES] {
            conn.execute_batch(part).unwrap();
        }
        for path in ["youtube:abc", "deezer:7"] {
            conn.execute("INSERT INTO online VALUES (?1,'T','A','',9,'http://c','abc def',5)", [path])
                .unwrap();
        }
        conn.pragma_update(None, "user_version", 4).unwrap();
        Db::upgrade(&mut conn).unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM online WHERE videos <> '' OR found <> 0", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
        let songs = Db { conn }.online().unwrap();
        assert_eq!(songs.len(), 2);
        for o in songs {
            assert_eq!(o.cover.is_empty(), o.track.path == Path::new("youtube:abc"));
        }
    }

    #[test]
    fn found_videos_are_kept_for_a_while() {
        let mut db = db();
        let song = Online {
            track: Track { path: "deezer:9".into(), title: "T".into(), ..Default::default() },
            cover: String::new(),
        };
        let path = song.track.path.clone();
        db.save_online(std::slice::from_ref(&song)).unwrap();
        assert!(db.videos(&path).unwrap().is_empty());
        let ids = vec!["abcDEF_12-3".to_string(), "abcDEF_12-4".to_string()];
        db.set_videos(&path, &ids).unwrap();
        db.save_online(&[song]).unwrap();
        assert_eq!(db.videos(&path).unwrap(), ids);
        db.conn.execute("UPDATE online SET found = found - ?1", [VIDEOS_KEPT_FOR + 1]).unwrap();
        assert!(db.videos(&path).unwrap().is_empty());
    }

    #[test]
    fn a_library_comes_over_from_the_earlier_name() {
        let dir = std::env::temp_dir().join(format!("diver-over-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join("old.sqlite"), dir.join("new").join("library.sqlite"));
        bring_over(&old, &new).unwrap();
        assert!(!new.exists());
        let first = Db::open(&old).unwrap();
        first.like(Path::new("a.mp3"), true).unwrap();
        bring_over(&old, &new).unwrap();
        let likes = |d: &Db| {
            d.conn.query_row("SELECT count(*) FROM likes", [], |r| r.get::<_, i64>(0)).unwrap()
        };
        let second = Db::open(&new).unwrap();
        assert_eq!((likes(&first), likes(&second)), (1, 1));
        first.like(Path::new("b.mp3"), true).unwrap();
        bring_over(&old, &new).unwrap();
        assert_eq!(likes(&second), 1);
        drop((first, second));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_profile_picture_can_change() {
        let db = db();
        assert_eq!((db.portrait_at().unwrap(), db.portrait().unwrap()), (None, None));
        db.set_portrait(Some(&[1])).unwrap();
        db.set_portrait(Some(&[2])).unwrap();
        assert!(db.portrait_at().unwrap().is_some());
        assert_eq!(db.portrait().unwrap(), Some(vec![2]));
        db.set_portrait(None).unwrap();
        assert_eq!(db.portrait().unwrap(), None);
    }

    #[test]
    fn likes_and_online_songs() {
        let mut db = db();
        let song = Online {
            track: Track {
                path: PathBuf::from("deezer:7"),
                title: "Song".into(),
                ..Default::default()
            },
            cover: "https://example.com/a.jpg".into(),
        };
        db.save_online(&[song.clone()]).unwrap();
        db.save_online(&[song.clone()]).unwrap();
        assert_eq!(db.online().unwrap(), [song]);
        for p in ["a", "deezer:7", "a"] {
            db.like(Path::new(p), true).unwrap();
        }
        db.like(Path::new("gone"), true).unwrap();
        db.like(Path::new("gone"), false).unwrap();
        assert_eq!(db.liked().unwrap(), [PathBuf::from("deezer:7"), PathBuf::from("a")]);
    }

    #[test]
    fn version_1_libraries_are_upgraded() {
        let file = std::env::temp_dir().join(format!("diver-upgrade-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let old = Connection::open(&file).unwrap();
        old.execute_batch(SCHEMA).unwrap();
        old.execute("INSERT INTO playlists (name) VALUES ('Kept')", []).unwrap();
        old.execute("INSERT INTO tracks VALUES ('a','A','Someone','','',0,0,9,'',NULL,NULL,0,0,0)", [])
            .unwrap();
        old.execute("INSERT INTO plays VALUES ('a', unixepoch()), ('gone', 5)", []).unwrap();
        old.pragma_update(None, "user_version", 1).unwrap();
        drop(old);
        let db = Db::open(&file).unwrap();
        assert_eq!(db.playlists().unwrap()[0].list.name, "Kept");
        assert!(db.liked().unwrap().is_empty());
        let listens = db.listens().unwrap();
        assert_eq!((listens.len(), listens[0].artist.as_str()), (1, "Someone"));
        db.record_listen(Path::new("a"), "Someone", 7.0).unwrap();
        assert_eq!(db.listens().unwrap().iter().filter(|l| l.part == 1.0).count(), 1);
        db.forget_listens().unwrap();
        assert!(db.listens().unwrap().is_empty());
        drop(db);
        std::fs::remove_file(&file).unwrap();
    }

    #[test]
    fn backups_restore_everything() {
        let dir = std::env::temp_dir().join(format!("diver-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut db = Db::open(&dir.join("library.sqlite")).unwrap();
        db.set_setting("x", &1u32).unwrap();
        db.save_tracks(&[track("a")]).unwrap();
        let file = dir.join("copy.sqlite");
        db.backup(&file).unwrap();
        db.backup(&file).unwrap();
        db.set_setting("x", &2u32).unwrap();
        db.save_tracks(&[]).unwrap();

        let wrong = dir.join("wrong.sqlite");
        std::fs::write(&wrong, "not a database at all, just some text").unwrap();
        assert!(matches!(db.restore(&wrong), Err(StorageError::NotBackup)));
        assert_eq!(db.setting::<u32>("x").unwrap(), 2, "a wrong file changes nothing");

        db.restore(&file).unwrap();
        assert_eq!(db.setting::<u32>("x").unwrap(), 1);
        assert_eq!(db.tracks().unwrap().len(), 1);
        let before = Db::open(&dir.join("library-before-restore.sqlite")).unwrap();
        assert_eq!(before.setting::<u32>("x").unwrap(), 2);
        drop((db, before));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn settings_history_and_outlines() {
        let db = db();
        assert_eq!(db.setting::<u32>("x").unwrap(), 0);
        db.set_setting("x", &5u32).unwrap();
        assert_eq!(db.setting::<u32>("x").unwrap(), 5);
        assert_eq!(db.setting::<Vec<String>>("x").unwrap(), Vec::<String>::new());
        for n in ["a", "b", "a"] {
            db.record_play(Path::new(n)).unwrap();
        }
        assert_eq!(db.recent(5).unwrap(), [PathBuf::from("a"), PathBuf::from("b")]);
        let mut t = track("a");
        db.save_peaks(&t, &[1, 2]).unwrap();
        assert_eq!(db.peaks(&t).unwrap(), Some(vec![1, 2]));
        t.modified += 1;
        assert_eq!(db.peaks(&t).unwrap(), None, "a changed file is measured again");
    }

    #[test]
    fn reopening_keeps_data_and_refuses_newer_files() {
        let file = std::env::temp_dir().join(format!("diver-db-{}.sqlite", std::process::id()));
        let mut first = Db::open(&file).unwrap();
        first.save_tracks(&[track("a")]).unwrap();
        drop(first);
        let again = Db::open(&file).unwrap();
        assert_eq!(again.tracks().unwrap().len(), 1);
        again.conn.pragma_update(None, "user_version", 99).unwrap();
        drop(again);
        assert!(matches!(Db::open(&file), Err(StorageError::TooNew)));
        std::fs::remove_file(&file).unwrap();
    }
}
