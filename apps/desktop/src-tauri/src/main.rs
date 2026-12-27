//! Diver's desktop app.
#![cfg_attr(
    any(not(debug_assertions), feature = "custom-protocol"),
    windows_subsystem = "windows"
)]

mod commands;
mod online;
mod state;
mod system;

use state::App;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use diver_storage::{Db, bring_over};

fn setup(handle: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    // The override lets tests run without touching the user's own library.
    let dir = match std::env::var_os("DIVER_DATA_DIR") {
        Some(d) => PathBuf::from(d),
        None => handle.path().app_data_dir()?,
    };
    let file = dir.join("library.sqlite");
    // The app was called Waveform before.
    let old = dir.with_file_name("app.waveform.player").join("library.sqlite");
    let (db, problem) = match bring_over(&old, &file).and_then(|()| Db::open(&file)) {
        Ok(db) => (db, None),
        Err(e) => (
            Db::temporary()?,
            Some(format!(
                "Your library couldn't be opened, so changes won't be saved this time: {e}."
            )),
        ),
    };
    handle.manage(App::new(handle.clone(), db, problem)?);
    let app = handle.state::<App>();
    if let Some(window) = handle.get_webview_window("main")
        && let Ok(controls) = system::media_controls(&window, handle.clone())
    {
        app.set_controls(controls);
    }
    app.start_scan();
    let ticker = handle.clone();
    std::thread::Builder::new()
        .name("ticker".into())
        .spawn(move || {
            while let Some(app) = ticker.try_state::<App>() {
                std::thread::sleep(app.tick());
            }
        })?;
    Ok(())
}

fn main() -> Result<(), tauri::Error> {
    let mut builder = tauri::Builder::default();
    // Tests use their own data folder and may run next to the real app.
    if std::env::var_os("DIVER_DATA_DIR").is_none() {
        // Must come first, so a second copy exits before doing anything else.
        builder = builder.plugin(tauri_plugin_single_instance::init(|handle, _, _| {
            commands::focus(handle);
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .setup(|app| setup(app.handle()))
        .invoke_handler(tauri::generate_handler![
            commands::start,
            commands::library,
            commands::taste,
            commands::forget_taste,
            commands::play,
            commands::toggle,
            commands::skip,
            commands::seek,
            commands::set_modes,
            commands::queue_add,
            commands::queue_remove,
            commands::queue_jump,
            commands::queue_clear,
            commands::queue_move,
            commands::listening,
            commands::backup,
            commands::pick_picture,
            commands::clear_picture,
            commands::picture,
            commands::restore,
            commands::set_prefs,
            commands::cover,
            commands::lyrics,
            commands::outline,
            commands::add_folder,
            commands::remove_folder,
            commands::rescan,
            commands::create_playlist,
            commands::rename_playlist,
            commands::delete_playlist,
            commands::playlist_add,
            commands::playlist_remove,
            commands::export_playlist,
            commands::import_pick,
            commands::import_save,
            commands::mini,
            online::search,
            online::listing,
            online::popular,
            online::mix,
            online::has_key,
            online::set_key,
            online::free,
            online::open_source,
            online::update,
            online::open_releases,
            online::show_video,
            online::video_report,
            online::like,
        ])
        .run(tauri::generate_context!())
}