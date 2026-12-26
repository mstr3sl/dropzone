#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod dock;
mod gesture;
mod ingest;
mod platform;
mod store;
mod windows;
#[cfg(target_os = "windows")]
mod windows_native;

use anyhow::Result;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Default)]
struct PreferencesLock(Mutex<()>);

fn initialize(app: &AppHandle) -> Result<()> {
    let store = store::Store::open(&app.path().app_data_dir()?)?;
    let settings = store.settings()?;
    store.expire(settings.cleanup_days)?;
    if store.shelves()?.is_empty() {
        store.create_shelf()?;
    }
    let shelf_ids: Vec<String> = store.shelves()?.into_iter().map(|shelf| shelf.id).collect();
    app.manage(store);
    app.manage(ingest::ClipboardState::default());
    app.manage(windows::ActiveShelf::default());
    app.manage(dock::Dock::default());
    app.manage(PreferencesLock::default());
    windows::menu(app)?;
    windows::drop_target(app, &settings)?;
    #[cfg(target_os = "macos")]
    gesture::macos::configure(app, settings.shake)?;
    if !settings.dock_on_edge && !std::env::args().any(|arg| arg == "--background") {
        windows::show_shelf(app, &shelf_ids[0], true)?;
    }
    let main = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = main.global_shortcut().register(settings.shortcut.as_str()) {
            let message = format!("The global shortcut could not be registered: {error}");
            eprintln!("Dropzone: {message}");
            let _ = main.emit("app-error", message);
            commands::record_shortcut_error(&main, true);
        }
    });
    Ok(())
}

fn main() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            windows::report(windows::toggle(app))
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--background"])
                .build(),
        )
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _, event| {
                    if event.state == ShortcutState::Pressed {
                        let handle = app.clone();
                        let _ = app
                            .run_on_main_thread(move || windows::report(windows::toggle(&handle)));
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            app.manage(commands::ShortcutStatus::default());
            initialize(app.handle())?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::get_items,
            commands::get_settings,
            commands::save_settings,
            commands::new_shelf,
            commands::show_shelf,
            commands::open_settings,
            commands::rename_shelf,
            commands::delete_shelf,
            commands::hide_window,
            commands::resize_shelf,
            commands::dock_hover,
            commands::show_active,
            commands::remove_items,
            commands::paste,
            commands::drop_text,
            commands::drop_image,
            commands::thumbnail,
            commands::item_action,
            commands::begin_drag,
            commands::storage,
            commands::reclaim_storage,
        ])
        .build(tauri::generate_context!());
    match result {
        Ok(app) => app.run(|_app, event| {
            if let tauri::RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
            }
        }),
        Err(error) => {
            eprintln!("Dropzone could not start: {error}");
            std::process::exit(1);
        }
    }
}
