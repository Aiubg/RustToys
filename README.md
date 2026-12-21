# RustToys

A lightweight, high-performance Windows 11 desktop utility suite built with **Rust**, **Slint**, and native **Win32 APIs**.

Inspired by Microsoft PowerToys, RustToys focuses on native Windows 11 visual fidelity, ultra-low memory footprint, zero background polling, and an extensible modular workspace architecture.

## Features

- **Window Pinner (窗口置顶器)**
  - Pin or unpin any window above all other windows via global hotkey (`Win + Ctrl + T` by default).
  - Real-time anti-aliased rounded highlight border overlay (`UpdateLayeredWindow` + `SetWinEventHook`) with configurable Windows accent / custom color, opacity, thickness, and rounded corners.
  - Optional system sound cue and per-process exclusion list.
- **Color Picker (颜色选取器)**
  - System-wide eyedropper (`Win + Shift + C` by default) with compact DPI-aware pill overlay and scroll-wheel pixel magnifier.
  - Configurable activation behavior: pick & open editor, open editor only, or pick only (unified across hotkey and Quick Access).
  - Minimal frameless Color Editor that appears near the click position, with 5-step shade strip, color history swatches, and one-click copy for `HEX`, `RGB`, `HSL`, `HSV`, and `CMYK`.
- **Screen Ruler (屏幕标尺)**
  - Press `Win + Ctrl + Shift + M` or launch from Quick Access. Choose bounds, cross, horizontal, or vertical with the toolbar or `Ctrl + 1` through `Ctrl + 4`.
  - Drag for bounds or hover to detect edges. Scroll to adjust tolerance by 15. Click or release to copy and return to the floating toolbar. Hold Shift to pin measurements. Press Esc or right-click to cancel measuring and restore the desktop. Click `×` or press the shortcut again to exit.
  - Settings include a default tool, per-channel comparison, line color, end marks, and additional units. Measurements use a snapshot of each display and report physical pixels within a single display. Physical units depend on the DPI reported by the monitor.
- **Shortcut Guide (快捷键指南)**
  - Press `Win + Shift + /` to search and pin Windows and RustToys shortcuts in a panel docked to the left or right edge of the screen. Hold the Windows key to show numbered taskbar indicators, the guide, or both. Both follow the RustToys theme. You can exclude specific apps from activation.
- **Awake (唤醒)**
  - Keep the PC awake indefinitely or for a set time, with an option to keep the screen on.
- **Crop And Lock (窗口裁剪器)**
  - Press `Win + Ctrl + Shift + T` or launch from Quick Access, then drag over part of the active window to create a live, resizable, always-on-top thumbnail. Press Esc or right-click to cancel.
- **Mouse Utilities (鼠标实用工具)**
  - Double-tap left Ctrl by default to spotlight the pointer with Find My Mouse. You can also choose right Ctrl or a mouse shake.
  - Enable Mouse Highlighter and press `Win + Shift + H` to toggle it. Choose Spotlight to dim the area around the pointer, Circle highlight to mark clicks with fading dots, or Ripple for expanding rings. Ripple can follow drags and show a pulse on right-click release.
  - Toggle Mouse Pointer Crosshairs with `Win + Alt + P`. Customize the colors, size, and opacity.
- **Shortcut Conflicts Manager (快捷方式冲突)**
  - Detects both inter-module shortcut collisions and Windows system shortcut conflicts in real time.
  - Dedicated resolution window with conflict grouping, per-shortcut ignore persistence, inline hotkey re-recording modal, direct module navigation, and Windows shortcuts reference link.
- **Windows 11 Native Experience & i18n**
  - Windows 11 settings UI with Light / Dark / Windows Default theme support, native rounded corners, custom titlebar with native Windows right-click system menu, and interactive search.
  - Built-in Simplified Chinese (`简体中文`) and English (`English`) localization, defaulting to **Windows default** (`GetUserDefaultUILanguage`) with live switching across all windows and the system tray menu.
  - Home keeps the version and shortcut conflict status visible as the cards scroll. Select a utility to open its settings, or use its switch to enable or disable it.
  - The tray’s All apps list shares the sort order and switches with Home. Find My Mouse, Mouse Highlighter and Mouse Pointer Crosshairs have independent switches. Quick Access and shortcut cards show enabled tools only.

## Workspace Architecture

```text
crates/
├── core/                  # Shared config (TOML), color math, hotkey specs, module trait & events
├── winapi-ext/            # Win32 helpers, global hotkeys, Awake, DWM thumbnails, mouse hooks and overlays
├── ui/                    # Slint Fluent Win11 UI components, I18n dictionary, Main/Flyout/Editor/Conflicts windows
├── modules/
│   ├── always-on-top/     # Window Pinner module & layered rounded border manager
│   └── color-picker/      # Color Picker module & GDI/layered cursor overlay
└── app/                   # Settings, tray, event dispatcher, Screen Ruler, Shortcut Guide and crop selection
```

## Build & Run

### Prerequisites

- Windows 10/11 (x64)
- Rust toolchain (Edition 2024, `stable-x86_64-pc-windows-msvc`)
- Visual Studio C++ Build Tools and the Windows SDK, including the resource compiler (`rc.exe`)

### Commands

```powershell
# Run workspace tests
cargo test --workspace

# Run Clippy linter
cargo clippy --workspace --all-targets -- -D warnings

# Build optimized release binary -> target\release\RustToys.exe
cargo build --release
```

## Configuration & Portable Mode

By default, settings are stored as TOML at:

```text
%APPDATA%\RustToys\config.toml
```

**Portable Mode:** If a `portable.flag` file (or an existing `config.toml`) is present in the same directory as `RustToys.exe`, RustToys automatically reads and writes `config.toml` alongside the executable without touching `%APPDATA%`.

## Release Distributions & Packaging

Pushing a version tag (`v*`, e.g. `git tag v0.3.0 && git push origin v0.3.0`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml) on `windows-latest` to run `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, and publish all Windows x64 packages to GitHub Releases:

- **Portable ZIP** (`RustToys-<tag>-x64-portable.zip`) — Ready to extract and run with `portable.flag` included.
- **MSI Installer** (`RustToys-<tag>-x64.msi`) — Machine-wide install built with [WiX 3.14.1](installer/build-msi.ps1). Windows Installer selects Simplified Chinese or falls back to English.
- **EXE Installer** (`RustToys-<tag>-x64-setup.exe`) — [Inno Setup 6](installer/rusttoys.iss) with English and Simplified Chinese, per-user or machine-wide installation.
- **Checksums** (`SHA256SUMS.txt`) — SHA-256 verification digests for all release assets.

Both installers offer independent desktop and Start menu shortcuts, unchecked by default. For silent installations, use `DESKTOPSHORTCUT=1 STARTMENUSHORTCUT=1` with MSI or `/TASKS="desktopicon,startmenuicon"` with Inno Setup to create both. Use one installer format per installation.

## License

[MIT](LICENSE)
