# RTSS Hover Monitor

A lightweight, cross-platform desktop hardware telemetry widget anchored to the top-right corner of the screen, built with **Tauri v2 + Rust + Svelte 5 + Tailwind CSS**.

- **Compact Hover Pill**: Sits unobtrusively at the top-right corner showing GPU/CPU utilization bars and memory stats, and expands smoothly on hover to display Clock, Temp, Power, Usage, Memory, and MC / Sum metrics.
- **No Browser Required**: Runs as a native desktop window (WebView2 on Windows, WebKitGTK on Linux) with system tray controls (Snap to Top-Right, Exit) and click-and-drag repositioning.
- **3-Tier Telemetry Auto-Detection (Windows)**:
  1. **PawnIO (`pawnio`)**: Direct kernel-level AMD SMN/MSR temperature, power, and clock reading via `PawnIOLib.dll` + `AMDFamily17.bin` (requires administrator privileges) paired with NVML + Win32 APIs.
  2. **RTSS Shared Memory (`rtss`)**: Reads `RTSSSharedMemoryV2` (`RTSSOverlayEditor` slot, supporting both 37-layer and 40-layer layouts) without requiring elevated permissions.
  3. **Standalone NVML + Win32 (`standalone`)**: Falls back automatically to NVIDIA NVML + Windows native APIs (`GlobalMemoryStatusEx`, `NtQuerySystemInformation`, `CallNtPowerInformation`) so GPU metrics, RAM, CPU usage, and CPU clock still work even without RTSS or PawnIO.
- **Native Linux Telemetry (`linux`)**: Reads CPU usage/RAM/frequency from `/proc` & `sysfs`, CPU temperature & power from `hwmon` (`k10temp`, `zenpower`, `coretemp`, `amd_energy`) / `powercap` (`intel-rapl`), and NVIDIA GPU metrics via NVML.

## Project Structure

- `src/` — Svelte 5 + Tailwind CSS v4 frontend (`App.svelte`, `types.ts`, `app.css`, `main.ts`)
- `src-tauri/` — Rust backend & Tauri v2 configuration (`src/telemetry/`, `src/lib.rs`, `tauri.conf.json`)
- `rtss-layout/` — RTSS overlay layout & background setup scripts (`LLM_Monitor.ovl`, `Setup_RTSS_Background.ps1`, `Setup_RTSS_Background.bat`)
- `legacy-csharp/` — Archived original C# WPF prototype

## Development & Build

```bash
# Install frontend dependencies
npm install

# Type-check Svelte & TypeScript
npm run check

# Run Rust telemetry unit tests
cargo test --manifest-path src-tauri/Cargo.toml

# Start desktop app in development mode
npm run tauri dev

# Build release executable (without installer bundle)
npm run tauri build -- --no-bundle
```

On Windows, the standalone release executable is output to:
`src-tauri/target/release/rtss-hover-monitor.exe`

## Optional: Tier 1 PawnIO Setup (Windows without RTSS)

To read AMD Ryzen CPU temperature and package power without running RTSS:
1. Install PawnIO (`C:\Program Files\PawnIO\PawnIOLib.dll`).
2. Place `AMDFamily17.bin` inside PawnIO's `modules/` directory.
3. Run the application as Administrator so `pawnio_open` succeeds; otherwise, it automatically falls back to RTSS or Standalone NVML + Win32 mode.
