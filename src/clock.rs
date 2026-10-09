//! Local wall-clock time via `localtime_r(3)` — the OS owns timezone and
//! DST rules, we only read the broken-down result. Allocation-free.

use std::fmt;

pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Local {
    pub unix: u64,
    pub year: i32,
    pub month: u8,
    pub day: u8,
    /// 0 = Monday … 6 = Sunday.
    pub wday: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: u8,
    /// Seconds east of UTC.
    pub gmtoff: i32,
}

#[repr(C)]
struct Tm {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
    tm_gmtoff: i64,
    tm_zone: *const std::ffi::c_char,
}

unsafe extern "C" {
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
}

pub fn local(unix: u64) -> Local {
    let t = unix as i64;
    let mut tm = Tm {
        tm_sec: 0,
        tm_min: 0,
        tm_hour: 0,
        tm_mday: 1,
        tm_mon: 0,
        tm_year: 70,
        tm_wday: 4,
        tm_yday: 0,
        tm_isdst: 0,
        tm_gmtoff: 0,
        tm_zone: std::ptr::null(),
    };
    if unsafe { localtime_r(&t, &mut tm) }.is_null() {
        return Local { unix, year: 1970, month: 1, day: 1, wday: 3, ..Local::default() };
    }
    Local {
        unix,
        year: tm.tm_year + 1900,
        month: (tm.tm_mon + 1) as u8,
        day: tm.tm_mday as u8,
        wday: ((tm.tm_wday + 6) % 7) as u8,
        hour: tm.tm_hour as u8,
        min: tm.tm_min as u8,
        sec: tm.tm_sec as u8,
        gmtoff: tm.tm_gmtoff as i32,
    }
}

pub fn now() -> Local {
    local(crate::config::unix_now())
}

impl Local {
    pub fn minute_of_day(&self) -> u16 {
        self.hour as u16 * 60 + self.min as u16
    }

    /// Fraction of the day elapsed, 0.0 ..< 1.0.
    pub fn day_frac(&self) -> f32 {
        (self.minute_of_day() as f32 * 60.0 + self.sec as f32) / 86_400.0
    }

    /// Seconds until the next minute boundary (event-loop wake-up).
    pub fn secs_to_next_minute(&self) -> u32 {
        60 - self.sec as u32
    }
}

/// "Fri 9 Oct · 14:32"
impl fmt::Display for Local {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} {} {} · {:02}:{:02}",
            DAYS[self.wday as usize % 7],
            self.day,
            MONTHS[(self.month as usize).clamp(1, 12) - 1],
            self.hour,
            self.min
        )
    }
}

/// "2h 05m", "45m", "12s" — durations on the stack.
pub struct Dur(pub u64);

impl fmt::Display for Dur {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.0;
        if s >= 3600 {
            write!(f, "{}h {:02}m", s / 3600, (s / 60) % 60)
        } else if s >= 60 {
            write!(f, "{}m {:02}s", s / 60, s % 60)
        } else {
            write!(f, "{s}s")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_is_consistent_with_utc_offset() {
        let t = 1_791_547_200; // 2026-10-09 12:00 UTC, a Friday
        let l = local(t);
        let utc_min = 12 * 60;
        let local_min = (utc_min as i64 + l.gmtoff as i64 / 60).rem_euclid(1440) as u16;
        assert_eq!(l.minute_of_day(), local_min);
        assert!(l.day == 9 || l.day == 8 || l.day == 10);
        if l.day == 9 {
            assert_eq!(DAYS[l.wday as usize], "Fri");
        }
        assert_eq!(l.year, 2026);
        let s = crate::stackstr::fmt::<32>(format_args!("{l}"));
        assert!(s.as_str().contains("Oct"));
    }

    #[test]
    fn durations() {
        assert_eq!(crate::stackstr::fmt::<16>(format_args!("{}", Dur(7500))).as_str(), "2h 05m");
        assert_eq!(crate::stackstr::fmt::<16>(format_args!("{}", Dur(125))).as_str(), "2m 05s");
        assert_eq!(crate::stackstr::fmt::<16>(format_args!("{}", Dur(9))).as_str(), "9s");
    }
}
