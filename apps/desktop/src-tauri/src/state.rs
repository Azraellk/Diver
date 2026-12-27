//! App state and playback control. The interface only sends requests here.

use crate::online::{self, Playable, Proxy};
use crate::system::{self, Shown, Status};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use diver_audio::{AudioError, Engine, Event, Item, Tuning};
use diver_core::library::{self, Entry, Playlist, Track, is_online};
use diver_core::queue::{Queue, Repeat};
use diver_core::transfer::{Matcher, TransferError};
use diver_storage::{Db, Online, StorageError};

/// What the interface receives when something fails: a code and a message.
#[derive(Clone, Debug, Serialize)]
pub struct UiError {
    pub code: &'static str,
    pub message: String,
}

impl UiError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        UiError {
            code,
            message: message.into(),
        }
    }
}

impl From<StorageError> for UiError {
    fn from(e: StorageError) -> Self {
        let text = e.to_string();
        let mut chars = text.chars();
        let first = chars.next().map(|c| c.to_uppercase().to_string());
        UiError::new("storage", first.unwrap_or_default() + chars.as_str() + ".")
    }
}

impl From<TransferError> for UiError {
    fn from(e: TransferError) -> Self {
        UiError::new("transfer", e.to_string())
    }
}

pub type Reply<T> = Result<T, UiError>;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum Background {
    #[default]
    Glow,
    Dots,
    Off,
}

/// How see-through panels are drawn, from richest to cheapest.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum Glass {
    #[default]
    Liquid,
    Frosted,
    Solid,
}

/// How many songs in a row may turn out not to be available before stopping.
const MOST_SKIPPED: usize = 40;

/// The service that the current song comes from.
#[derive(Clone)]
pub struct Origin {
    name: String,
    pub link: String,
}

/// The current song, when it plays in YouTube's player in the window.
struct Video {
    /// Best match first. The first one plays.
    ids: Vec<String>,
    position: f32,
    length: f32,
    /// The user took the player away. It isn't running then, so neither is the
    /// song: YouTube's rules only let it play while it can be seen.
    hidden: bool,
}

fn youtube(id: &str) -> Origin {
    Origin {
        name: "YouTube".into(),
        link: format!("https://www.youtube.com/watch?v={id}"),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub folders: Vec<PathBuf>,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub crossfade: f32,
    pub normalize: bool,
    /// Looks up lyrics by title and artist when a song has none.
    pub online_lyrics: bool,
    /// Plays songs in YouTube's player when they aren't available elsewhere.
    pub youtube: bool,
    /// Asks GitHub for a newer version when the app starts.
    pub updates: bool,
    /// Shows playlists, albums and artists as a list instead of a grid.
    pub list_view: bool,
    pub eq_on: bool,
    pub eq: [f32; 10],
    /// Discord status stays off until the user enters an application ID.
    pub discord_app_id: String,
    pub background: Background,
    pub dots_react: bool,
    pub glass: Glass,
    pub reduce_motion: bool,
    /// The name on the user's profile. It never leaves this computer.
    pub name: String,
    /// What was searched for, newest first.
    pub searches: Vec<String>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            folders: Vec::new(),
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            crossfade: 0.0,
            normalize: true,
            online_lyrics: true,
            youtube: true,
            updates: true,
            list_view: false,
            eq_on: false,
            eq: [0.0; 10],
            discord_app_id: String::new(),
            background: Background::Glow,
            dots_react: true,
            glass: Glass::Liquid,
            reduce_motion: false,
            name: String::new(),
            searches: Vec::new(),
        }
    }
}

impl Prefs {
    /// Keeps values within safe limits, whatever was sent or saved.
    pub fn cleaned(mut self) -> Self {
        let fix = |v: f32, lo: f32, hi: f32, or: f32| {
            if v.is_finite() { v.clamp(lo, hi) } else { or }
        };
        self.volume = fix(self.volume, 0.0, 1.0, 0.8);
        self.crossfade = fix(self.crossfade, 0.0, 12.0, 0.0);
        self.eq = self.eq.map(|g| fix(g, -12.0, 12.0, 0.0));
        self.discord_app_id.retain(|c| c.is_ascii_digit());
        self.discord_app_id.truncate(24);
        self.name = self.name.chars().take(40).collect();
        self.searches.truncate(10);
        for s in &mut self.searches {
            *s = s.chars().take(150).collect();
        }
        self
    }

