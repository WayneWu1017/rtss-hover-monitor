# Ring Pill & I/O Fan Page Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans (or `llm-bridge` `delegate_task` for bounded Rust/Svelte coding tasks) to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the collapsed text pill with a compact 6-metric circular-ring pill and add an in-place Page 2 (`System · I/O & Fan`) inside the expanded panel with NVML GPU fan/enc/dec, Win32 disk/network/uptime, and optional HWiNFO/LHM motherboard fan RPM.

**Architecture:** Extend `TelemetrySnapshot` in Rust and TypeScript with fan, disk, network, encoder/decoder, and uptime fields; keep each collector (`nvml_reader`, `win_native`, `win_sensors`) modular and non-blocking; render `TempRing.svelte` SVG rings in the collapsed pill and a wheel/click two-page switcher in `App.svelte`.

**Tech Stack:** Tauri v2, Rust (`windows-sys 0.59`, `nvml-wrapper 0.10`, `serde_json`), Svelte 5 (`$state`, `$derived`), Tailwind CSS v4, TypeScript.

**Spec:** [2026-12-02-ring-pill-and-io-fan-design.md](../specs/2026-12-02-ring-pill-and-io-fan-design.md)

## Global Constraints
- Preserve existing `296 × 202` expanded card size (`+28px` for context menu) and right-edge anchored window resizing (`resize_anchored`).
- Telemetry collection loop runs every `1000 ms`; all readers must be non-blocking (network/JSON probe timeout `<= 50 ms`, never spawn subprocesses).
- When HWiNFO / LHM is not running, `fans` MUST be empty and CPU/chassis fan row MUST NOT render.
- All new `TelemetrySnapshot` fields must compile cleanly on both `windows` and `linux` targets.

## Review Focus
- `TempRing` percentage clamping (`0%`, `100%`, `null`, `NaN`) must not produce broken SVG `stroke-dashoffset` or `NaN` attributes.
- HWiNFO shared memory parsing on malformed/truncated buffers or missing signature must return `None` safely without out-of-bounds panic.
- Disk / Network counter wraparound or first-sample delta (`dt <= 0` or counter reset) must yield `None`/`0.0` rather than huge spike values or `NaN`.
- Switching `Core` ↔ `I/O & Fan` via wheel or click must NOT trigger window drag (`handleMouseDown`) or collapse while hovering, and collapsing must reset page back to `core`.
- Collapsed pill width (`PILL_SIZE`) must fit `--W` / `295W` / `99°` / `26.4G` without horizontal clipping against the `8px` top-right screen margin.

---

### Task 1: Extend Telemetry Types (Rust & TypeScript) + NVML Fan / Enc / Dec

**Files:**
- Modify: `src-tauri/src/telemetry/types.rs`
- Modify: `src-tauri/src/telemetry/nvml_reader.rs`
- Modify: `src/types.ts`

**Interfaces:**
- Produces in `src-tauri/src/telemetry/types.rs`:
  - `pub struct FanReading { pub label: String, pub rpm: f64 }` (`#[serde(rename_all = "camelCase")]`)
  - `pub struct DiskDriveStat { pub letter: String, pub active_pct: Option<f64>, pub read_mb_s: Option<f64>, pub write_mb_s: Option<f64>, pub free_gb: Option<f64>, pub total_gb: Option<f64> }`
  - New `TelemetrySnapshot` fields: `gpu_fan_pct: Option<f64>`, `gpu_fan_rpm: Option<f64>`, `gpu_enc_pct: Option<f64>`, `gpu_dec_pct: Option<f64>`, `fan_source: Option<String>`, `fans: Vec<FanReading>`, `disks: Vec<DiskDriveStat>`, `net_down_mb_s: Option<f64>`, `net_up_mb_s: Option<f64>`, `uptime_secs: Option<u64>`.
- Produces in `src/types.ts`: matching `FanReading`, `DiskDriveStat`, and `TelemetrySnapshot` TypeScript fields.

