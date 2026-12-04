# Background PawnIO Service, Intel CPU Telemetry & NSIS Packaging Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Run PawnIO kernel telemetry inside a `SYSTEM`-privileged Windows Service over an On-demand Named Pipe, add Intel CPU temperature/power support alongside AMD Ryzen, and package the widget, service, modules, and optional PawnIO installer into a Tauri v2 NSIS installer.

**Architecture:** Convert `src-tauri/Cargo.toml` into a Cargo workspace containing `pawnio-core` (CPU vendor detection, AMD/Intel register decoding, PawnIO DLL/module loader, fixed binary wire protocol, and Named Pipe server/client), `hover-monitor-service` (a lightweight `windows-service` binary with zero Tauri/WebView dependencies), and the existing `rtss-hover-monitor` desktop app. `src-tauri/src/telemetry/win_pawnio.rs` queries the `\\.\pipe\HoverMonitorPawnIO` service first (with a 5s cooldown on disconnect) and retains direct in-process `PawnIoEngine` as an elevated portable fallback, while Tauri v2 `perMachine` NSIS `installerHooks` handle service lifecycle and optional silent PawnIO installation.

**Tech Stack:** Rust (2021 edition), Tauri v2 (`nsis` bundler), `windows-sys 0.59`, `windows-service 0.8`, PowerShell (bundle staging script), NSIS (`hooks.nsh`).

**Spec:** [2026-12-04-pawnio-service-intel-packaging-design.md](../specs/2026-12-04-pawnio-service-intel-packaging-design.md)

## Global Constraints
- Foreground `rtss-hover-monitor.exe` must run as a standard unprivileged user with no UAC elevation manifest.
- `hover-monitor-service.exe` must not depend on `tauri` or WebView2 crates.
- Named Pipe `\\.\pipe\HoverMonitorPawnIO` must use SDDL `D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)` and `PIPE_REJECT_REMOTE_CLIENTS` (no anonymous/Everyone/remote access).
- Pipe client calls must complete or time out within 50ms, backing off for 5 seconds when the pipe is absent so Tier 2 (`rtss`) and Tier 3 (`nvml`) fallbacks stay responsive.
- Do not modify official redistributables (`PawnIO_setup.exe`, `AMDFamily17.bin`, `IntelMSR.bin`); verify SHA-256 checksums before bundling.
- Compile and pass `cargo test --manifest-path src-tauri/Cargo.toml --workspace`, `npm run check`, and `npm run build`.

## Review Focus
- **Intel `MSR_TEMPERATURE_TARGET` (`0x1A2`) returning `0` or corrupt TjMax:** Must fall back to `100.0` °C rather than emitting negative CPU temperatures (`test_decode_intel_temp_tjmax_fallback`).
- **32-bit RAPL `MSR_PKG_ENERGY_STATUS` (`0x611`) wrap-around and tiny `dt`:** Wrapping subtraction must handle `curr < prev` accurately, and `dt <= 0.1` or `watts > 500.0` must be ignored without poisoning `last_power_w` (`test_rapl_power_wrapping_and_bounds`).
- **Corrupted, truncated, or version-mismatched Named Pipe payload:** `PawnIoWireReply::decode` must return `None` without panicking or passing NaN/garbage values (`test_wire_reply_rejects_invalid_and_truncated`).
- **Service absent or stopped while UI is running:** `PawnIoReader::fill` must back off for 5s on `NotFound`, never block > 50ms, and recover automatically once `HoverMonitorService` starts (`test_pipe_client_missing_server_fast_timeout_and_cooldown`).
- **Upgrading or uninstalling while `HoverMonitorService` is running:** `NSIS_HOOK_PREINSTALL` and `NSIS_HOOK_PREUNINSTALL` must stop and delete `HoverMonitorService` before copying or deleting files.

---

### Task 1: Workspace Scaffold & `pawnio-core` CPUID, Register Math & Wire Protocol

