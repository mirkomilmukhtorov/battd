use std::collections::BTreeMap;
use std::ffi::{c_char, c_void, CString};
use std::process::Command;

type MachPort = u32;
type IoObject = u32;
type IoRegistryEntry = IoObject;
type KernReturn = i32;
type IOPMAssertionID = u32;
type IOPMAssertionLevel = u32;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFMutableDictionaryRef = *mut c_void;
type CFStringRef = *const c_void;
type CFBooleanRef = *const c_void;
type CFTypeID = usize;
type CFIndex = isize;

const K_IO_MAIN_PORT_DEFAULT: MachPort = 0;
const K_IO_RETURN_SUCCESS: KernReturn = 0;
const K_IOPM_ASSERTION_LEVEL_ON: IOPMAssertionLevel = 255;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: MachPort, matching: *mut c_void) -> IoRegistryEntry;
    fn IORegistryEntryCreateCFProperties(
        entry: IoRegistryEntry,
        properties: *mut CFMutableDictionaryRef,
        allocator: CFAllocatorRef,
        options: u32,
    ) -> KernReturn;
    fn IOObjectRelease(object: IoObject) -> KernReturn;
    fn IOPMAssertionCreateWithName(
        assertion_type: CFStringRef,
        assertion_level: IOPMAssertionLevel,
        assertion_name: CFStringRef,
        assertion_id: *mut IOPMAssertionID,
    ) -> KernReturn;
    fn IOPMAssertionRelease(assertion_id: IOPMAssertionID) -> KernReturn;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    fn CFBooleanGetTypeID() -> CFTypeID;
    fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;
    fn CFDictionaryGetValue(dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: u32,
        is_external_representation: u8,
    ) -> CFStringRef;
}

struct CfGuard(CFTypeRef);

impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CFRelease(self.0);
            }
        }
    }
}

fn cf_str(s: &str) -> Option<CfGuard> {
    let ptr = unsafe {
        CFStringCreateWithBytes(
            kCFAllocatorDefault,
            s.as_ptr(),
            s.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
            0,
        )
    };
    if ptr.is_null() {
        None
    } else {
        Some(CfGuard(ptr))
    }
}

/// Holds an IOKit PreventUserIdleSystemSleep assertion so Calibration or Force Discharge
/// isn't interrupted by idle system sleep. Automatically releases on Drop.
#[derive(Default)]
pub struct SleepAssertion {
    id: Option<IOPMAssertionID>,
}

impl SleepAssertion {
    pub fn is_active(&self) -> bool {
        self.id.is_some()
    }

    pub fn set_active(&mut self, active: bool, reason: &str) {
        if active {
            if self.id.is_some() {
                return;
            }
            let Some(kind) = cf_str("PreventUserIdleSystemSleep") else {
                return;
            };
            let Some(name) = cf_str(reason) else {
                return;
            };
            let mut aid: IOPMAssertionID = 0;
            let kr = unsafe {
                IOPMAssertionCreateWithName(
                    kind.0 as CFStringRef,
                    K_IOPM_ASSERTION_LEVEL_ON,
                    name.0 as CFStringRef,
                    &mut aid,
                )
            };
            if kr == K_IO_RETURN_SUCCESS && aid != 0 {
                self.id = Some(aid);
            }
        } else if let Some(aid) = self.id.take() {
            unsafe {
                let _ = IOPMAssertionRelease(aid);
            }
        }
    }
}

impl Drop for SleepAssertion {
    fn drop(&mut self) {
        self.set_active(false, "");
    }
}

/// Reads `AppleClamshellState` from `IOPMrootDomain` (true = laptop lid closed).
pub fn read_clamshell_closed() -> bool {
    let name = CString::new("IOPMrootDomain").unwrap();
    let entry = unsafe {
        let matching = IOServiceMatching(name.as_ptr());
        if matching.is_null() {
            return false;
        }
        IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching)
    };
    if entry == 0 {
        return false;
    }

    let mut props: CFMutableDictionaryRef = std::ptr::null_mut();
    let kr = unsafe {
        IORegistryEntryCreateCFProperties(entry, &mut props, kCFAllocatorDefault, 0)
    };
    unsafe {
        IOObjectRelease(entry);
    }
    if kr != K_IO_RETURN_SUCCESS || props.is_null() {
        return false;
    }

    let _guard = CfGuard(props as CFTypeRef);
    let Some(key) = cf_str("AppleClamshellState") else {
        return false;
    };
    let val = unsafe { CFDictionaryGetValue(props as CFDictionaryRef, key.0) };
    if val.is_null() {
        return false;
    }
    unsafe {
        CFGetTypeID(val) == CFBooleanGetTypeID() && CFBooleanGetValue(val) != 0
    }
}

pub fn read_low_power_mode() -> Option<bool> {
    let out = Command::new("/usr/bin/pmset").arg("-g").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_low_power_mode(&text)
}

pub fn parse_low_power_mode(pmset_output: &str) -> Option<bool> {
    for line in pmset_output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("lowpowermode") {
            let val = rest.trim();
            if val == "1" {
                return Some(true);
            }
            if val == "0" {
                return Some(false);
            }
        }
    }
    None
}

