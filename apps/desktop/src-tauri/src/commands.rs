//! Everything the interface is allowed to ask for. File paths are only accepted
//! for songs already in the library; other files are chosen in system dialogs.

use crate::state::{App, PlayerState, Prefs, Reply, UiError, lock};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::ipc::Response;
use tauri::{AppHandle, LogicalSize, Manager, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use diver_core::library::{self, Entry, Playlist, Track, is_online};
use diver_core::lyrics::Lyrics;
use diver_core::queue::Repeat;
use diver_core::taste::{self, Taste};
use diver_core::transfer::{self, Matcher};
use diver_storage::{Online, Saved};

#[derive(Serialize)]
pub struct Library {
    tracks: Vec<Track>,
    online: Vec<Online>,
    liked: Vec<PathBuf>,
    playlists: Vec<Saved>,
    recent: Vec<PathBuf>,
    /// Changes with the profile's picture. Nothing without one.
    portrait: Option<i64>,
}

#[derive(Serialize)]
pub struct Start {
    prefs: Prefs,
    player: PlayerState,
    problem: Option<String>,
}

#[tauri::command(async)]
pub fn start(app: State<App>) -> Start {
    // On its own line, so the lock is released before `player` takes it.
    let prefs = app.session().prefs.clone();
    Start {
        prefs,
        player: app.player(),
        problem: app.startup_problem.clone(),
    }
}

#[tauri::command(async)]
pub fn library(app: State<App>) -> Reply<Library> {
    let tracks = app.session().tracks.clone();
    let db = app.db();
    Ok(Library {
        tracks,
        online: db.online()?,
        liked: db.liked()?,
        playlists: db.playlists()?,
        recent: db.recent(30)?,
        portrait: db.portrait_at()?,
    })
}

/// What the user seems to like, learned on this computer.
#[tauri::command(async)]
pub fn taste(app: State<App>) -> Reply<Taste> {
    let (listens, liked) = {
        let db = app.db();
        (db.listens()?, db.liked()?)
    };
    let liked: Vec<_> = {
        let i = app.session();
        liked
            .into_iter()
            .filter_map(|p| i.track(&p).map(|t| t.artist.clone()).map(|artist| (p, artist)))
            .collect()
    };
    Ok(taste::learn(&listens, &liked))
}

/// What was played most in the last 30 days.
#[derive(Serialize)]
pub struct Listening {
    seconds: f32,
    songs: Vec<(PathBuf, usize)>,
    artists: Vec<(String, usize)>,
}

#[tauri::command(async)]
pub fn listening(app: State<App>) -> Reply<Listening> {
    fn top<K: Ord + Clone>(counts: HashMap<K, usize>) -> Vec<(K, usize)> {
        let mut all: Vec<_> = counts.into_iter().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        all.truncate(5);
        all
    }
    let listens = app.db().listens()?;
    let i = app.session();
    let (mut seconds, mut songs, mut artists) = (0.0, HashMap::new(), HashMap::new());
    for l in listens.into_iter().filter(|l| l.days_ago <= 30.0) {
        let Some(track) = i.track(&l.path) else { continue };
        seconds += track.seconds * l.part;
        // A song left early wasn't really played.
        if l.part >= 0.3 {
            *songs.entry(l.path).or_default() += 1;
            *artists.entry(l.artist).or_default() += 1;
        }
    }
    Ok(Listening {
        seconds,
        songs: top(songs),
        artists: top(artists),
    })
}

/// Saves a backup where the user chooses. Returns false if they cancel.
#[tauri::command(async)]
pub fn backup(handle: AppHandle, app: State<App>) -> Reply<bool> {
    let picked = handle
        .dialog()
        .file()
        .add_filter("Diver backup", &["sqlite"])
        .set_file_name("Diver backup.sqlite")
        .blocking_save_file();
    let Some(file) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(false);
    };
    app.db().backup(&file)?;
    Ok(true)
}

/// Replaces the library with a backup the user chooses.
#[tauri::command(async)]
pub fn restore(handle: AppHandle, app: State<App>) -> Reply<Option<Prefs>> {
    let picked = handle
        .dialog()
        .file()
        .add_filter("Diver backup", &["sqlite"])
        .blocking_pick_file();
    match picked.and_then(|p| p.into_path().ok()) {
        Some(file) => app.restore(&file).map(Some),
        None => Ok(None),
    }
}

/// Starts learning again. Likes and the list of recent songs stay.
#[tauri::command(async)]
pub fn forget_taste(app: State<App>) -> Reply<()> {
    app.db().forget_listens()?;
    app.emit("taste", ());
    Ok(())
}

// ---- Playback ----

#[tauri::command(async)]
pub fn play(app: State<App>, paths: Vec<PathBuf>, start: Option<usize>) -> Reply<()> {
    app.play(paths, start)
}

