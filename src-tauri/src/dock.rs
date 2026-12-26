use crate::{store::Store, windows};
use anyhow::{Context, Result};
use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Default)]
struct Presence {
    shelf: Option<String>,
    edge_inside: bool,
    shelf_inside: bool,
    revision: u64,
}

impl Presence {
    fn activate(&mut self, label: &str) -> Option<String> {
        self.revision = self.revision.wrapping_add(1);
        if self.shelf.as_deref() == Some(label) {
            return None;
        }
        self.shelf_inside = false;
        self.shelf.replace(label.into())
    }

    fn update(&mut self, label: &str, inside: bool) -> Option<u64> {
        if label == "drop-target" {
            if self.edge_inside == inside {
                return None;
            }
            self.edge_inside = inside;
        } else if self.shelf.as_deref() == Some(label) {
            if self.shelf_inside == inside {
                return None;
            }
            self.shelf_inside = inside;
        } else {
            return None;
        }
        self.revision = self.revision.wrapping_add(1);
        self.idle_ticket()
    }

    fn idle_ticket(&self) -> Option<u64> {
        (self.shelf.is_some() && !self.edge_inside && !self.shelf_inside).then_some(self.revision)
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
    let previous = presence(&dock)?.activate(label);
    if let Some(window) = previous.and_then(|label| app.get_webview_window(&label)) {
        window.hide()?;
    }
    if !was_visible {
        app.emit_to(label, "dock-revealed", ())?;
    }
    Ok(())
}

pub fn reset(app: &AppHandle) -> Result<()> {
    let dock = app.state::<Dock>();
    let mut state = presence(&dock)?;
    *state = Presence {
        revision: state.revision.wrapping_add(1),
        ..Presence::default()
    };
    Ok(())
}

pub fn hover(app: &AppHandle, label: &str, inside: bool) -> Result<()> {
    if !app.state::<Store>().settings()?.dock_on_edge {
        return Ok(());
    }
    let dock = app.state::<Dock>();
    if label == "drop-target" && inside {
        let was_inside = presence(&dock)?.edge_inside;
        if !was_inside {
            let id = windows::destination(app, label)?;
            windows::show_shelf(app, &id, false)?;
        }
    }
    let ticket = presence(&dock)?.update(label, inside);
    if let Some(ticket) = ticket {
        schedule(app, ticket);
    }
    Ok(())
}

pub fn deposited(app: &AppHandle, label: &str, released_here: bool) -> Result<()> {
    if !app.state::<Store>().settings()?.dock_on_edge {
        return Ok(());
    }
    let dock = app.state::<Dock>();
    let mut state = presence(&dock)?;
    if state.shelf.as_deref() != Some(label) {
        return Ok(());
    }
    if released_here {
        state.shelf_inside = false;
    }
    state.revision = state.revision.wrapping_add(1);
    if let Some(ticket) = state.idle_ticket() {
        schedule(app, ticket);
    }
    Ok(())
}

fn schedule(app: &AppHandle, ticket: u64) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(640)).await;
        let main = handle.clone();
        let _ = handle.run_on_main_thread(move || windows::report(hide_if_idle(&main, ticket)));
    });
}

fn hide_if_idle(app: &AppHandle, ticket: u64) -> Result<()> {
    let dock = app.state::<Dock>();
    let label = {
        let mut state = presence(&dock)?;
        if state.idle_ticket() != Some(ticket) {
            return Ok(());
        }
        state
            .shelf
            .take()
            .context("Docked shelf no longer exists.")?
    };
    if let Some(window) = app.get_webview_window(&label) {
        window.hide()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossing_the_gap_cancels_a_pending_hide() {
        let mut dock = Presence::default();
        dock.activate("shelf-a");
        assert_eq!(dock.update("drop-target", true), None);
        let stale = dock.update("drop-target", false).unwrap();
        assert_eq!(dock.update("shelf-a", true), None);
        assert_eq!(dock.idle_ticket(), None);
        let current = dock.update("shelf-a", false).unwrap();
        assert_ne!(current, stale);
        assert_eq!(dock.idle_ticket(), Some(current));
    }

    #[test]
    fn an_old_shelf_cannot_hide_the_current_one() {
        let mut dock = Presence::default();
        dock.activate("shelf-a");
        dock.update("shelf-a", true);
        assert_eq!(dock.activate("shelf-b").as_deref(), Some("shelf-a"));
        let revision = dock.revision;
        assert_eq!(dock.update("shelf-a", false), None);
        assert_eq!(dock.revision, revision);
    }
}
