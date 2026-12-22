# RustToys

**English** · [Simplified Chinese](README.zh-CN.md)

RustToys is a lightweight collection of Windows desktop utilities inspired by [Microsoft PowerToys](https://github.com/microsoft/PowerToys). It uses Rust, Slint, and native Win32 APIs to bring window management, screen measurement, color picking, and mouse tools together in one system tray app.

## Download and install

[Download the latest Windows x64 release](https://github.com/Aiubg/RustToys/releases/latest). Choose one package. If you are upgrading, exit RustToys from the system tray first.

| Package | When to use it |
| --- | --- |
| `RustToys-<tag>-x64-setup.exe` | Install for your account or for everyone on the PC. |
| `RustToys-<tag>-x64.msi` | Install for everyone on the PC using Windows Installer. |
| `RustToys-<tag>-x64-portable.zip` | Extract the entire archive and run `RustToys.exe`. Settings stay in the extracted folder. |

Both installers support English and Simplified Chinese. Desktop and Start menu shortcuts are optional and unchecked by default. Each release includes `SHA256SUMS.txt` so you can verify your download.

## Utilities and default shortcuts

Open **Home** to enable a utility or select its name to change its settings. The **All apps** list in the system tray shares the same switches and sort order. Quick Access and the shortcut list show only enabled tools.

| Utility | Default shortcut | What it does |
| --- | --- | --- |
| Window Pinner | `Win + Ctrl + T` | Keep the active window on top or unpin it. |
| Color Picker | `Win + Shift + C` | Sample a screen color and open the editor. |
| Screen Ruler | `Win + Ctrl + Shift + M` | Measure a region or the space between edges. |
| Shortcut Guide | `Win + Shift + /` | Search and pin Windows and RustToys shortcuts. |
| Text Extractor | `Win + Ctrl + Shift + T` | Select an area of the screen and copy its text with Windows OCR. |
| Find My Mouse | Double-tap left `Ctrl` | Spotlight the pointer. You can switch to right `Ctrl` or shaking the mouse. |
| Mouse Highlighter | `Win + Shift + H` | Toggle a spotlight, fading click circles, or expanding ripples. |
| Mouse Pointer Crosshairs | `Win + Alt + P` | Toggle crosshairs centered on the pointer. |
| Awake | Settings only | Keep the PC awake for a set time or indefinitely, with an option to keep the display on. |

Awake, Mouse Highlighter, and Mouse Pointer Crosshairs are off by default. Each mouse tool has its own switch.

### Window and mouse tools

- **Window Pinner** can use the Windows accent color or a custom border color. Adjust opacity, thickness, and rounded corners, enable sound feedback, or exclude specific processes.
- **Mouse Highlighter** can make ripples follow a drag and show a pulse when you release the right button. **Mouse Pointer Crosshairs** lets you adjust color, size, and opacity.

### Color Picker

Use the mouse wheel to magnify pixels. The shortcut and Quick Access use the same activation setting. You can pick a color and open the editor, open only the editor, or just copy the color.

The editor opens near the selected point and shows a five-step shade strip and recent colors. Copy a value in `HEX`, `RGB`, `HSL`, `HSV`, or `CMYK` with one click.

### Screen Ruler

1. Open the ruler from Quick Access or with its shortcut. Use the toolbar or `Ctrl + 1` through `Ctrl + 4` to choose Bounds, Spacing, Horizontal, or Vertical.
2. Drag to measure a region or hover to detect edges. In spacing modes, scroll to adjust edge tolerance in steps of 15.
3. Click or release the mouse button to copy the result and return to the toolbar. Hold `Shift` to keep multiple measurements visible.
4. Press `Esc` or right-click to cancel a measurement. Click `×` or press the ruler shortcut again to exit.

Each measurement uses a snapshot of a single display and reports physical pixels. Length conversions depend on the display's reported DPI. Settings include the default tool, per-channel edge detection, line color, end marks, and additional units.

### Text Extractor

Click a word to copy it, or drag over an area on one display to extract multiple lines. Hold `Shift` while dragging to move the selection. Release the mouse button to copy, or press `Esc` to cancel. If no text is found, you can try again without losing your clipboard contents.

Recognition runs locally using installed Windows OCR language packs. By default, RustToys looks for a pack matching your Windows display language. Choose a preferred language in settings or switch temporarily on the capture toolbar. Normal mode keeps line breaks, Single line joins lines, and Table uses text positions to infer rows and columns, with tabs between cells.

### Shortcut Guide and conflicts

Dock the guide on either edge of the screen. Holding the Windows key shows numbered taskbar indicators by default. You can show the guide instead, show both, or disable the gesture for specific apps.

Home keeps the version and shortcut conflict status visible while you scroll. Open **Shortcut conflicts** to review grouped conflicts, record a replacement, jump to a tool's settings, or ignore a specific combination. You can save a shortcut such as `Win + Shift + V` after a warning, but Windows or another app may still intercept it.

## Settings and portable mode

Search settings from the title bar. The interface follows Windows by default. You can switch between light and dark themes or between English and Simplified Chinese without restarting. Language changes also apply to the tray menu.

RustToys normally stores settings in `%APPDATA%\RustToys\config.toml`. If `portable.flag` or an existing `config.toml` is next to `RustToys.exe`, RustToys reads and writes the local `config.toml`. The portable ZIP includes `portable.flag`.

## Build and run

Use Windows 10 or 11 (x64), stable Rust with Edition 2024 support (`stable-x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools, and the Windows SDK with `rc.exe`.

Run these commands from the repository root.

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
├── core/                  # TOML settings, color math, shortcuts, module interfaces and events
├── winapi-ext/            # Win32 APIs, hotkeys, Awake, mouse hooks and overlays
├── ui/                    # Slint components, windows, themes and translations
├── modules/
│   ├── always-on-top/     # Window pinning and border rendering
│   └── color-picker/      # Screen color sampling and magnifier
└── app/                   # Settings, tray, events, ruler, shortcut guide and text extraction
```

### Release and deployment

Pushing a tag such as `v0.4.0` that matches the workspace version starts the [release workflow](https://github.com/Aiubg/RustToys/blob/main/.github/workflows/release.yml). GitHub Actions checks formatting, runs Clippy and tests, builds the Windows x64 packages, and publishes them with checksums on GitHub Releases.

To create both shortcuts during a silent installation, use the options for your installer.

| Installer | Shortcut options |
| --- | --- |
| [WiX 3.14.1 MSI](https://github.com/Aiubg/RustToys/blob/main/installer/build-msi.ps1) | `DESKTOPSHORTCUT=1 STARTMENUSHORTCUT=1` |
| [Inno Setup 6 EXE](https://github.com/Aiubg/RustToys/blob/main/installer/rusttoys.iss) | `/TASKS="desktopicon,startmenuicon"` |

## License

[MIT License](https://github.com/Aiubg/RustToys/blob/main/LICENSE)
