//! Diver's proxy. It does the online searches and keeps the user's keys
//! out of the interface, and it limits and caches requests.
//!
//! It only listens on this computer for now. Hosting it for other people needs
//! TLS and accounts first, so other addresses are refused.

mod catalog;
mod lyrics;
mod music;
mod update;
mod vault;
mod youtube;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use catalog::Catalog;
use serde::Deserialize;
use music::Music;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use diver_api::{Found, Key, List, Problem, Song, Stream, Update, Videos, Words};
use youtube::YouTube;

const KEPT_FOR: Duration = Duration::from_secs(60 * 60);
const REQUESTS_PER_MINUTE: usize = 240;

#[derive(Clone, Debug, thiserror::Error)]
pub enum Failure {
    #[error("Jamendo didn't accept that Client ID. Check that you copied all of it.")]
    BadKey,
    #[error("That song can't be streamed for free.")]
    Unavailable,
    #[error("No YouTube key is saved.")]
    NoKey,
    #[error("YouTube didn't accept that key. Check that you copied all of it and that YouTube Data API v3 is on.")]
    BadYouTubeKey,
    #[error("YouTube's daily limit for your key is used up. It starts again at midnight Pacific time.")]
    Quota,
    #[error("That song wasn't found on YouTube.")]
    NoVideo,
    #[error("The key couldn't be saved in your system's credential store.")]
    Vault,
    #[error("The online library can't be reached. Check your internet connection.")]
    Offline,
    #[error("The online library sent an unexpected answer. Try again.")]
    Unexpected,
    #[error("Too many requests at once. Wait a minute and try again.")]
    Busy,
    #[error("Only the Diver app can use this.")]
    Forbidden,
    #[error("That request isn't valid.")]
    Invalid,
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let (status, code) = match self {
            Failure::BadKey => (StatusCode::SERVICE_UNAVAILABLE, "bad_key"),
            Failure::Unavailable | Failure::NoVideo => (StatusCode::NOT_FOUND, "unavailable"),
            Failure::NoKey => (StatusCode::SERVICE_UNAVAILABLE, "no_key"),
            Failure::BadYouTubeKey => (StatusCode::SERVICE_UNAVAILABLE, "bad_youtube_key"),
            Failure::Quota => (StatusCode::TOO_MANY_REQUESTS, "quota"),
            Failure::Vault => (StatusCode::INTERNAL_SERVER_ERROR, "vault"),
            Failure::Offline | Failure::Unexpected => (StatusCode::BAD_GATEWAY, "online"),
            Failure::Busy => (StatusCode::TOO_MANY_REQUESTS, "busy"),
            Failure::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            Failure::Invalid => (StatusCode::BAD_REQUEST, "invalid"),
        };
        let body = Problem {
            code: code.to_string(),
            message: self.to_string(),
        };
        (status, Json(body)).into_response()
    }
}

/// Answers kept for a while, so repeats are instant.
struct Cache<T>(Mutex<HashMap<String, (Instant, T)>>);

impl<T: Clone> Cache<T> {
    fn new() -> Self {
        Cache(Mutex::new(HashMap::new()))
    }

    fn get(&self, key: &str) -> Option<T> {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.retain(|_, (at, _)| at.elapsed() < KEPT_FOR);
        all.get(key).map(|(_, v)| v.clone())
    }

    fn put(&self, key: String, value: &T) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() < 500 {
            all.insert(key, (Instant::now(), value.clone()));
        }
    }
}

struct Server {
    http: reqwest::Client,
    lyrics: Cache<String>,
    catalog: Catalog,
    music: Music,
    youtube: YouTube,
    searches: Cache<Found>,
    lists: Cache<List>,
    recent: Mutex<Vec<Instant>>,
}

type App = State<Arc<Server>>;
type Reply<T> = Result<Json<T>, Failure>;

impl Server {
    /// Turns away web pages trying to use the proxy, and floods of requests.
    fn admit(&self, headers: &HeaderMap) -> Result<(), Failure> {
        let local = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .is_some_and(|h| h.starts_with("127.0.0.1:"));
        if !local || headers.contains_key(header::ORIGIN) {
            return Err(Failure::Forbidden);
        }
        let mut recent = self.recent.lock().unwrap_or_else(PoisonError::into_inner);
        recent.retain(|t| t.elapsed() < Duration::from_secs(60));
        if recent.len() >= REQUESTS_PER_MINUTE {
            return Err(Failure::Busy);
        }
        recent.push(Instant::now());
        Ok(())
    }
}

