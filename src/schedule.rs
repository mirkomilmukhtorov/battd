use std::ffi::c_int;

use crate::config::{MAX_LIMIT_PCT, MIN_LIMIT_PCT};

/// Bitmask: bit 0 = Mon, bit 1 = Tue, ..., bit 6 = Sun.
pub const DAYS_WEEKDAYS: u8 = 0b001_1111;
pub const DAYS_WEEKENDS: u8 = 0b110_0000;
pub const DAYS_DAILY: u8 = 0b111_1111;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleAction {
    TopUp,
    Limit(u8),
    Discharge(u8),
    Calibrate,
    LowPowerOn,
    LowPowerOff,
}

impl ScheduleAction {
    pub fn as_str(&self) -> String {
        match self {
            Self::TopUp => "topup".into(),
            Self::Limit(n) => format!("limit:{}", n),
            Self::Discharge(n) => format!("discharge:{}", n),
            Self::Calibrate => "calibrate".into(),
            Self::LowPowerOn => "lowpower:on".into(),
            Self::LowPowerOff => "lowpower:off".into(),
        }
    }

    pub fn display_label(&self) -> String {
        match self {
            Self::TopUp => "Top up to 100%".into(),
            Self::Limit(n) => format!("Set limit to {}%", n),
            Self::Discharge(n) => format!("Discharge to {}%", n),
            Self::Calibrate => "Start calibration".into(),
            Self::LowPowerOn => "Low Power Mode on".into(),
            Self::LowPowerOff => "Low Power Mode off".into(),
        }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        let lower = s.trim().to_ascii_lowercase();
        match lower.as_str() {
            "topup" | "top-up" | "100" => Ok(Self::TopUp),
            "calibrate" | "calibration" => Ok(Self::Calibrate),
            "lowpower:on" | "lpm:on" => Ok(Self::LowPowerOn),
            "lowpower:off" | "lpm:off" => Ok(Self::LowPowerOff),
            _ => {
                if let Some(rest) = lower.strip_prefix("limit:") {
                    let n = rest
                        .parse::<u8>()
                        .map_err(|_| format!("Invalid limit value '{}'", rest))?;
                    if !(MIN_LIMIT_PCT..=MAX_LIMIT_PCT).contains(&n) {
                        return Err(format!("Limit must be {}..={}", MIN_LIMIT_PCT, MAX_LIMIT_PCT));
                    }
                    Ok(Self::Limit(n))
                } else if let Some(rest) = lower.strip_prefix("discharge:") {
                    let n = rest
                        .parse::<u8>()
                        .map_err(|_| format!("Invalid discharge target '{}'", rest))?;
                    if !(MIN_LIMIT_PCT..=MAX_LIMIT_PCT).contains(&n) {
                        return Err(format!(
                            "Discharge target must be {}..={}",
                            MIN_LIMIT_PCT, MAX_LIMIT_PCT
                        ));
                    }
                    Ok(Self::Discharge(n))
                } else {
                    Err(format!(
                        "Unknown schedule action '{}' (use: topup, limit:80, discharge:80, calibrate, lowpower:on, lowpower:off)",
                        s
                    ))
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleEntry {
    pub id: u32,
    pub days_mask: u8,
    pub hour: u8,
    pub minute: u8,
    pub action: ScheduleAction,
    pub enabled: bool,
}

impl ScheduleEntry {
    pub fn serialize(&self) -> String {
        format!(
            "{}|{}|{:02}:{:02}|{}|{}",
            self.id,
            format_days(self.days_mask),
            self.hour,
            self.minute,
            self.action.as_str(),
            self.enabled
        )
    }

    pub fn parse_serialized(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split('|').collect();
        if parts.len() < 4 {
            return None;
        }
        let id = parts[0].trim().parse::<u32>().ok()?;
        let days_mask = parse_days(parts[1]).ok()?;
        let (hour, minute) = parse_hhmm(parts[2]).ok()?;
        let action = ScheduleAction::parse(parts[3]).ok()?;
        let enabled = parts
            .get(4)
            .and_then(|v| v.trim().parse::<bool>().ok())
            .unwrap_or(true);
        Some(Self {
            id,
            days_mask,
            hour,
            minute,
            action,
            enabled,
        })
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"id\":{},\"days\":\"{}\",\"time\":\"{:02}:{:02}\",\"action\":\"{}\",\"label\":\"{}\",\"enabled\":{}}}",
            self.id,
            format_days(self.days_mask),
            self.hour,
            self.minute,
            self.action.as_str(),
            self.action.display_label(),
            self.enabled
        )
    }
}

pub fn parse_days(s: &str) -> Result<u8, String> {
    let lower = s.trim().to_ascii_lowercase();
    match lower.as_str() {
        "daily" | "all" | "everyday" | "*" => return Ok(DAYS_DAILY),
        "weekdays" | "mon-fri" => return Ok(DAYS_WEEKDAYS),
        "weekends" | "sat-sun" => return Ok(DAYS_WEEKENDS),
        _ => {}
    }
    let mut mask: u8 = 0;
    for tok in lower.split(',') {
        let bit = match tok.trim() {
            "mon" | "monday" => 0,
            "tue" | "tues" | "tuesday" => 1,
            "wed" | "wednesday" => 2,
            "thu" | "thur" | "thurs" | "thursday" => 3,
            "fri" | "friday" => 4,
            "sat" | "saturday" => 5,
            "sun" | "sunday" => 6,
            other => {
                return Err(format!(
                    "Invalid day '{}' (use daily, weekdays, weekends, or mon,tue,wed,thu,fri,sat,sun)",
                    other
                ))
            }
        };
        mask |= 1 << bit;
    }
    if mask == 0 {
        return Err("At least one day must be specified".into());
    }
    Ok(mask)
}

pub fn format_days(mask: u8) -> String {
    let m = mask & DAYS_DAILY;
    if m == DAYS_DAILY {
        return "daily".into();
    }
    if m == DAYS_WEEKDAYS {
        return "weekdays".into();
    }
    if m == DAYS_WEEKENDS {
        return "weekends".into();
    }
    const NAMES: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let mut out = Vec::new();
    for (idx, name) in NAMES.iter().enumerate() {
        if (m & (1 << idx)) != 0 {
            out.push(*name);
        }
    }
    out.join(",")
}

pub fn parse_hhmm(s: &str) -> Result<(u8, u8), String> {
    let Some((h_s, m_s)) = s.trim().split_once(':') else {
        return Err(format!("Invalid time '{}' (expected HH:MM)", s));
    };
    let hour = h_s
        .parse::<u8>()
        .map_err(|_| format!("Invalid hour in '{}'", s))?;
    let minute = m_s
        .parse::<u8>()
        .map_err(|_| format!("Invalid minute in '{}'", s))?;
    if hour > 23 || minute > 59 {
        return Err(format!("Time '{}' out of range (00:00..23:59)", s));
    }
    Ok((hour, minute))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalClock {
    /// 0 = Monday .. 6 = Sunday
    pub weekday_mon0: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    /// Monotonically unique minute key for deduplication (unix_secs / 60).
    pub minute_key: u64,
}

#[repr(C)]
struct LibcTm {
    tm_sec: c_int,
    tm_min: c_int,
    tm_hour: c_int,
    tm_mday: c_int,
    tm_mon: c_int,
    tm_year: c_int,
    tm_wday: c_int,
    tm_yday: c_int,
    tm_isdst: c_int,
    tm_gmtoff: isize,
    tm_zone: *const i8,
}

extern "C" {
    fn localtime_r(timep: *const isize, result: *mut LibcTm) -> *mut LibcTm;
}

pub fn local_clock_from_unix(unix_secs: u64) -> LocalClock {
    let t = unix_secs as isize;
    let mut tm = LibcTm {
        tm_sec: 0,
        tm_min: 0,
        tm_hour: 0,
        tm_mday: 0,
        tm_mon: 0,
        tm_year: 0,
        tm_wday: 0,
        tm_yday: 0,
        tm_isdst: 0,
        tm_gmtoff: 0,
        tm_zone: std::ptr::null(),
    };
    unsafe {
        let _ = localtime_r(&t, &mut tm);
    }
    // libc tm_wday: 0=Sun, 1=Mon..6=Sat -> convert to 0=Mon..6=Sun
    let weekday_mon0 = ((tm.tm_wday + 6) % 7) as u8;
    LocalClock {
        weekday_mon0,
        hour: tm.tm_hour.clamp(0, 23) as u8,
        minute: tm.tm_min.clamp(0, 59) as u8,
        second: tm.tm_sec.clamp(0, 59) as u8,
        minute_key: unix_secs / 60,
    }
}

/// Returns enabled schedule entries matching `now` that haven't fired in `now.minute_key`.
pub fn due_schedules(
    entries: &[ScheduleEntry],
    now: LocalClock,
    last_fired_minute_key: Option<u64>,
) -> Vec<ScheduleEntry> {
    if last_fired_minute_key == Some(now.minute_key) {
        return Vec::new();
    }
    let day_bit = 1u8 << now.weekday_mon0;
    entries
        .iter()
        .filter(|e| e.enabled && (e.days_mask & day_bit) != 0 && e.hour == now.hour && e.minute == now.minute)
        .cloned()
        .collect()
}

/// Returns seconds until the next enabled scheduled event (at least 1s, up to 7 days).
pub fn next_schedule_delay_secs(entries: &[ScheduleEntry], now: LocalClock) -> Option<u64> {
    let now_min_of_day = (now.hour as u64) * 60 + (now.minute as u64);
    let now_sec_of_day = now_min_of_day * 60 + (now.second as u64);
    let mut best: Option<u64> = None;

    for e in entries.iter().filter(|e| e.enabled && (e.days_mask & DAYS_DAILY) != 0) {
        let target_sec_of_day = (e.hour as u64) * 3600 + (e.minute as u64) * 60;
        for day_offset in 0u64..=7 {
            let day = ((now.weekday_mon0 as u64 + day_offset) % 7) as u8;
            if (e.days_mask & (1u8 << day)) == 0 {
                continue;
            }
            let delta = if day_offset == 0 {
                if target_sec_of_day > now_sec_of_day {
                    target_sec_of_day - now_sec_of_day
                } else {
                    continue;
                }
            } else {
                day_offset * 86_400 + target_sec_of_day - now_sec_of_day
            };
            if delta > 0 {
                best = Some(best.map_or(delta, |b| b.min(delta)));
                break;
            }
        }
    }
    best
}

pub fn schedules_to_json(entries: &[ScheduleEntry]) -> String {
    let inner: Vec<String> = entries.iter().map(ScheduleEntry::to_json).collect();
    format!("[{}]", inner.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_days_roundtrip() {
        assert_eq!(parse_days("daily").unwrap(), DAYS_DAILY);
        assert_eq!(format_days(DAYS_DAILY), "daily");
        assert_eq!(parse_days("weekdays").unwrap(), DAYS_WEEKDAYS);
        assert_eq!(format_days(DAYS_WEEKDAYS), "weekdays");
        assert_eq!(parse_days("weekends").unwrap(), DAYS_WEEKENDS);
        assert_eq!(format_days(DAYS_WEEKENDS), "weekends");
        let custom = parse_days("mon,wed,sun").unwrap();
        assert_eq!(format_days(custom), "mon,wed,sun");
    }

    #[test]
    fn schedule_entry_roundtrip_and_due_dedup() {
        let entry = ScheduleEntry {
            id: 1,
            days_mask: DAYS_WEEKDAYS,
            hour: 7,
            minute: 30,
            action: ScheduleAction::TopUp,
            enabled: true,
        };
        let parsed = ScheduleEntry::parse_serialized(&entry.serialize()).unwrap();
        assert_eq!(entry, parsed);

        let now = LocalClock {
            weekday_mon0: 0, // Monday
            hour: 7,
            minute: 30,
            second: 10,
            minute_key: 1000,
        };
        assert_eq!(due_schedules(&[entry.clone()], now, None).len(), 1);
        assert!(due_schedules(&[entry.clone()], now, Some(1000)).is_empty());

        let sunday = LocalClock {
            weekday_mon0: 6,
            hour: 7,
            minute: 30,
            second: 0,
            minute_key: 2000,
        };
        assert!(due_schedules(&[entry], sunday, None).is_empty());
    }

    #[test]
    fn next_schedule_delay_computes_exact_seconds() {
        let entries = vec![ScheduleEntry {
            id: 1,
            days_mask: DAYS_DAILY,
            hour: 8,
            minute: 0,
            action: ScheduleAction::TopUp,
            enabled: true,
        }];
        let now = LocalClock {
            weekday_mon0: 2,
            hour: 7,
            minute: 45,
            second: 30,
            minute_key: 500,
        };
        // 14m 30s = 870s
        assert_eq!(next_schedule_delay_secs(&entries, now), Some(870));
    }
}
