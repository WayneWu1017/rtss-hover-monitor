# RTSS Hover Monitor

A lightweight, cross-platform desktop hardware telemetry widget anchored to the top-right corner of the screen, built with **Tauri v2 + Rust + Svelte 5 + Tailwind CSS**.

- **Compact Hover Pill**: Sits unobtrusively at the top-right corner showing GPU/CPU utilization bars and memory stats, and expands smoothly on hover to display Clock, Temp, Power, Usage, Memory, and MC / Sum metrics.
- **No Browser Required**: Runs as a native desktop window (WebView2 on Windows, WebKitGTK on Linux) with system tray controls (Snap to Top-Right, Exit) and click-and-drag repositioning.
- **3-Tier Telemetry Auto-Detection (Windows)**:
  1. **Tier 1 PawnIO (`pawnio`)**: Kernel-level CPU temperature, package power, and clock reading via `PawnIOLib.dll` on both **AMD Ryzen** (`AMDFamily17.bin`, SMN/MSR) and **Intel** (`IntelMSR.bin`, MSR/RAPL) CPUs, paired with NVML + Win32 APIs. Two access paths:
     - **`SYSTEM`-privileged `HoverMonitorService`** (`providerDetail`: `PawnIO Service + NVML`): a background Windows Service registered by the installer reads PawnIO and streams telemetry to the widget over a local named pipe, so the app runs as a normal non-admin user.
     - **Portable elevated fallback** (`providerDetail`: `PawnIO + NVML`): running the standalone `Hover Monitor.exe` as Administrator talks to PawnIO (`PawnIO + NVML`) directly without the service.
  2. **RTSS Shared Memory (`rtss`)**: Reads `RTSSSharedMemoryV2` (`RTSSOverlayEditor` slot, supporting both 37-layer and 40-layer layouts) without requiring elevated permissions.
  3. **Standalone NVML + Win32 (`standalone`)**: Falls back automatically to NVIDIA NVML + Windows native APIs (`GlobalMemoryStatusEx`, `NtQuerySystemInformation`, `CallNtPowerInformation`) so GPU metrics, RAM, CPU usage, and CPU clock still work even without RTSS or PawnIO.
- **AI write monitor (Windows)**: Tracks how much AI coding tools (Antigravity, agy, Claude, Codex, Cursor, editable in Settings) write to disk. A tool writing more than 5 GB in an hour raises a notification and a red border; writes by programs it spawns are shown but do not notify. Daily totals are kept for 30 days. Counts come from per-process I/O counters, so they include inter-process transfers and run higher than physical disk writes. `scripts/write-test.ps1` writes 1.2 GB for checking it.
- **Native Linux Telemetry (`linux`)**: Reads CPU usage/RAM/frequency from `/proc` & `sysfs`, CPU temperature & power from `hwmon` (`k10temp`, `zenpower`, `coretemp`, `amd_energy`) / `powercap` (`intel-rapl`), and NVIDIA GPU metrics via NVML.

## Project Structure

- `src/` — Svelte 5 + Tailwind CSS v4 frontend (`App.svelte`, `types.ts`, `app.css`, `main.ts`)
- `src-tauri/` — Rust backend & Tauri v2 configuration (`src/telemetry/`, `src/lib.rs`, `tauri.conf.json`)
- `rtss-layout/` — RTSS overlay layout & background setup scripts (`LLM_Monitor.ovl`, `Setup_RTSS_Background.ps1`, `Setup_RTSS_Background.bat`)

## Development & Build

```bash
# Install frontend dependencies
npm install

# Type-check Svelte & TypeScript
npm run check

# Run Rust telemetry unit tests
cargo test --manifest-path src-tauri/Cargo.toml --workspace

# Start desktop app in development mode
npm run tauri dev

# Build release executable (without installer bundle)
npm run tauri build -- --no-bundle

# Build the NSIS installer bundle (runs scripts/prepare-bundle.ps1 first)
npm run tauri:bundle
```

On Windows, the standalone release executable is output to:
`src-tauri/target/release/rtss-hover-monitor.exe`

The NSIS installer is output to:
`src-tauri/target/release/bundle/nsis/Hover Monitor_<version>_x64-setup.exe`

## Building the NSIS Installer (Windows)

`npm run tauri:bundle` (`tauri build --config src-tauri/tauri.bundle.conf.json`) executes `scripts/prepare-bundle.ps1` (`beforeBuildCommand`), which:
1. Builds the frontend (`npm run build`) and the `hover-monitor-service` binary (`cargo build -p hover-monitor-service --release`).
2. Stages `hover-monitor-service.exe`, the PawnIO module blobs (`AMDFamily17.bin`, `IntelMSR.bin`), and `PawnIO_setup.exe` into the gitignored `src-tauri/resources/` directory.
3. Caches third-party redistributables in `vendor/` and verifies pinned SHA-256 checksums for every file (the build fails on any mismatch).

The installer is `perMachine`: it asks for a single UAC elevation, optionally installs the PawnIO kernel driver, and registers/starts `HoverMonitorService` (repaired on uninstall via NSIS hooks in `src-tauri/windows/hooks.nsh`).

- **Interactive install**: if no PawnIO install is detected and the CPU is AMD or Intel, a prompt offers to install the bundled `PawnIO_setup.exe` silently. Decline it if you use strict anti-cheat (e.g. FACEIT). `HoverMonitorService` is only registered when `C:\Program Files\PawnIO\PawnIOLib.dll` is present.
- **Silent install (`Hover Monitor_..._x64-setup.exe /S`)**: no prompts; the PawnIO driver is not installed automatically. If PawnIO is already present, `HoverMonitorService` is registered and started normally.

## Optional: Tier 1 PawnIO Setup (Windows without RTSS)

The installer handles this automatically. For the portable (`--no-bundle`) build, to read AMD Ryzen or Intel CPU temperature and package power without running RTSS:
1. Install PawnIO (`C:\Program Files\PawnIO\PawnIOLib.dll`) and place `AMDFamily17.bin` (AMD) or `IntelMSR.bin` (Intel) inside PawnIO's `modules/` directory.
2. Either install `HoverMonitorService` (`sc.exe create HoverMonitorService binPath= "<path>\hover-monitor-service.exe"` …) so the widget works unprivileged, or run the application as Administrator; otherwise it automatically falls back to RTSS or Standalone NVML + Win32 mode.