- [ ] **Step 1: Add unit test for new `TelemetrySnapshot` defaults and JSON camelCase serialization** in `src-tauri/src/telemetry/mod.rs` (`test_snapshot_serialization_defaults` asserting `fans.is_empty()`, `disks.is_empty()`, and camelCase keys `"gpuFanPct"`, `"netDownMbS"`).
- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml test_snapshot_serialization_defaults` to verify it fails.**
- [ ] **Step 3: Update `src-tauri/src/telemetry/types.rs` and `src/types.ts`** with `FanReading`, `DiskDriveStat`, and the new `TelemetrySnapshot` fields.
- [ ] **Step 4: Update `NvmlReader::fill` in `src-tauri/src/telemetry/nvml_reader.rs`** to populate `gpu_fan_pct` (`dev.fan_speed(0)`), `gpu_enc_pct` (`dev.encoder_utilization()`), and `gpu_dec_pct` (`dev.decoder_utilization()`).
- [ ] **Step 5: Run `cargo test --manifest-path src-tauri/Cargo.toml` and `npm run check`**, confirm PASS.

---

### Task 2: Windows Native Disk I/O, Free Space, Network Throughput & Uptime

**Files:**
- Modify: `src-tauri/Cargo.toml` (enable `Win32_System_Performance`, `Win32_Storage_FileSystem`, `Win32_NetworkManagement_IpHelper`, `Win32_NetworkManagement_Ndis` on `windows-sys`)
- Create: `src-tauri/src/telemetry/win_io.rs`
- Modify: `src-tauri/src/telemetry/mod.rs`

**Interfaces:**
- Produces in `src-tauri/src/telemetry/win_io.rs`:
  - `pub struct WinIoReader { ... }` with `pub fn new() -> Self` and `pub fn fill(&mut self, snap: &mut TelemetrySnapshot)`
  - Pure helper `pub(crate) fn compute_rate_mb_s(prev: u64, curr: u64, dt_secs: f64) -> Option<f64>` (handles `dt_secs <= 0.05` and counter wrap/reset `curr < prev` safely).
  - Pure helper `pub(crate) fn normalize_drive_letter(raw: &str) -> Option<String>` (keeps `C:`, `D:`, skips `_Total` and `HarddiskVolume*`).

- [ ] **Step 1: Write unit tests in `src-tauri/src/telemetry/win_io.rs`** (`test_compute_rate_mb_s_normal_and_reset`, `test_normalize_drive_letter`, and live `test_win_io_reader_collects_uptime_and_disks`).
- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml win_io` to verify failure.**
- [ ] **Step 3: Add `windows-sys` features in `src-tauri/Cargo.toml` and implement `WinIoReader`** using PDH `\LogicalDisk(*)` counters (`% Disk Time`, `Disk Read Bytes/sec`, `Disk Write Bytes/sec`), `GetDiskFreeSpaceExW`, `GetIfTable2` / `FreeMibTable` (filtering connected non-loopback interfaces), and `GetTickCount64`.
- [ ] **Step 4: Wire `win_io: win_io::WinIoReader` into `TelemetryCollector`** in `src-tauri/src/telemetry/mod.rs` inside `collect_windows()`.
- [ ] **Step 5: Run `cargo test --manifest-path src-tauri/Cargo.toml`** and verify all tests PASS.

---

### Task 3: Optional HWiNFO Shared Memory & LibreHardwareMonitor Fan Reader

**Files:**
- Create: `src-tauri/src/telemetry/win_sensors.rs`
- Modify: `src-tauri/src/telemetry/mod.rs`

**Interfaces:**
- Produces in `src-tauri/src/telemetry/win_sensors.rs`:
  - `pub struct WinSensorReader { ... }` with `pub fn new() -> Self` and `pub fn fill(&mut self, snap: &mut TelemetrySnapshot)`
  - Pure parser `pub(crate) fn parse_hwinfo_sm2(bytes: &[u8]) -> Option<(Vec<FanReading>, Option<f64>)>` (extracts motherboard/CPU fan RPMs and optional GPU fan RPM; returns `None` on invalid signature or truncated bounds).
  - Pure parser `pub(crate) fn parse_lhm_json(json_str: &str) -> Vec<FanReading>` (walks LHM `data.json` tree for `Fan` nodes excluding GPU fans, parses `"1,180 RPM"` / `"1180 RPM"`).

- [ ] **Step 1: Write unit tests in `src-tauri/src/telemetry/win_sensors.rs`** covering:
  - Invalid/truncated HWiNFO SM2 byte buffer returns `None`.
  - Valid synthetic HWiNFO SM2 buffer extracts CPU/Chassis RPMs and ignores `0 RPM` or invalid entries.
  - Sample LHM JSON tree extracts CPU/System fan RPMs and ignores non-fan nodes.
