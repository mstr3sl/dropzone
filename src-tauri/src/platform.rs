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

#[cfg(target_os = "macos")]
pub fn pointer_over(window: &WebviewWindow) -> Option<bool> {
    use objc2_app_kit::NSView;
    objc2::MainThreadMarker::new()?;
    // The WebviewWindow retains this view while we read its local pointer position.
    let view = unsafe { &*window.ns_view().ok()?.cast::<NSView>() };
    let native = view.window()?;
    let point = view.convertPoint_fromView(native.mouseLocationOutsideOfEventStream(), None);
    let bounds = view.bounds();
    Some(
        point.x >= bounds.origin.x
            && point.y >= bounds.origin.y
            && point.x < bounds.origin.x + bounds.size.width
            && point.y < bounds.origin.y + bounds.size.height,
    )
}

#[cfg(not(target_os = "macos"))]
pub fn pointer_over(window: &WebviewWindow) -> Option<bool> {
    let point = window.cursor_position().ok()?;
    #[cfg(target_os = "linux")]
    if point.x == 0.0 && point.y == 0.0 && std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    let x = point.x - f64::from(position.x);
    let y = point.y - f64::from(position.y);
    Some(x >= 0.0 && y >= 0.0 && x < f64::from(size.width) && y < f64::from(size.height))
}

#[cfg(target_os = "macos")]
pub mod edge_tracking {
    use anyhow::{Context, Result};
    use objc2::{
        define_class, msg_send, rc::Retained, AnyThread, DefinedClass, MainThreadMarker,
        MainThreadOnly,
    };
    use objc2_app_kit::{NSEvent, NSTrackingArea, NSTrackingAreaOptions, NSView};
    use objc2_foundation::NSObject;
    use std::cell::RefCell;
    use tauri::{AppHandle, Manager, WebviewWindow};

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DropzoneEdgeTrackingOwner"]
        #[ivars = AppHandle]
        struct Owner;

        impl Owner {
            #[unsafe(method(mouseEntered:))]
            fn entered(&self, _event: &NSEvent) { self.presence(true); }

            #[unsafe(method(mouseExited:))]
            fn exited(&self, _event: &NSEvent) { self.presence(false); }
        }
    );

    impl Owner {
        fn presence(&self, inside: bool) {
            let app = self.ivars().clone();
            let _ = self.ivars().run_on_main_thread(move || {
                crate::windows::report(crate::dock::hover(&app, "drop-target", inside));
            });
        }
    }

    thread_local! {
        // NSTrackingArea does not retain its owner. The single edge window lives
        // for the lifetime of the app, even when hidden.
        static TRACKER: RefCell<Option<Retained<Owner>>> = const { RefCell::new(None) };
    }

    pub fn install(window: &WebviewWindow) -> Result<()> {
        let mtm = MainThreadMarker::new().context("Edge tracking must run on the UI thread.")?;
        // Tauri owns the live NSView; AppKit retains the installed tracking area.
        let view = unsafe { &*window.ns_view()?.cast::<NSView>() };
        let owner = Owner::alloc(mtm).set_ivars(window.app_handle().clone());
        let owner: Retained<Owner> = unsafe { msg_send![super(owner), init] };
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect
            | NSTrackingAreaOptions::EnabledDuringMouseDrag;
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                view.bounds(),
                options,
                Some(&owner),
                None,
            )
        };
        view.addTrackingArea(&area);
        TRACKER.with(|slot| *slot.borrow_mut() = Some(owner));
        Ok(())
    }
}
