# Dropzone

Dropzone is a floating desktop shelf for files, folders, images, text, and links. Collect items from several apps, switch workspaces, and drag the collection out when you need it. Each shelf has its own contents and remembers its position.

## Install

Builds are available from successful [GitHub Actions runs](https://github.com/mstr3sl/dropzone/actions/workflows/build.yml). Open a run, download the artifact for your system, and extract the ZIP before installing. GitHub requires a signed-in account with repository access.

| Platform | Package | Installation |
| --- | --- | --- |
| macOS | `.dmg` for Apple silicon or Intel | Open the disk image and move Dropzone to Applications. |
| Windows x64 | NSIS `*-setup.exe` | Run the installer. A current Microsoft Edge WebView2 Runtime is required. |
| Ubuntu 24.04 x64 | `.deb` | Run `sudo apt install ./Dropzone_0.1.0_amd64.deb` using the downloaded filename. |
| Linux x64 | `.AppImage` | Make the file executable and launch it. A compatible FUSE runtime may be needed. |
| Arch Linux x86_64 | `.pkg.tar.zst` | Run `sudo pacman -U ./dropzone-desktop-0.1.0-1-x86_64.pkg.tar.zst` using the downloaded filename. |

Development builds do not carry Developer ID notarization or a Windows signing certificate. Distribution signing requires the repository owner's Apple and Windows signing credentials. The macOS application uses standard desktop permissions. Access to a protected folder can prompt for permission through macOS.

## Use Dropzone

1. Hover the tab on the right edge of your screen to reveal the shelf. It tucks away after you leave the shelf and tab. You can also press **⌘⇧Space** on macOS or **Ctrl+Shift+Space** on Windows and Linux, or use the menu bar or tray.
2. Drop local items into the shelf, or copy something and use **Paste**. The **+** button creates an independent shelf.
3. Drag an item out to another app. Hold Command on Mac or Ctrl on Windows and Linux while clicking to select several rows, or select all with Command/Ctrl+A. File drags offer a copy operation. Returning a file to the same shelf keeps a single entry. Text and URLs are exported as `.txt` and `.url` files for drops into apps that accept files.
4. Right-click a row for Quick Preview, Copy, Open, Show in File Manager, Share on supported systems, or Remove. Quick Preview renders supported images and shows the full text, URL, or path and metadata.
5. Choose **Settings → Shelves → Dock side** to move the tab to the left or right. Disable **Dock to screen edge** for independent floating windows you can move by their headers. Dropzone starts in graphite dark mode, with light and system modes in Settings.

### Platform behavior

- **macOS** uses AppKit and WKWebView for drag input, native drag sessions for output, and the system share picker. Optional shake activation observes mouse-drag events, checks the drag pasteboard for file URLs, and opens the shelf after several quick horizontal reversals. It leaves the drag in progress and may be unavailable when macOS restricts event observation.
- **Windows** uses WebView2's native file-drop bridge to resolve Explorer paths without reading the files. It uses Windows drag and drop for outgoing files and the Windows share panel for supported items. Incoming image payloads without a local path vary by source app and WebView2 runtime.
- **Linux** uses GTK drag and drop and the desktop clipboard. X11 is the supported session for global shortcuts and shelf positioning. On Wayland, shortcuts, positioning, tray visibility, and clipboard ownership depend on the compositor and session. GNOME may require an AppIndicator extension for the tray. Images from the file manager can be dropped as files, and clipboard images can be pasted. Some applications and webviews expose dragged links or selected text only as clipboard data. Linux has no system share picker in Dropzone.
- A drop source must provide readable local paths or supported text/image data. Download cloud-only or virtual attachments before dropping when their app does not expose a local file. Apps that accept only inline text can use **Copy** and then paste.
- File and folder entries reference their existing locations. Missing sources show as unavailable. To reconnect a moved file, drop it from its new location. Text and image previews are bounded, and unsupported or very large images show an icon instead. Folder size is omitted to avoid traversing folder contents.

### Local data

SQLite and managed files are stored in the OS application-data directory for `dev.mstr3sl.dropzone`:

| Platform | Default data directory |
| --- | --- |
| macOS | `~/Library/Application Support/dev.mstr3sl.dropzone/` |
| Windows | `%APPDATA%\dev.mstr3sl.dropzone\` |
| Linux | `${XDG_DATA_HOME:-$HOME/.local/share}/dev.mstr3sl.dropzone/` |

Removing an entry removes its reference. Clipboard image copies and generated snippet exports stay in managed storage until **Clear copies** reclaims unused files. Optional age-based expiration runs at application startup. Quit Dropzone before backing up the entire data directory.

## Develop

Use Node.js 22.12 or newer and a current stable Rust toolchain. See the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for platform setup.

- **macOS** – Install Xcode Command Line Tools with `xcode-select --install`.
- **Windows** – Install the Visual Studio C++ desktop build tools and WebView2 Evergreen Runtime.
- **Ubuntu 24.04** – Install the native libraries and tools shown below.
- **Arch Linux** – Install the native libraries and tools shown below. Build in a fully updated system.

```sh
# Ubuntu
sudo apt install build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev patchelf libfuse2t64

# Arch Linux
sudo pacman -S --needed base-devel webkit2gtk-4.1 libayatana-appindicator librsvg xdotool
```

```sh
git clone https://github.com/mstr3sl/dropzone.git
cd dropzone
npm ci
npm run tauri dev
```

### Tests and builds

```sh
npm run lint
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
npm run tauri build -- --locked
```

Native bundles appear under `src-tauri/target/release/bundle/`. The [workflow](.github/workflows/build.yml) builds macOS, Windows, and Ubuntu on native runners and builds the Arch package in an Arch container. The Arch [PKGBUILD](packaging/arch/PKGBUILD) also supports local `makepkg -si` from its directory after access to the repository and version tag is configured.

When testing desktop integration, drag a file and a folder from the file manager into a shelf, drag both back to a temporary destination, and verify the originals are still present. Also test clipboard images and text, hiding and reopening via the global shortcut, a second shelf across relaunch, a moved source, and window positioning on a second display. The Rust tests cover persistence, shelf isolation, missing sources, validation, storage cleanup, shake recognition, and the edge dock’s hide and cancel transitions.

### Architecture

- `src/` contains the React shelf and settings windows. Tailwind handles layout utilities and Motion handles transitions.
- `src-tauri/src/store.rs` owns the SQLite schema, transactions, settings, and app-managed files.
- `src-tauri/src/ingest.rs` handles clipboard reads, drag imports, and bounded thumbnail decoding.
- `src-tauri/src/commands.rs` validates app commands and moves filesystem and clipboard work off the UI thread.
- `src-tauri/src/windows.rs` coordinates shelf windows, work areas, and tray or menu bar actions. The platform modules handle native drag sources, share APIs, and macOS shake activation. The edge dock uses native pointer and drag events and checks cursor position only while a shelf is visible.
