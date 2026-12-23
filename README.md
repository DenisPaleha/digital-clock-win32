# Digital Clock Win32

A lightweight, native 7-segment desktop clock widget for Windows written in **Rust + Win32 API**.  
It compiles to a single standalone executable (**~326 KB**) with an embedded application icon — no JVM, external DLLs, or extra folders required.

> Originally built in Kotlin/Compose Desktop (~120 MB), then rewritten from scratch in native Rust/Win32 to reduce binary size by ~370× and achieve instant startup with minimal memory usage.

## Screenshots

| Clock Widget | Settings Window |
| :---: | :---: |
| ![Clock Widget](docs/clock.png) | ![Settings Window](docs/settings.png) |

## Features

- **Single standalone EXE (~326 KB):** Portable binary with embedded `app.ico` via `winres`.
- **Flicker-free transparent overlay:** Rendered directly with GDI/DIB and `UpdateLayeredWindow`.
- **Two-stage idle mode:**
  - **Auto-reveal:** Smoothly fades in over active windows after a configurable idle timeout (`Test Reveal (3s)` included).
  - **Screen dimming:** Gradually dims the screen while revealed (`Test Dim (3s)` included).
- **Color customization:** Quick color presets, interactive HSV palette, and a **DPI-aware screen eyedropper** color picker.
- **OLED burn-in protection:** Periodic pixel shift to prevent static image retention.
- **Desktop integration:** Resizable widget, position lock, system tray icon, optional launch at Windows startup, and automatic settings persistence.

## Installation & Usage

1. Download the latest `digital-clock.exe` from the [Releases](https://github.com/DenisPaleha/digital-clock-win32/releases) page.
2. Run it directly — settings are saved automatically in `~/.digital-clock-widget/settings.properties`.
3. Use the **system tray icon** to open settings or exit the app.

> **Note:** Because the binary is unsigned, Windows SmartScreen may show a warning on first launch. Click **More info → Run anyway**.

## Comparison: Kotlin/Compose vs. Rust/Win32

| Metric | Kotlin / Compose (legacy) | Rust / Win32 (current) |
| :--- | :---: | :---: |
| Binary / bundle size | ~120 MB | **~326 KB** |
| Runtime dependencies | JVM + Skiko/Skia | **None (native Win32)** |
| Startup time | Noticeable delay | **Instant** |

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
- **APIs:** `windows-rs` (Win32 API, GDI/DIB, `UpdateLayeredWindow`, `SetProcessDPIAware`)
- **Build:** `winres` for embedding `resources/app.ico`
