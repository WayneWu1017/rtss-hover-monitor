//! CPU identification helpers (CPUID-based) for selecting vendor-specific
//! telemetry decode paths (AMD SMN/P-state vs Intel MSR/TjMax).

/// Vendor family detected via CPUID leaf 0 / leaf 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CpuVendor {
    Amd,
    Intel,
    #[default]
    Other,
}

/// Detects the CPU vendor by inspecting the CPUID leaf-0 vendor string.
pub fn detect_cpu_vendor() -> CpuVendor {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use std::arch::x86_64::__cpuid;

        let leaf0 = __cpuid(0);
        let mut vendor = [0u8; 12];
        vendor[..4].copy_from_slice(&leaf0.ebx.to_le_bytes());
        vendor[4..8].copy_from_slice(&leaf0.edx.to_le_bytes());
        vendor[8..12].copy_from_slice(&leaf0.ecx.to_le_bytes());

        match &vendor {
            b"AuthenticAMD" => CpuVendor::Amd,
            b"GenuineIntel" => CpuVendor::Intel,
            _ => CpuVendor::Other,
        }
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        CpuVendor::Other
    }
}

/// Returns true when the CPU is an AMD Zen 5 part (family 0x1A), which uses
/// the new 5 MHz-per-step P-state / SMN encoding.
pub fn detect_amd_zen5() -> bool {
    if detect_cpu_vendor() != CpuVendor::Amd {
        return false;
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use std::arch::x86_64::__cpuid;

        let leaf1 = __cpuid(1);
        let base_family = (leaf1.eax >> 8) & 0xF;
        let ext_family = (leaf1.eax >> 20) & 0xFF;
        let family = if base_family == 0xF {
            base_family + ext_family
        } else {
            base_family
        };
        family == 0x1A
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        false
    }
}
