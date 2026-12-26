use crate::{platform, store::Store, windows};
use anyhow::Result;
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const HIDE_DELAY: Duration = Duration::from_millis(600);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(110);

#[derive(Default)]
struct Presence {
    shelf: Option<String>,
    edge_inside: bool,
    shelf_inside: bool,
    watching: u64,
    armed: bool,
    outside_since: Option<Instant>,
}

impl Presence {
    fn activate(&mut self, label: &str) -> Option<String> {
        self.watching = self.watching.wrapping_add(1);
        self.armed = self.edge_inside;
        self.shelf_inside = false;
        self.outside_since = None;
        self.shelf
            .replace(label.into())
            .filter(|previous| previous != label)
    }

    fn sample(&mut self, over_window: bool, now: Instant) -> bool {
        if over_window {
            self.armed = true;
            self.outside_since = None;
            false
        } else if self.armed {
            now.duration_since(*self.outside_since.get_or_insert(now)) >= HIDE_DELAY
        } else {
            false
        }
    }
}

#[derive(Default)]
pub struct Dock(Mutex<Presence>);

fn presence(dock: &Dock) -> Result<MutexGuard<'_, Presence>> {
    dock.0
        .lock()
        .map_err(|_| anyhow::anyhow!("Edge dock is unavailable."))
}

pub fn opened(app: &AppHandle, label: &str, was_visible: bool) -> Result<()> {
    let dock = app.state::<Dock>();
    let (previous, token) = {
        let mut state = presence(&dock)?;
        if was_visible && state.shelf.as_deref() == Some(label) {
            return Ok(());
        }
        let previous = state.activate(label);
        (previous, state.watching)
    };
    if let Some(window) = previous.and_then(|label| app.get_webview_window(&label)) {
        window.hide()?;
    }
    app.emit_to(label, "dock-revealed", ())?;
    watch(app, token);
    Ok(())
}

pub fn reset(app: &AppHandle) -> Result<()> {
    let dock = app.state::<Dock>();
    let mut state = presence(&dock)?;
    *state = Presence {
        watching: state.watching.wrapping_add(1),
        ..Presence::default()
    };
    Ok(())
}

pub fn hover(app: &AppHandle, label: &str, inside: bool) -> Result<()> {
    if !app.state::<Store>().settings()?.dock_on_edge {
        return Ok(());
    }
    let dock = app.state::<Dock>();
    let show = {
        let mut state = presence(&dock)?;
        if label == "drop-target" {
            let show = inside && !state.edge_inside;
            state.edge_inside = inside;
            show
        } else {
            if state.shelf.as_deref() == Some(label) {
                state.shelf_inside = inside;
            }
            false
        }
    };
    if show {
        let id = windows::destination(app, label)?;
        windows::show_shelf(app, &id, false)?;
    }
    Ok(())
}

pub fn deposited(app: &AppHandle, label: &str) -> Result<()> {
    let dock = app.state::<Dock>();
    let mut state = presence(&dock)?;
    if state.shelf.as_deref() == Some(label) {
        state.armed = true;
    }
    Ok(())
}

// Some webviews omit the final pointer-leave event when a native drag ends or
// the pointer moves directly to another app. Sample only while a shelf is visible.
fn watch(app: &AppHandle, token: u64) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(SAMPLE_INTERVAL).await;
        let main = handle.clone();
        let _ = handle.run_on_main_thread(move || match tick(&main, token) {
            Ok(true) => watch(&main, token),
            other => windows::report(other),
        });
    });
}

fn tick(app: &AppHandle, token: u64) -> Result<bool> {
    let dock = app.state::<Dock>();
    let label = {
        let state = presence(&dock)?;
        if state.watching != token {
            return Ok(false);
        }
        state.shelf.clone()
    };
    let Some(window) = label.and_then(|label| app.get_webview_window(&label)) else {
        return Ok(false);
    };
    if !window.is_visible()? {
        reset(app)?;
        return Ok(false);
    }
    let over_shelf = platform::pointer_over(&window);
    let over_tab = app
        .get_webview_window("drop-target")
        .and_then(|tab| platform::pointer_over(&tab));
    let hide = {
        let mut state = presence(&dock)?;
        if state.watching != token {
            return Ok(false);
        }
        let inside =
            over_shelf.unwrap_or(state.shelf_inside) || over_tab.unwrap_or(state.edge_inside);
        let hide = state.sample(inside, Instant::now());
        if hide {
            state.edge_inside = false;
            state.shelf_inside = false;
            state.shelf = None;
        }
        hide
    };
    if hide {
        window.hide()?;
    }
    Ok(!hide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_the_gap_cancels_a_pending_hide() {
        let mut dock = Presence::default();
        dock.activate("shelf-a");
        let start = Instant::now();
        assert!(!dock.sample(true, start));
        assert!(!dock.sample(false, start + Duration::from_millis(200)));
        assert!(!dock.sample(true, start + Duration::from_millis(400)));
        assert!(!dock.sample(false, start + Duration::from_millis(600)));
        assert!(!dock.sample(false, start + Duration::from_millis(1100)));
        assert!(dock.sample(false, start + Duration::from_millis(1200)));
    }

    #[test]
    fn a_shortcut_can_open_the_shelf_without_the_pointer() {
        let mut dock = Presence::default();
        dock.activate("shelf-a");
        let start = Instant::now();
        assert!(!dock.sample(false, start));
        assert!(!dock.sample(false, start + Duration::from_secs(5)));
        dock.armed = true;
        assert!(!dock.sample(false, start + Duration::from_secs(6)));
        assert!(dock.sample(false, start + Duration::from_secs(7)));
        let previous_token = dock.watching;
        assert_eq!(dock.activate("shelf-b").as_deref(), Some("shelf-a"));
        assert_ne!(dock.watching, previous_token);
    }
}