    fn tuning(&self) -> Tuning {
        Tuning {
            crossfade: self.crossfade,
            eq_on: self.eq_on,
            eq: self.eq,
        }
    }
}

#[derive(Default)]
pub struct Inner {
    pub tracks: Vec<Track>,
    by_path: HashMap<PathBuf, usize>,
    pub queue: Queue,
    pub prefs: Prefs,
    playing: bool,
    /// The engine has nothing loaded, so "play" must load the song again.
    unloaded: bool,
    last_id: u64,
    current_id: u64,
    next_id: Option<u64>,
    failures: usize,
    /// Online songs seen so far, including search results.
    pub online: HashMap<PathBuf, Online>,
    /// The current song is online and is being looked up.
    loading: bool,
    /// The user picked the current song, so another one can't take its place.
    picked: bool,
    pub origin: Option<Origin>,
    /// Set while the current song plays from YouTube.
    video: Option<Video>,
    hearing: Option<Hearing>,
    ticked: Option<Instant>,
}

/// How much of the current song has been heard.
struct Hearing {
    load: u64,
    path: PathBuf,
    artist: String,
    heard: f32,
    position: f32,
    length: f32,
}

impl Inner {
    pub fn track(&self, path: &Path) -> Option<&Track> {
        let local = self.by_path.get(path).and_then(|&i| self.tracks.get(i));
        local.or_else(|| self.online.get(path).map(|o| &o.track))
    }

    /// What to play for each path, with its place in the list. The user's own
    /// file comes before an online song; paths that aren't known are left out.
    pub fn playable(&self, paths: &[PathBuf]) -> Vec<(usize, PathBuf)> {
        let matcher = paths.iter().any(|p| is_online(p)).then(|| Matcher::new(&self.tracks));
        let choose = |p: &PathBuf| {
            if self.by_path.contains_key(p) {
                return Some(p.clone());
            }
            let song = &self.online.get(p)?.track;
            let wanted = Entry { path: None, ..Entry::from(song) };
            let own = matcher.as_ref().and_then(|m| m.find(&wanted));
            Some(own.map_or_else(|| p.clone(), |t| t.path.clone()))
        };
        paths.iter().enumerate().filter_map(|(n, p)| Some((n, choose(p)?))).collect()
    }

    pub fn set_tracks(&mut self, tracks: Vec<Track>) {
        self.by_path = tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.path.clone(), i))
            .collect();
        self.tracks = tracks;
    }

    /// Adds up listening time. Returns the previous song once it has ended.
    fn follow(&mut self, position: f32, length: f32) -> Option<Hearing> {
        let now = Instant::now();
        let passed = self.ticked.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        let same = !self.unloaded && self.hearing.as_ref().is_some_and(|h| h.load == self.current_id);
        if same {
            if self.playing
                && let Some(h) = self.hearing.as_mut()
                && h.position != position
            {
                h.heard += passed.min(1.0);
                h.position = position;
                h.length = length;
            }
            return None;
        }
        let done = self.hearing.take();
        if !self.unloaded
            && let Some(path) = self.queue.current().cloned()
        {
            let artist = self.track(&path).map(|t| t.artist.clone()).unwrap_or_default();
            self.hearing = Some(Hearing {
                load: self.current_id,
                path,
                artist,
                heard: 0.0,
                position,
                length,
            });
        }
        // Flicking past a song in a second or two says nothing about it.
        done.filter(|h| h.heard >= 2.0 && h.length > 0.0)
    }

    fn item(&mut self, path: PathBuf) -> Item {
        self.last_id += 1;
        let gain = match self.track(&path) {
            Some(t) if self.prefs.normalize => t.replay_gain(),
            _ => 1.0,
        };
        Item {
            id: self.last_id,
            path,
            gain,
            remote: None,
        }
    }
}

