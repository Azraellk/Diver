//! The online library. Searches go through the proxy, which starts with the
//! app. Songs arrive from the service that offers them, into the audio engine.
//! Only songs that nobody offers play in YouTube's own player, in the window.

use crate::state::{App, Reply, UiError, lock};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use diver_api::{Card, Found, Key, List, Problem, Song, Stream, Update, Videos};
use diver_audio::Remote;
use diver_core::library::Track;
use diver_storage::Online;

/// Playback starts once this much of a song is here.
const HEAD_START: usize = 192 * 1024;
/// Covers kept in memory while the app is open.
const COVERS_KEPT: usize = 250;
/// Songs are held in memory, so there is a limit: about 80 minutes at 320 kbps.
const LARGEST: usize = 200 * 1024 * 1024;

pub struct Proxy {
    address: Option<String>,
    /// Its standard input stays open while this is held; closing ends it.
    _child: Mutex<Option<Child>>,
    http: OnceLock<reqwest::Client>,
    /// For songs and pictures, which come straight from the services.
    web: OnceLock<reqwest::Client>,
    covers: Mutex<HashMap<String, Arc<Vec<u8>>>>,
    /// Picture servers that didn't answer, which are tried last.
    slow: Mutex<HashSet<String>>,
}

fn unavailable() -> UiError {
    UiError::new(
        "proxy",
        "The online library couldn't start. Restart Diver to try again.",
    )
}

impl Proxy {
    pub fn start() -> Self {
        let (address, child) = launch().unzip();
        Proxy {
            address,
            _child: Mutex::new(child),
            http: OnceLock::new(),
            web: OnceLock::new(),
            covers: Mutex::default(),
            slow: Mutex::default(),
        }
    }

