# rustbar

A lightweight, pure-Rust Windows 11 desktop bar, all-in-one taskbar replacement, quick app launcher, window border styler, desktop widget, and Game Mode performance HUD — built directly on **Win32 + Direct2D1 + DirectWrite + DWM** with **zero WebView2, zero Electron, and zero C/C++ build dependencies**.

## Features

- **All-in-One Status Bar & Taskbar Replacement**
  - **4 live-switchable layouts:** `Top Pill`, `Top Slim`, `Bottom Dock`, and `Bottom Slim` (edge-to-edge taskbar replacement).
  - **Open App Switcher:** Lists running desktop windows right on the bar — click to focus or minimize, with active-window accent indicators.
  - **Opt-In Windows Taskbar Hiding:** Optionally hide the native Windows taskbar from Settings; `rustbar` automatically restores it whenever you exit.
  - **Live Telemetry Chips:** Clock (12h/24h, optional seconds & date), CPU %, RAM usage, Battery %, and active window title.
- **Visual Settings UI (Live Preview + Auto-Save)**
  - Native Direct2D1 Settings window with 4 tabs (**Appearance**, **Bar & Taskbar**, **Modules**, **Game Mode**).
  - **4 built-in themes:** `Frosted Glass` (Windows 11 DWM Acrylic), `Minimalist Monochrome`, `Terminal Cyber`, and `Cozy Dark Pastel`.
  - Custom accent color swatches, adjustable bar height, margin, corner radius, background opacity, per-module toggles, and Run-at-Startup toggle (`HKCU\...\Run`).
  - Settings persist to `%APPDATA%\rustbar\config.json` (UTF-8 without BOM).
- **Quick App Launcher (`Alt + Space`)**
  - Instant fuzzy search over Start Menu shortcuts (`.lnk` / `.exe`) with keyboard navigation (`Up`/`Down`/`Enter`/`Esc`).
  - Built-in `>` commands: `>theme`, `>pos`, `>settings`, `>widget`, `>borders`, `>game`, `>quit`.
- **Custom Colored Window Borders**
  - Event-driven (`SetWinEventHook`) Windows 11 `DWMWA_BORDER_COLOR` styling synced to your active theme/accent — zero extra overlay windows, automatically restored to default on exit.
- **Minimal Desktop Widget**
  - Draggable, toggleable floating clock + CPU/RAM card (automatically paused & hidden in Game Mode).
- **Game Mode (`Alt + Shift + G`)**
  - Displays a sleek, **click-through** Gaming HUD (`FPS`, `GPU % / °C`, `CPU %`, `RAM GB`) configurable to any screen corner.
  - Uses dynamic `nvml.dll` FFI for NVIDIA GPUs with automatic Win32 PDH (`\GPU Engine(*)\Utilization Percentage`) fallback for AMD/Intel GPUs, plus user-space DWM composition FPS (`DwmGetCompositionTimingInfo`) — **no Admin privileges and no DLL injection**.
  - Pauses non-essential desktop effects/widget/bar updates and optionally switches Windows to High Performance power mode (automatically restoring your original power scheme on toggle-off or exit).

## Controls & Hotkeys

| Action | Shortcut / Control |
| :--- | :--- |
| Toggle Quick App Launcher | `Alt + Space` (or click `Apps` / `Search` on bar) |
| Toggle Game Mode + Gaming HUD | `Alt + Shift + G` (or click `Game` on bar) |
| Open Visual Settings | Click `Settings` on bar, Tray → **Settings...**, or `>settings` in Launcher |
| System Tray Menu | Right-click the `rustbar` tray icon (Settings, Theme, Position, Widget, Borders, Game Mode, Exit) |

## Building from Source

Designed to compile cleanly on **`stable-x86_64-pc-windows-gnu`** (MinGW-w64) as well as MSVC — only 3 pure-Rust crates (`windows`, `serde`, `serde_json`).

```powershell
# Clone the repository
git clone https://github.com/aMelonGod1/rustbar.git
cd rustbar

# Build optimized stripped release binary
cargo build --release

# Run
.\target\release\rustbar.exe
```

## Safety & Reversibility

- Runs 100% in **user space** via standard Win32 / DWM / PDH APIs.
- Does **not** require Administrator privileges, does **not** patch system files, and does **not** inject DLLs into `explorer.exe` or games.
- Exiting cleanly (via Tray → **Exit** or `>quit` in Launcher) restores default window borders, restores the Windows taskbar if hidden, and restores your original Windows power plan.

## License

MIT License — see [LICENSE](LICENSE) for details.
