//! Core, UI-free logic for PawnIO-based CPU telemetry: CPUID vendor probing,
//! the fixed-size wire protocol shared with the PawnIO worker, and the
//! vendor-specific register decoders.

pub mod cpuid;
pub mod protocol;
pub mod telemetry;

#[cfg(windows)]
pub mod pipe;

pub use cpuid::{detect_amd_zen5, detect_cpu_vendor, CpuVendor};
pub use protocol::{CpuTelemetrySample, PawnIoWireReply};

#[cfg(windows)]
pub use telemetry::PawnIoEngine;