#[derive(Deserialize)]
struct Search {
    q: String,
}

async fn search(State(s): App, headers: HeaderMap, Query(ask): Query<Search>) -> Reply<Found> {
    s.admit(&headers)?;
    let q = ask.q.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if q.is_empty() || q.chars().count() > 150 {
        return Err(Failure::Invalid);
    }
    if let Some(found) = s.searches.get(&q) {
        return Ok(Json(found));
    }
    let full = async {
        match s.music.free(&q).await {
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(500)).await;
                s.music.free(&q).await
            }
            ok => ok,
        }
    };
    let (found, free) = tokio::join!(s.catalog.search(&q), full);
    let found = found?;
    match free {
        Ok(free) => {
            let found = Found { free, ..found };
            s.searches.put(q, &found);
            Ok(Json(found))
        }
        // Not kept, so that the next search asks for full songs again.
        Err(e) => {
            eprintln!("full songs: {e}");
            Ok(Json(found))
        }
    }
}

async fn popular(State(s): App, headers: HeaderMap) -> Reply<Found> {
    s.admit(&headers)?;
    // Searches are never empty, so this name can't clash with one.
    if let Some(found) = s.searches.get("") {
        return Ok(Json(found));
    }
    let found = s.catalog.popular().await?;
    s.searches.put(String::new(), &found);
    Ok(Json(found))
}

#[derive(Deserialize)]
struct Free {
    #[serde(default)]
    q: String,
}

/// Full songs only: for a search, or what's popular.
async fn free(State(s): App, headers: HeaderMap, Query(ask): Query<Free>) -> Reply<List> {
    s.admit(&headers)?;
    let q = ask.q.trim().to_lowercase();
    if q.chars().count() > 150 {
        return Err(Failure::Invalid);
    }
    let name = format!("free/{q}");
    if let Some(list) = s.lists.get(&name) {
        return Ok(Json(list));
    }
    let list = List { songs: s.music.free(&q).await?, ..Default::default() };
    s.lists.put(name, &list);
    Ok(Json(list))
}

#[derive(Deserialize)]
struct Genre {
    genre: String,
}

async fn mix(State(s): App, headers: HeaderMap, Query(ask): Query<Genre>) -> Reply<List> {
    s.admit(&headers)?;
    let genre = ask.genre.trim();
    if genre.is_empty() || genre.chars().count() > 40 {
        return Err(Failure::Invalid);
    }
    let name = format!("mix/{genre}");
    if let Some(list) = s.lists.get(&name) {
        return Ok(Json(list));
    }
    let list = s.music.mix(genre).await?;
    s.lists.put(name, &list);
    Ok(Json(list))
}

#[derive(Deserialize)]
struct Which {
    kind: String,
    #[serde(default)]
    id: u64,
}

async fn list(State(s): App, headers: HeaderMap, Query(ask): Query<Which>) -> Reply<List> {
    s.admit(&headers)?;
    if !["artist", "album", "playlist", "chart"].contains(&ask.kind.as_str()) {
        return Err(Failure::Invalid);
    }
    let name = format!("{}/{}", ask.kind, ask.id);
    if let Some(list) = s.lists.get(&name) {
        return Ok(Json(list));
    }
    let list = s.catalog.list(&ask.kind, ask.id).await?;
    s.lists.put(name, &list);
    Ok(Json(list))
}

#[derive(Deserialize)]
struct Wanted {
    #[serde(default)]
    key: String,
    title: String,
    artist: String,
    seconds: f32,
}

async fn stream(State(s): App, headers: HeaderMap, Query(ask): Query<Wanted>) -> Reply<Stream> {
    s.admit(&headers)?;
    let want = Song {
        key: ask.key,
        title: ask.title,
        artist: ask.artist,
        seconds: ask.seconds,
        ..Default::default()
    };
    Ok(Json(s.music.stream(&want).await?))
}

