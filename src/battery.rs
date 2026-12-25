use std::ffi::{c_char, c_void, CString};

type MachPort = u32;
type IoObject = u32;
type IoRegistryEntry = IoObject;
type KernReturn = i32;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFMutableDictionaryRef = *mut c_void;
type CFStringRef = *const c_void;
type CFNumberRef = *const c_void;
type CFBooleanRef = *const c_void;
type CFTypeID = usize;
type CFIndex = isize;

const K_IO_MAIN_PORT_DEFAULT: MachPort = 0;
const K_IO_RETURN_SUCCESS: KernReturn = 0;
const K_CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const K_CF_NUMBER_SINT64_TYPE: CFIndex = 4;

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
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFAllocatorDefault: CFAllocatorRef;
    fn CFRelease(cf: CFTypeRef);
    fn CFGetTypeID(cf: CFTypeRef) -> CFTypeID;
    fn CFDictionaryGetTypeID() -> CFTypeID;
    fn CFNumberGetTypeID() -> CFTypeID;
    fn CFBooleanGetTypeID() -> CFTypeID;
    fn CFStringGetTypeID() -> CFTypeID;
    fn CFDictionaryGetValue(dict: CFDictionaryRef, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithBytes(
        alloc: CFAllocatorRef,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: u32,
        is_external_representation: u8,
    ) -> CFStringRef;
    fn CFStringGetCString(
        the_string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: CFIndex,
        encoding: u32,
    ) -> u8;
    fn CFNumberGetValue(number: CFNumberRef, the_type: CFIndex, value_ptr: *mut c_void) -> u8;
    fn CFBooleanGetValue(boolean: CFBooleanRef) -> u8;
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

fn dict_get(dict: CFDictionaryRef, key: &str) -> CFTypeRef {
    let Some(k) = cf_str(key) else {
        return std::ptr::null();
    };
    unsafe { CFDictionaryGetValue(dict, k.0) }
}

fn dict_get_i64(dict: CFDictionaryRef, key: &str) -> Option<i64> {
    let val = dict_get(dict, key);
    if val.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(val) != CFNumberGetTypeID() {
            return None;
        }
        let mut out: i64 = 0;
        if CFNumberGetValue(val, K_CF_NUMBER_SINT64_TYPE, &mut out as *mut i64 as *mut c_void) != 0
        {
            Some(out)
        } else {
            None
        }
    }
}

fn dict_get_bool(dict: CFDictionaryRef, key: &str) -> Option<bool> {
    let val = dict_get(dict, key);
    if val.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(val) == CFBooleanGetTypeID() {
            Some(CFBooleanGetValue(val) != 0)
        } else if CFGetTypeID(val) == CFNumberGetTypeID() {
            let mut out: i64 = 0;
            if CFNumberGetValue(val, K_CF_NUMBER_SINT64_TYPE, &mut out as *mut i64 as *mut c_void)
                != 0
            {
                Some(out != 0)
            } else {
                None
            }
        } else {
            None
        }
    }
}

fn dict_get_string(dict: CFDictionaryRef, key: &str) -> Option<String> {
    let val = dict_get(dict, key);
    if val.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(val) != CFStringGetTypeID() {
            return None;
        }
        let mut buf = [0u8; 256];
        if CFStringGetCString(
            val,
            buf.as_mut_ptr() as *mut c_char,
            buf.len() as CFIndex,
            K_CF_STRING_ENCODING_UTF8,
        ) != 0
        {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            String::from_utf8(buf[..end].to_vec()).ok()
        } else {
            None
        }
    }
}

