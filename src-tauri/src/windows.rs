use crate::{
    ingest::{self, DropPayload},
    platform,
    store::{Settings, Shelf, Store},
};
use anyhow::{bail, Context, Result};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, DragDropEvent, Emitter, LogicalSize, Manager, Monitor, PhysicalPosition, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

#[derive(Default)]
pub struct ActiveShelf(Mutex<Option<String>>);
pub fn report<T>(result: Result<T>) {
    if let Err(error) = result {
        eprintln!("Dropzone: {error:#}");
    }
}
fn set_active(app: &AppHandle, id: &str) {
    if let Ok(mut selected) = app.state::<ActiveShelf>().0.lock() {
        *selected = Some(id.into());
    }
}
pub fn destination(app: &AppHandle, label: &str) -> Result<String> {
    if let Some(id) = label.strip_prefix("shelf-") {
        return Ok(id.into());
    }
    if label != "drop-target" {
        bail!("Drop onto a shelf.");
    }
    let shelves = app.state::<Store>().shelves()?;
    let active = app
        .state::<ActiveShelf>()
        .0
        .lock()
        .ok()
        .and_then(|id| id.clone());
    if let Some(shelf) = shelves
        .iter()
        .find(|shelf| Some(&shelf.id) == active.as_ref())
        .or_else(|| shelves.first())
    {
        return Ok(shelf.id.clone());
    }
    Ok(app.state::<Store>().create_shelf()?.id)
}
pub fn active_shelf(app: &AppHandle) -> Result<String> {
    destination(app, "drop-target")
}

fn monitor(app: &AppHandle) -> Option<Monitor> {
    app.cursor_position()
        .ok()
        .and_then(|pos| app.monitor_from_point(pos.x, pos.y).ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten())
}
fn place(
    window: &WebviewWindow,
    settings: &Settings,
    saved: Option<(i32, i32)>,
    target: bool,
) -> Result<()> {
    if let Some((x, y)) = saved {
        if let Some(screen) = window.monitor_from_point(f64::from(x) + 28.0, f64::from(y) + 26.0)? {
            let work = screen.work_area();
            let area_right = work.position.x.saturating_add(work.size.width as i32);
            let area_bottom = work.position.y.saturating_add(work.size.height as i32);
            let size = window.outer_size()?;
            return Ok(window.set_position(PhysicalPosition::new(
                x.clamp(
                    work.position.x,
                    (area_right - size.width as i32).max(work.position.x),
                ),
                y.clamp(
                    work.position.y,
                    (area_bottom - size.height as i32).max(work.position.y),
                ),
            ))?);
        }
    }
    if let Some(screen) = monitor(window.app_handle()) {
        let work = screen.work_area();
        let scale = screen.scale_factor();
        let width = (f64::from(if target { 58 } else { settings.width }) * scale).round() as i32;
        let margin = (18.0 * scale).round() as i32;
        let available = work.size.width as i32;
        let x = match settings.position.as_str() {
            "left" => margin,
            "center" if !target => (available - width) / 2,
            _ => available - width - margin,
        };
        let open_shelves = window
            .app_handle()
            .webview_windows()
            .into_iter()
            .filter(|(label, window)| {
                label.starts_with("shelf-") && window.is_visible().unwrap_or(false)
            })
            .count();
        let y = if target {
            (work.size.height as i32 - width) / 2
        } else {
            let step = (67.0 * scale).round() as i32;
            let room = (work.size.height as i32 - (315.0 * scale) as i32).max(0);
            let slots = (room / step).max(1) as usize;
            margin * 2 + (open_shelves % slots) as i32 * step
        };
        window.set_position(PhysicalPosition::new(
            work.position.x + x.max(0),
            work.position.y + y.max(0),
        ))?;
    }
    Ok(())
}

const DOCK_TAB_WIDTH: f64 = 29.0;
const DOCK_TAB_HEIGHT: f64 = 86.0;

fn place_docked(window: &WebviewWindow, settings: &Settings, tab: bool) -> Result<()> {
    let app = window.app_handle();
    let screen = if tab {
        monitor(app)
    } else {
        app.get_webview_window("drop-target")
            .and_then(|edge| edge.current_monitor().ok().flatten())
            .or_else(|| monitor(app))
    };
    let Some(screen) = screen else {
        return Ok(());
    };
    let work = screen.work_area();
    let scale = screen.scale_factor();
    let pixels = |logical: f64| (logical * scale).round() as i32;
    let left = settings.position == "left";
    let inset = if tab { 0 } else { pixels(DOCK_TAB_WIDTH + 5.0) };
    let width = pixels(if tab {
        DOCK_TAB_WIDTH
    } else {
        f64::from(settings.width)
    });
    let x = if left {
        inset
    } else {
        (work.size.width as i32 - inset - width).max(0)
    };
    let y = work.size.height as i32 / 2 - pixels(if tab { DOCK_TAB_HEIGHT / 2.0 } else { 67.0 });
    let max_y =
        (work.size.height as i32 - pixels(if tab { DOCK_TAB_HEIGHT } else { 530.0 })).max(0);
    window.set_position(PhysicalPosition::new(
        work.position.x + x,
        work.position.y + y.clamp(0, max_y),
    ))?;
    Ok(())
}

