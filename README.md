# Codex Quota

A lightweight Windows floating widget for viewing local Codex quota snapshots
and recent posts from Tibo (@thsottiaux).

![Application icon](native-rust/assets/app-icon-preview.png)

## Features

- Native Rust + Win32 + Slint UI with no Electron or WebView runtime
- Semi-transparent, rounded, draggable, and resizable floating window
- Reads quota snapshots from local Codex session JSONL files
- Topmost, minimize, and position persistence
- A local Chrome extension syncs Tibo's three latest posts, avatar, and static images
- Inno Setup script for building a single-file installer

## Development

Requirements: Windows, Rust stable, MSYS2/MinGW runtime dependencies, and
Inno Setup 7 when building an installer.

```powershell
cd native-rust
cargo check
.\build-release.ps1
```

Build the installer:

```powershell
cd native-rust
.\build-installer.ps1
```

After installation, follow `native-rust/installer/INSTALLATION.txt` to load
the `chrome-extension` folder at `chrome://extensions` and enable Tibo post
syncing.

## Privacy

The application reads Codex session files from the current Windows user only.
The browser extension sends post data only to `127.0.0.1:9185` and cached
images remain in the current user's AppData directory. This repository does
not include API tokens, user sessions, caches, or build artifacts.

## License

No open-source license has been selected yet. Do not treat this repository as
granting permission to redistribute the code until a license is added.
