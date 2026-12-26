use crate::store::Store;
use anyhow::{bail, Context, Result};
use arboard::Clipboard;
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use std::{io::Cursor, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager};

pub const IMAGE_FILE_LIMIT: u64 = 40 * 1024 * 1024;
const PIXELS_LIMIT: usize = 24_000_000;

pub enum DropPayload {
    Paths(Vec<PathBuf>),
    Text(String),
    Image(Vec<u8>),
}

#[derive(Default)]
pub struct ClipboardState(Mutex<Option<Clipboard>>);
impl ClipboardState {
    pub fn with_clipboard<T>(&self, f: impl FnOnce(&mut Clipboard) -> Result<T>) -> Result<T> {
        let mut slot = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("Clipboard is unavailable."))?;
        if slot.is_none() {
            *slot = Some(Clipboard::new().context("The desktop clipboard is unavailable.")?);
        }
        f(slot
            .as_mut()
            .context("The desktop clipboard is unavailable.")?)
    }
}
pub fn clipboard_import(store: &Store, shelf: &str, clipboard: &mut Clipboard) -> Result<usize> {
    if let Ok(paths) = clipboard.get().file_list() {
        if !paths.is_empty() {
            return store.add_paths(shelf, paths);
        }
    }
    if let Ok(data) = clipboard.get_image() {
        let len = data
            .width
            .checked_mul(data.height)
            .context("Image is too large.")?;
        if len > PIXELS_LIMIT {
            bail!("Clipboard images can have up to 24 megapixels.");
        }
        let image = image::RgbaImage::from_raw(
            data.width.try_into()?,
            data.height.try_into()?,
            data.bytes.into_owned(),
        )
        .context("The clipboard image could not be read.")?;
        store.add_image(shelf, image)?;
        return Ok(1);
    }
    let text = clipboard
        .get_text()
        .context("Copy a file, folder, image, link or some text first.")?;
    store.add_text(shelf, text)?;
    Ok(1)
}
fn limit_image(
    mut reader: ImageReader<impl std::io::BufRead + std::io::Seek>,
) -> Result<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    Ok(reader.decode()?)
}
pub fn import(store: &Store, shelf: &str, payload: DropPayload) -> Result<usize> {
    match payload {
        DropPayload::Paths(paths) => store.add_paths(shelf, paths),
        DropPayload::Text(text) => {
            store.add_text(shelf, text)?;
            Ok(1)
        }
        DropPayload::Image(bytes) => {
            if bytes.len() as u64 > IMAGE_FILE_LIMIT {
                bail!("Dropped image exceeds 40 MiB.");
            }
            let image = limit_image(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)?;
            if u64::from(image.width()) * u64::from(image.height()) > PIXELS_LIMIT as u64 {
                bail!("Dropped images can have up to 24 megapixels.");
            }
            store.add_image(shelf, image.into_rgba8())?;
            Ok(1)
        }
    }
}

pub fn accept(app: AppHandle, label: String, payload: DropPayload) {
    tauri::async_runtime::spawn_blocking(move || {
        let outcome: Result<usize> = (|| {
            let shelf = crate::windows::destination(&app, &label)?;
            let count = import(app.state::<Store>().inner(), &shelf, payload)?;
            app.emit("shelves-changed", &shelf)?;
            if label == "drop-target" {
                let main = app.clone();
                app.run_on_main_thread(move || {
                    crate::windows::report(
                        crate::windows::show_shelf(&main, &shelf, false).and_then(|()| {
                            crate::dock::deposited(&main, &format!("shelf-{shelf}"), false)
                        }),
                    )
                })?;
            } else {
                crate::dock::deposited(&app, &label, true)?;
            }
            Ok(count)
        })();
        match outcome {
            Ok(count) => {
                let _ = app.emit_to(&label, "drop-feedback", count);
            }
            Err(error) => {
                let _ = app.emit_to(&label, "app-error", format!("{error:#}"));
            }
        }
    });
}

pub fn thumbnail(store: &Store, id: &str, large: bool) -> Result<Option<String>> {
    let item = store.item(id)?;
    if item.kind != "image" {
        return Ok(None);
    }
    let path = crate::platform::checked_path(item.path().context("Missing image path.")?)?;
    if std::fs::metadata(&path)?.len() > IMAGE_FILE_LIMIT {
        return Ok(None);
    }
    let image = limit_image(ImageReader::open(path)?.with_guessed_format()?)?;
    let size = if large { 960 } else { 88 };
    let mut out = Cursor::new(Vec::new());
    image
        .thumbnail(size, size)
        .write_to(&mut out, ImageFormat::Png)?;
    Ok(Some(format!(
        "data:image/png;base64,{}",
        STANDARD.encode(out.into_inner())
    )))
}
