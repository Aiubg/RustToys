<div align="center">

<img src="crates/ui/assets/icons/powertoys.svg" width="76" height="76" alt="RustToys Logo" />

# RustToys

**A lightweight, native Windows 11 desktop utility suite built with Rust, Slint, and Win32 APIs.**

[![Latest Release](https://img.shields.io/github/v/release/Aiubg/RustToys?style=flat-square&logo=github)](https://github.com/Aiubg/RustToys/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20(x64)-0078D4?style=flat-square&logo=windows)](https://github.com/Aiubg/RustToys/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![License](https://img.shields.io/github/license/Aiubg/RustToys?style=flat-square)](LICENSE)

**English** | [简体中文](README.zh-CN.md)

[Download](#download-and-install) · [Utilities](#utilities-and-default-shortcuts) · [Screenshots](#screenshots) · [Build](#build-and-run)

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/home-dark.png" />
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/home-light.png" />
  <img src="docs/screenshots/home-light.png" width="880" alt="RustToys Settings Home" />
</picture>

</div>

---

Inspired by [Microsoft PowerToys](https://github.com/microsoft/PowerToys), **RustToys** brings window management, pixel measurement, color picking, local Windows OCR, shortcut discovery, and GPU-accelerated mouse utilities together in a single fast system tray executable—with a Windows 11 Fluent interface, instant sub-setting search, and portable mode support.

## Screenshots

<table>
  <tr>
    <td align="center" width="38%">
      <img src="docs/screenshots/shortcut-guide.png" height="360" alt="Shortcut Guide" />
      <br />
      <sub><b>Shortcut Guide</b> — Edge-docked searchable & pinnable reference</sub>
    </td>
    <td align="center" width="32%">
      <img src="docs/screenshots/color-editor.png" height="300" alt="Color Picker Editor" />
      <br />
      <sub><b>Color Picker Editor</b> — Shades, history & one-click format copy</sub>
    </td>
    <td align="center" width="30%">
      <img src="docs/screenshots/tray-flyout.png" height="360" alt="System Tray Flyout" />
      <br />
      <sub><b>Tray Flyout</b> — Quick Access & live utility switches</sub>
    </td>
  </tr>
</table>

<details>
<summary>View both Light &amp; Dark themes</summary>
<br />
<table>
  <tr>
    <td align="center" width="50%">
      <img src="docs/screenshots/home-light.png" alt="RustToys Light Theme" />
      <br />
      <sub>Light Theme</sub>
    </td>
    <td align="center" width="50%">
      <img src="docs/screenshots/home-dark.png" alt="RustToys Dark Theme" />
      <br />
      <sub>Dark Theme</sub>
    </td>
  </tr>
</table>
</details>

## Download and install

[Download the latest Windows x64 release](https://github.com/Aiubg/RustToys/releases/latest) and choose one package. If you are upgrading, exit RustToys from the system tray first.

| Package | When to use it |
| --- | --- |
| `RustToys-<tag>-x64-setup.exe` | Install for your account or for everyone on the PC. |
| `RustToys-<tag>-x64.msi` | Install for everyone on the PC using Windows Installer. |
| `RustToys-<tag>-x64-portable.zip` | Extract the entire archive and run `RustToys.exe`. Settings stay in the extracted folder. |

Both installers support English and Simplified Chinese. Desktop and Start menu shortcuts are optional and unchecked by default. Each release includes `SHA256SUMS.txt` so you can verify your download.

## Utilities and default shortcuts

Open **Home** to enable a utility or select its name to jump to its settings. The **All apps** list in the system tray shares the same switches and sort order. Quick Access and the shortcut list show only enabled tools.

| Utility | Default shortcut | What it does |
| --- | --- | --- |
| **Window Pinner** | `Win + Ctrl + T` | Pin the active window on top with a customizable accent or custom border. |
| **Color Picker** | `Win + Shift + C` | Sample any screen pixel with a zoom magnifier and open the color editor. |
| **Screen Ruler** | `Win + Ctrl + Shift + M` | Measure regions or edge-to-edge pixel spacing with live snapping. |
| **Shortcut Guide** | `Win + Shift + /` | Edge-docked panel to search and pin Windows and RustToys shortcuts. |
| **Text Extractor** | `Win + Ctrl + Shift + T` | Click a word or drag a region to copy text via local Windows OCR. |
| **Find My Mouse** | Double-tap left `Ctrl` | GPU-accelerated spotlight with zoom-in/out animation to locate your cursor. |
| **Mouse Highlighter** | `Win + Shift + H` | Toggle a GPU spotlight, fading click circles, or expanding click ripples. |
| **Mouse Pointer Crosshairs** | `Win + Alt + P` | Draw customizable crosshairs centered on the pointer. |
| **Awake** | Settings only | Keep the PC (and optionally the display) awake indefinitely or on a timer. |

Awake, Mouse Highlighter, and Mouse Pointer Crosshairs are off by default. Each mouse tool has its own independent switch.

### Window and mouse tools

- **Window Pinner** supports Windows accent color or custom border colors, adjustable opacity, thickness, rounded corners, optional sound feedback, and per-process exclusion lists.
- **Find My Mouse** renders with Direct3D 11 + Direct2D + DirectComposition and `DwmFlush` VSync pacing for smooth zoom-in/out focus animations and instant cursor tracking (with automatic GDI fallback). Trigger via double-tapping Left/Right `Ctrl` or shaking the mouse.
- **Mouse Highlighter** supports Spotlight, Circle highlight, and Ripple modes—including drag tracking and right-click release pulses. **Mouse Pointer Crosshairs** lets you tune color, border, thickness, center gap, and opacity.

### Color Picker

Scroll the mouse wheel while sampling to zoom in on pixels. Both the shortcut and Quick Access honor your activation mode: pick and open editor, open editor only, or pick and copy only.

The editor opens near the sampled point with a five-step shade strip, recent color history, and one-click copying in `HEX`, `RGB`, `HSL`, `HSV`, or `CMYK`.

### Screen Ruler

1. Open the ruler from Quick Access or its shortcut, then select **Bounds**, **Spacing**, **Horizontal**, or **Vertical** from the toolbar or `Ctrl + 1` through `Ctrl + 4`.
2. Drag to measure bounds or hover to detect edges. In spacing modes, scroll the mouse wheel to adjust edge tolerance in steps of 15.
3. Click or release to copy the measurement and return to the toolbar. Hold `Shift` to pin multiple measurements on screen.
4. Press `Esc` or right-click to cancel a measurement; click `×` or press the shortcut again to exit.

Measurements operate on a crisp single-display snapshot in physical pixels, with optional conversion to inches, centimeters, millimeters, or DIPs.

### Text Extractor

Click a word to copy it, or drag over an area on one display to extract multi-line text. Hold `Shift` while dragging to reposition the selection, release to copy, or press `Esc` to cancel. If no text is found, your existing clipboard is preserved.

Recognition runs 100% locally using installed Windows OCR language packs. Normal mode preserves line breaks, Single line joins lines, and Table infers rows and columns separated by tabs.

### Shortcut Guide and conflicts

Dock the guide on either edge of the screen with smooth slide-in/out transitions. Holding the Windows key displays numbered taskbar indicators by default, or can open the Shortcut Guide, show both, or stay disabled in excluded apps.

Open **Shortcut conflicts** from Home to inspect grouped internal and Windows system shortcut conflicts, record a replacement, jump directly to a module's settings, or ignore a specific combination.

## Settings, search, and portable mode

- **Instant Settings Search**: Search modules and individual sub-settings from the title bar with matching icons, keyboard navigation, and a full **Show all results** view.
- **Native Appearance**: Follows Windows Light/Dark theme, system accent color, animation preferences, and display language (English / Simplified Chinese) with live switching and tray menu sync.
- **Portable Mode**: Settings are normally stored in `%APPDATA%\RustToys\config.toml`. Placing `portable.flag` or an existing `config.toml` next to `RustToys.exe` switches to local portable storage (pre-configured in the portable ZIP).

## Build and run

Requirements: Windows 10 or 11 (x64), stable Rust with Edition 2024 (`stable-x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools, and the Windows SDK (`rc.exe`).

Run from the repository root:

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p rust-toys --bin RustToys
.\target\release\RustToys.exe
```

### Workspace layout

```text
crates/
├── core/                  # TOML config, color math, hotkeys, module traits and events
├── winapi-ext/            # Win32 APIs, hotkeys, Awake, mouse hooks, Direct2D/DComp overlays & OCR
├── ui/                    # Slint Fluent components, windows, themes, icons and translations
├── modules/
│   ├── always-on-top/     # Window pinning and rounded border rendering
│   └── color-picker/      # Screen color sampling and magnifier overlay
└── app/                   # Settings UI, search index, tray, ruler, shortcut guide & text extractor
```

### Release and deployment

Pushing a version tag matching `Cargo.toml` (e.g., `v0.4.2`) triggers the [release workflow](https://github.com/Aiubg/RustToys/blob/main/.github/workflows/release.yml), which checks formatting, runs Clippy and tests, builds the Windows x64 packages, and publishes them with `SHA256SUMS.txt` on GitHub Releases.

Silent installation shortcut flags:

| Installer | Shortcut options |
| --- | --- |
| [WiX 3.14.1 MSI](https://github.com/Aiubg/RustToys/blob/main/installer/build-msi.ps1) | `DESKTOPSHORTCUT=1 STARTMENUSHORTCUT=1` |
| [Inno Setup 6 EXE](https://github.com/Aiubg/RustToys/blob/main/installer/rusttoys.iss) | `/TASKS="desktopicon,startmenuicon"` |

## License

[MIT License](LICENSE)
