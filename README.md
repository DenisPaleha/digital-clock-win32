# Digital Clock Win32

A lightweight, native 7-segment desktop clock widget for Windows written in **Rust + Win32 API**.  
It compiles to a single standalone executable (**~245 KB**) with an embedded application icon and uses only **~2.2 MB of RAM** — no external DLLs or extra folders required.

<p align="center">
  <img src="docs/demo.gif" alt="Digital Clock Widget Demo" width="750">
</p>

## Screenshots

| Clock Widget | Settings Window |
| :---: | :---: |
| ![Clock Widget](docs/clock.png) | ![Settings Window](docs/settings.png) |

## Features

- **Single standalone EXE (~245 KB):** Portable binary with embedded `app.ico` via `winres` and minimal memory footprint (~2.2 MB RAM).
- **Flicker-free transparent overlay:** Rendered directly with GDI/DIB and `UpdateLayeredWindow`.
- **Two-stage idle mode:**
  - **Auto-reveal:** Smoothly fades in over active windows after a configurable idle timeout (`Test Reveal (3s)` included).
  - **Screen dimming:** Gradually dims the screen while revealed (`Test Dim (3s)` included).
- **Multi-monitor & Per-Monitor DPI v2:**
  - Screen dimming covers the entire virtual desktop across all connected displays.
  - Consistent clock scaling across monitors with different DPI settings (`WM_DPICHANGED`).
  - Automatic recovery to the primary monitor if a secondary display is disconnected (`WM_DISPLAYCHANGE`).
- **Color customization:** Quick color presets, interactive HSV palette, and a **DPI-aware screen eyedropper** color picker.
- **OLED burn-in protection:** Periodic pixel shift to prevent static image retention.
- **Run at Windows startup:** Optional auto-start toggle right in the settings window (no manual shortcuts or registry editing needed).
- **Desktop integration:** Resizable widget, position lock, system tray icon, global exit hotkey (`Ctrl+Alt+Q`), and automatic settings persistence.

## Installation & Usage

1. Download the latest `digital-clock.exe` from the [Releases](https://github.com/DenisPaleha/digital-clock-win32/releases) page.
2. Run it directly — settings are saved automatically in `~/.digital-clock-widget/settings.properties`.
3. Use the **system tray icon** or right-click the clock to open settings (including the **Run at startup** toggle), or press `Ctrl+Alt+Q` to exit.

> **Note:** Because the binary is unsigned, Windows SmartScreen may show a warning on first launch. Click **More info → Run anyway**.

## Building from Source

Requires Rust toolchain (MSVC target on Windows):

```powershell
git clone https://github.com/DenisPaleha/digital-clock-win32.git
cd digital-clock-win32
cargo build --release
```

The standalone executable will be generated at `target\release\digital-clock.exe`.

## Tech Stack

- **Language:** Rust
- **APIs:** `windows-rs` (Win32 API, GDI/DIB, `UpdateLayeredWindow`, Per-Monitor DPI v2 / `SetProcessDpiAwarenessContext`)
- **Build:** `winres` for embedding `resources/app.ico`
