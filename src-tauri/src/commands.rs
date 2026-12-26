use crate::{
    ingest::{self, ClipboardState, DropPayload},
    platform,
    store::{Item, Settings, Shelf, Store},
    windows, PreferencesLock, Shortcut,
};
use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, WebviewWindow};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_global_shortcut::GlobalShortcutExt as _;
use tauri_plugin_opener::OpenerExt as _;

type Ipc<T = ()> = Result<T, String>;
fn message(error: impl std::fmt::Display) -> String {
    format!("{error:#}")
}

async fn worker<T: Send + 'static>(job: impl FnOnce() -> Result<T> + Send + 'static) -> Ipc<T> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(message)?
        .map_err(message)
}
async fn main_thread<T: Send + 'static>(
    app: &AppHandle,
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Ipc<T> {
    let (send, receive) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = send.send(job());
    })
    .map_err(message)?;
    worker(move || receive.recv()?).await
}
fn shelf_from(window: &WebviewWindow) -> Ipc<String> {
    window
        .label()
        .strip_prefix("shelf-")
        .map(str::to_owned)
        .ok_or_else(|| "Open a shelf first.".into())
}
fn changed(app: &AppHandle, shelf: &str) -> Result<()> {
    Ok(app.emit("shelves-changed", shelf)?)
}

#[derive(Default)]
pub struct ShortcutStatus(AtomicBool);
pub fn record_shortcut_error(app: &AppHandle, failed: bool) {
    app.state::<ShortcutStatus>()
        .0
        .store(failed, Ordering::Relaxed);
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    shelves: Vec<Shelf>,
    settings: Settings,
    platform: &'static str,
    shortcut_unavailable: bool,
}
#[tauri::command]
pub async fn bootstrap(app: AppHandle) -> Ipc<Bootstrap> {
    worker(move || {
        let store = app.state::<Store>();
        Ok(Bootstrap {
            shelves: store.shelves()?,
            settings: store.settings()?,
            platform: std::env::consts::OS,
            shortcut_unavailable: app.state::<ShortcutStatus>().0.load(Ordering::Relaxed),
        })
    })
    .await
}
#[tauri::command]
pub async fn get_items(app: AppHandle, window: WebviewWindow) -> Ipc<Vec<Item>> {
    let shelf = shelf_from(&window)?;
    worker(move || app.state::<Store>().items(&shelf)).await
}
#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Ipc<Settings> {
    worker(move || {
        let mut settings = app.state::<Store>().settings()?;
        settings.startup = app.autolaunch().is_enabled().unwrap_or(settings.startup);
        Ok(settings)
    })
    .await
}

fn write_preferences(app: &AppHandle, settings: &Settings) -> Result<()> {
    let guard = app.state::<PreferencesLock>();
    let _lock = guard
        .0
        .lock()
        .map_err(|_| anyhow::anyhow!("Settings are unavailable."))?;
    settings.validate()?;
    let store = app.state::<Store>();
    let previous = store.settings()?;
    let old_hotkey: Shortcut = previous
        .shortcut
        .parse()
        .context("Invalid previous shortcut.")?;
    let hotkey: Shortcut = settings
        .shortcut
        .parse()
        .context("Enter a shortcut such as CommandOrControl+Shift+Space.")?;
    if hotkey.mods.is_empty() {
        bail!("Include a modifier such as Shift, Control, Alt or Super.");
    }
    let shortcuts = app.global_shortcut();
    let register = !shortcuts.is_registered(hotkey);
    if register {
        shortcuts
            .register(hotkey)
            .context("That shortcut is unavailable.")?;
    }
    let startup = app.autolaunch();
    let old_startup = startup.is_enabled().unwrap_or(previous.startup);
    let update = (|| {
        if old_startup != settings.startup {
            if settings.startup {
                startup.enable()?;
            } else {
                startup.disable()?;
            }
        }
        store.save_settings(settings)?;
        Ok(())
    })();
    if update.is_err() {
        if register {
            let _ = shortcuts.unregister(hotkey);
        }
        if old_startup != settings.startup {
            let _ = if old_startup {
                startup.enable()
            } else {
                startup.disable()
            };
        }
        return update;
    }
    if old_hotkey != hotkey && shortcuts.is_registered(old_hotkey) {
        shortcuts.unregister(old_hotkey)?;
    }
    record_shortcut_error(app, false);
    Ok(())
}
#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Ipc {
    let source = app.clone();
    let prefs = settings.clone();
    worker(move || write_preferences(&source, &prefs)).await?;
    let ui = app.clone();
    main_thread(&app, move || windows::apply(&ui, &settings)).await
}