pub fn set_low_power_mode(enable: bool, dry_run: bool) -> Result<(), String> {
    if dry_run {
        eprintln!("[battd dry-run] pmset -a lowpowermode {}", if enable { 1 } else { 0 });
        return Ok(());
    }
    let val = if enable { "1" } else { "0" };
    let status = Command::new("/usr/bin/pmset")
        .args(["-a", "lowpowermode", val])
        .status()
        .map_err(|e| format!("Failed executing pmset: {}", e))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("pmset -a lowpowermode {} failed (exit {:?})", val, status.code()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct EnergyConsumer {
    pub name: String,
    pub cpu_pct: f32,
    pub memory_mb: u32,
    pub pid: i32,
    pub proc_count: u32,
}

pub fn parse_top_energy_consumers(ps_output: &str, limit: usize) -> Vec<EnergyConsumer> {
    let mut grouped: BTreeMap<String, (f32, u64, i32, u32)> = BTreeMap::new();

    for line in ps_output.lines().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut iter = trimmed.split_whitespace();
        let Some(pid_s) = iter.next() else { continue };
        let Some(cpu_s) = iter.next() else { continue };
        let Some(rss_s) = iter.next() else { continue };
        let Ok(pid) = pid_s.parse::<i32>() else { continue };
        let Ok(cpu) = cpu_s.parse::<f32>() else { continue };
        let Ok(rss_kb) = rss_s.parse::<u64>() else { continue };

        let rest: Vec<&str> = iter.collect();
        if rest.is_empty() {
            continue;
        }
        let path = rest.join(" ");
        // Focus on user applications and notable non-OS runtimes
        if !path.starts_with("/Applications/") && !path.starts_with("/Users/") {
            continue;
        }
        let app_name = extract_app_display_name(&path);
        if app_name.is_empty() || app_name == "Battery" {
            continue;
        }

        let entry = grouped.entry(app_name).or_insert((0.0, 0, pid, 0));
        entry.0 += cpu;
        entry.1 += rss_kb;
        // Prefer the top-level main app PID over helper PIDs
        if !path.contains("Helper") && !path.contains(".appex") {
            entry.2 = pid;
        }
        entry.3 += 1;
    }

    let mut list: Vec<EnergyConsumer> = grouped
        .into_iter()
        .map(|(name, (cpu_pct, rss_kb, pid, proc_count))| EnergyConsumer {
            name,
            cpu_pct,
            memory_mb: (rss_kb / 1024) as u32,
            pid,
            proc_count,
        })
        .filter(|e| e.cpu_pct >= 0.2 || e.memory_mb >= 50)
        .collect();

    // Sort primarily by CPU (live energy drain), tie-break by RAM
    list.sort_by(|a, b| {
        b.cpu_pct
            .partial_cmp(&a.cpu_pct)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.memory_mb.cmp(&a.memory_mb))
    });
    list.truncate(limit);
    list
}

fn extract_app_display_name(path: &str) -> String {
    if let Some(after_apps) = path.strip_prefix("/Applications/") {
        if let Some(dot_app) = after_apps.find(".app") {
            return after_apps[..dot_app].to_string();
        }
    }
    if let Some(dot_app) = path.find(".app/") {
        let prefix = &path[..dot_app];
        if let Some(slash) = prefix.rfind('/') {
            let name = &prefix[slash + 1..];
            if !name.contains("Helper") {
                return name.to_string();
            }
        }
    }
    if path.contains("/Steam.AppBundle/") {
        return "Steam".to_string();
    }
    path.rsplit('/').next().unwrap_or("").to_string()
}

pub fn list_top_energy_consumers(limit: usize) -> Vec<EnergyConsumer> {
    let Ok(out) = Command::new("/bin/ps")
        .args(["-axo", "pid,%cpu,rss,comm"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    parse_top_energy_consumers(&text, limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pmset_low_power_mode() {
        assert_eq!(parse_low_power_mode(" lowpowermode         1\n"), Some(true));
        assert_eq!(parse_low_power_mode(" lowpowermode         0\n"), Some(false));
        assert_eq!(parse_low_power_mode(" sleep 10\n"), None);
    }

    #[test]
    fn aggregates_top_energy_apps_cleanly() {
        let sample = "\
  PID  %CPU    RSS COMM
  100  18.5 512000 /Applications/Discord.app/Contents/MacOS/Discord
  101   6.2 256000 /Applications/Discord.app/Contents/Frameworks/Discord Helper.app/Contents/MacOS/Discord Helper
  200   4.1 102400 /Applications/Slack.app/Contents/MacOS/Slack
  300   0.0  10240 /System/Library/CoreServices/Finder.app/Contents/MacOS/Finder
";
        let top = parse_top_energy_consumers(sample, 5);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].name, "Discord");
        assert_eq!(top[0].pid, 100);
        assert_eq!(top[0].proc_count, 2);
        assert!((top[0].cpu_pct - 24.7).abs() < 0.1);
        assert_eq!(top[0].memory_mb, 750);
        assert_eq!(top[1].name, "Slack");
    }
}
