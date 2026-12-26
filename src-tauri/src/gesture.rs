#[cfg(any(target_os = "macos", test))]
#[derive(Default)]
struct Shake {
    previous: f64,
    last: f64,
    started: f64,
    direction: f64,
    distance: f64,
    strokes: u8,
    fired: bool,
}

#[cfg(any(target_os = "macos", test))]
impl Shake {
    fn sample(&mut self, x: f64, time: f64) -> bool {
        if self.last == 0.0 || time - self.last > 0.25 {
            *self = Self {
                previous: x,
                last: time,
                started: time,
                ..Self::default()
            };
            return false;
        }
        self.last = time;
        let delta = x - self.previous;
        self.previous = x;
        if self.fired || delta.abs() < 2.0 {
            return false;
        }
        if time - self.started > 0.65 {
            self.started = time;
            self.strokes = 0;
            self.distance = 0.0;
        }
        if self.direction != delta.signum() {
            self.direction = delta.signum();
            self.distance = 0.0;
        }
        let previous = self.distance;
        self.distance += delta.abs();
        if previous < 34.0 && self.distance >= 34.0 {
            self.strokes += 1;
        }
        self.fired = self.strokes >= 4;
        self.fired
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use super::Shake;
    use anyhow::{Context, Result};
    use block2::RcBlock;
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_app_kit::{
        NSEvent, NSEventMask, NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypeFileURL,
    };
    use objc2_foundation::NSArray;
    use std::{cell::RefCell, ptr::NonNull};
    use tauri::AppHandle;

    thread_local! {
        static MONITOR: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    }

    pub fn configure(app: &AppHandle, enabled: bool) -> Result<()> {
        objc2::MainThreadMarker::new()
            .context("Shake activation must be configured on the UI thread.")?;
        MONITOR.with(|slot| {
            let mut monitor = slot.borrow_mut();
            if !enabled {
                if let Some(monitor) = monitor.take() {
                    // The token was returned by addGlobalMonitor below and is still retained.
                    unsafe { NSEvent::removeMonitor(&monitor) };
                }
            } else if monitor.is_none() {
                let app = app.clone();
                let gesture = RefCell::new(Shake::default());
                let block = RcBlock::new(move |event: NonNull<NSEvent>| {
                    // AppKit supplies a live NSEvent for this callback.
                    let event = unsafe { event.as_ref() };
                    if !gesture
                        .borrow_mut()
                        .sample(NSEvent::mouseLocation().x, event.timestamp())
                    {
                        return;
                    }
                    let is_file_drag = unsafe {
                        NSPasteboard::pasteboardWithName(NSPasteboardNameDrag)
                            .availableTypeFromArray(&NSArray::arrayWithObject(
                                NSPasteboardTypeFileURL,
                            ))
                            .is_some()
                    };
                    if is_file_drag {
                        let main = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            crate::windows::report(
                                crate::windows::destination(&main, "drop-target")
                                    .and_then(|id| crate::windows::show_shelf(&main, &id, false)),
                            );
                        });
                    }
                });
                *monitor = Some(
                    NSEvent::addGlobalMonitorForEventsMatchingMask_handler(
                        NSEventMask::LeftMouseDragged,
                        &block,
                    )
                    .context("macOS could not start the drag gesture monitor.")?,
                );
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_reversals_and_fires_once_until_drag_pauses() {
        let mut shake = Shake::default();
        for (n, x) in [0.0, 50.0, 100.0, 150.0].into_iter().enumerate() {
            assert!(!shake.sample(x, 1.0 + n as f64 * 0.06));
        }
        let mut shake = Shake::default();
        for (n, x) in [0.0, 40.0, 0.0, 40.0].into_iter().enumerate() {
            assert!(!shake.sample(x, 1.0 + n as f64 * 0.06));
        }
        assert!(shake.sample(0.0, 1.24));
        assert!(!shake.sample(40.0, 1.30));
        assert!(!shake.sample(0.0, 2.0));
    }
}