fn dict_get_dict(dict: CFDictionaryRef, key: &str) -> Option<CFDictionaryRef> {
    let val = dict_get(dict, key);
    if val.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(val) == CFDictionaryGetTypeID() {
            Some(val)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BatterySnapshot {
    pub current_capacity_pct: u8,
    pub raw_current_capacity_mah: u32,
    pub raw_max_capacity_mah: u32,
    pub design_capacity_mah: u32,
    pub cycle_count: u32,
    pub is_charging: bool,
    pub fully_charged: bool,
    pub external_connected: bool,
    pub voltage_mv: u32,
    pub amperage_ma: i32,
    pub temperature_c: Option<f32>,
    pub adapter_watts: Option<u32>,
    pub adapter_name: String,
    pub telemetry_system_load_w: Option<f32>,
    pub telemetry_system_power_in_w: Option<f32>,
    pub telemetry_battery_power_w: Option<f32>,
    pub time_to_full_min: Option<u32>,
    pub time_to_empty_min: Option<u32>,
    pub clamshell_closed: bool,
}

impl BatterySnapshot {
    pub fn health_pct(&self) -> f64 {
        if self.design_capacity_mah == 0 {
            return 0.0;
        }
        (self.raw_max_capacity_mah as f64 / self.design_capacity_mah as f64) * 100.0
    }
}

pub fn read_battery() -> Result<BatterySnapshot, String> {
    let name = CString::new("AppleSmartBattery").unwrap();
    let entry = unsafe {
        let matching = IOServiceMatching(name.as_ptr());
        if matching.is_null() {
            return Err("IOServiceMatching(AppleSmartBattery) returned null".into());
        }
        IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching)
    };
    if entry == 0 {
        return Err("AppleSmartBattery service not found".into());
    }

    let mut props: CFMutableDictionaryRef = std::ptr::null_mut();
    let kr = unsafe {
        IORegistryEntryCreateCFProperties(entry, &mut props, kCFAllocatorDefault, 0)
    };
    unsafe {
        IOObjectRelease(entry);
    }
    if kr != K_IO_RETURN_SUCCESS || props.is_null() {
        return Err(format!(
            "IORegistryEntryCreateCFProperties failed: 0x{:08x}",
            kr as u32
        ));
    }

    let _guard = CfGuard(props as CFTypeRef);
    let dict = props as CFDictionaryRef;

    let current_capacity_pct = dict_get_i64(dict, "CurrentCapacity")
        .unwrap_or(0)
        .clamp(0, 100) as u8;
    let raw_current_capacity_mah = dict_get_i64(dict, "AppleRawCurrentCapacity")
        .unwrap_or(0)
        .max(0) as u32;
    let raw_max_capacity_mah = dict_get_i64(dict, "AppleRawMaxCapacity")
        .unwrap_or(0)
        .max(0) as u32;
    let design_capacity_mah = dict_get_i64(dict, "DesignCapacity")
        .unwrap_or(0)
        .max(0) as u32;
    let cycle_count = dict_get_i64(dict, "CycleCount").unwrap_or(0).max(0) as u32;
    let is_charging = dict_get_bool(dict, "IsCharging").unwrap_or(false);
    let fully_charged = dict_get_bool(dict, "FullyCharged").unwrap_or(false);
    let external_connected = dict_get_bool(dict, "ExternalConnected").unwrap_or(false);
    let voltage_mv = dict_get_i64(dict, "Voltage").unwrap_or(0).max(0) as u32;
    let amperage_ma = dict_get_i64(dict, "InstantAmperage")
        .or_else(|| dict_get_i64(dict, "Amperage"))
        .unwrap_or(0) as i32;
    let temperature_c = dict_get_i64(dict, "Temperature")
        .map(|raw| raw as f32 / 100.0)
        .filter(|t| *t > -10.0 && *t < 100.0);

    let (adapter_watts, adapter_name) = if let Some(ad) = dict_get_dict(dict, "AdapterDetails") {
        let w = dict_get_i64(ad, "Watts")
            .filter(|&v| v > 0 && v < 1000)
            .map(|v| v as u32);
        let n = dict_get_string(ad, "Name").unwrap_or_default();
        (w, n)
    } else {
        (None, String::new())
    };

    let (telemetry_system_load_w, telemetry_system_power_in_w, telemetry_battery_power_w) =
        if let Some(pt) = dict_get_dict(dict, "PowerTelemetryData") {
            let load = dict_get_i64(pt, "SystemLoad")
                .filter(|&v| v >= 0 && v < 500_000)
                .map(|v| v as f32 / 1000.0);
            let power_in = dict_get_i64(pt, "SystemPowerIn")
                .filter(|&v| v >= 0 && v < 500_000)
                .map(|v| v as f32 / 1000.0);
            let bat_p = dict_get_i64(pt, "BatteryPower")
                .filter(|&v| v.abs() < 500_000)
                .map(|v| v as f32 / 1000.0);
            (load, power_in, bat_p)
        } else {
            (None, None, None)
        };

    let time_to_full_min = dict_get_i64(dict, "AvgTimeToFull")
        .filter(|&v| v > 0 && v < 65_535)
        .map(|v| v as u32);
    let time_to_empty_min = dict_get_i64(dict, "AvgTimeToEmpty")
        .or_else(|| dict_get_i64(dict, "TimeRemaining"))
        .filter(|&v| v > 0 && v < 65_535)
        .map(|v| v as u32);
    let clamshell_closed = crate::power_ops::read_clamshell_closed();

    Ok(BatterySnapshot {
        current_capacity_pct,
        raw_current_capacity_mah,
        raw_max_capacity_mah,
        design_capacity_mah,
        cycle_count,
        is_charging,
        fully_charged,
        external_connected,
        voltage_mv,
        amperage_ma,
        temperature_c,
        adapter_watts,
        adapter_name,
        telemetry_system_load_w,
        telemetry_system_power_in_w,
        telemetry_battery_power_w,
        time_to_full_min,
        time_to_empty_min,
        clamshell_closed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_pct_computes_ratio() {
        let b = BatterySnapshot {
            raw_max_capacity_mah: 5239,
            design_capacity_mah: 6249,
            ..Default::default()
        };
        assert!((b.health_pct() - 83.8374).abs() < 0.01);
    }

    #[test]
    fn health_pct_zero_design_safe() {
        let b = BatterySnapshot::default();
        assert_eq!(b.health_pct(), 0.0);
    }
}