#[tauri::command(async)]
pub fn toggle(app: State<App>) {
    app.toggle();
}

#[tauri::command(async)]
pub fn skip(app: State<App>, forward: bool) {
    app.skip(forward);
}

#[tauri::command(async)]
pub fn seek(app: State<App>, seconds: f64) {
    app.seek(seconds);
    app.announce();
}

#[tauri::command(async)]
pub fn set_modes(app: State<App>, shuffle: bool, repeat: Repeat) -> Reply<()> {
    app.edit_modes(shuffle, repeat);
    app.change_prefs(|p| {
        p.shuffle = shuffle;
        p.repeat = repeat;
    })?;
    Ok(())
}

#[tauri::command(async)]
pub fn queue_add(app: State<App>, paths: Vec<PathBuf>, next: bool) -> Reply<()> {
    let paths: Vec<PathBuf> = app.session().playable(&paths).into_iter().map(|(_, p)| p).collect();
    if paths.is_empty() {
        return Err(UiError::new("missing", "That song isn't in your library."));
    }
    app.edit_queue(|i| {
        if next {
            for path in paths.into_iter().rev() {
                i.queue.play_next(path);
            }
        } else {
            for path in paths {
                i.queue.add(path);
            }
        }
    });
    Ok(())
}

#[tauri::command(async)]
pub fn queue_remove(app: State<App>, index: usize) {
    app.edit_queue(|i| i.queue.remove(index));
}

#[tauri::command(async)]
pub fn queue_clear(app: State<App>) {
    app.edit_queue(|i| i.queue.clear_next());
}

#[tauri::command(async)]
pub fn queue_move(app: State<App>, from: usize, to: usize) {
    app.edit_queue(|i| i.queue.shift(from, to));
}

#[tauri::command(async)]
pub fn queue_jump(app: State<App>, index: usize) {
    app.jump(index);
}

/// Saves settings. Folders are changed only through their own commands.
#[tauri::command(async)]
pub fn set_prefs(app: State<App>, prefs: Prefs) -> Reply<Prefs> {
    app.change_prefs(|p| {
        let kept = p.clone();
        *p = Prefs {
            folders: kept.folders,
            shuffle: kept.shuffle,
            repeat: kept.repeat,
            ..prefs
        };
    })
}

// ---- Song details ----

fn known(app: &App, path: &PathBuf) -> Reply<Track> {
    app.session()
        .track(path)
        .cloned()
        .ok_or_else(|| UiError::new("missing", "That song isn't in your library."))
}

/// A small JPEG of the song's cover, or nothing if it has none.
#[tauri::command]
pub async fn cover(app: State<'_, App>, path: PathBuf, size: u32) -> Reply<Response> {
    let track = known(&app, &path)?;
    let size = size.clamp(32, 1000);
    let picture = if is_online(&path) {
        let address = app.session().online.get(&path).map(|o| o.cover.clone()).unwrap_or_default();
        if address.is_empty() { None } else { app.proxy.picture(&address).await.map(|p| p.to_vec()) }
    } else {
        None
    };
    // Decoding takes a moment, so it stays out of the way of other requests.
    let small = tauri::async_runtime::spawn_blocking(move || {
        let bytes = if is_online(&track.path) { picture } else { library::cover_bytes(&track.path) };
        to_jpeg(&open_picture(bytes?)?.thumbnail(size, size))
    });
    Ok(Response::new(small.await.ok().flatten().unwrap_or_default()))
}

fn open_picture(bytes: Vec<u8>) -> Option<image::DynamicImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    reader.limits(limits);
    reader.decode().ok()
}

/// Lets the user choose a picture for a playlist, or for their profile when no
/// playlist is given. Returns false if they cancel.
#[tauri::command(async)]
pub fn pick_picture(handle: AppHandle, app: State<App>, id: Option<i64>) -> Reply<bool> {
    const LARGEST: u64 = 40 * 1024 * 1024;
    let picked = handle
        .dialog()
        .file()
        .add_filter("Picture", &["jpg", "jpeg", "png", "webp"])
        .blocking_pick_file();
    let Some(file) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(false);
    };
    let unusable = || UiError::new("picture", "That picture can't be used. Try a JPG, PNG or WebP under 40 MB.");
    if std::fs::metadata(&file).map_err(|_| unusable())?.len() > LARGEST {
        return Err(unusable());
    }
    let picture = std::fs::read(&file).ok().and_then(open_picture).ok_or_else(unusable)?;
    // A square from the middle, large enough for the playlist's page.
    let square = picture.resize_to_fill(640, 640, image::imageops::FilterType::Triangle);
    let data = to_jpeg(&square).ok_or_else(unusable)?;
    keep_picture(&app, id, Some(&data))?;
    app.emit("library", ());
    Ok(true)
}

