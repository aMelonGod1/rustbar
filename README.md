# rustbar v3.0

A lightweight, pure-Rust Windows 11 desktop suite — **all-in-one dynamic taskbar replacement, omni-launcher, power tools, folder stacks, desktop widget, colored window borders, and auto Game Mode HUD** — built directly on **Win32 + Direct2D1 + DirectWrite + DWM** in a single **~725 KB** stripped binary (**~47 MB** steady-state RAM, **zero WebView2, zero Electron, zero `explorer.exe` DLL injection, and zero kernel drivers**).

## Why rustbar v3.0?

`rustbar` unifies the most loved Windows desktop utilities into one cohesive, ultra-fast native Rust binary:

| Inspired By | What `rustbar v3.0` Delivers (Pure Rust, User-Space) |
| :--- | :--- |
| **TranslucentTB** | **Dynamic Bar Mode** — crystal-clear glass on an empty desktop, smoothly shifting to high-contrast frosted/solid when any window is maximized. |
| **Smooth / Windhawk** | **All-in-One Bar & Taskbar** with real cached Direct2D1 app icons, 4 positions (`Top Pill`, `Top Slim`, `Bottom Dock`, `Bottom Taskbar`), multi-monitor picker, and opt-in native taskbar hiding — **zero `explorer.exe` DLL injection**. |
| **TrafficMonitor** | **Live Network Speed (`↓ / ↑`)** + **CPU / RAM / Battery** chips via pure user-space `GetIfTable2` — **zero `WinRing0` kernel drivers**. |
| **Cairo / Droptop** | **Pinned Folder Stacks** (`Downloads`, `Documents`, `Desktop`) with a clickable **Newest-First (Date) / A–Z** sort toggle. |
| **Flow Launcher / Raycast** | **Sub-50ms Omni-Launcher (`Alt + Space`)** with fuzzy + frecency ranking, inline calculator & unit converter (`= 24 * 15`, `100 km to mi`, `0xff`), fast file search (`f <query>`, Everything `es.exe` or bounded fallback), and **in-memory Clipboard History** (`Ctrl + Shift + V`, 25 items, zero disk storage). |
| **Microsoft PowerToys** | **Color Picker Loupe (`Ctrl + Shift + C`)**, **Always-on-Top Pin (`Ctrl + Win + T`)** with accent border highlight, and **Window Snap Zones (`Alt + Win + Arrows / C`)** with configurable gaps. |
| **Rainmeter** | **Auto-Detect Fullscreen Game Mode** + toggleable draggable **Desktop Widget** (clock, CPU/RAM bars, live net, focus note) that pauses automatically during games. |

## Core Features

- **6 Signature Themes + Deep Live Customization**
  - `Frosted Glass` (Windows 11 DWM Acrylic), `Minimalist Monochrome`, `Terminal Cyber`, `Cozy Dark Pastel`, `Catppuccin Mocha`, and `Tokyo Night`.
  - 9 accent color swatches, adjustable bar height, margin, corner radius, background opacity, and per-app border exclusions (`obs64.exe`, `vlc.exe`, `mpv.exe`).
- **Interactive Volume & Network Controls**
  - Click the Volume pill to mute/unmute, or **scroll the mouse wheel** over it to adjust master volume (±5%) via Core Audio (`IAudioEndpointVolume`).
- **Auto Game Mode + Click-Through Gaming HUD**
  - Toggle manually (`Alt + Shift + G`) or let `rustbar` automatically detect fullscreen games.
  - Displays a click-through Gaming HUD (`FPS`, `GPU % / °C`, `CPU %`, `RAM GB`) in any screen corner using dynamic `nvml.dll` FFI (NVIDIA) + Win32 PDH fallback (AMD/Intel) + user-space DWM composition FPS (`DwmGetCompositionTimingInfo`).
  - Pauses non-essential widgets/borders/bar updates and optionally boosts Windows to High Performance power mode (automatically restoring your original power scheme when the game exits).

## 6-Tab Visual Settings UI

Open Settings from the bar (**`⚙ Settings`**), System Tray (**Settings...**), or Launcher (**`>settings`**). Every change previews live and auto-saves to `%APPDATA%\rustbar\config.json` (UTF-8 without BOM):