#[tauri::command]
pub async fn new_shelf(app: AppHandle) -> Ipc {
    let ui = app.clone();
    main_thread(&app, move || windows::new_shelf(&ui)).await
}
#[tauri::command]
pub async fn show_shelf(app: AppHandle, id: String) -> Ipc {
    let ui = app.clone();
    main_thread(&app, move || windows::show_shelf(&ui, &id, true)).await
}
#[tauri::command]
pub async fn open_settings(app: AppHandle) -> Ipc {
    let ui = app.clone();
    main_thread(&app, move || windows::settings(&ui)).await
}
#[tauri::command]
pub async fn rename_shelf(app: AppHandle, window: WebviewWindow, name: String) -> Ipc {
    let shelf = shelf_from(&window)?;
    let source = app.clone();
    worker(move || {
        source.state::<Store>().rename(&shelf, &name)?;
        window.set_title(name.trim())?;
        changed(&source, &shelf)
    })
    .await?;
    let ui = app.clone();
    main_thread(&app, move || windows::menu(&ui)).await
}
#[tauri::command]
pub async fn delete_shelf(app: AppHandle, window: WebviewWindow) -> Ipc {
    let shelf = shelf_from(&window)?;
    let source = app.clone();
    worker(move || {
        source.state::<Store>().delete_shelf(&shelf)?;
        changed(&source, &shelf)
    })
    .await?;
    let ui = app.clone();
    main_thread(&app, move || {
        window.destroy()?;
        windows::menu(&ui)
    })
    .await
}
#[tauri::command]
pub async fn hide_window(window: WebviewWindow) -> Ipc {
    window.hide().map_err(message)
}
#[tauri::command]
pub async fn dock_hover(app: AppHandle, window: WebviewWindow, inside: bool) -> Ipc {
    let ui = app.clone();
    let label = window.label().to_owned();
    main_thread(&app, move || crate::dock::hover(&ui, &label, inside)).await
}

#[tauri::command]
pub async fn show_active(app: AppHandle) -> Ipc {
    let ui = app.clone();
    main_thread(&app, move || {
        let id = windows::active_shelf(&ui)?;
        windows::show_shelf(&ui, &id, true)
    })
    .await
}