fn connect(window: &WebviewWindow, shelf: Option<Shelf>) -> Result<()> {
    let handle = window.app_handle().clone();
    let label = window.label().to_owned();
    #[cfg(target_os = "windows")]
    crate::windows_native::connect(window)?;
    window.on_window_event(move |event| match event {
        WindowEvent::DragDrop(DragDropEvent::Enter { .. }) => {
            let _ = handle.emit_to(&label, "native-hover", true);
            report(crate::dock::hover(&handle, &label, true));
        }
        WindowEvent::DragDrop(DragDropEvent::Leave) => {
            let _ = handle.emit_to(&label, "native-hover", false);
            report(crate::dock::hover(&handle, &label, false));
        }
        WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
            let _ = handle.emit_to(&label, "native-hover", false);
            #[cfg(target_os = "macos")]
            if paths.is_empty() {
                if let Some(payload) = platform::mac_drop() {
                    ingest::accept(handle.clone(), label.clone(), payload);
                }
                return;
            }
            #[cfg(target_os = "linux")]
            if let Some(link) = paths
                .first()
                .and_then(|p| p.to_str())
                .filter(|p| p.starts_with("https://") || p.starts_with("http://"))
            {
                ingest::accept(
                    handle.clone(),
                    label.clone(),
                    DropPayload::Text(link.to_owned()),
                );
                return;
            }
            if !paths.is_empty() {
                ingest::accept(
                    handle.clone(),
                    label.clone(),
                    DropPayload::Paths(paths.clone()),
                );
            }
        }
        WindowEvent::Focused(true) => {
            if let Some(shelf) = &shelf {
                set_active(&handle, &shelf.id);
            }
            let _ = handle.emit_to(&label, "refresh-shelf", ());
        }
        WindowEvent::Moved(pos) => {
            if let Some(shelf) = &shelf {
                let store = handle.state::<Store>();
                let result = store.settings().and_then(|settings| {
                    if !settings.dock_on_edge {
                        store.position(&shelf.id, pos.x, pos.y)?;
                    }
                    Ok(())
                });
                report(result);
            }
        }
        #[cfg(target_os = "windows")]
        WindowEvent::Destroyed => crate::windows_native::clear_share(&label),
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Some(window) = handle.get_webview_window(&label) {
                let _ = window.hide();
            }
        }
        _ => {}
    });
    Ok(())
}

