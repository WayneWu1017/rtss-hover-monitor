# Hover Monitor — Background PawnIO Service, Intel CPU Telemetry & NSIS Packaging Design

## Intent & Why
Currently, reading CPU temperature and package power on Windows without running RTSS relies on `src-tauri/src/telemetry/win_pawnio.rs`, which:
1. Requires the entire Tauri desktop application to be launched as Administrator so `pawnio_open` succeeds.
2. Only supports AMD Ryzen processors (`AMDFamily17.bin` + AMD SMN/MSR registers), leaving Intel CPUs without PawnIO temperature/power telemetry.
3. Has no installer bundling (`bundle.active = false` in `src-tauri/tauri.conf.json`), requiring users to manually install PawnIO, copy `.bin` modules, and manage privileges.

Moving PawnIO access into a dedicated `SYSTEM`-privileged Windows Service (`hover-monitor-service.exe`) communicating over an On-demand Named Pipe lets the foreground Tauri widget run with standard user privileges while receiving real-time CPU telemetry on both AMD and Intel machines, packaged into a single NSIS installer.

## Goals & Non-Goals
- **Goals:**
  - Extract PawnIO driver interaction and CPU vendor detection into a shared library crate (`pawnio-core`) with zero Tauri/WebView dependencies.
  - Add Intel CPU telemetry support via `IntelMSR.bin` (`IA32_TEMPERATURE_TARGET` `0x1A2`, `IA32_PACKAGE_THERM_STATUS` `0x1B1`, `MSR_RAPL_POWER_UNIT` `0x606`, `MSR_PKG_ENERGY_STATUS` `0x611`), alongside existing AMD Ryzen support (`AMDFamily17.bin`).
  - Implement a lightweight `SYSTEM`-privileged Windows Service (`hover-monitor-service.exe`) that opens a Named Pipe (`\\.\pipe\HoverMonitorPawnIO`) with an SDDL allowing non-elevated local users read/write access, reading PawnIO on-demand per request (zero idle background polling).
  - Update `TelemetryCollector` on Windows to query the Named Pipe first (Tier 1a), keep direct in-process `PawnIoReader` as a portable Admin fallback (Tier 1b), and preserve RTSS (Tier 2) and Standalone NVML+Win32 (Tier 3) fallbacks.
  - Configure Tauri v2 NSIS `perMachine` bundling (`bundle.active = true`) with lifecycle hooks (`NSIS_HOOK_PREINSTALL`, `NSIS_HOOK_POSTINSTALL`, `NSIS_HOOK_PREUNINSTALL`) to detect hardware/existing PawnIO, optionally install `PawnIO_setup.exe -install -silent`, and register/start/stop/remove `HoverMonitorService`.
- **Non-Goals:**
  - Do not add code signing certificates yet (SignPath.io open-source signing will be integrated later on top of this build/bundle setup).
  - Do not implement native AMD Radeon or Intel Arc GPU telemetry in this phase (non-NVIDIA GPUs continue to rely on RTSS when available).
  - Do not modify Linux telemetry (`src-tauri/src/telemetry/linux.rs`) or frontend UI layout (`src/App.svelte`).

## Constraints
- Foreground Tauri process (`rtss-hover-monitor.exe`) must run cleanly as a standard unprivileged user with no UAC prompt on startup.
- Service binary (`hover-monitor-service.exe`) must not link `tauri` or WebView2 dependencies; it must build as a small standalone Windows binary in a Cargo workspace.
- Named Pipe security descriptor must restrict access to `SYSTEM`, `Administrators`, and `Authenticated Users` (no anonymous/network `Everyone` access) and use `PIPE_REJECT_REMOTE_CLIENTS` when supported.
- When `HoverMonitorService` is stopped, uninstalled, or PawnIO is declined/blocked (e.g., strict anti-cheat), `TelemetryCollector` must fall back to Tier 1b / Tier 2 / Tier 3 within <= 50ms without blocking the 1Hz UI loop, and back off pipe retries for 5 seconds on missing pipe.
- External redistributables (`PawnIO_setup.exe`, `AMDFamily17.bin`, `IntelMSR.bin`) must not be modified; official binaries/modules are fetched or staged with SHA-256 verification outside git history (gitignored staging path) or verified before bundling.