fn keep_picture(app: &App, id: Option<i64>, data: Option<&[u8]>) -> Reply<()> {
    let db = app.db();
    match id {
        Some(playlist) => db.set_picture(playlist, data)?,
        None => db.set_portrait(data)?,
    }
    Ok(())
}

/// Removes a playlist's own picture, or the profile's.
#[tauri::command(async)]
pub fn clear_picture(app: State<App>, id: Option<i64>) -> Reply<()> {
    keep_picture(&app, id, None)?;
    app.emit("library", ());
    Ok(())
}

#[tauri::command(async)]
pub fn picture(app: State<App>, id: Option<i64>) -> Reply<Response> {
    let db = app.db();
    let data = match id {
        Some(playlist) => db.picture(playlist)?,
        None => db.portrait()?,
    };
    Ok(Response::new(data.unwrap_or_default()))
}

fn to_jpeg(picture: &image::DynamicImage) -> Option<Vec<u8>> {
    let picture = picture.to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86)
        .encode_image(&picture)
        .ok()?;
    Some(out)
}

#[derive(Serialize)]
pub struct Words {
    synced: bool,
    lines: Vec<(f32, String)>,
}

/// Lyrics from the song's own files first, then online if that's on.
#[tauri::command]
pub async fn lyrics(app: State<'_, App>, path: PathBuf) -> Reply<Words> {
    let track = known(&app, &path)?;
    let mut found = if is_online(&path) {
        Lyrics::default()
    } else {
        Lyrics::load(&track.path)
    };
    let search = app.session().prefs.online_lyrics;
    if found.lines.is_empty() && search && !track.title.is_empty() && !track.artist.is_empty() {
        found = Lyrics::parse(&app.proxy.lyrics(&track).await?);
    }
    Ok(Words {
        synced: found.synced,
        lines: found.lines,
    })
}

/// The song's loudness outline, drawn as the seek bar.
#[tauri::command(async)]
pub fn outline(app: State<App>, path: PathBuf) -> Reply<Vec<u8>> {
    let track = known(&app, &path)?;
    if is_online(&path) {
        return Ok(Vec::new());
    }
    if let Some(saved) = app.db().peaks(&track)? {
        return Ok(saved);
    }
    let peaks = diver_audio::peaks(&track.path, 240)
        .map_err(|e| UiError::new("audio", e.to_string()))?;
    app.db().save_peaks(&track, &peaks)?;
    Ok(peaks)
}

// ---- Music folders ----

#[tauri::command(async)]
pub fn add_folder(handle: AppHandle, app: State<App>) -> Reply<Prefs> {
    let picked = handle.dialog().file().blocking_pick_folder();
    let folder = picked.and_then(|p| p.into_path().ok());
    let prefs = app.change_prefs(|p| {
        if let Some(f) = &folder
            && !p.folders.contains(f)
        {
            p.folders.push(f.clone());
        }
    })?;
    if folder.is_some() {
        app.start_scan();
    }
    Ok(prefs)
}

#[tauri::command(async)]
pub fn remove_folder(app: State<App>, folder: PathBuf) -> Reply<Prefs> {
    let prefs = app.change_prefs(|p| p.folders.retain(|f| *f != folder))?;
    app.start_scan();
    Ok(prefs)
}

#[tauri::command(async)]
pub fn rescan(app: State<App>) {
    app.start_scan();
}

// ---- Playlists ----

fn clean_name(name: &str) -> Reply<String> {
    let name: String = name.trim().chars().take(120).collect();
    if name.is_empty() {
        return Err(UiError::new("name", "Give the playlist a name."));
    }
    Ok(name)
}

fn entries(app: &App, paths: &[PathBuf]) -> Vec<Entry> {
    app.keep_online(paths);
    let inner = app.session();
    paths
        .iter()
        .filter_map(|p| inner.track(p))
        .map(Entry::from)
        .collect()
}

fn edit(app: &App, id: i64, change: impl FnOnce(&mut Playlist)) -> Reply<()> {
    let mut db = app.db();
    let mut saved = db
        .playlists()?
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| UiError::new("missing", "That playlist no longer exists."))?;
    change(&mut saved.list);
    db.update_playlist(&saved)?;
    drop(db);
    app.emit("library", ());
    Ok(())
}

#[tauri::command(async)]
pub fn create_playlist(app: State<App>, name: String, paths: Vec<PathBuf>) -> Reply<i64> {
    let list = Playlist {
        name: clean_name(&name)?,
        entries: entries(&app, &paths),
    };
    let ids = app.db().add_playlists(&[list])?;
    app.emit("library", ());
    Ok(ids.first().copied().unwrap_or_default())
}

#[tauri::command(async)]
pub fn rename_playlist(app: State<App>, id: i64, name: String) -> Reply<()> {
    let name = clean_name(&name)?;
    edit(&app, id, |p| p.name = name)
}