**Files:**
- Create: `src-tauri/pawnio-core/Cargo.toml`
- Create: `src-tauri/pawnio-core/src/lib.rs`
- Create: `src-tauri/pawnio-core/src/cpuid.rs`
- Create: `src-tauri/pawnio-core/src/protocol.rs`
- Create: `src-tauri/pawnio-core/src/telemetry.rs`
- Modify: `src-tauri/Cargo.toml` (add `[workspace]` members `["pawnio-core"]` for now; `pawnio-service` added in Task 3)

**Interfaces:**
- Produces in `pawnio-core`:
  - `pub enum CpuVendor { Amd, Intel, Other }`
  - `pub fn detect_cpu_vendor() -> CpuVendor`
  - `pub fn detect_amd_zen5() -> bool`
  - `pub struct CpuTelemetrySample { pub cpu_temp_c: Option<f64>, pub cpu_power_w: Option<f64>, pub cpu_clock_mhz: Option<f64>, pub vendor: CpuVendor }`
  - `pub struct PawnIoWireReply` with `pub const WIRE_MAGIC: u32 = 0x5049_4F31;`, `pub const WIRE_VERSION: u16 = 1;`, `pub const WIRE_SIZE: usize = 32;`
  - `pub fn PawnIoWireReply::encode(&self) -> [u8; 32]`
  - `pub fn PawnIoWireReply::decode(bytes: &[u8]) -> Option<Self>`
  - `pub fn PawnIoWireReply::from_sample(sample: &CpuTelemetrySample, driver_ready: bool) -> Self`
  - `pub fn PawnIoWireReply::into_sample(self) -> Option<CpuTelemetrySample>`
  - Pure math functions in `telemetry.rs`:
    - `pub fn decode_amd_tctl_temp(raw_smn: u64) -> Option<f64>`
    - `pub fn decode_amd_pstate_mhz(pstate: u64, is_zen5: bool) -> Option<f64>`
    - `pub fn decode_intel_tjmax(msr_temp_target: u64) -> f64`
    - `pub fn decode_intel_pkg_temp(msr_pkg_therm_status: u64, tjmax_c: f64) -> Option<f64>`
    - `pub fn decode_rapl_energy_unit(msr_rapl_unit: u64) -> Option<f64>`
    - `pub fn compute_rapl_watts(prev_raw: u32, curr_raw: u32, dt_secs: f64, energy_unit: f64) -> Option<f64>`

- [ ] **Step 1: Create `src-tauri/pawnio-core/Cargo.toml` and register `[workspace]` in `src-tauri/Cargo.toml`.**
  - `pawnio-core` targets `windows-sys` (`0.59`) only under `[target.'cfg(windows)'.dependencies]` (`Win32_Foundation`, `Win32_Security`, `Win32_Security_Authorization`, `Win32_Storage_FileSystem`, `Win32_System_IO`, `Win32_System_LibraryLoader`, `Win32_System_Pipes`, `Win32_System_Threading`) so pure tests run on any OS.

- [ ] **Step 2: Write unit tests first** in `src-tauri/pawnio-core/src/protocol.rs` and `src-tauri/pawnio-core/src/telemetry.rs`:
  - `test_wire_reply_round_trip`: encodes `CpuTelemetrySample { cpu_temp_c: Some(62.5), cpu_power_w: Some(48.2), cpu_clock_mhz: Some(5150.0), vendor: CpuVendor::Intel }`, decodes back, asserts exact equality.
  - `test_wire_reply_rejects_invalid_and_truncated`: asserts `decode(&[])`, `decode(&[0u8; 31])`, wrong magic, wrong version, and `NaN` fields all return `None` or sanitize non-finite floats.
  - `test_decode_amd_tctl_and_pstate`: tests normal Tctl, bit-19 `-49.0` offset (`0x80000`), Zen4 `200 * FID / DID`, and Zen5 `5 * FID`.
  - `test_decode_intel_temp_tjmax_fallback`: verifies `0x1A2` TjMax `100` (`0x0064_0000`) with `0x1B1` margin `35` (`0x0023_0000`) -> `65.0` °C; verifies `0x1A2 = 0` falls back to `100.0` °C TjMax; verifies out-of-range temperature returns `None`.
  - `test_rapl_power_wrapping_and_bounds`: tests `prev = 0xFFFF_F000`, `curr = 0x0000_1000`, `dt = 1.0`, `unit = 1.0 / 65536.0`; verifies `dt = 0.05` and `watts = 900.0` return `None`.

