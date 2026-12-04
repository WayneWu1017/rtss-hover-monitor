//! Fixed-size wire format shared between the app and the PawnIO worker.
//!
//! Layout (little-endian, [`WIRE_SIZE`] = 32 bytes):
//! - `[0..4]`  magic ([`WIRE_MAGIC`], u32)
//! - `[4..6]`  version ([`WIRE_VERSION`], u16)
//! - `[6]`     flags ([`FLAG_DRIVER_READY`], u8)
//! - `[7]`     vendor tag (u8, 0 = Other, 1 = Amd, 2 = Intel)
//! - `[8..16]` cpu_temp_c   (f64, NaN = unavailable)
//! - `[16..24]` cpu_power_w (f64, NaN = unavailable)
//! - `[24..32]` cpu_clock_mhz (f64, NaN = unavailable)

use crate::cpuid::CpuVendor;

pub const WIRE_MAGIC: u32 = 0x5049_4F31;
pub const WIRE_VERSION: u16 = 1;
pub const WIRE_SIZE: usize = 32;
pub const FLAG_DRIVER_READY: u8 = 0x01;

/// A vendor-agnostic CPU telemetry sample produced by the decode layer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CpuTelemetrySample {
    pub cpu_temp_c: Option<f64>,
    pub cpu_power_w: Option<f64>,
    pub cpu_clock_mhz: Option<f64>,
    pub vendor: CpuVendor,
}

/// A decoded telemetry reply frame coming off the PawnIO worker channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PawnIoWireReply {
    pub magic: u32,
    pub version: u16,
    pub flags: u8,
    pub vendor: u8,
    pub cpu_temp_c: f64,
    pub cpu_power_w: f64,
    pub cpu_clock_mhz: f64,
}

impl PawnIoWireReply {
    /// Serializes this reply into the fixed 32-byte wire layout.
    pub fn encode(&self) -> [u8; 32] {
        let mut buf = [0u8; WIRE_SIZE];
        buf[0..4].copy_from_slice(&self.magic.to_le_bytes());
        buf[4..6].copy_from_slice(&self.version.to_le_bytes());
        buf[6] = self.flags;
        buf[7] = self.vendor;
        buf[8..16].copy_from_slice(&self.cpu_temp_c.to_le_bytes());
        buf[16..24].copy_from_slice(&self.cpu_power_w.to_le_bytes());
        buf[24..32].copy_from_slice(&self.cpu_clock_mhz.to_le_bytes());
        buf
    }