/// Only asked for songs that can't be streamed anywhere else.
async fn videos(State(s): App, headers: HeaderMap, Query(ask): Query<Wanted>) -> Reply<Videos> {
    s.admit(&headers)?;
    let want = Song {
        title: ask.title,
        artist: ask.artist,
        seconds: ask.seconds,
        ..Default::default()
    };
    if want.title.trim().is_empty() || want.title.chars().count() > 300 || want.artist.chars().count() > 300 {
        return Err(Failure::Invalid);
    }
    Ok(Json(Videos { ids: s.youtube.find(&want).await? }))
}

async fn words(State(s): App, headers: HeaderMap, Query(ask): Query<Wanted>) -> Reply<Words> {
    s.admit(&headers)?;
    let (title, artist) = (ask.title.trim(), ask.artist.trim());
    if title.is_empty() || title.chars().count() > 300 || artist.chars().count() > 300 || !ask.seconds.is_finite() {
        return Err(Failure::Invalid);
    }
    let name = format!("{title}\n{artist}\n{:.0}", ask.seconds);
    if let Some(text) = s.lyrics.get(&name) {
        return Ok(Json(Words { text }));
    }
    let text = lyrics::find(&s.http, title, artist, ask.seconds).await?;
    s.lyrics.put(name, &text);
    Ok(Json(Words { text }))
}

#[derive(Deserialize)]
struct Art {
    id: String,
}

async fn artwork(State(s): App, headers: HeaderMap, Query(ask): Query<Art>) -> Reply<Vec<String>> {
    s.admit(&headers)?;
    Ok(Json(s.music.artwork(&ask.id).await?))
}

async fn newest(State(s): App, headers: HeaderMap) -> Reply<Update> {
    s.admit(&headers)?;
    Ok(Json(update::check(&s.http).await?))
}

fn key_state(s: &Server, service: &str) -> Reply<Key> {
    let set = match service {
        "jamendo" => s.music.has_key(),
        "youtube" => s.youtube.has_key(),
        _ => return Err(Failure::Invalid),
    };
    Ok(Json(Key { key: String::new(), set }))
}

async fn get_key(State(s): App, headers: HeaderMap, Path(service): Path<String>) -> Reply<Key> {
    s.admit(&headers)?;
    key_state(&s, &service)
}

async fn put_key(
    State(s): App,
    headers: HeaderMap,
    Path(service): Path<String>,
    Json(new): Json<Key>,
) -> Reply<Key> {
    s.admit(&headers)?;
    if new.key.len() > 200 {
        return Err(Failure::Invalid);
    }
    match service.as_str() {
        "jamendo" => s.music.set_key(&new.key).await?,
        "youtube" => s.youtube.set_key(&new.key).await?,
        _ => return Err(Failure::Invalid),
    }
    key_state(&s, &service)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let address: SocketAddr = std::env::var("DIVER_PROXY_ADDRESS")
        .unwrap_or_else(|_| "127.0.0.1:0".into())
        .parse()?;
    if !address.ip().is_loopback() {
        return Err("this version only runs on 127.0.0.1, because it has no TLS yet".into());
    }
    let http = reqwest::Client::builder()
        .user_agent("Diver/0.1")
        .timeout(Duration::from_secs(12))
        .build()?;
    let server = Arc::new(Server {
        http: http.clone(),
        lyrics: Cache::new(),
        catalog: Catalog::new(http.clone()),
        music: Music::new(http.clone()),
        youtube: YouTube::new(http),
        searches: Cache::new(),
        lists: Cache::new(),
        recent: Mutex::default(),
    });
    let routes = Router::new()
        .route("/v1/search", get(search))
        .route("/v1/list", get(list))
        .route("/v1/popular", get(popular))
        .route("/v1/mix", get(mix))
        .route("/v1/stream", get(stream))
        .route("/v1/free", get(free))
        .route("/v1/artwork", get(artwork))
        .route("/v1/videos", get(videos))
        .route("/v1/lyrics", get(words))
        .route("/v1/update", get(newest))
        .route("/v1/key/{service}", get(get_key).put(put_key))
        .with_state(server);
    let listener = tokio::net::TcpListener::bind(address).await?;
    // The app that started the proxy reads this line to find it.
    println!("http://{}", listener.local_addr()?);
    if std::env::var_os("DIVER_CHILD").is_some() {
        // The app holds the other end of standard input. When the app closes
        // for any reason, reading ends and so does the proxy.
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            std::process::exit(0);
        });
    }
    axum::serve(listener, routes).await?;
    Ok(())
}