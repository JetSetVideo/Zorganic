//! Raw OS hardware probes. On macOS every value comes straight from
//! `sysctlbyname(3)` / `gethostuuid(2)` — no frameworks, no subprocesses.
//! GPU tier, VRAM budget and thermal limits are Phase 2 (Metal / IOKit).

use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplaySpec {
    pub width_pt: u32,
    pub height_pt: u32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareTier {
    Constrained,
    Standard,
    Performance,
    Workstation,
}

impl HardwareTier {
    pub fn name(self) -> &'static str {
        match self {
            HardwareTier::Constrained => "Constrained",
            HardwareTier::Standard => "Standard",
            HardwareTier::Performance => "Performance",
            HardwareTier::Workstation => "Workstation",
        }
    }

    /// Frame budget the renderer is held to on this tier (60 Hz vs 120 Hz).
    pub fn frame_budget_ms(self) -> f32 {
        match self {
            HardwareTier::Constrained | HardwareTier::Standard => 16.67,
            HardwareTier::Performance | HardwareTier::Workstation => 8.33,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SystemSpecs {
    pub os_version: String,
    pub arch: &'static str,
    pub model: String,
    pub cpu_brand: String,
    pub logical_cores: u32,
    pub physical_cores: u32,
    pub perf_cores: u32,
    pub efficiency_cores: u32,
    pub mem_bytes: u64,
    pub page_size: u32,
    pub cacheline: u32,
    pub l1d_bytes: u64,
    pub l2_bytes: u64,
    pub host_uuid: [u8; 16],
    pub display: Option<DisplaySpec>,
    pub probe_micros: u32,
}

impl SystemSpecs {
    pub fn probe() -> SystemSpecs {
        let t0 = Instant::now();
        let mut s = probe_os();
        s.arch = std::env::consts::ARCH;
        if s.logical_cores == 0 {
            s.logical_cores = std::thread::available_parallelism().map(|n| n.get() as u32).unwrap_or(1);
        }
        s.probe_micros = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
        s
    }

    pub fn tier(&self) -> HardwareTier {
        let gib = self.mem_bytes >> 30;
        let cores = self.physical_cores.max(self.logical_cores / 2);
        if gib >= 64 && cores >= 12 {
            HardwareTier::Workstation
        } else if gib >= 16 && cores >= 8 {
            HardwareTier::Performance
        } else if gib >= 8 {
            HardwareTier::Standard
        } else {
            HardwareTier::Constrained
        }
    }

    /// Human-readable rows for Settings › System (built once, cached by the renderer).
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let mut cores = format!("{} logical · {} physical", self.logical_cores, self.physical_cores);
        if self.perf_cores > 0 {
            cores.push_str(&format!(" ({}P + {}E)", self.perf_cores, self.efficiency_cores));
        }
        let tier = self.tier();
        vec![
            ("Machine", or_unknown(&self.model)),
            ("CPU", or_unknown(&self.cpu_brand)),
            ("Architecture", self.arch.to_string()),
            ("Cores", cores),
            ("Memory", bytes_h(self.mem_bytes)),
            (
                "Caches",
                format!("L1d {} · L2 {} · line {} B", bytes_h(self.l1d_bytes), bytes_h(self.l2_bytes), self.cacheline),
            ),
            ("Page size", bytes_h(self.page_size as u64)),
            ("OS", format!("macOS {}", or_unknown(&self.os_version))),
            (
                "Display",
                match self.display {
                    Some(d) => format!("{}×{} pt @{}x", d.width_pt, d.height_pt, d.scale),
                    None => "headless".to_string(),
                },
            ),
            ("Tier", format!("{} → {:.2} ms frame budget", tier.name(), tier.frame_budget_ms())),
            ("GPU / VRAM", "Phase 2 · Metal device probe".to_string()),
            ("Thermal", "Phase 2 · IOKit thermal state".to_string()),
            ("Probe time", format!("{:.2} ms", self.probe_micros as f32 / 1000.0)),
        ]
    }
}

fn or_unknown(s: &str) -> String {
    if s.is_empty() { "unknown".to_string() } else { s.to_string() }
}

pub fn bytes_h(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v.fract() == 0.0 { format!("{} {}", v as u64, UNITS[u]) } else { format!("{:.1} {}", v, UNITS[u]) }
}

#[cfg(target_os = "macos")]
mod os {
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::ptr::null_mut;

    #[repr(C)]
    struct Timespec {
        tv_sec: i64,
        tv_nsec: i64,
    }

    unsafe extern "C" {
        fn sysctlbyname(name: *const c_char, oldp: *mut c_void, oldlenp: *mut usize, newp: *mut c_void, newlen: usize) -> c_int;
        fn gethostuuid(id: *mut u8, wait: *const Timespec) -> c_int;
    }

    pub fn string(name: &CStr) -> String {
        let mut len = 0usize;
        unsafe {
            if sysctlbyname(name.as_ptr(), null_mut(), &mut len, null_mut(), 0) != 0 || len == 0 {
                return String::new();
            }
            let mut buf = vec![0u8; len];
            if sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast(), &mut len, null_mut(), 0) != 0 {
                return String::new();
            }
            buf.truncate(len);
            while buf.last() == Some(&0) {
                buf.pop();
            }
            String::from_utf8(buf).unwrap_or_default()
        }
    }

    pub fn number(name: &CStr) -> u64 {
        let mut v: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let rc = unsafe { sysctlbyname(name.as_ptr(), (&mut v as *mut u64).cast(), &mut len, null_mut(), 0) };
        match (rc, len) {
            (0, 4) => v & 0xFFFF_FFFF, // 32-bit int written into the low half (little-endian)
            (0, 8) => v,
            _ => 0,
        }
    }

    pub fn host_uuid() -> [u8; 16] {
        let mut id = [0u8; 16];
        let wait = Timespec { tv_sec: 2, tv_nsec: 0 };
        if unsafe { gethostuuid(id.as_mut_ptr(), &wait) } != 0 {
            return [0; 16];
        }
        id
    }
}

#[cfg(target_os = "macos")]
fn probe_os() -> SystemSpecs {
    SystemSpecs {
        os_version: os::string(c"kern.osproductversion"),
        model: os::string(c"hw.model"),
        cpu_brand: os::string(c"machdep.cpu.brand_string"),
        logical_cores: os::number(c"hw.logicalcpu") as u32,
        physical_cores: os::number(c"hw.physicalcpu") as u32,
        perf_cores: os::number(c"hw.perflevel0.physicalcpu") as u32,
        efficiency_cores: os::number(c"hw.perflevel1.physicalcpu") as u32,
        mem_bytes: os::number(c"hw.memsize"),
        page_size: os::number(c"hw.pagesize") as u32,
        cacheline: os::number(c"hw.cachelinesize") as u32,
        l1d_bytes: os::number(c"hw.l1dcachesize"),
        l2_bytes: os::number(c"hw.l2cachesize"),
        host_uuid: os::host_uuid(),
        ..SystemSpecs::default()
    }
}

#[cfg(not(target_os = "macos"))]
fn probe_os() -> SystemSpecs {
    SystemSpecs::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_real_hardware() {
        let s = SystemSpecs::probe();
        assert!(s.logical_cores >= 1);
        if cfg!(target_os = "macos") {
            assert!(s.mem_bytes >= 1 << 30, "at least 1 GiB of RAM");
            assert!(s.page_size == 4096 || s.page_size == 16384);
            assert_ne!(s.host_uuid, [0u8; 16]);
            assert!(!s.model.is_empty());
        }
        assert_eq!(s.rows().len(), 13);
    }

    #[test]
    fn tiers_and_budgets() {
        let mut s = SystemSpecs { mem_bytes: 4 << 30, physical_cores: 4, ..Default::default() };
        assert_eq!(s.tier(), HardwareTier::Constrained);
        s.mem_bytes = 32 << 30;
        s.physical_cores = 10;
        assert_eq!(s.tier(), HardwareTier::Performance);
        assert_eq!(s.tier().frame_budget_ms(), 8.33);
    }

    #[test]
    fn human_bytes() {
        assert_eq!(bytes_h(16384), "16 KB");
        assert_eq!(bytes_h(34359738368), "32 GB");
        assert_eq!(bytes_h(1536), "1.5 KB");
    }
}