pub fn show_shelf(app: &AppHandle, id: &str, focus: bool) -> Result<()> {
    let label = format!("shelf-{id}");
    let settings = app.state::<Store>().settings()?;
    let window = if let Some(window) = app.get_webview_window(&label) {
        window
    } else {
        let shelf = app
            .state::<Store>()
            .shelves()?
            .into_iter()
            .find(|shelf| shelf.id == id)
            .context("That shelf was removed.")?;
        let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::default())
            .title(&shelf.name)
            .visible(false)
            .focused(false)
            .decorations(false)
            .resizable(false)
            .transparent(true)
            .shadow(true)
            .skip_taskbar(true)
            .inner_size(f64::from(settings.width), 294.0)
            .always_on_top(settings.always_on_top || settings.dock_on_edge);
        #[cfg(target_os = "windows")]
        let builder = builder.disable_drag_drop_handler();
        let window = builder.build()?;
        if !settings.dock_on_edge {
            place(&window, &settings, shelf.position, false)?;
        }
        if let Err(error) = platform::glass(
            &window,
            settings.transparency && !(settings.dock_on_edge && settings.animate),
        ) {
            eprintln!("Dropzone glass: {error}");
        }
        connect(&window, Some(shelf))?;
        window
    };
    set_active(app, id);
    let was_visible = window.is_visible()?;
    if settings.dock_on_edge && !was_visible {
        place_docked(&window, &settings, false)?;
    }
    window.show()?;
    if settings.dock_on_edge {
        crate::dock::opened(app, &label, was_visible, settings.animate)?;
    }
    if focus {
        window.set_focus()?;
    }
    let _ = window.emit("refresh-shelf", ());
    Ok(())
}
pub fn toggle(app: &AppHandle) -> Result<()> {
    let shelf = active_shelf(app)?;
    if let Some(window) = app.get_webview_window(&format!("shelf-{shelf}")) {
        if window.is_visible()? && window.is_focused()? {
            return Ok(window.hide()?);
        }
    }
    show_shelf(app, &shelf, true)
}
pub fn new_shelf(app: &AppHandle) -> Result<()> {
    let shelf = app.state::<Store>().create_shelf()?;
    show_shelf(app, &shelf.id, true)?;
    app.emit("shelves-changed", &shelf.id)?;
    menu(app)
}
pub fn settings(app: &AppHandle) -> Result<()> {
    let window = if let Some(window) = app.get_webview_window("settings") {
        window
    } else {
        WebviewWindowBuilder::new(app, "settings", WebviewUrl::default())
            .title("Dropzone Settings")
            .inner_size(674.0, 516.0)
            .min_inner_size(570.0, 430.0)
            .center()
            .build()?
    };
    window.show()?;
    window.set_focus()?;
    Ok(())
}
pub fn drop_target(app: &AppHandle, settings: &Settings) -> Result<()> {
    let existing = app.get_webview_window("drop-target");
    if !settings.edge_target && !settings.dock_on_edge {
        if let Some(window) = existing {
            window.hide()?;
        }
        return Ok(());
    }
    let (width, height) = if settings.dock_on_edge {
        (DOCK_TAB_WIDTH, DOCK_TAB_HEIGHT)
    } else {
        (58.0, 58.0)
    };
    let window = if let Some(window) = existing {
        window.set_size(LogicalSize::new(width, height))?;
        window
    } else {
        let builder = WebviewWindowBuilder::new(app, "drop-target", WebviewUrl::default())
            .title("Dropzone Edge Tab")
            .visible(false)
            .focused(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .inner_size(width, height)
            .always_on_top(true)
            .skip_taskbar(true);
        #[cfg(target_os = "windows")]
        let builder = builder.disable_drag_drop_handler();
        let window = builder.build()?;
        connect(&window, None)?;
        #[cfg(target_os = "macos")]
        platform::edge_tracking::install(&window)?;
        window
    };
    if settings.dock_on_edge {
        place_docked(&window, settings, true)?;
    } else {
        place(&window, settings, None, true)?;
    }
    window.show()?;
    Ok(())
}
pub fn apply(app: &AppHandle, settings: &Settings) -> Result<()> {
    crate::dock::reset(app)?;
    drop_target(app, settings)?;
    for (label, window) in app.webview_windows() {
        if label.starts_with("shelf-") {
            let height = window
                .inner_size()?
                .to_logical::<f64>(window.scale_factor()?)
                .height;
            window.set_size(LogicalSize::new(f64::from(settings.width), height))?;
            window.set_always_on_top(settings.always_on_top || settings.dock_on_edge)?;
            let _ = platform::glass(
                &window,
                settings.transparency && !(settings.dock_on_edge && settings.animate),
            );
            if settings.dock_on_edge {
                window.hide()?;
            } else if settings.hide_empty {
                let id = label.trim_start_matches("shelf-");
                if app.state::<Store>().items(id)?.is_empty() {
                    window.hide()?;
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    crate::gesture::macos::configure(app, settings.shake)?;
    app.emit("preferences-changed", settings)?;
    Ok(())
}
pub fn menu(app: &AppHandle) -> Result<()> {
    let menu = Menu::new(app)?;
    let open = MenuItem::with_id(app, "open", "Show Shelf", true, None::<&str>)?;
    let new = MenuItem::with_id(app, "new", "New Shelf", true, None::<&str>)?;
    let preferences = MenuItem::with_id(app, "settings", "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Dropzone", true, None::<&str>)?;
    menu.append_items(&[
        &open,
        &new,
        &preferences,
        &PredefinedMenuItem::separator(app)?,
    ])?;
    for shelf in app.state::<Store>().shelves()? {
        menu.append(&MenuItem::with_id(
            app,
            format!("open:{}", shelf.id),
            shelf.name,
            true,
            None::<&str>,
        )?)?;
    }
    menu.append_items(&[&PredefinedMenuItem::separator(app)?, &quit])?;
    if let Some(tray) = app.tray_by_id("dropzone") {
        tray.set_menu(Some(menu))?;
    } else {
        let mut builder = TrayIconBuilder::with_id("dropzone")
            .tooltip("Dropzone")
            .menu(&menu)
            .show_menu_on_left_click(cfg!(target_os = "macos"))
            .on_menu_event(|app, event| {
                report(match event.id().as_ref() {
                    "open" => active_shelf(app).and_then(|id| show_shelf(app, &id, true)),
                    "new" => new_shelf(app),
                    "settings" => settings(app),
                    "quit" => {
                        app.exit(0);
                        Ok(())
                    }
                    id => id
                        .strip_prefix("open:")
                        .map_or(Ok(()), |id| show_shelf(app, id, true)),
                })
            })
            .on_tray_icon_event(|tray, event| {
                if !cfg!(target_os = "macos")
                    && matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        }
                    )
                {
                    report(toggle(tray.app_handle()));
                }
            });
        if let Some(icon) = app.default_window_icon() {
            builder = builder.icon(icon.clone());
        }
        builder.build(app)?;
    }
    Ok(())
}