    /// Parses a 32-byte frame, rejecting bad length / magic / version.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != WIRE_SIZE {
            return None;
        }

        let magic = u32::from_le_bytes(bytes[0..4].try_into().ok()?);
        if magic != WIRE_MAGIC {
            return None;
        }

        let version = u16::from_le_bytes(bytes[4..6].try_into().ok()?);
        if version != WIRE_VERSION {
            return None;
        }

        Some(PawnIoWireReply {
            magic,
            version,
            flags: bytes[6],
            vendor: bytes[7],
            cpu_temp_c: f64::from_le_bytes(bytes[8..16].try_into().ok()?),
            cpu_power_w: f64::from_le_bytes(bytes[16..24].try_into().ok()?),
            cpu_clock_mhz: f64::from_le_bytes(bytes[24..32].try_into().ok()?),
        })
    }

    /// Builds a reply frame from a telemetry sample plus driver-ready status.
    pub fn from_sample(sample: &CpuTelemetrySample, driver_ready: bool) -> Self {
        let finite = |v: Option<f64>| v.map(|x| if x.is_finite() { x } else { f64::NAN }).unwrap_or(f64::NAN);

        PawnIoWireReply {
            magic: WIRE_MAGIC,
            version: WIRE_VERSION,
            flags: if driver_ready { FLAG_DRIVER_READY } else { 0 },
            vendor: match sample.vendor {
                CpuVendor::Other => 0,
                CpuVendor::Amd => 1,
                CpuVendor::Intel => 2,
            },
            cpu_temp_c: finite(sample.cpu_temp_c),
            cpu_power_w: finite(sample.cpu_power_w),
            cpu_clock_mhz: finite(sample.cpu_clock_mhz),
        }
    }

    /// Converts back to a sample; returns `None` when the driver-ready flag
    /// is unset, and sanitizes non-finite fields to `None`.
    pub fn into_sample(self) -> Option<CpuTelemetrySample> {
        if (self.flags & FLAG_DRIVER_READY) == 0 {
            return None;
        }

        Some(CpuTelemetrySample {
            cpu_temp_c: self.cpu_temp_c.is_finite().then_some(self.cpu_temp_c),
            cpu_power_w: self.cpu_power_w.is_finite().then_some(self.cpu_power_w),
            cpu_clock_mhz: self.cpu_clock_mhz.is_finite().then_some(self.cpu_clock_mhz),
            vendor: match self.vendor {
                1 => CpuVendor::Amd,
                2 => CpuVendor::Intel,
                _ => CpuVendor::Other,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wire_reply_round_trip() {
        let sample = CpuTelemetrySample {
            cpu_temp_c: Some(62.5),
            cpu_power_w: Some(48.2),
            cpu_clock_mhz: Some(5150.0),
            vendor: CpuVendor::Intel,
        };

        let reply = PawnIoWireReply::from_sample(&sample, true);
        assert_eq!(reply.magic, WIRE_MAGIC);
        assert_eq!(reply.version, WIRE_VERSION);
        assert_eq!(reply.flags & FLAG_DRIVER_READY, FLAG_DRIVER_READY);

        let bytes = reply.encode();
        assert_eq!(bytes.len(), WIRE_SIZE);

        let decoded = PawnIoWireReply::decode(&bytes).expect("round-trip decode should succeed");
        assert_eq!(decoded, reply);

        let back = decoded.into_sample().expect("driver-ready reply converts to sample");
        assert_eq!(back, sample);

        // driver_ready = false => into_sample() must refuse to surface data.
        let not_ready = PawnIoWireReply::from_sample(&sample, false);
        assert_eq!(not_ready.flags & FLAG_DRIVER_READY, 0);
        assert!(not_ready.into_sample().is_none());
    }

    #[test]
    fn test_wire_reply_rejects_invalid_and_truncated() {
        // Empty / truncated frames.
        assert!(PawnIoWireReply::decode(&[]).is_none());
        assert!(PawnIoWireReply::decode(&[0u8; 31]).is_none());

        let sample = CpuTelemetrySample {
            cpu_temp_c: Some(62.5),
            cpu_power_w: Some(48.2),
            cpu_clock_mhz: Some(5150.0),
            vendor: CpuVendor::Intel,
        };
        let good = PawnIoWireReply::from_sample(&sample, true);

        // Wrong magic.
        let mut bad_magic = good.encode();
        bad_magic[..4].copy_from_slice(&(WIRE_MAGIC ^ 0xFFFF_FFFF).to_le_bytes());
        assert!(PawnIoWireReply::decode(&bad_magic).is_none());

        // Wrong version.
        let mut bad_version = good.encode();
        bad_version[4..6].copy_from_slice(&(WIRE_VERSION + 1).to_le_bytes());
        assert!(PawnIoWireReply::decode(&bad_version).is_none());

        // Non-finite f64 fields must sanitize to None.
        let junk = CpuTelemetrySample {
            cpu_temp_c: Some(f64::NAN),
            cpu_power_w: Some(f64::INFINITY),
            cpu_clock_mhz: Some(f64::NEG_INFINITY),
            vendor: CpuVendor::Amd,
        };
        let reply = PawnIoWireReply::from_sample(&junk, true);
        let sanitized = reply.encode();
        let decoded = PawnIoWireReply::decode(&sanitized).expect("framing is still valid");
        let back = decoded.into_sample().expect("driver-ready reply converts");
        assert_eq!(back.cpu_temp_c, None);
        assert_eq!(back.cpu_power_w, None);
        assert_eq!(back.cpu_clock_mhz, None);
        assert_eq!(back.vendor, CpuVendor::Amd);
    }
}
