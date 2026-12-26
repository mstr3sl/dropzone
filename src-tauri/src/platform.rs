use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use tauri::WebviewWindow;

pub fn start_drag(window: &WebviewWindow, paths: Vec<PathBuf>) -> Result<()> {
    #[cfg(target_os = "linux")]
    let handle = window.gtk_window()?;
    #[cfg(not(target_os = "linux"))]
    let handle = window;
    drag::start_drag(
        &handle,
        drag::DragItem::Files(paths),
        drag::Image::Raw(include_bytes!("../icons/32x32.png").to_vec()),
        |_, _| {},
        drag::Options {
            mode: drag::DragMode::Copy,
            ..Default::default()
        },
    )
    .context("Could not start a native file drag.")
}

pub fn glass(window: &WebviewWindow, enabled: bool) -> tauri::Result<()> {
    use tauri::window::{Effect, EffectsBuilder};
    if !enabled {
        return window.set_effects(None);
    }
    #[cfg(target_os = "macos")]
    return window.set_effects(
        EffectsBuilder::new()
            .effect(Effect::HudWindow)
            .radius(17.0)
            .build(),
    );
    #[cfg(target_os = "windows")]
    return window.set_effects(EffectsBuilder::new().effect(Effect::Acrylic).build());
    #[cfg(target_os = "linux")]
    {
        let _ = (window, Effect::HudWindow, EffectsBuilder::new());
        Ok(())
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static SHARE_PICKER: std::cell::RefCell<Option<objc2::rc::Retained<objc2_app_kit::NSSharingServicePicker>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "macos")]
pub fn share(window: &WebviewWindow, item: &crate::store::Item, path: Option<&Path>) -> Result<()> {
    use objc2::{rc::Retained, AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSSharingServicePicker, NSView};
    use objc2_foundation::{NSArray, NSObject, NSRectEdge, NSString, NSURL};
    let _mtm = MainThreadMarker::new().context("Sharing must run on the UI thread.")?;
    let objects: Vec<Retained<NSObject>> = if let Some(path) = path {
        vec![NSURL::fileURLWithPath(&NSString::from_str(
            path.to_str().context("Invalid file path.")?,
        ))
        .into_super()]
    } else if item.kind == "url" {
        vec![NSURL::URLWithString(&NSString::from_str(item.value.trim()))
            .context("Invalid link.")?
            .into_super()]
    } else {
        vec![NSString::from_str(&item.value).into_super()]
    };
    // The live Tauri window owns this NSView for the duration of the callback.
    let view = unsafe { &*window.ns_view()?.cast::<NSView>() };
    // NSArray generic arguments are erased by Objective-C. Every entry is an NSObject.
    let objects =
        unsafe { Retained::cast_unchecked::<NSArray>(NSArray::from_retained_slice(&objects)) };
    let picker =
        unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &objects) };
    SHARE_PICKER.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(previous) = slot.take() {
            previous.close();
        }
        picker.showRelativeToRect_ofView_preferredEdge(view.bounds(), view, NSRectEdge::MaxY);
        *slot = Some(picker);
    });
    Ok(())
}

#[cfg(target_os = "windows")]
pub use crate::windows_native::share;

#[cfg(target_os = "linux")]
pub fn share(
    _window: &WebviewWindow,
    _item: &crate::store::Item,
    _path: Option<&Path>,
) -> Result<()> {
    anyhow::bail!("A system share picker is unavailable on this platform.")
}

pub fn checked_path(path: &Path) -> Result<PathBuf> {
    if !path.is_absolute() {
        bail!("This item has an invalid path.");
    }
    let meta = std::fs::metadata(path)
        .context("This item moved or is unavailable. Drop its new location to add it again.")?;
    if !meta.is_dir() && !meta.is_file() {
        bail!("Only regular files and folders can be used.");
    }
    Ok(path.to_owned())
}

#[cfg(target_os = "macos")]
pub fn mac_drop() -> Option<crate::ingest::DropPayload> {
    use objc2_app_kit::{
        NSPasteboard, NSPasteboardNameDrag, NSPasteboardTypePNG, NSPasteboardTypeString,
        NSPasteboardTypeURL,
    };
    objc2::MainThreadMarker::new()?;
    // These are AppKit's constant pasteboard names.
    unsafe {
        let board = NSPasteboard::pasteboardWithName(NSPasteboardNameDrag);
        if let Some(data) = board
            .dataForType(NSPasteboardTypePNG)
            .filter(|data| data.length() <= crate::ingest::IMAGE_FILE_LIMIT as usize)
        {
            return Some(crate::ingest::DropPayload::Image(data.to_vec()));
        }
        board
            .stringForType(NSPasteboardTypeURL)
            .or_else(|| board.stringForType(NSPasteboardTypeString))
            .map(|text| crate::ingest::DropPayload::Text(text.to_string()))
    }
}