#[tauri::command]
pub async fn resize_shelf(app: AppHandle, window: WebviewWindow, height: u32) -> Ipc {
    shelf_from(&window)?;
    worker(move || {
        let width = app.state::<Store>().settings()?.width;
        Ok(window.set_size(LogicalSize::new(
            f64::from(width),
            f64::from(height.clamp(52, 650)),
        ))?)
    })
    .await
}
#[tauri::command]
pub async fn remove_items(app: AppHandle, window: WebviewWindow, ids: Vec<String>) -> Ipc {
    let shelf = shelf_from(&window)?;
    worker(move || {
        let store = app.state::<Store>();
        store.remove(&shelf, &ids)?;
        changed(&app, &shelf)?;
        if store.settings()?.hide_empty && store.items(&shelf)?.is_empty() {
            window.hide()?;
        }
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn paste(app: AppHandle, window: WebviewWindow) -> Ipc<usize> {
    let label = window.label().to_owned();
    worker(move || {
        let shelf = windows::destination(&app, &label)?;
        let store = app.state::<Store>();
        let count = app
            .state::<ClipboardState>()
            .with_clipboard(|clipboard| ingest::clipboard_import(&store, &shelf, clipboard))?;
        changed(&app, &shelf)?;
        crate::dock::deposited(&app, &label, false)?;
        Ok(count)
    })
    .await
}
#[tauri::command]
pub async fn drop_text(app: AppHandle, window: WebviewWindow, text: String) -> Ipc {
    let label = window.label().to_owned();
    if text.len() > crate::store::TEXT_LIMIT {
        return Err("Use text under 1 MiB.".into());
    }
    ingest::accept(app, label, DropPayload::Text(text));
    Ok(())
}
#[tauri::command]
pub async fn drop_image(app: AppHandle, window: WebviewWindow, data: String) -> Ipc {
    let label = window.label().to_owned();
    if data.len() > (ingest::IMAGE_FILE_LIMIT as usize).div_ceil(3) * 4 {
        return Err("Dropped image exceeds 40 MiB.".into());
    }
    let bytes = worker(move || Ok(STANDARD.decode(data)?)).await?;
    ingest::accept(app, label, DropPayload::Image(bytes));
    Ok(())
}
#[tauri::command]
pub async fn thumbnail(app: AppHandle, id: String, large: bool) -> Ipc<Option<String>> {
    worker(move || ingest::thumbnail(app.state::<Store>().inner(), &id, large)).await
}

#[tauri::command]
pub async fn item_action(app: AppHandle, window: WebviewWindow, id: String, action: String) -> Ipc {
    let source = app.clone();
    let share = action == "share";
    let (item, path) = worker(move || {
        let store = source.state::<Store>();
        let item = store.item(&id)?;
        let path = item.path().map(platform::checked_path).transpose()?;
        match action.as_str() {
            "open" if item.kind == "url" => {
                source.opener().open_url(item.value.trim(), None::<&str>)?
            }
            "open" if item.kind == "text" => {
                let file = store.export_text(&item)?;
                source
                    .opener()
                    .open_path(file.to_string_lossy(), None::<&str>)?;
            }
            "open" => source.opener().open_path(&item.value, None::<&str>)?,
            "reveal" => source.opener().reveal_item_in_dir(
                path.as_ref()
                    .context("This item has no original location.")?,
            )?,
            "copy" => source
                .state::<ClipboardState>()
                .with_clipboard(|clipboard| {
                    if let Some(path) = &path {
                        clipboard.set().file_list(&[path])?;
                    } else {
                        clipboard.set_text(item.value.clone())?;
                    }
                    Ok(())
                })?,
            "share" => {}
            _ => bail!("Unknown item action."),
        }
        Ok((item, path))
    })
    .await?;
    if share {
        main_thread(&app, move || {
            platform::share(&window, &item, path.as_deref())
        })
        .await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn begin_drag(app: AppHandle, window: WebviewWindow, ids: Vec<String>) -> Ipc {
    if ids.is_empty() || ids.len() > 1024 {
        return Err("Drag between 1 and 1024 items.".into());
    }
    let source = app.clone();
    let paths = worker(move || {
        let store = source.state::<Store>();
        ids.iter()
            .map(|id| {
                let item = store.item(id)?;
                if let Some(path) = item.path() {
                    platform::checked_path(path)
                } else {
                    store.export_text(&item)
                }
            })
            .collect::<Result<Vec<PathBuf>>>()
    })
    .await?;
    main_thread(&app, move || platform::start_drag(&window, paths)).await
}
#[tauri::command]
pub async fn storage(app: AppHandle) -> Ipc<u64> {
    worker(move || app.state::<Store>().storage_bytes()).await
}
#[tauri::command]
pub async fn reclaim_storage(app: AppHandle) -> Ipc<usize> {
    worker(move || app.state::<Store>().reclaim()).await
}
