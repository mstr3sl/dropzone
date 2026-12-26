<div align="center">
  <img src="src-tauri/icons/128x128.png" width="88" height="88" alt="Dropzone app icon">
  <h1>Dropzone</h1>
  <p>A desktop shelf for the files, images, links, and text you need between apps.</p>
  <p>
    <a href="https://github.com/mstr3sl/dropzone/releases/latest"><strong>Download Dropzone</strong></a>
    · <a href="https://github.com/mstr3sl/dropzone/releases">All versions</a>
    · <a href="#first-run">Get started</a>
  </p>
</div>

## Install

Choose your platform to download the installer directly. For an older build, open [all versions](https://github.com/mstr3sl/dropzone/releases).

| Platform | Download | Install |
| --- | --- | --- |
| macOS · Apple silicon | [DMG](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-macOS-Apple-Silicon.dmg) | Open the disk image and drag Dropzone into Applications. |
| macOS · Intel | [DMG](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-macOS-Intel.dmg) | Open the disk image and drag Dropzone into Applications. |
| Windows · x64 | [Setup EXE](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-Windows-x64-Setup.exe) | Run the installer. Dropzone uses Microsoft Edge WebView2. |
| Ubuntu 24.04 · x64 | [DEB package](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-Ubuntu-amd64.deb) | From your Downloads folder, run `sudo apt install ./Dropzone-Ubuntu-amd64.deb`. |
| Arch Linux · x86_64 | [Pacman package](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-Arch-x86_64.pkg.tar.zst) | From your Downloads folder, run `sudo pacman -U ./Dropzone-Arch-x86_64.pkg.tar.zst`. |
| Linux · x64 | [AppImage](https://github.com/mstr3sl/dropzone/releases/latest/download/Dropzone-Linux-amd64.AppImage) | Run `chmod +x Dropzone-Linux-amd64.AppImage`, then open it. Some distributions require FUSE 2. |

The macOS builds are ad-hoc signed and lack Apple notarization. If macOS blocks the first launch, follow Apple’s guidance for opening an app you trust. Windows builds lack a publisher certificate and may show a SmartScreen prompt. Each release includes SHA-256 checksums. [Apple’s first-launch guidance](https://support.apple.com/en-us/102445)

## First run

1. **Hover over the tab on the right edge of your screen.** The shelf expands inward and retracts when you leave. You can also open it with **⌘⇧Space** on macOS or **Ctrl+Shift+Space** on Windows and Linux.
2. **Drop something in.** Add files, folders, images, links, and text, or use **Paste** to import from the clipboard.
3. **Drag items out when you need them.** Hold **Command** on macOS or **Ctrl** on Windows and Linux to select multiple entries. Returning a file to the same shelf leaves one entry.
4. **Make it yours.** Use **+** for another shelf, or go to **Settings → Shelves → Dock side** to switch edges. Turn off **Dock to screen edge** to move shelves independently.

Right-click any item to preview, copy, open, reveal, or remove it. macOS and Windows also offer system sharing where supported. Choose graphite dark, light, or system appearance in Settings, along with options for the shortcut, animation, and launch at login.

## Your files stay local

Dropzone stores shelf contents in a local SQLite database. File and folder entries reference their original locations. Removing an entry leaves the original file in place. If a source moves, the shelf marks it unavailable so you can add it again from its new location.

Clipboard images and text exports can create managed copies. Use **Settings → Storage → Clear unused copies** to reclaim space. Quit Dropzone before backing up the full data folder. Installing a newer version over the existing app keeps its data folder.

| Platform | Data folder |
| --- | --- |
| macOS | `~/Library/Application Support/dev.mstr3sl.dropzone/` |
| Windows | `%APPDATA%\dev.mstr3sl.dropzone\` |
| Linux | `${XDG_DATA_HOME:-$HOME/.local/share}/dev.mstr3sl.dropzone/` |

## Platform details

- **macOS** supports optional shake-to-reveal for file drags. Access to protected folders follows macOS permissions.
- **Windows** uses WebView2 to receive local file paths from Explorer. Some virtual items, such as cloud-only attachments, need to be downloaded first.
- **Linux** uses GTK drag and drop. Global shortcuts and edge placement are supported on X11. Wayland behavior varies by compositor, and GNOME may need an AppIndicator extension to display the tray icon.
- **Text and links** leave the shelf as `.txt` and `.url` files when dragged out. Use **Copy** for apps that accept inline text.

## Build from source

Install Node.js 22.12 or newer, the current stable Rust toolchain, and the native development tools for your platform. [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)

<details>
<summary>Native dependencies</summary>

- **macOS** — Xcode Command Line Tools with `xcode-select --install`.
- **Windows** — Visual Studio C++ desktop build tools and WebView2 Evergreen Runtime.
- **Ubuntu 24.04** — Install the packages below.
- **Arch Linux** — Update the system before installing the packages below.

```sh
# Ubuntu
sudo apt install build-essential libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
  librsvg2-dev libxdo-dev patchelf libfuse2t64

# Arch Linux
sudo pacman -S --needed base-devel webkit2gtk-4.1 libayatana-appindicator librsvg xdotool
```
</details>

```sh
git clone https://github.com/mstr3sl/dropzone.git
cd dropzone
npm ci
npm run tauri dev
```

```sh
npm run lint
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --locked
npm run tauri build -- --locked
```

Native packages appear in `src-tauri/target/release/bundle/`. The [build workflow](.github/workflows/build.yml) runs native builds on macOS, Windows, and Ubuntu, and packages Arch Linux inside an Arch container. For a local Arch package, run `makepkg -si` from [packaging/arch](packaging/arch).

The interface uses React, TypeScript, and Motion. Tauri and Rust handle native windows, drag and drop, clipboard access, and local storage. The Rust tests cover shelf persistence, duplicate prevention, missing files, storage cleanup, the shake gesture, and dock transitions.