- [ ] **Step 3: Run tests to verify failure before implementation:**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml -p pawnio-core`
  - Expected: FAIL (modules/functions not yet implemented).

- [ ] **Step 4: Implement `cpuid.rs`, `protocol.rs`, and pure math helpers in `telemetry.rs`.**
  - `cpuid.rs`: `__cpuid(0)` compares `ebx/edx/ecx` 12-byte vendor string against `"AuthenticAMD"` / `"GenuineIntel"`; `detect_amd_zen5` checks family `0x1A`.
  - `protocol.rs`: fixed 32-byte little-endian layout (`magic: u32`, `version: u16`, `flags: u8`, `vendor: u8`, `cpu_temp_c: f64`, `cpu_power_w: f64`, `cpu_clock_mhz: f64`), using `f64::NAN` for `None` on the wire and converting `!val.is_finite()` back to `None` on `decode`.
  - `telemetry.rs`: implement the 6 pure math functions using the exact bit masks from the spec (`0x1A2` bits `[23:16]`, `0x1B1` bits `[22:16]`, `0x606` bits `[12:8]`, `0x611` 32-bit wrapping delta).

- [ ] **Step 5: Run tests to verify pass:**
  - Run: `cargo test --manifest-path src-tauri/Cargo.toml -p pawnio-core`
  - Expected: PASS (all unit tests green).

- [ ] **Step 6: Commit:**
  - `git add src-tauri/Cargo.toml src-tauri/pawnio-core`
  - `git commit -m "feat(pawnio-core): add CPUID detection, AMD/Intel MSR math, and wire protocol"`

---

### Task 2: PawnIO Engine (AMD + Intel) & Windows Named Pipe Transport (`pawnio-core`)

**Files:**
- Modify: `src-tauri/pawnio-core/src/telemetry.rs` (add `PawnIoEngine` under `#[cfg(windows)]`)
- Create: `src-tauri/pawnio-core/src/pipe.rs` (`#[cfg(windows)]`)
- Modify: `src-tauri/pawnio-core/src/lib.rs` (export `PawnIoEngine`, `pipe`)

**Interfaces:**
- Consumes from Task 1: `CpuVendor`, `detect_cpu_vendor`, `detect_amd_zen5`, `CpuTelemetrySample`, `PawnIoWireReply`, and the 6 pure math helpers.
- Produces in `pawnio-core`:
  - `pub const PIPE_NAME: &str = r"\\.\pipe\HoverMonitorPawnIO";`
  - `pub struct PawnIoEngine` (`#[cfg(windows)]`):
    - `pub fn new() -> Self`
    - `pub fn read_sample(&mut self) -> Option<CpuTelemetrySample>`
  - `pub mod pipe` (`#[cfg(windows)]`):
    - `pub struct PipeServer` (`pub fn create() -> std::io::Result<Self>`, `pub fn serve_once(&self, handler: impl FnOnce() -> PawnIoWireReply) -> std::io::Result<()>`)
    - `pub fn wake_pipe_for_shutdown()` (connects briefly as a local client to unblock `ConnectNamedPipe` on service stop)
    - `pub struct PawnIoPipeClient` (`pub fn new() -> Self`, `pub fn fetch(&mut self) -> Option<CpuTelemetrySample>`)

