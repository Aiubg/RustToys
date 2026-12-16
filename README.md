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
- **Shortcut Conflicts Manager (快捷方式冲突)**
  - Detects both inter-module shortcut collisions and Windows system shortcut conflicts in real time.
  - Dedicated resolution window with conflict grouping, per-shortcut ignore persistence, inline hotkey re-recording modal, direct module navigation, and Windows shortcuts reference link.
- **Windows 11 Native Experience & i18n**
  - Seamless Windows 11 Mica-style UI with Light / Dark / Windows Default theme support, native rounded corners, custom titlebar with native Windows right-click system menu, and interactive search.
  - Built-in Simplified Chinese (`简体中文`) and English (`English`) localization, defaulting to **Windows default** (`GetUserDefaultUILanguage`) with live switching across all windows and the system tray menu.
  - System tray quick-access flyout (`Quick Access` / `All apps` with slide transition) and startup registration.

## Workspace Architecture

```text
crates/
├── core/                  # Shared config (TOML), color math, hotkey specs, module trait & events
├── winapi-ext/            # Win32 bindings: global hotkeys & recorder, DWM, tray/window helpers, locale, sound
├── ui/                    # Slint Fluent Win11 UI components, I18n dictionary, Main/Flyout/Editor/Conflicts windows
├── modules/
│   ├── always-on-top/     # Window Pinner module & layered rounded border manager
│   └── color-picker/      # Color Picker module & GDI/layered cursor overlay
└── app/                   # RustToys binary entry point, tray orchestration, event dispatcher
```

## Build & Run

### Prerequisites

- Windows 10/11 (x64)
- Rust toolchain (Edition 2024, `stable-x86_64-pc-windows-msvc`)

### Commands

```powershell
# Run workspace tests
cargo test --workspace

# Run Clippy linter
cargo clippy --workspace --all-targets -- -D warnings

# Build optimized release binary -> target\release\RustToys.exe
cargo build --release
```

## Configuration

Settings are stored automatically as TOML at:

```text
%APPDATA%\RustToys\config.toml
```

## License

[MIT](LICENSE)