    fn request(&self, method: reqwest::Method, path: &str) -> Reply<reqwest::RequestBuilder> {
        let address = self.address.as_ref().ok_or_else(unavailable)?;
        let http = match self.http.get() {
            Some(h) => h,
            None => {
                let _ = rustls::crypto::ring::default_provider().install_default();
                let new = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(30))
                    .build()
                    .map_err(|_| unavailable())?;
                self.http.get_or_init(|| new)
            }
        };
        Ok(http.request(method, format!("{address}{path}")))
    }

    async fn send<T: DeserializeOwned>(request: reqwest::RequestBuilder) -> Reply<T> {
        let reply = request.send().await.map_err(|_| unavailable())?;
        if reply.status().is_success() {
            return reply.json().await.map_err(|_| unavailable());
        }
        let problem: Problem = reply.json().await.map_err(|_| unavailable())?;
        let code = match problem.code.as_str() {
            "bad_key" => "bad_key",
            "bad_youtube_key" => "bad_youtube_key",
            "no_key" => "no_key",
            "quota" => "quota",
            "unavailable" => "unavailable",
            _ => "online",
        };
        Err(UiError::new(code, problem.message))
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Reply<T> {
        Self::send(self.request(reqwest::Method::GET, path)?.query(query)).await
    }

    fn web(&self) -> Reply<&reqwest::Client> {
        if let Some(w) = self.web.get() {
            return Ok(w);
        }
        let _ = rustls::crypto::ring::default_provider().install_default();
        let new = reqwest::Client::builder()
            .user_agent("Diver/0.1")
            .https_only(true)
            .connect_timeout(Duration::from_secs(6))
            .read_timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| unavailable())?;
        Ok(self.web.get_or_init(|| new))
    }

    async fn stream(&self, t: &Track) -> Reply<Stream> {
        let seconds = t.seconds.to_string();
        let key = t.path.to_string_lossy();
        let query = [
            ("key", key.as_ref()),
            ("title", t.title.as_str()),
            ("artist", t.artist.as_str()),
            ("seconds", seconds.as_str()),
        ];
        self.get("/v1/stream", &query).await
    }

    /// Looks a song up on YouTube.
    async fn videos(&self, t: &Track) -> Reply<Vec<String>> {
        let seconds = t.seconds.to_string();
        let query = [
            ("title", t.title.as_str()),
            ("artist", t.artist.as_str()),
            ("seconds", seconds.as_str()),
        ];
        Ok(self.get::<Videos>("/v1/videos", &query).await?.ids)
    }

    /// Starts fetching a song. Returns once there is enough to begin playing;
    /// the rest keeps arriving for as long as something still plays it.
    async fn open(&self, s: &Stream) -> Reply<Arc<Remote>> {
        let lost = || UiError::new("online", format!("The song couldn't be loaded from {}. Try again.", s.source));
        let ask = || async { self.web().ok()?.get(&s.url).send().await.ok()?.error_for_status().ok() };
        // Asking again usually leads to another server.
        let mut reply = match ask().await {
            Some(r) => r,
            None => ask().await.ok_or_else(lost)?,
        };
        let size = reply.content_length();
        if size.is_some_and(|n| n > LARGEST as u64) {
            return Err(UiError::new("online", "That recording is too long to stream."));
        }
        let remote = Remote::new(size, f64::from(s.seconds));
        while remote.len() < HEAD_START {
            match reply.chunk().await.map_err(|_| lost())? {
                Some(part) => remote.push(&part),
                None => {
                    remote.finish(true);
                    return Ok(remote);
                }
            }
        }
        let feed = remote.clone();
        tauri::async_runtime::spawn(async move {
            // This task holds one of the references; without others, nothing plays it.
            while Arc::strong_count(&feed) > 1 && feed.len() < LARGEST {
                match reply.chunk().await {
                    Ok(Some(part)) => feed.push(&part),
                    Ok(None) => return feed.finish(true),
                    Err(_) => return feed.finish(false),
                }
            }
            feed.finish(false);
        });
        Ok(remote)
    }

    /// Fetches an online song's cover. Only some services need this; the
    /// interface loads the others itself.
    pub async fn picture(&self, cover: &str) -> Option<Arc<Vec<u8>>> {
        if let Some(known) = lock(&self.covers).get(cover) {
            return Some(known.clone());
        }
        let mut places = match cover.strip_prefix("audius:") {
            Some(id) => self.get::<Vec<String>>("/v1/artwork", &[("id", id)]).await.ok()?,
            None => vec![cover.to_string()],
        };
        let host = |url: &str| url.split('/').nth(2).unwrap_or_default().to_string();
        {
            let slow = lock(&self.slow);
            places.sort_by_key(|p| slow.contains(&host(p)));
        }
        for place in places {
            let Some(data) = self.fetch_picture(&place).await else {
                lock(&self.slow).insert(host(&place));
                continue;
            };
            let data = Arc::new(data);
            let mut kept = lock(&self.covers);
            if kept.len() >= COVERS_KEPT {
                kept.clear();
            }
            kept.insert(cover.to_string(), data.clone());
            return Some(data);
        }
        None
    }

    async fn fetch_picture(&self, url: &str) -> Option<Vec<u8>> {
        const LARGEST_PICTURE: usize = 8 * 1024 * 1024;
        let request = self.web().ok()?.get(url).timeout(Duration::from_secs(4));
        let mut reply = request.send().await.ok()?.error_for_status().ok()?;
        let mut data = Vec::new();
        while let Some(part) = reply.chunk().await.ok()? {
            data.extend_from_slice(&part);
            if data.len() > LARGEST_PICTURE {
                return None;
            }
        }
        Some(data)
    }

    pub async fn lyrics(&self, t: &Track) -> Reply<String> {
        let seconds = t.seconds.to_string();
        let query = [
            ("title", t.title.as_str()),
            ("artist", t.artist.as_str()),
            ("seconds", seconds.as_str()),
        ];
        Ok(self.get::<diver_api::Words>("/v1/lyrics", &query).await?.text)
    }
}

/// Starts the proxy that sits next to the app, and learns its address.
fn launch() -> Option<(String, Child)> {
    let name = if cfg!(windows) {
        "diver-proxy.exe"
    } else {
        "diver-proxy"
    };
    let mut command = Command::new(std::env::current_exe().ok()?.with_file_name(name));
    command
        .env("DIVER_CHILD", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().ok()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take()?)
        .read_line(&mut line)
        .ok()?;
    let address = line.trim().to_string();
    address
        .starts_with("http://127.0.0.1:")
        .then_some((address, child))
}

