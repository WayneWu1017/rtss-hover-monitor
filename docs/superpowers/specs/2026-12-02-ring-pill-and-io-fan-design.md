# RTSS Hover Monitor — Ring Pill & I/O Fan Page Design

**Figma Spec & Prototype:** https://www.figma.com/design/kHJdJbK1UjdodouOM1a9sr

## Goals
1. **Compact Ring Pill (Option C):** Show all 6 key telemetry metrics (`totalPowerW`, `cpuUsagePct`, `cpuTempC`, `gpuUsagePct`, `gpuTempC`, `ramUsedGb`) in the collapsed pill while staying smaller (`~184 × 40 px`) than the previous `205 × 40 px` pill.
2. **Uncluttered Expanded View (Two-Page Switcher):** Keep the default expanded Core page (`296 × 202 px`) unchanged, and add an in-place Page 2 (`System · I/O & Fan`) toggled via mouse wheel or footer pill `[ ● Core | ○ I/O ]`. Collapsing automatically resets back to `Core`.
3. **Graceful Fan RPM Detection:** Read GPU fan speed via NVML (always available on NVIDIA GPUs). Optionally read CPU/chassis fan RPM from HWiNFO Shared Memory (`Global\HWiNFO_SENS_SM2` / `HWiNFO_SENS_SM2`) or LibreHardwareMonitor local JSON (`127.0.0.1:8085/data.json`). When neither is running, omit the CPU/chassis fan row entirely.

## Non-Goals
- No custom Super I/O register parser (`LpcIO`) inside Rust (avoids maintaining per-motherboard chip tables).
- No changes to expanded window dimensions (`296 × 202 px`, `+28 px` when context menu is open).

## UI Specifications
- **TempRing (`28 × 28 px` SVG):**
  - Background track ring tinted by subsystem (`cyan-300/20` for CPU, `emerald-300/20` for GPU).
  - Clockwise arc starting at 12 o'clock representing load `0–100%`.
  - Center text displays temperature (`58°`), `tabular-nums`.
  - Color shifts to `amber-400` (`>= 65°C` or `>= 75%` load) and `red-400` (`>= 75°C` or `>= 85%` load).
- **Collapsed Pill (`~184 × 40 px`):**
  - `[ StatusDot · TotalPowerW · CpuRing · GpuRing · RamUsedGb ]`
  - Default memory metric in the pill is System RAM (`ramUsedGb`).
- **Expanded Page 2 (`I/O & Fan`, `296 × 202 px`):**
  - `GPU Fan`: `%` and `RPM` (when available).
  - `CPU / Sys`: shown **only** when `snap.fans.length > 0` (from HWiNFO / LHM).
  - `Disk C:` / `Disk D:` (up to 2 fixed drives): Active `%` and `R / W MB/s`.
  - `Network`: Download `↓ MB/s` and Upload `↑ MB/s`.
  - `GPU Enc`: `Enc %` and `Dec %`.
  - `Storage` (shown in place of missing `CPU / Sys` when `fans.length === 0`): `C: Free GB` and `Uptime`.