#[tauri::command(async)]
pub fn delete_playlist(app: State<App>, id: i64) -> Reply<()> {
    app.db().delete_playlist(id)?;
    app.emit("library", ());
    Ok(())
}

#[tauri::command(async)]
pub fn playlist_add(app: State<App>, id: i64, paths: Vec<PathBuf>) -> Reply<()> {
    let new = entries(&app, &paths);
    edit(&app, id, |p| p.entries.extend(new))
}

#[tauri::command(async)]
pub fn playlist_remove(app: State<App>, id: i64, index: usize) -> Reply<()> {
    edit(&app, id, |p| {
        if index < p.entries.len() {
            p.entries.remove(index);
        }
    })
}

#[tauri::command(async)]
pub fn export_playlist(handle: AppHandle, app: State<App>, id: i64) -> Reply<bool> {
    let saved = app.db().playlists()?.into_iter().find(|p| p.id == id);
    let Some(saved) = saved else {
        return Err(UiError::new("missing", "That playlist no longer exists."));
    };
    let safe: String = saved
        .list
        .name
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '-' } else { c })
        .collect();
    let picked = handle
        .dialog()
        .file()
        .add_filter("Playlist", &["m3u8"])
        .set_file_name(format!("{safe}.m3u8"))
        .blocking_save_file();
    let Some(file) = picked.and_then(|p| p.into_path().ok()) else {
        return Ok(false);
    };
    std::fs::write(&file, transfer::to_m3u8(&saved.list))
        .map_err(|e| UiError::new("export", format!("The playlist couldn't be saved: {e}.")))?;
    Ok(true)
}

// ---- Playlist transfer ----

#[derive(Serialize)]
pub struct Preview {
    name: String,
    total: usize,
    found: usize,
    /// Up to 200 songs that have no matching file yet.
    missing: Vec<Entry>,
}

#[derive(Serialize)]
pub struct Import {
    lists: Vec<Preview>,
    /// Files that couldn't be read, and why.
    problems: Vec<String>,
}

/// Lets the user choose exported playlist files, and reports what matched.
/// Nothing is saved until `import_save`.
#[tauri::command(async)]
pub fn import_pick(handle: AppHandle, app: State<App>) -> Reply<Option<Import>> {
    let picked = handle
        .dialog()
        .file()
        .add_filter("Playlists", transfer::FILE_TYPES)
        .blocking_pick_files();
    let Some(files) = picked else {
        return Ok(None);
    };
    let files: Vec<PathBuf> = files.into_iter().filter_map(|f| f.into_path().ok()).collect();
    Ok(Some(read_imports(&app, &files)))
}

pub fn read_imports(app: &App, files: &[PathBuf]) -> Import {
    let mut lists = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        match transfer::read_file(file) {
            Ok(found) => lists.extend(found),
            Err(e) => {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                problems.push(format!("{name}: {e}"));
            }
        }
    }
    let tracks = app.session().tracks.clone();
    let matcher = Matcher::new(&tracks);
    let previews = lists
        .iter_mut()
        .map(|l| Preview {
            found: matcher.link(&mut l.entries),
            name: l.name.clone(),
            total: l.entries.len(),
            missing: l
                .entries
                .iter()
                .filter(|e| !matcher.has(e))
                .take(200)
                .cloned()
                .collect(),
        })
        .collect();
    *lock(&app.pending) = lists;
    Import {
        lists: previews,
        problems,
    }
}

/// Saves the chosen playlists from the last preview.
#[tauri::command(async)]
pub fn import_save(app: State<App>, chosen: Vec<usize>) -> Reply<usize> {
    let lists: Vec<Playlist> = {
        let pending = lock(&app.pending);
        chosen
            .iter()
            .filter_map(|&i| pending.get(i).cloned())
            .collect()
    };
    app.db().add_playlists(&lists)?;
    lock(&app.pending).clear();
    app.emit("library", ());
    Ok(lists.len())
}

// ---- Window ----

/// Switches between the full window and a small one that stays on top.
#[tauri::command(async)]
pub fn mini(window: WebviewWindow, on: bool, video: bool) -> Reply<()> {
    // YouTube's player needs room here too.
    let height = if video { 400.0 } else { 170.0 };
    let result = (|| {
        if on {
            window.unmaximize()?;
            window.set_min_size(Some(LogicalSize::new(360.0, height - 10.0)))?;
            window.set_size(LogicalSize::new(400.0, height))?;
        } else {
            window.set_size(LogicalSize::new(1180.0, 760.0))?;
            window.set_min_size(Some(LogicalSize::new(1000.0, 620.0)))?;
        }
        window.set_always_on_top(on)
    })();
    result.map_err(|e: tauri::Error| UiError::new("window", e.to_string()))
}

pub fn focus(handle: &AppHandle) {
    if let Some(w) = handle.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