fn online(s: Song) -> Online {
    Online {
        track: Track {
            path: PathBuf::from(s.key),
            title: s.title,
            artist: s.artist,
            album: s.album,
            seconds: s.seconds,
            ..Default::default()
        },
        cover: s.cover,
    }
}

#[derive(Serialize)]
pub struct Results {
    songs: Vec<Online>,
    free: Vec<Online>,
    artists: Vec<Card>,
    albums: Vec<Card>,
    playlists: Vec<Card>,
}

/// Searches the online catalogue.
#[tauri::command]
pub async fn search(app: State<'_, App>, text: String) -> Reply<Results> {
    let found = app.proxy.get("/v1/search", &[("q", text.trim())]).await?;
    Ok(app.results(found))
}

/// Songs that stream in full: for a search, or what's popular.
#[tauri::command]
pub async fn free(app: State<'_, App>, text: String) -> Reply<Vec<Online>> {
    let list: List = app.proxy.get("/v1/free", &[("q", text.trim())]).await?;
    Ok(app.learn(list.songs.into_iter().map(online).collect()))
}

/// Opens the page of the song playing now, at the service it comes from.
#[tauri::command(async)]
pub fn open_source(handle: AppHandle, app: State<App>) -> Reply<()> {
    let link = app.session().origin.as_ref().map(|o| o.link.clone()).unwrap_or_default();
    let known = ["https://www.youtube.com/watch?v=", "https://audius.co/", "https://www.jamendo.com/", "https://jamendo.com/"];
    if !known.iter().any(|k| link.starts_with(k)) {
        return Err(UiError::new("link", "That song has no page to open."));
    }
    let opened = handle.opener().open_url(link, None::<&str>);
    opened.map_err(|_| UiError::new("link", "The page couldn't be opened."))
}

/// The version of a newer release, or nothing.
#[tauri::command]
pub async fn update(app: State<'_, App>) -> Reply<Option<String>> {
    let found: Update = app.proxy.get("/v1/update", &[]).await?;
    Ok(Some(found.version).filter(|v| !v.is_empty()))
}

/// Opens the page with all releases, newest first.
#[tauri::command(async)]
pub fn open_releases(handle: AppHandle) -> Reply<()> {
    let page = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
    let opened = handle.opener().open_url(page, None::<&str>);
    opened.map_err(|_| UiError::new("link", "The page couldn't be opened."))
}

/// What's popular now, for the home page.
#[tauri::command]
pub async fn popular(app: State<'_, App>) -> Reply<Results> {
    Ok(app.results(app.proxy.get("/v1/popular", &[]).await?))
}

/// Songs of one genre that stream in full.
#[tauri::command]
pub async fn mix(app: State<'_, App>, genre: String) -> Reply<Listing> {
    let list = app.proxy.get("/v1/mix", &[("genre", &genre)]).await?;
    Ok(app.show(list))
}

#[derive(Serialize)]
pub struct Listing {
    name: String,
    note: String,
    cover: String,
    songs: Vec<Online>,
}

/// The songs of an online artist, album or playlist, or what's popular.
#[tauri::command]
pub async fn listing(app: State<'_, App>, kind: String, id: String) -> Reply<Listing> {
    let id = if id.is_empty() { "0" } else { &id };
    let list: List = app
        .proxy
        .get("/v1/list", &[("kind", &kind), ("id", id)])
        .await?;
    Ok(app.show(list))
}

/// Whether a service's key is saved. It is never sent back.
#[tauri::command]
pub async fn has_key(app: State<'_, App>, service: String) -> Reply<bool> {
    Ok(app.proxy.get::<Key>(key_page(&service)?, &[]).await?.set)
}

/// Checks and saves a service's key, or removes it if the text is empty.
#[tauri::command]
pub async fn set_key(app: State<'_, App>, service: String, key: String) -> Reply<bool> {
    let request = app.proxy.request(reqwest::Method::PUT, key_page(&service)?)?;
    let new = Key { key, set: false };
    Ok(Proxy::send::<Key>(request.json(&new)).await?.set)
}