- [ ] **Step 1: Write Windows Named Pipe loopback and cooldown tests** in `src-tauri/pawnio-core/src/pipe.rs` (`#[cfg(all(test, windows))]`):
  - `test_pipe_client_missing_server_fast_timeout_and_cooldown`: calls `client.fetch()` against an unused pipe name, asserts it returns `None` in `< 100ms`, and asserts a second immediate call hits the 5-second cooldown (`cooldown_active() == true`).
  - `test_pipe_server_client_roundtrip`: spawns a thread with `PipeServer::create_named(&test_pipe)`, serves one `PawnIoWireReply` with `cpu_temp_c = Some(58.0)` and `cpu_power_w = Some(42.5)`, calls `fetch_from(&test_pipe)` from `PawnIoPipeClient`, asserts values match.

- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml -p pawnio-core pipe` to verify failure before implementation.**

- [ ] **Step 3: Implement `PawnIoEngine` in `src-tauri/pawnio-core/src/telemetry.rs` (`#[cfg(windows)]`).**
  - At `try_init()`:
    - Detect `CpuVendor`; return `false` immediately for `CpuVendor::Other`.
    - Locate `PawnIOLib.dll` (`<exe_dir>\PawnIOLib.dll` or `C:\Program Files\PawnIO\PawnIOLib.dll`).
    - Locate module blob (`AMDFamily17.bin` for `Amd`, `IntelMSR.bin` for `Intel`) in `<exe_dir>\modules\<file>`, `<exe_dir>\<file>`, `modules\<file>`, or `C:\Program Files\PawnIO\modules\<file>`.
    - Load DLL, call `pawnio_open` + `pawnio_load`.
    - For `Amd`: cache `energy_unit` from `AMD_MSR_RAPL_UNIT` (`0xC001_0299`).
    - For `Intel`: cache `tjmax_c` from `MSR_TEMPERATURE_TARGET` (`0x1A2`) and `energy_unit` from `MSR_RAPL_POWER_UNIT` (`0x606`).
  - At `read_sample()`:
    - Dispatch on `self.vendor`: AMD reads SMN `0x59800`, MSR `0xC001_029B`, MSR `0xC001_0293`; Intel reads MSR `0x1B1` and MSR `0x611`.

- [ ] **Step 4: Implement `src-tauri/pawnio-core/src/pipe.rs` (`#[cfg(windows)]`).**
  - Server builds `SECURITY_ATTRIBUTES` via `ConvertStringSecurityDescriptorToSecurityDescriptorW` with `SDDL = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)"` (freed with `LocalFree`), creating pipe with `PIPE_ACCESS_DUPLEX`, `PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS`, max 4 instances, 64-byte buffers.
  - Client uses `CreateFileW` (`GENERIC_READ | GENERIC_WRITE`) with `WaitNamedPipeW(..., 50)` when `ERROR_PIPE_BUSY`, sends a 4-byte request (`b"GET\0"`), reads `WIRE_SIZE` (32 bytes), decodes `PawnIoWireReply`, and tracks `last_miss: Option<Instant>` with `COOLDOWN = Duration::from_secs(5)` on `ERROR_FILE_NOT_FOUND` / `ERROR_ACCESS_DENIED`.

- [ ] **Step 5: Run `cargo test --manifest-path src-tauri/Cargo.toml -p pawnio-core` and confirm all tests PASS.**

- [ ] **Step 6: Commit:**
  - `git add src-tauri/pawnio-core`
  - `git commit -m "feat(pawnio-core): implement AMD/Intel PawnIoEngine and Windows Named Pipe IPC"`

---

### Task 3: `hover-monitor-service` Windows Service Binary (`src-tauri/pawnio-service/`)

**Files:**
- Create: `src-tauri/pawnio-service/Cargo.toml`
- Create: `src-tauri/pawnio-service/src/main.rs`
- Modify: `src-tauri/Cargo.toml` (add `"pawnio-service"` to `[workspace].members`)

**Interfaces:**
- Consumes from `pawnio-core`: `PawnIoEngine`, `PawnIoWireReply`, `pipe::PipeServer`, `pipe::wake_pipe_for_shutdown`.
- Produces binary: `hover-monitor-service.exe` (Windows Service name `"HoverMonitorService"`).