#[derive(Clone, Serialize)]
pub struct PlayerState {
    path: Option<PathBuf>,
    playing: bool,
    shuffle: bool,
    repeat: Repeat,
    volume: f32,
    /// Songs from the current one onward, with their place in the queue.
    queue: Vec<PathBuf>,
    index: usize,
    total: usize,
    position: f32,
    /// Changes whenever a song is loaded, even the same one again.
    load: u64,
    /// An online song is being looked up.
    loading: bool,
    /// The service an online song comes from.
    source: Option<String>,
    /// The YouTube video to show, and whether the user has hidden it.
    video: Option<String>,
    video_hidden: bool,
}

#[derive(Clone, Serialize)]
struct Tick {
    position: f32,
    length: f32,
    bass: f32,
}

pub struct App {
    handle: AppHandle,
    pub proxy: Proxy,
    pub engine: Engine,
    inner: Mutex<Inner>,
    pub db: Mutex<Db>,
    pub pending: Mutex<Vec<Playlist>>,
    controls: Mutex<Option<Sender<Shown>>>,
    discord: Sender<Status>,
    scanning: AtomicBool,
    rescan: AtomicBool,
    pub startup_problem: Option<String>,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl App {
    pub fn new(handle: AppHandle, db: Db, problem: Option<String>) -> Result<Self, AudioError> {
        let events = handle.clone();
        let engine = Engine::start(move |e| {
            if let Some(app) = events.try_state::<App>() {
                app.on_audio(e);
            }
        })?;
        let mut problem = problem;
        let prefs = db.setting::<Prefs>("prefs").unwrap_or_default().cleaned();
        let tracks = db.tracks().unwrap_or_else(|e| {
            problem = Some(e.to_string());
            Vec::new()
        });
        let known = db.online().unwrap_or_default();
        engine.set_volume(prefs.volume);
        engine.tune(prefs.tuning());
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        let mut inner = Inner {
            queue: Queue::new(prefs.shuffle, prefs.repeat, seed),
            prefs,
            online: known.into_iter().map(|o| (o.track.path.clone(), o)).collect(),
            ..Default::default()
        };
        inner.set_tracks(tracks);
        Ok(App {
            handle,
            proxy: Proxy::start(),
            engine,
            inner: Mutex::new(inner),
            db: Mutex::new(db),
            pending: Mutex::default(),
            controls: Mutex::new(None),
            discord: system::discord(),
            scanning: AtomicBool::new(false),
            rescan: AtomicBool::new(false),
            startup_problem: problem,
        })
    }

    pub fn session(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    pub fn db(&self) -> MutexGuard<'_, Db> {
        lock(&self.db)
    }

    pub fn set_controls(&self, c: Sender<Shown>) {
        *lock(&self.controls) = Some(c);
    }

    pub fn emit(&self, event: &str, payload: impl Serialize + Clone) {
        let _ = self.handle.emit(event, payload);
    }

    pub fn toast(&self, message: impl Into<String>) {
        self.emit("toast", UiError::new("notice", message));
    }

    // ---- Playback ----

    pub fn player(&self) -> PlayerState {
        let i = self.session();
        let index = i.queue.position();
        PlayerState {
            loading: i.loading,
            source: i.origin.as_ref().map(|o| o.name.clone()),
            video: i.video.as_ref().and_then(|v| v.ids.first().cloned()),
            video_hidden: i.video.as_ref().is_some_and(|v| v.hidden),
            load: i.current_id,
            path: i.queue.current().cloned(),
            playing: i.playing,
            shuffle: i.queue.shuffle(),
            repeat: i.queue.repeat,
            volume: i.prefs.volume,
            queue: (index..i.queue.len().min(index + 200))
                .filter_map(|n| i.queue.at(n).cloned())
                .collect(),
            index,
            total: i.queue.len(),
            position: self.position_in(&i),
        }
    }

    fn position_in(&self, i: &Inner) -> f32 {
        match &i.video {
            _ if i.loading => 0.0,
            Some(v) => v.position,
            None => self.engine.position(),
        }
    }

    pub fn position(&self) -> f32 {
        self.position_in(&self.session())
    }

    /// Tells the interface, media keys and Discord about the current state.
    pub fn announce(&self) {
        let state = self.player();
        let (track, app_id) = {
            let i = self.session();
            let track = state.path.as_deref().and_then(|p| i.track(p)).cloned();
            (track, i.prefs.discord_app_id.clone())
        };
        if let Some(c) = lock(&self.controls).as_ref() {
            let _ = c.send(Shown {
                track: track.clone(),
                playing: state.playing,
                position: state.position,
            });
        }
        let song = track.filter(|_| state.playing).map(|t| {
            let length = t.seconds;
            (t.title, t.artist, state.position, length)
        });
        let _ = self.discord.send(Status { app_id, song });
        let _ = self.handle.emit("player", state);
    }

    fn load_current(&self, i: &mut Inner, play: bool) {
        let Some(path) = i.queue.current().cloned() else {
            return;
        };
        let item = i.item(path);
        i.current_id = item.id;
        i.playing = play;
        i.unloaded = false;
        i.loading = false;
        i.origin = None;
        i.video = None;
        if is_online(&item.path) {
            self.engine.stop();
            i.next_id = None;
            if let Some(track) = i.track(&item.path).cloned() {
                i.loading = true;
                online::find_song(self.handle.clone(), item.id, track);
            }
            return;
        }
        self.engine.load(item, play, 0.0);
        self.prepare_next(i);
    }

    /// Gives the engine the next song early, for gapless playback and fades.
    fn prepare_next(&self, i: &mut Inner) {
        if i.loading || i.video.is_some() {
            return;
        }
        // Online songs aren't prepared; they load when this one finishes.
        let next = i.queue.peek().filter(|p| !is_online(p)).cloned();
        let item = next.map(|p| i.item(p));
        i.next_id = item.as_ref().map(|n| n.id);
        self.engine.set_next(item);
    }

    /// Plays a list. Without a place to start, it begins with the first song
    /// that is available.
    pub fn play(&self, paths: Vec<PathBuf>, start: Option<usize>) -> Reply<()> {
        {
            let mut i = self.session();
            let songs = i.playable(&paths);
            let at = match start {
                Some(n) => songs.iter().position(|(place, _)| *place == n),
                None => (!songs.is_empty()).then_some(0),
            };
            let Some(at) = at else {
                return Err(UiError::new("missing", "That song isn't in your library."));
            };
            let songs = songs.into_iter().map(|(_, p)| p).collect();
            i.picked = start.is_some();
            i.failures = 0;
            i.queue.set(songs, at);
            self.load_current(&mut i, true);
        }
        self.record_play();
        self.announce();
        Ok(())
    }

    fn record_play(&self) {
        let path = {
            let i = self.session();
            // Counted once it's found, since it may not be available.
            i.queue.current().filter(|_| !i.loading).cloned()
        };
        if let Some(p) = path {
            self.keep_online(std::slice::from_ref(&p));
            // History is a nicety; failing to save it shouldn't interrupt music.
            let _ = self.db().record_play(&p);
        }
    }

    pub fn set_playing(&self, on: bool) {
        {
            let mut i = self.session();
            if i.queue.current().is_none() {
                return;
            }
            if on && i.unloaded {
                i.failures = 0;
                i.picked = true;
                self.load_current(&mut i, true);
            } else {
                i.playing = on;
                if i.loading {
                    // It starts, or waits, as chosen here once it's found.
                } else if let Some(v) = i.video.as_mut() {
                    // The player follows the state sent below, and only plays in sight.
                    v.hidden &= !on;
                } else if on {
                    self.engine.play();
                } else {
                    self.engine.pause();
                }
            }
        }
        self.announce();
    }

    pub fn toggle(&self) {
        let on = !self.session().playing;
        self.set_playing(on);
    }

    pub fn skip(&self, forward: bool) {
        {
            let mut i = self.session();
            i.failures = 0;
            i.picked = false;
            // "Previous" restarts the song first, like most players.
            if !forward && self.position_in(&i) > 3.0 && !i.unloaded {
                self.seek_in(&mut i, 0.0);
            } else {
                let moved = if forward {
                    i.queue.next(true).is_some()
                } else {
                    i.queue.previous().is_some()
                };
                if !moved {
                    return;
                }
                self.load_current(&mut i, true);
            }
        }
        self.record_play();
        self.announce();
    }

    pub fn jump(&self, index: usize) {
        {
            let mut i = self.session();
            i.failures = 0;
            i.picked = true;
            i.queue.jump(index);
            self.load_current(&mut i, true);
        }
        self.record_play();
        self.announce();
    }

    pub fn seek(&self, seconds: f64) {
        if seconds.is_finite() {
            self.seek_in(&mut self.session(), seconds.max(0.0));
        }
    }

    fn seek_in(&self, i: &mut Inner, seconds: f64) {
        if let Some(v) = i.video.as_mut() {
            v.position = seconds as f32;
            self.emit("video-seek", seconds);
        } else if !i.loading {
            self.engine.seek(seconds);
        }
    }

    /// Changes the queue, then keeps the prepared next song in step.
    pub fn edit_queue(&self, edit: impl FnOnce(&mut Inner)) {
        {
            let mut i = self.session();
            let was_empty = i.queue.current().is_none();
            edit(&mut i);
            if was_empty {
                i.picked = true;
                self.load_current(&mut i, true);
            } else {
                self.prepare_next(&mut i);
            }
        }
        self.announce();
    }

    pub fn edit_modes(&self, shuffle: bool, repeat: Repeat) {
        {
            let mut i = self.session();
            i.queue.set_shuffle(shuffle);
            i.queue.repeat = repeat;
            self.prepare_next(&mut i);
        }
        self.announce();
    }

    /// Moves on after a song has played to its end.
    fn finished(&self, id: u64) {
        let more = {
            let mut i = self.session();
            if id != i.current_id {
                return;
            }
            let more = i.queue.next(false).is_some();
            i.picked = false;
            if more {
                self.load_current(&mut i, true);
            } else {
                i.playing = false;
                i.unloaded = true;
            }
            more
        };
        if more {
            self.record_play();
        }
        self.announce();
    }

    /// Called when the current online song is ready to play, or can't be.
    pub fn song_found(&self, load: u64, found: Reply<Playable>) {
        {
            let mut i = self.session();
            if load != i.current_id || !i.loading {
                return;
            }
            let Some(path) = i.queue.current().cloned() else {
                return;
            };
            match found {
                Ok(Playable::Videos(ids)) => {
                    i.loading = false;
                    i.origin = ids.first().map(|id| youtube(id));
                    i.video = Some(Video {
                        ids,
                        position: 0.0,
                        length: 0.0,
                        hidden: false,
                    });
                }
                Ok(Playable::Stream(remote, stream)) => {
                    i.loading = false;
                    i.origin = Some(Origin {
                        name: stream.source,
                        link: stream.link,
                    });
                    let item = Item {
                        id: load,
                        path,
                        gain: 1.0,
                        remote: Some(remote),
                    };
                    self.engine.load(item, i.playing, 0.0);
                    self.prepare_next(&mut i);
                }
                Err(problem) => {
                    i.failures += 1;
                    // A list goes on without YouTube when its daily limit is reached.
                    let absent = problem.code == "unavailable";
                    let pass = absent || problem.code == "quota";
                    let playing = i.playing;
                    if pass && !i.picked && i.failures < MOST_SKIPPED && i.queue.next(true).is_some() {
                        self.load_current(&mut i, playing);
                        if i.loading {
                            // Nothing is shown until one is found.
                            return;
                        }
                    } else {
                        let title = i.track(&path).map(|t| t.title.clone()).unwrap_or_default();
                        let picked = i.picked;
                        i.loading = false;
                        i.playing = false;
                        i.unloaded = true;
                        drop(i);
                        self.emit("toast", match (absent, picked) {
                            (true, true) => UiError::new(
                                "unavailable",
                                format!("\u{201c}{title}\u{201d} can't be streamed for free. Add the file to a music folder to play it."),
                            ),
                            (true, false) => UiError::new(
                                "unavailable",
                                "None of these songs can be streamed for free. Add the files to a music folder to play them.",
                            ),
                            _ => problem,
                        });
                    }
                }
            }
        }
        self.record_play();
        self.announce();
    }

    /// Follows the YouTube player, which can also be used directly.
    pub fn video_report(&self, load: u64, event: &str, position: f32, length: f32) {
        let mut i = self.session();
        if load != i.current_id || !position.is_finite() || !length.is_finite() {
            return;
        }
        let Some(v) = i.video.as_mut().filter(|v| !v.hidden) else {
            return;
        };
        match event {
            "time" => {
                v.position = position.max(0.0);
                v.length = length.max(0.0);
            }
            "playing" | "paused" => {
                let on = event == "playing";
                if i.playing != on {
                    i.playing = on;
                    drop(i);
                    self.announce();
                }
            }
            "ended" => {
                drop(i);
                self.finished(load);
            }
            "error" => {
                // Some videos can't play outside YouTube, so try the next match.
                v.ids.remove(0);
                v.position = 0.0;
                let left = v.ids.clone();
                let path = i.queue.current().cloned();
                if let Some(id) = left.first() {
                    i.origin = Some(youtube(id));
                } else {
                    i.video = None;
                    i.origin = None;
                    i.loading = true;
                }
                drop(i);
                if let Some(p) = path {
                    let _ = self.db().set_videos(&p, &left);
                }
                if left.is_empty() {
                    let message = "That song can't be played outside YouTube.";
                    self.song_found(load, Err(UiError::new("unavailable", message)));
                } else {
                    self.announce();
                }
            }
            _ => {}
        }
    }

    /// Shows YouTube's player, or takes it away, which pauses the song.
    pub fn show_video(&self, on: bool) {
        {
            let mut i = self.session();
            let Some(v) = i.video.as_mut() else { return };
            v.hidden = !on;
            i.playing = on;
        }
        self.announce();
    }

    /// Reacts to the audio engine. This runs on the audio thread.
    fn on_audio(&self, event: Event) {
        match event {
            Event::Started(id) => {
                {
                    let mut i = self.session();
                    if i.queue.next(false).is_none() {
                        return;
                    }
                    if i.next_id == Some(id) {
                        i.current_id = id;
                        self.prepare_next(&mut i);
                    } else if id > i.current_id {
                        // The queue changed at the very moment the song did.
                        self.load_current(&mut i, true);
                    }
                }
                self.record_play();
            }
            Event::Finished(id) => return self.finished(id),
            Event::Failed(id, e) => {
                let mut i = self.session();
                if id != i.current_id {
                    return;
                }
                let name = i
                    .queue
                    .current()
                    .and_then(|p| i.track(p))
                    .map_or_else(|| "This song".to_string(), |t| format!("“{}”", t.title));
                i.failures += 1;
                let device = matches!(e, AudioError::Device(_));
                // Skip a bad file, but don't race through a whole broken list.
                let carry_on = !device
                    && i.failures < i.queue.len().min(5)
                    && i.queue.next(true).is_some();
                if carry_on {
                    self.load_current(&mut i, true);
                } else {
                    i.playing = false;
                    i.unloaded = true;
                }
                drop(i);
                self.toast(if device {
                    "No working sound device was found. Connect one and press play.".to_string()
                } else {
                    format!("{name} can't be played: {e}.")
                });
            }
            Event::DeviceLost => {
                {
                    let mut i = self.session();
                    if i.video.is_some() {
                        return;
                    }
                    i.playing = false;
                }
                self.toast("Your sound device was disconnected. Press play to continue.");
            }
        }
        self.announce();
    }

    /// Sends position and bass level to the interface while music plays.
    pub fn tick(&self) -> Duration {
        let (playing, position, length, done) = {
            let mut i = self.session();
            let position = self.position_in(&i);
            if i.playing && position > 1.0 {
                i.failures = 0;
            }
            let known = i.queue.current().and_then(|p| i.track(p)).map_or(0.0, |t| t.seconds);
            let length = match &i.video {
                _ if i.loading => known,
                Some(v) if v.length > 0.0 => v.length,
                Some(_) => known,
                None => self.engine.length(),
            };
            let done = i.follow(position, length);
            (i.playing, position, length, done)
        };
        if let Some(h) = done {
            // Taste is a nicety; failing to save it shouldn't interrupt music.
            let _ = self.db().record_listen(&h.path, &h.artist, h.heard / h.length);
            self.emit("taste", ());
        }
        self.emit(
            "tick",
            Tick {
                position,
                length,
                bass: self.engine.bass(),
            },
        );
        Duration::from_millis(if playing { 50 } else { 250 })
    }

    // ---- Settings ----

    pub fn change_prefs(&self, change: impl FnOnce(&mut Prefs)) -> Reply<Prefs> {
        // Held throughout, so quick changes are saved in the order they were made.
        let db = self.db();
        let (old, new) = {
            let mut i = self.session();
            let old = i.prefs.clone();
            let mut new = old.clone();
            change(&mut new);
            i.prefs = new.cleaned();
            (old, i.prefs.clone())
        };
        self.engine.set_volume(new.volume);
        if old.tuning() != new.tuning() {
            self.engine.tune(new.tuning());
        }
        if old.normalize != new.normalize {
            let mut i = self.session();
            let gain = match i.queue.current().and_then(|p| i.track(p)) {
                Some(t) if new.normalize => t.replay_gain(),
                _ => 1.0,
            };
            self.engine.set_gain(gain);
            self.prepare_next(&mut i);
        }
        let stopped = old.youtube && !new.youtube && {
            let mut i = self.session();
            let had = i.video.take().is_some();
            if had {
                i.playing = false;
                i.unloaded = true;
                i.origin = None;
            }
            had
        };
        if stopped || old.discord_app_id != new.discord_app_id {
            self.announce();
        }
        db.set_setting("prefs", &new)?;
        Ok(new)
    }

    /// Replaces the library and settings with a backup.
    pub fn restore(&self, file: &Path) -> Reply<Prefs> {
        let (prefs, tracks, online) = {
            let mut db = self.db();
            db.restore(file)?;
            (db.setting::<Prefs>("prefs")?.cleaned(), db.tracks()?, db.online()?)
        };
        {
            let mut i = self.session();
            self.engine.stop();
            i.queue = Queue::new(prefs.shuffle, prefs.repeat, i.last_id + 7);
            i.playing = false;
            i.unloaded = true;
            i.loading = false;
            i.origin = None;
            i.video = None;
            i.prefs = prefs.clone();
            i.online = online.into_iter().map(|o| (o.track.path.clone(), o)).collect();
            i.set_tracks(tracks);
        }
        self.engine.set_volume(prefs.volume);
        self.engine.tune(prefs.tuning());
        self.announce();
        self.emit("library", ());
        self.emit("taste", ());
        self.start_scan();
        Ok(prefs)
    }

    // ---- Library ----

    /// Scans in the background. A request during a scan runs another one after.
    pub fn start_scan(&self) {
        self.rescan.store(true, SeqCst);
        if self.scanning.swap(true, SeqCst) {
            return;
        }
        let handle = self.handle.clone();
        let started = std::thread::Builder::new()
            .name("scan".into())
            .spawn(move || {
                let Some(app) = handle.try_state::<App>() else {
                    return;
                };
                while app.rescan.swap(false, SeqCst) {
                    app.scan();
                }
                app.scanning.store(false, SeqCst);
            });
        if started.is_err() {
            self.scanning.store(false, SeqCst);
            self.toast("The music scan could not start. Try again.");
        }
    }

    fn scan(&self) {
        let (folders, known) = {
            let i = self.session();
            (i.prefs.folders.clone(), i.tracks.clone())
        };
        self.emit("scan", Some(0));
        let result = library::scan(&folders, &known, |n| {
            if n % 50 == 0 {
                self.emit("scan", Some(n));
            }
        });
        for folder in &result.missing {
            self.toast(format!(
                "{} can't be reached. Its songs were kept.",
                folder.display()
            ));
        }
        let saved = self.db().save_tracks(&result.tracks);
        self.session().set_tracks(result.tracks);
        if let Err(e) = saved.map_err(UiError::from).and_then(|()| self.relink()) {
            self.toast(e.message);
        }
        self.emit("scan", None::<usize>);
        self.emit("library", ());
    }

    /// Looks for library files matching playlist songs that had none.
    pub fn relink(&self) -> Reply<()> {
        let tracks = self.session().tracks.clone();
        let matcher = Matcher::new(&tracks);
        let mut db = self.db();
        for mut saved in db.playlists()? {
            let before = saved.list.entries.clone();
            matcher.link(&mut saved.list.entries);
            if saved.list.entries != before {
                db.update_playlist(&saved)?;
            }
        }
        Ok(())
    }
}