## Approaches Considered
1. **Service-to-UI IPC — On-Demand Named Pipe (Chosen) vs. Background Polling + Shared Memory:**
   - *Chosen (On-Demand Named Pipe):* The service blocks on `ConnectNamedPipe` (zero CPU/timer wakeups when the desktop widget is closed) and reads PawnIO MSR/SMN registers only when the widget sends a 1Hz request. RAPL energy `dt` is measured accurately between client requests, and there is no double-sampling lag.
   - *Rejected (Shared Memory):* Requires the service to poll MSRs continuously every second even when the widget is closed or asleep, or requires adding separate wakeup events.
2. **Privilege Elevation — Dedicated `SYSTEM` Windows Service (Chosen) vs. UAC Manifest / Scheduled Task:**
   - *Chosen (Windows Service):* Standard security boundary used by hardware monitors; keeps the WebView2 UI unprivileged, avoids UAC prompts on every launch, and avoids running Chromium/WebView2 elevated.
   - *Rejected (UAC / Task Scheduler):* Running a WebView2 process elevated expands attack surface and triggers UAC friction.
3. **NSIS Customization — Tauri `installerHooks` (`hooks.nsh`) (Chosen) vs. Forking Full `installer.nsi` Template:**
   - *Chosen (`installerHooks`):* Uses `perMachine` + `NSIS_HOOK_PREINSTALL` / `NSIS_HOOK_POSTINSTALL` / `NSIS_HOOK_PREUNINSTALL` with a `MessageBox MB_YESNO` prompt (only shown when CPU is AMD/Intel and `PawnIOLib.dll` is not already installed, and skipped in `/S` silent installs). Avoids maintaining an ~800-line fork of Tauri's upstream NSIS template.

## Architecture
### 1. Cargo Workspace Layout (`src-tauri/Cargo.toml`)
Convert `src-tauri/Cargo.toml` into a Cargo workspace with three members:
- `pawnio-core` (`src-tauri/pawnio-core/`):
  - `cpuid.rs`: Detects CPU vendor (`CpuVendor::Amd`, `CpuVendor::Intel`, `CpuVendor::Other`) and AMD family (`is_zen5`).
  - `telemetry.rs`: Pure register-decoding math (testable cross-platform without hardware) + `PawnIoEngine` (loads `PawnIOLib.dll` and either `AMDFamily17.bin` or `IntelMSR.bin` based on `CpuVendor`, tracks RAPL `prev_energy` delta, returns `CpuTelemetrySample`).
  - `protocol.rs`: Fixed `#[repr(C)]` binary wire struct (`PawnIoWireReply` with magic `0x5049_4F31` `"PIO1"`, version `1`, `flags`, `cpu_temp_c`, `cpu_power_w`, `cpu_clock_mhz`, `vendor`) + encode/decode helpers (no `serde` dependency needed inside IPC).
  - `pipe.rs` (`#[cfg(windows)]`): Pipe server (SDDL `"D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)"`, `PIPE_REJECT_REMOTE_CLIENTS`) and pipe client with 50ms timeout.
- `hover-monitor-service` (`src-tauri/pawnio-service/`):
  - Uses `windows-service` (`0.8`) to register `HoverMonitorService`, handle `Stop`/`Shutdown` cleanly via an atomic flag + dummy pipe connection or overlapped wait to unblock `ConnectNamedPipe`, and serve `PawnIoEngine` snapshots over `\\.\pipe\HoverMonitorPawnIO`.
- `rtss-hover-monitor` (`src-tauri/`):
  - Depends on `pawnio-core`. `win_pawnio.rs` tries `PawnIoPipeClient` (with 5s cooldown on `NotFound`) first, then falls back to direct `PawnIoEngine` if the user runs a portable `.exe` elevated.

