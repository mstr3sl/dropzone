use crate::{platform, store::Store, windows};
use anyhow::Result;
use std::{
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const HIDE_DELAY: Duration = Duration::from_millis(430);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(70);
// Keep the window alive through the webview's 205 ms closing transition.
const RETRACT_DELAY: Duration = Duration::from_millis(255);

#[derive(Debug, PartialEq)]
enum DockMotion {
    None,
    Reveal,
    Retract,
    Hide,
}

#[derive(Default)]
struct Presence {
    shelf: Option<String>,
    edge_inside: bool,
    shelf_inside: bool,
    watching: u64,
    armed: bool,
    outside_since: Option<Instant>,
    retract_since: Option<Instant>,
    animate: bool,
}

impl Presence {
    fn activate(&mut self, label: &str) -> Option<String> {
        self.watching = self.watching.wrapping_add(1);
        self.armed = self.edge_inside;
        self.shelf_inside = false;
        self.outside_since = None;
        self.retract_since = None;
        self.shelf
            .replace(label.into())
            .filter(|previous| previous != label)
    }

    fn motion(&mut self, over_window: bool, now: Instant) -> DockMotion {
        if over_window {
            self.armed = true;
            self.outside_since = None;
            return if self.retract_since.take().is_some() {
                DockMotion::Reveal
            } else {
                DockMotion::None
            };
        }
        if !self.armed || now.duration_since(*self.outside_since.get_or_insert(now)) < HIDE_DELAY {
            return DockMotion::None;
        }
        if !self.animate {
            return DockMotion::Hide;
        }
        match self.retract_since {
            Some(start) if now.duration_since(start) >= RETRACT_DELAY => DockMotion::Hide,
            Some(_) => DockMotion::None,
            None => {
                self.retract_since = Some(now);
                DockMotion::Retract
            }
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

pub fn opened(app: &AppHandle, label: &str, was_visible: bool, animate: bool) -> Result<()> {
    let dock = app.state::<Dock>();
    let (previous, token) = {
        let mut state = presence(&dock)?;
        if was_visible && state.shelf.as_deref() == Some(label) {
            return Ok(());
        }
        let previous = state.activate(label);
        state.animate = animate;
        (previous, state.watching)
    };
    if let Some(window) = previous.and_then(|label| app.get_webview_window(&label)) {
        window.hide()?;
    }
    app.emit_to(label, "dock-revealed", ())?;
    app.emit_to("drop-target", "dock-expanded", true)?;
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
    drop(state);
    app.emit_to("drop-target", "dock-expanded", false)?;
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
    let motion = {
        let mut state = presence(&dock)?;
        if state.watching != token {
            return Ok(false);
        }
        let inside =
            over_shelf.unwrap_or(state.shelf_inside) || over_tab.unwrap_or(state.edge_inside);
        let motion = state.motion(inside, Instant::now());
        if motion == DockMotion::Hide {
            state.edge_inside = false;
            state.shelf_inside = false;
            state.shelf = None;
        }
        motion
    };
    match motion {
        DockMotion::Reveal => window.emit("dock-revealed", ())?,
        DockMotion::Retract => window.emit("dock-retracting", ())?,
        DockMotion::Hide => {
            window.hide()?;
            app.emit_to("drop-target", "dock-expanded", false)?;
            return Ok(false);
        }
        DockMotion::None => {}
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_back_into_the_shelf_reverses_retraction() {
        let mut dock = Presence {
            animate: true,
            ..Presence::default()
        };
        dock.activate("shelf-a");
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(dock.motion(true, start), DockMotion::None);
        assert_eq!(dock.motion(false, at(10)), DockMotion::None);
        assert_eq!(dock.motion(true, at(100)), DockMotion::None);
        assert_eq!(dock.motion(false, at(200)), DockMotion::None);
        assert_eq!(dock.motion(false, at(630)), DockMotion::Retract);
        assert_eq!(dock.motion(true, at(730)), DockMotion::Reveal);
        assert_eq!(dock.motion(false, at(800)), DockMotion::None);
        assert_eq!(dock.motion(false, at(1230)), DockMotion::Retract);
        assert_eq!(dock.motion(false, at(1484)), DockMotion::None);
        assert_eq!(dock.motion(false, at(1485)), DockMotion::Hide);
    }

    #[test]
    fn a_shortcut_keeps_the_shelf_open_until_used() {
        let mut dock = Presence::default();
        dock.activate("shelf-a");
        let start = Instant::now();
        assert_eq!(dock.motion(false, start), DockMotion::None);
        assert_eq!(
            dock.motion(false, start + Duration::from_secs(5)),
            DockMotion::None
        );
        dock.armed = true;
        assert_eq!(
            dock.motion(false, start + Duration::from_secs(6)),
            DockMotion::None
        );
        assert_eq!(
            dock.motion(false, start + Duration::from_secs(7)),
            DockMotion::Hide
        );
        let previous_token = dock.watching;
        assert_eq!(dock.activate("shelf-b").as_deref(), Some("shelf-a"));
        assert_ne!(dock.watching, previous_token);
    }
}