- [ ] **Step 2: Run `cargo test --manifest-path src-tauri/Cargo.toml win_sensors` to verify failure.**
- [ ] **Step 3: Implement `WinSensorReader`** in `src-tauri/src/telemetry/win_sensors.rs`:
  - Check `Global\HWiNFO_SENS_SM2` then `HWiNFO_SENS_SM2` via `OpenFileMappingW` + `MapViewOfFile`.
  - If HWiNFO yields no fans, probe `127.0.0.1:8085` (`/data.json`) with `TcpStream::connect_timeout(..., Duration::from_millis(40))` and `read_timeout = 50ms` (with a cooldown, e.g. re-probe every 5s when unavailable so idle overhead is near zero).
  - Populate `snap.fans` (up to 2–3 labeled entries) and `snap.fan_source` (`"HWiNFO"` or `"LHM"`), plus `snap.gpu_fan_rpm` if still `None`.
- [ ] **Step 4: Wire `win_sensors` into `TelemetryCollector::collect_windows()`** in `src-tauri/src/telemetry/mod.rs`.
- [ ] **Step 5: Run `cargo test --manifest-path src-tauri/Cargo.toml`** and verify PASS.

---

### Task 4: Frontend `TempRing.svelte`, Ring Pill, and Two-Page Expanded Switcher

**Files:**
- Create: `src/lib/TempRing.svelte`
- Create: `src/lib/formatters.ts` (pure formatting & threshold helpers so unit/type checks stay clean)
- Modify: `src/App.svelte`

**Interfaces:**
- Produces in `src/lib/TempRing.svelte`: props `{ pct: number | null; tempC: number | null; accent: "cpu" | "gpu"; size?: number }`.
- Produces in `src/lib/formatters.ts`: `fmtRate(mbps: number | null): string`, `fmtUptime(secs: number | null): string`, `severityColor(...)`, `clampPct(pct: number | null): number`.

- [ ] **Step 1: Create `src/lib/formatters.ts` and `src/lib/TempRing.svelte`** matching the Figma spec (`28 × 28 px` SVG ring, `stroke-width: 3`, 12 o'clock clockwise arc, cyan/emerald base track, amber `>= 65°C / >= 75%`, red `>= 75°C / >= 85%`, `tabular-nums` center temp `58°` or `--°`).
- [ ] **Step 2: Update collapsed pill in `src/App.svelte`**:
  - Replace `pillSummary` text with `[ StatusDot · totalPowerW (or --W) · CPU TempRing · GPU TempRing · ramUsedGb ]`.
  - Update `PILL_SIZE` (measure exact rendered width ~`184 × 40`, verify no clipping on max strings like `295W` / `99°` / `31.8G`).
- [ ] **Step 3: Add Two-Page Switcher in `src/App.svelte` expanded view**:
  - Add `let expandedPage = $state<"core" | "io">("core");`, reset to `"core"` in `setExpanded(false)`.
  - Add `onwheel` handler on the expanded card to toggle `"core" <-> "io"`, plus clickable `[ ● Core | ○ I/O ]` footer toggle (and guard `handleMouseDown` so clicking buttons/switcher does not start window drag).
  - Render `Page 2: SYSTEM · I/O & FAN` inside the exact `296 × 202` card:
    - `GPU Fan` (`gpuFanPct` / `gpuFanRpm`)
    - `CPU / Sys` (only rendered when `snap.fans.length > 0`)
    - Up to 2 `Disk` rows (`activePct` + `R / W`)
    - `Network` (`↓` / `↑ MB/s`)
    - `GPU Enc` (`Enc %` / `Dec %`)
    - `Storage` (`C: freeGb` + `uptimeSecs`) when `snap.fans.length === 0` so the card maintains visual balance.
- [ ] **Step 4: Run `npm run check` and `npm run build`**, verify 0 TypeScript/Svelte errors.

---

### Task 5: End-to-End Verification & Visual Check

- [ ] **Step 1: Run full backend test suite** `cargo test --manifest-path src-tauri/Cargo.toml` and confirm all tests pass.
- [ ] **Step 2: Run full frontend check & build** `npm run check && npm run build`.
- [ ] **Step 3: Run `npm run tauri dev` (smoke check)** to visually verify on desktop:
  - Collapsed pill shows Total Power + CPU Ring + GPU Ring + RAM within `~184 × 40 px`.
  - Hover expands smoothly to Core Page; wheel/click switches to I/O & Fan; mouse leave resets back to Core Page; HWiNFO/LHM closed hides `CPU / Sys` row cleanly.