### 2. Intel CPU Telemetry Math (`pawnio-core/src/telemetry.rs`)
When `CpuVendor::Intel`:
- Load `IntelMSR.bin` (from `<exe_dir>/modules/IntelMSR.bin` or `C:\Program Files\PawnIO\modules\IntelMSR.bin`).
- Read `MSR_TEMPERATURE_TARGET` (`0x1A2`) once at init: `tj_max = ((val >> 16) & 0xFF) as f64` (default `100.0` if `0` or outside `50.0..=125.0`).
- Read `IA32_PACKAGE_THERM_STATUS` (`0x1B1`): `dts = ((val >> 16) & 0x7F) as f64`, `temp = tj_max - dts` (accepted if `0.0 < temp < 130.0`).
- Read `MSR_RAPL_POWER_UNIT` (`0x606`) once at init: `esu = ((val >> 8) & 0x1F) as u32`, `energy_unit = 1.0 / (1u64 << esu) as f64`.
- Read `MSR_PKG_ENERGY_STATUS` (`0x611`) per sample: 32-bit wrapping delta `* energy_unit / dt` (clamped `0.0..=500.0` W).
- Leave `cpu_clock_mhz` `None` on Intel (or read via `win_native.rs` `CallNtPowerInformation`, which already populates `cpu_clock_mhz`).

### 3. Build & NSIS Packaging (`src-tauri/tauri.conf.json`, `scripts/`, `src-tauri/windows/hooks.nsh`)
- `scripts/prepare-bundle.ps1` (run manually or from `beforeBuildCommand` when bundling):
  - Builds `hover-monitor-service.exe` (`cargo build --manifest-path src-tauri/Cargo.toml -p hover-monitor-service --release`).
  - Stages `hover-monitor-service.exe`, `AMDFamily17.bin`, `IntelMSR.bin`, and `PawnIO_setup.exe` into `src-tauri/resources/` (verifying SHA-256 checksums for external binaries).
- `src-tauri/tauri.conf.json`:
  - Enable `"bundle": { "active": true, "targets": ["nsis"], "resources": { ... }, "windows": { "nsis": { "installMode": "perMachine", "installerHooks": "./windows/hooks.nsh" } } }`.
- `src-tauri/windows/hooks.nsh`:
  - `NSIS_HOOK_PREINSTALL`: `nsExec::ExecToLog '"$SYSDIR\sc.exe" stop HoverMonitorService'` and `delete HoverMonitorService` (ignoring missing-service exit codes) so binary replacement never fails with file-in-use.
  - `NSIS_HOOK_POSTINSTALL`:
    1. Check if `C:\Program Files\PawnIO\PawnIOLib.dll` exists.
    2. If missing, read `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0\VendorIdentifier`; if `AuthenticAMD` or `GenuineIntel` (and not silent `/S`), ask via `MessageBox MB_YESNO|MB_ICONQUESTION` whether to install the PawnIO kernel driver for CPU temperature & power; on Yes, run `"$INSTDIR\redist\PawnIO_setup.exe" -install -silent`.
    3. Register `HoverMonitorService` (`binPath= "\"$INSTDIR\hover-monitor-service.exe\"" start= auto`, description + failure restart policy) and start it (`sc.exe start HoverMonitorService`).
  - `NSIS_HOOK_PREUNINSTALL`: Stop and delete `HoverMonitorService` before removing files.

## Verification
- Unit tests (`cargo test --manifest-path src-tauri/Cargo.toml --workspace`):
  - Wire protocol round-trip & invalid magic/truncated buffer rejection.
  - Intel & AMD MSR/SMN pure math decoding (TjMax margin, wrapping 32-bit RAPL delta, Zen4 vs Zen5 P-state, bounds checks).
  - Windows Named Pipe client/server loopback test under `#[cfg(windows)]` (verifies `PawnIoWireReply` exchange, short timeout when server absent).
- Integration verification on Windows (AMD and/or Intel):
  1. Build NSIS installer (`npm run tauri build`).
  2. Install on a standard Windows machine -> verify UAC prompt once for installer, `HoverMonitorService` running as `SYSTEM`, and `Hover Monitor.exe` launching as normal user while displaying `PawnIO` CPU temp/power.
  3. Stop `HoverMonitorService` (`sc stop HoverMonitorService`) -> verify foreground widget falls back cleanly to RTSS/Standalone within 1s without crashing or freezing; start service again -> verify widget recovers `pawnio-service` within 5s.
  4. Uninstall -> verify `HoverMonitorService` is stopped and removed cleanly.