fn key_page(service: &str) -> Reply<&'static str> {
    match service {
        "jamendo" => Ok("/v1/key/jamendo"),
        "youtube" => Ok("/v1/key/youtube"),
        _ => Err(UiError::new("invalid", "That service isn't known.")),
    }
}

/// What the YouTube player in the window says about itself.
#[tauri::command(async)]
pub fn video_report(app: State<App>, load: u64, event: String, position: f32, length: f32) {
    app.video_report(load, &event, position, length);
}

/// Shows YouTube's player, or takes it away, which pauses the song.
#[tauri::command(async)]
pub fn show_video(app: State<App>, on: bool) {
    app.show_video(on);
}

/// Where the current online song plays from.
pub enum Playable {
    Stream(Arc<Remote>, Stream),
    /// YouTube's videos of it, best match first.
    Videos(Vec<String>),
}

/// Finds and starts loading the current song in the background.
pub fn find_song(handle: AppHandle, load: u64, track: Track) {
    tauri::async_runtime::spawn(async move {
        let Some(app) = handle.try_state::<App>() else {
            return;
        };
        let found = match app.proxy.stream(&track).await {
            Ok(s) => app.proxy.open(&s).await.map(|remote| Playable::Stream(remote, s)),
            Err(e) if e.code == "unavailable" && app.session().prefs.youtube => {
                match app.known_or_found_videos(&track).await {
                    Ok(ids) => Ok(Playable::Videos(ids)),
                    // Without a key, YouTube simply isn't one of the choices.
                    Err(y) if y.code == "no_key" => Err(e),
                    Err(y) => Err(y),
                }
            }
            Err(e) => Err(e),
        };
        let videos = match &found {
            Ok(Playable::Videos(ids)) => ids.clone(),
            _ => Vec::new(),
        };
        app.song_found(load, found);
        if !videos.is_empty() {
            // Remembering this spares the daily limit; if it fails, it's found again.
            let _ = app.db().set_videos(&track.path, &videos);
        }
    });
}

/// Likes a song, or takes the like back.
#[tauri::command(async)]
pub fn like(app: State<App>, path: PathBuf, on: bool) -> Reply<()> {
    let kept = {
        let i = app.session();
        if i.track(&path).is_none() {
            return Err(UiError::new("missing", "That song isn't available any more."));
        }
        i.online.get(&path).cloned()
    };
    let mut db = app.db();
    if let Some(o) = kept {
        db.save_online(&[o])?;
    }
    db.like(&path, on)?;
    drop(db);
    app.emit("library", ());
    Ok(())
}

impl App {
    async fn known_or_found_videos(&self, track: &Track) -> Reply<Vec<String>> {
        // Songs from older libraries can already name their video.
        if let Some(id) = track.path.to_str().and_then(|p| p.strip_prefix("youtube:"))
            && id.len() == 11
            && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Ok(vec![id.to_string()]);
        }
        let known = self.db().videos(&track.path).unwrap_or_default();
        if known.is_empty() { self.proxy.videos(track).await } else { Ok(known) }
    }

    fn results(&self, found: Found) -> Results {
        Results {
            songs: self.learn(found.songs.into_iter().map(online).collect()),
            free: self.learn(found.free.into_iter().map(online).collect()),
            artists: found.artists,
            albums: found.albums,
            playlists: found.playlists,
        }
    }

    fn show(&self, list: List) -> Listing {
        Listing {
            name: list.name,
            note: list.note,
            cover: list.cover,
            songs: self.learn(list.songs.into_iter().map(online).collect()),
        }
    }

    /// Remembers online songs, so they can be played and added to playlists.
    fn learn(&self, songs: Vec<Online>) -> Vec<Online> {
        let mut i = self.session();
        for o in &songs {
            i.online
                .entry(o.track.path.clone())
                .or_insert_with(|| o.clone());
        }
        songs
    }

    /// Saves the online songs among these, for playlists and history.
    pub fn keep_online(&self, paths: &[PathBuf]) {
        let kept: Vec<Online> = {
            let i = self.session();
            paths.iter().filter_map(|p| i.online.get(p).cloned()).collect()
        };
        if !kept.is_empty() && lock(&self.db).save_online(&kept).is_err() {
            self.toast("Some online songs couldn't be saved.");
        }
    }
}
