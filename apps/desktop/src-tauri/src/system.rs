//! Connections to the rest of the system: media keys and Discord status.

use crate::state::App;
use discord_rich_presence::activity::{Activity, ActivityType, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig, SeekDirection,
};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, WebviewWindow};
use diver_core::library::Track;

/// What the system's media controls show.
pub struct Shown {
    pub track: Option<Track>,
    pub playing: bool,
    pub position: f32,
}

/// Registers with Windows' media controls, which also handles media keys.
/// Windows can call back while it is being updated, so keys and updates each
/// get their own thread and never wait for one another.
pub fn media_controls(window: &WebviewWindow, handle: AppHandle) -> Result<Sender<Shown>, String> {
    #[cfg(windows)]
    let hwnd = Some(window.hwnd().map_err(|e| e.to_string())?.0);
    #[cfg(not(windows))]
    let hwnd = {
        let _ = window;
        None
    };
    let mut controls = MediaControls::new(PlatformConfig {
        display_name: "Diver",
        dbus_name: "diver",
        hwnd,
    })
    .map_err(|e| e.to_string())?;
    let (pressed, keys) = mpsc::channel::<MediaControlEvent>();
    controls
        .attach(move |event| {
            let _ = pressed.send(event);
        })
        .map_err(|e| e.to_string())?;
    std::thread::spawn(move || {
        while let Ok(event) = keys.recv() {
            let Some(app) = handle.try_state::<App>() else {
                return;
            };
            let step = |by: f64| app.seek((f64::from(app.position()) + by).max(0.0));
            match event {
                MediaControlEvent::Play => app.set_playing(true),
                MediaControlEvent::Pause | MediaControlEvent::Stop => app.set_playing(false),
                MediaControlEvent::Toggle => app.toggle(),
                MediaControlEvent::Next => app.skip(true),
                MediaControlEvent::Previous => app.skip(false),
                MediaControlEvent::Seek(SeekDirection::Forward) => step(10.0),
                MediaControlEvent::Seek(SeekDirection::Backward) => step(-10.0),
                MediaControlEvent::SetPosition(p) => app.seek(p.0.as_secs_f64()),
                _ => {}
            }
        }
    });
    let (tx, updates) = mpsc::channel::<Shown>();
    std::thread::spawn(move || {
        while let Ok(mut now) = updates.recv() {
            while let Ok(newer) = updates.try_recv() {
                now = newer;
            }
            show_in_controls(&mut controls, now.track.as_ref(), now.playing, now.position);
        }
    });
    Ok(tx)
}

fn show_in_controls(
    controls: &mut MediaControls,
    track: Option<&Track>,
    playing: bool,
    pos: f32,
) {
    let progress = Some(MediaPosition(Duration::from_secs_f32(pos.max(0.0))));
    let Some(t) = track else {
        let _ = controls.set_playback(MediaPlayback::Stopped);
        return;
    };
    let _ = controls.set_metadata(MediaMetadata {
        title: Some(&t.title),
        artist: Some(&t.artist),
        album: Some(&t.album),
        cover_url: None,
        duration: Some(Duration::from_secs_f32(t.seconds.max(0.0))),
    });
    let _ = controls.set_playback(if playing {
        MediaPlayback::Playing { progress }
    } else {
        MediaPlayback::Paused { progress }
    });
}

pub struct Status {
    pub app_id: String,
    /// Title, artist, position and length. `None` clears the status.
    pub song: Option<(String, String, f32, f32)>,
}

/// Runs Discord on its own thread, since connecting can block.
pub fn discord() -> Sender<Status> {
    let (tx, rx) = mpsc::channel::<Status>();
    std::thread::spawn(move || {
        let mut client: Option<DiscordIpcClient> = None;
        while let Ok(mut status) = rx.recv() {
            // Wait briefly and use only the newest update when skipping quickly.
            std::thread::sleep(Duration::from_millis(700));
            while let Ok(newer) = rx.try_recv() {
                status = newer;
            }
            if client.as_ref().is_some_and(|c| c.get_client_id() != status.app_id)
                && let Some(mut old) = client.take()
            {
                let _ = old.close();
            }
            if status.app_id.is_empty() {
                continue;
            }
            // One retry covers Discord having been restarted.
            for _ in 0..2 {
                if client.is_none() {
                    let mut c = DiscordIpcClient::new(&status.app_id);
                    client = c.connect().is_ok().then_some(c);
                }
                let Some(c) = client.as_mut() else { break };
                if update(c, &status).is_ok() {
                    break;
                }
                client = None;
            }
        }
        if let Some(mut c) = client {
            let _ = c.close();
        }
    });
    tx
}

fn update(
    client: &mut DiscordIpcClient,
    status: &Status,
) -> Result<(), discord_rich_presence::error::Error> {
    let Some((title, artist, pos, length)) = &status.song else {
        client.clear_activity()?;
        return Ok(());
    };
    // Discord rejects text shorter than 2 or longer than 128 characters.
    let fit = |s: &str| {
        let s: String = s.chars().take(120).collect();
        if s.chars().count() < 2 { format!("{s}  ") } else { s }
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let start = now - (pos * 1000.0) as i64;
    let mut times = Timestamps::new().start(start);
    if *length > 0.0 {
        times = times.end(start + (length * 1000.0) as i64);
    }
    let mut activity = Activity::new()
        .activity_type(ActivityType::Listening)
        .details(fit(title))
        .timestamps(times);
    if !artist.is_empty() {
        activity = activity.state(fit(artist));
    }
    client.set_activity(activity)?;
    Ok(())
}
