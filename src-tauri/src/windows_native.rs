//! WebView2's additional File objects carry the actual Explorer paths.
use crate::ingest::{self, DropPayload};
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use tauri::{Emitter, Manager, WebviewWindow};
use webview2_com::{
    CoTaskMemPWSTR,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2File, ICoreWebView2WebMessageReceivedEventArgs2,
    },
    WebMessageReceivedEventHandler,
};
use windows_core::{Interface, PWSTR};

pub fn connect(window: &WebviewWindow) -> anyhow::Result<()> {
    let app = window.app_handle().clone();
    let label = window.label().to_owned();
    window.with_webview(move |platform| {
        let status = unsafe {
            platform.controller().CoreWebView2().and_then(|view| {
                let callback = WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut message = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut message).is_err() || CoTaskMemPWSTR::from(message).to_string() != "dropzone-file-drop" { return Ok(()); }
                    let mut source = PWSTR::null();
                    args.Source(&mut source)?;
                    let origin = url::Url::parse(&CoTaskMemPWSTR::from(source).to_string()).ok();
                    let trusted = origin.as_ref().is_some_and(|url| {
                        (url.scheme() == "http" && url.host_str() == Some("tauri.localhost")) ||
                        (cfg!(debug_assertions) && url.scheme() == "http" && url.host_str() == Some("localhost") && url.port() == Some(1420))
                    });
                    if !trusted { return Ok(()); }
                    let objects = args.cast::<ICoreWebView2WebMessageReceivedEventArgs2>()?.AdditionalObjects()?;
                    let mut count = 0;
                    objects.Count(&mut count)?;
                    let mut paths = Vec::new();
                    for i in 0..count.min(1025) {
                        let object = objects.GetValueAtIndex(i)?;
                        let file = object.cast::<ICoreWebView2File>()?;
                        let mut path = PWSTR::null();
                        file.Path(&mut path)?;
                        let path = CoTaskMemPWSTR::from(path);
                        let guard = path.as_ref();
                        let wide = guard.as_pcwstr();
                        if !wide.is_null() {
                            let path = PathBuf::from(OsString::from_wide(wide.as_wide()));
                            if path.is_absolute() { paths.push(path); }
                        }
                    }
                    if paths.is_empty() {
                        let _ = app.emit_to(&label, "app-error", "No local paths were provided. Download the file or paste it from the clipboard.");
                    } else {
                        ingest::accept(app.clone(), label.clone(), DropPayload::Paths(paths));
                    }
                    Ok(())
                }));
                view.add_WebMessageReceived(&callback, &mut 0)
            })
        };
        if let Err(error) = status { eprintln!("Dropzone WebView2 drop bridge: {error}"); }
    })?;
    Ok(())
}

use std::{cell::RefCell, collections::HashMap, path::Path};
use windows::{
    ApplicationModel::DataTransfer::{DataRequest, DataRequestedEventArgs, DataTransferManager},
    Foundation::{TypedEventHandler, Uri},
    Storage::{IStorageItem, StorageFile, StorageFolder},
    Win32::UI::Shell::IDataTransferManagerInterop,
};
use windows_collections::IIterable;
use windows_core::{factory, RuntimeType, HSTRING};
use windows_future::{AsyncOperationCompletedHandler, IAsyncOperation};

thread_local! {
    static SHARES: RefCell<HashMap<String, (DataTransferManager, i64)>> = RefCell::new(HashMap::new());
}

pub fn clear_share(label: &str) {
    SHARES.with(|sessions| {
        if let Some((manager, token)) = sessions.borrow_mut().remove(label) {
            let _ = manager.RemoveDataRequested(token);
        }
    });
}

fn share_storage<T>(
    request: &DataRequest,
    operation: IAsyncOperation<T>,
) -> windows_core::Result<()>
where
    T: RuntimeType + Interface + 'static,
{
    let deferral = request.GetDeferral()?;
    let finish = deferral.clone();
    let request = request.clone();
    let registration = operation.SetCompleted(&AsyncOperationCompletedHandler::<T>::new(
        move |operation, _| {
            let result = (|| {
                let item = operation
                    .as_ref()
                    .ok_or_else(|| {
                        windows_core::Error::from_hresult(windows_core::HRESULT(
                            0x80004005u32 as i32,
                        ))
                    })?
                    .GetResults()?
                    .cast::<IStorageItem>()?;
                let items: IIterable<IStorageItem> = vec![Some(item)].into();
                request.Data()?.SetStorageItemsReadOnly(&items)
            })();
            if result.is_err() {
                let _ = request.FailWithDisplayText(&HSTRING::from(
                    "This file or folder is no longer available.",
                ));
            }
            finish.Complete()
        },
    ));
    if registration.is_err() {
        let _ = deferral.Complete();
    }
    registration
}

pub fn share(
    window: &WebviewWindow,
    item: &crate::store::Item,
    path: Option<&Path>,
) -> anyhow::Result<()> {
    let hwnd = window.hwnd()?;
    let interop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
    // The native handle is valid on the UI thread where this call runs.
    let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
    let path = path.map(|path| (HSTRING::from(path.as_os_str()), item.kind == "folder"));
    let title = HSTRING::from(item.title.as_str());
    let text = HSTRING::from(item.value.trim_end());
    let link = item.kind == "url";
    clear_share(window.label());
    let handler =
        TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let request = args.Request()?;
            let result = (|| {
                let data = request.Data()?;
                data.Properties()?.SetTitle(&title)?;
                match &path {
                    Some((path, true)) => {
                        share_storage(&request, StorageFolder::GetFolderFromPathAsync(path)?)
                    }
                    Some((path, false)) => {
                        share_storage(&request, StorageFile::GetFileFromPathAsync(path)?)
                    }
                    None if link => data.SetWebLink(&Uri::CreateUri(&text)?),
                    None => data.SetText(&text),
                }
            })();
            if result.is_err() {
                request.FailWithDisplayText(&HSTRING::from(
                    "Dropzone could not prepare this item for sharing.",
                ))?;
            }
            Ok(())
        });
    let token = manager.DataRequested(&handler)?;
    SHARES.with(|sessions| {
        sessions
            .borrow_mut()
            .insert(window.label().into(), (manager, token))
    });
    if let Err(error) = unsafe { interop.ShowShareUIForWindow(hwnd) } {
        clear_share(window.label());
        return Err(error.into());
    }
    Ok(())
}