- [ ] **Step 1: Create `src-tauri/pawnio-service/Cargo.toml`** depending on `pawnio-core = { path = "../pawnio-core" }` and `[target.'cfg(windows)'.dependencies] windows-service = "0.8"`. Update `src-tauri/Cargo.toml` `[workspace].members = ["pawnio-core", "pawnio-service"]`.

- [ ] **Step 2: Write unit tests in `src-tauri/pawnio-service/src/main.rs`** covering `--once` / handler smoke logic (`test_service_reply_builder_without_driver` verifying that when `PawnIoEngine` cannot open a driver, `build_reply(&mut engine)` still returns a valid encoded `PawnIoWireReply` with `driver_ready = false` rather than panicking).

- [ ] **Step 3: Run `cargo test --manifest-path src-tauri/Cargo.toml -p hover-monitor-service` to verify failure before implementation.**

- [ ] **Step 4: Implement `src-tauri/pawnio-service/src/main.rs`**:
  - Under `#[cfg(windows)]`:
    - Support `--console` CLI flag for local debugging without SCM, plus default `service_dispatcher::start("HoverMonitorService", ffi_service_main)`.
    - Register `ServiceControlHandler` listening for `ServiceControl::Stop` and `ServiceControl::Shutdown`, setting `shutdown_flag: Arc<AtomicBool>` and calling `wake_pipe_for_shutdown()` so `ConnectNamedPipe` exits immediately without waiting for a timeout.
    - Initialize `PawnIoEngine::new()` lazily or inside the service loop; on each pipe request (`PipeServer::serve_once`), read `PawnIoEngine::read_sample()` and respond with `PawnIoWireReply`.
    - Report `ServiceState::Running` and `ServiceState::Stopped` cleanly to SCM.
  - Under `#[cfg(not(windows))]`: provide a tiny stub `fn main() {}` so `--workspace` checks succeed on Linux/macOS CI.

- [ ] **Step 5: Run `cargo check --manifest-path src-tauri/Cargo.toml --workspace` and `cargo test --manifest-path src-tauri/Cargo.toml -p hover-monitor-service`, verify PASS.**

- [ ] **Step 6: Commit:**
  - `git add src-tauri/Cargo.toml src-tauri/pawnio-service`
  - `git commit -m "feat(service): add SYSTEM-privileged hover-monitor-service binary"`

---

### Task 4: Wire Foreground App (`win_pawnio.rs` & `mod.rs`) to Pipe Client + Fallback

**Files:**
- Modify: `src-tauri/Cargo.toml` (add `pawnio-core = { path = "pawnio-core" }` under `[target.'cfg(windows)'.dependencies]`)
- Modify: `src-tauri/src/telemetry/win_pawnio.rs` (replace duplicated DLL/MSR code with thin wrapper around `pawnio_core::pipe::PawnIoPipeClient` + `pawnio_core::PawnIoEngine`)
- Modify: `src-tauri/src/telemetry/mod.rs` (reflect `provider_detail` `"PawnIO Service + NVML"` vs `"PawnIO + NVML"`)

**Interfaces:**
- Consumes from `pawnio-core`: `PawnIoPipeClient`, `PawnIoEngine`, `CpuTelemetrySample`.
- Produces in `src-tauri/src/telemetry/win_pawnio.rs`:
  - `pub enum PawnIoSource { Service, Direct }`
  - `pub struct PawnIoReader`
  - `pub fn PawnIoReader::new() -> Self`
  - `pub fn PawnIoReader::fill(&mut self, snap: &mut TelemetrySnapshot) -> Option<PawnIoSource>`

- [ ] **Step 1: Write unit tests in `src-tauri/src/telemetry/win_pawnio.rs`** (`test_apply_sample_populates_missing_fields_without_overwriting`): verifies `apply_sample` populates `cpu_temp_c`, `cpu_power_w`, and `cpu_clock_mhz` only when `None`, and preserves existing values.

- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml win_pawnio` to verify failure before implementation.**

- [ ] **Step 3: Refactor `src-tauri/src/telemetry/win_pawnio.rs` and update `src-tauri/src/telemetry/mod.rs`**:
  - `PawnIoReader` holds `pipe: PawnIoPipeClient` and `direct: Option<PawnIoEngine>` (lazily created only if pipe misses AND direct fallback hasn't already failed).
  - `PawnIoReader::fill` calls `self.pipe.fetch()` first -> on `Some(sample)` returns `Some(PawnIoSource::Service)`; otherwise tries `direct` -> on `Some(sample)` returns `Some(PawnIoSource::Direct)`; otherwise returns `None` (and `mod.rs` proceeds to Tier 2 RTSS / Tier 3 Standalone).
  - In `mod.rs`, set `snap.provider = "pawnio"` and `snap.provider_detail = "PawnIO Service + NVML"` (for `Service`) or `"PawnIO + NVML"` (for `Direct`).

- [ ] **Step 4: Run `cargo test --manifest-path src-tauri/Cargo.toml --workspace`, verify all tests PASS (including `test_live_collector`).**

- [ ] **Step 5: Commit:**
  - `git add src-tauri/Cargo.toml src-tauri/src/telemetry/win_pawnio.rs src-tauri/src/telemetry/mod.rs`
  - `git commit -m "feat(telemetry): query HoverMonitorService via named pipe with direct fallback"`

---

### Task 5: Bundle Staging Script & Tauri v2 NSIS Installer Configuration

**Files:**
- Create: `scripts/prepare-bundle.ps1`
- Create: `src-tauri/windows/hooks.nsh`
- Modify: `src-tauri/tauri.conf.json`
- Modify: `.gitignore` (ignore `src-tauri/resources/` generated binaries so third-party executables/blobs aren't committed to git)
- Modify: `README.md` (document NSIS build, PawnIO optional install, and `HoverMonitorService`)

**Interfaces:**
- Consumes binary built by Task 3 (`hover-monitor-service.exe`).
- Produces NSIS installer under `src-tauri/target/release/bundle/nsis/Hover Monitor_<ver>_x64-setup.exe`.

- [ ] **Step 1: Add `src-tauri/resources/` to `.gitignore`** so staged `PawnIO_setup.exe`, `*.bin`, and built `hover-monitor-service.exe` stay out of git commits.

- [ ] **Step 2: Create `scripts/prepare-bundle.ps1`**:
  - Runs `npm run build` (or accepts `-SkipFrontend` when called standalone).
  - Builds `cargo build --manifest-path src-tauri/Cargo.toml -p hover-monitor-service --release` and copies `src-tauri/target/release/hover-monitor-service.exe` to `src-tauri/resources/hover-monitor-service.exe`.
  - Reads pinned URLs + expected SHA-256 hashes from a manifest (or local `vendor/` cache) to stage `AMDFamily17.bin`, `IntelMSR.bin` into `src-tauri/resources/modules/` and `PawnIO_setup.exe` into `src-tauri/resources/redist/`, failing loudly if any file is missing or checksum mismatches.

- [ ] **Step 3: Create `src-tauri/windows/hooks.nsh`** implementing:
  - `NSIS_HOOK_PREINSTALL`:
    - `nsExec::ExecToLog '"$SYSDIR\sc.exe" stop HoverMonitorService'`
    - `nsExec::ExecToLog '"$SYSDIR\sc.exe" delete HoverMonitorService'`
    - `Sleep 500`
  - `NSIS_HOOK_POSTINSTALL`:
    - Check `IfFileExists "C:\Program Files\PawnIO\PawnIOLib.dll" register_service check_cpu`
    - `check_cpu`: read `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0` `VendorIdentifier`; if `"AuthenticAMD"` or `"GenuineIntel"`, and `IfSilent` is false, show `MessageBox MB_YESNO|MB_ICONQUESTION "Install PawnIO kernel driver to enable CPU temperature and package power monitoring? (Skip if you use strict anti-cheat such as FACEIT)" IDNO skip_pawnio`; on Yes, run `nsExec::ExecToLog '"$INSTDIR\redist\PawnIO_setup.exe" -install -silent'`.
    - `register_service`: only register/start `HoverMonitorService` if `C:\Program Files\PawnIO\PawnIOLib.dll` exists (or register as `start= auto` with `sc.exe failure HoverMonitorService reset= 86400 actions= restart/5000/restart/5000/""/0`, and `sc.exe start HoverMonitorService`).
  - `NSIS_HOOK_PREUNINSTALL`:
    - `nsExec::ExecToLog '"$SYSDIR\sc.exe" stop HoverMonitorService'`
    - `nsExec::ExecToLog '"$SYSDIR\sc.exe" delete HoverMonitorService'`
    - `Sleep 500`

- [ ] **Step 4: Update `src-tauri/tauri.conf.json`**:
  - Update `"beforeBuildCommand": "powershell -ExecutionPolicy Bypass -File scripts/prepare-bundle.ps1"` (or keep `npm run build` in dev and run `prepare-bundle.ps1` inside `beforeBuildCommand`).
  - Set `"bundle.active": true`, `"bundle.targets": ["nsis"]`, `"bundle.resources"` mapping `resources/hover-monitor-service.exe`, `resources/modules/AMDFamily17.bin`, `resources/modules/IntelMSR.bin`, and `resources/redist/PawnIO_setup.exe`.
  - Add `"bundle.windows.nsis": { "installMode": "perMachine", "installerHooks": "./windows/hooks.nsh" }`.

- [ ] **Step 5: Verify checks and bundle dry-run:**
  - Run `npm run check` and `npm run build` -> Expected: PASS.
  - Run `cargo test --manifest-path src-tauri/Cargo.toml --workspace` -> Expected: PASS.
  - Run `powershell -ExecutionPolicy Bypass -File scripts/prepare-bundle.ps1` + `npm run tauri build` -> Expected: NSIS `*-setup.exe` generated cleanly under `src-tauri/target/release/bundle/nsis/`.

- [ ] **Step 6: Update `README.md`** documenting the NSIS installer build, optional PawnIO installation, `HoverMonitorService`, and portable `.exe` fallback behavior.

- [ ] **Step 7: Commit:**
  - `git add .gitignore scripts/prepare-bundle.ps1 src-tauri/windows/hooks.nsh src-tauri/tauri.conf.json README.md`
  - `git commit -m "build(packaging): add NSIS installer hooks, service registration, and bundle staging"`

---

### Task 6: End-to-End Windows Installer & Runtime Verification

**Files:**
- None (manual + CLI verification on target Windows machines)

- [ ] **Step 1: Fresh install verification (AMD and/or Intel Windows 11/10):**
  - Run the generated `*-setup.exe`, accept the single UAC prompt, accept the PawnIO prompt.
  - Verify `sc.exe qc HoverMonitorService` shows `SERVICE_START_NAME : LocalSystem` and `sc.exe query HoverMonitorService` shows `RUNNING`.
  - Launch `Hover Monitor` from Start Menu as a normal non-admin user -> verify `providerDetail` reports `PawnIO Service + NVML` (or `PawnIO Service` if no NVIDIA GPU) and displays CPU temp/power/clock.

- [ ] **Step 2: Resilience & fallback verification:**
  - Run `sc.exe stop HoverMonitorService` while widget is open -> verify UI switches cleanly to RTSS or Standalone within 5s without freezing.
  - Run `sc.exe start HoverMonitorService` -> verify widget recovers `PawnIO Service` telemetry within 5s.

- [ ] **Step 3: Upgrade & uninstall verification:**
  - Re-run `*-setup.exe` over the running installation -> verify `NSIS_HOOK_PREINSTALL` stops the old service cleanly with zero file-lock errors.
  - Run uninstaller -> verify `sc.exe query HoverMonitorService` returns `1060` (service removed) and install directory is cleaned up.