1. **Appearance:** 6 theme presets, 9 accent swatches, Dynamic Bar Mode, Acrylic toggle, Corner Radius & Opacity steppers.
2. **Bar & Taskbar:** 4 positions, Monitor picker, Bar Height & Margin steppers, opt-in **Hide Windows Taskbar**, Show Open Apps, Folder Stacks + Date sort, and **Run at Windows Startup** (`HKCU\...\Run`).
3. **Modules & Widget:** Individual toggles for 24h Clock, Seconds, Date, CPU, RAM, Battery, Network Speed, Volume, Active Title, Desktop Widget, Widget Net row, and Window Borders.
4. **Power Tools:** Toggles for Clipboard History, Color Picker, Always-on-Top Pin, Window Snap Zones, Snap Gap (`0–32px`), and quick-action buttons.
5. **Game Mode:** Live toggle, **Auto-Detect Fullscreen Games**, 4 HUD corners, Hide Main Bar, High-Perf Power Boost, and individual HUD metric toggles.
6. **Presets & Hotkeys:** 1-click **Export Preset to Clipboard**, **Import Preset from Clipboard**, **Reset All Defaults**, and active hotkey/exclusion overview.

### Sharing Presets

1. Open **Settings → Presets** and click **Export Preset to Clipboard** (or type `>export` in the Launcher) to copy your validated JSON theme/layout preset.
2. Share the JSON snippet with others — to apply any preset, copy it and click **Import Preset from Clipboard** (or type `>import` in the Launcher). Invalid fields are rejected safely and numeric ranges are clamped automatically.

## Controls, Hotkeys & Launcher Commands

| Action | Shortcut / Control |
| :--- | :--- |
| **Quick Omni-Launcher** | `Alt + Space` (or click `⌘ Apps` on bar) |
| **Clipboard History** | `Ctrl + Shift + V` (or `>clip` in Launcher) |
| **Screen Color Picker** | `Ctrl + Shift + C` (or `>color` in Launcher) |
| **Pin Window Always-on-Top** | `Ctrl + Win + T` (or `>top` in Launcher) |
| **Snap Active Window** | `Alt + Win + Left / Right / Up / Down / C` |
| **Toggle Game Mode + HUD** | `Alt + Shift + G` (or click `Game` on bar) |
| **Adjust / Mute Volume** | Scroll wheel / click on Volume pill |
| **Open Folder Stack** | Click `Files` on bar (toggle **Date / A–Z** inside flyout) |
| **Inline Calculator & Units** | Type e.g. `24 * 15`, `= (10+5)^2`, `0xff`, `100 km to mi`, `72 f to c` in Launcher |
| **Fast File Search** | Type `f <filename>` in Launcher |
| **Launcher Commands** | `>settings`, `>theme`, `>pos`, `>clip`, `>color`, `>top`, `>snap left/right/center/max`, `>widget`, `>borders`, `>game`, `>export`, `>import`, `>quit` |

## Building & Testing from Source

Compiles cleanly on **`stable-x86_64-pc-windows-gnu`** (MinGW-w64) and MSVC with only **3 pure-Rust crates** (`windows`, `serde`, `serde_json` — zero C/C++ build scripts):

```powershell
# Clone the repository
git clone https://github.com/aMelonGod1/rustbar.git
cd rustbar

# Run all 26 unit tests
cargo test

# Build optimized stripped release binary (~725 KB)
cargo build --release

# Launch
.\target\release\rustbar.exe
```

## Safety & Reversibility

- Runs 100% in **user space** via standard Win32 / Direct2D1 / DWM / Core Audio / IP Helper / PDH APIs.
- **Zero Administrator privileges required**, **zero system file patching**, **zero `explorer.exe` DLL injection**, and **zero anti-cheat hooks**.
- Exiting cleanly (Tray → **Exit** or `>quit`) automatically restores default window borders, unpins Always-on-Top windows, restores the native Windows taskbar if hidden, and restores your original Windows power plan.

## License

MIT License — see [LICENSE](LICENSE) for details.
