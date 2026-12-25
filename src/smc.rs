use std::ffi::{c_char, c_void, CString};

type MachPort = u32;
type IoObject = u32;
type IoService = IoObject;
type IoConnect = IoObject;
type KernReturn = i32;

const K_IO_MAIN_PORT_DEFAULT: MachPort = 0;
const K_IO_RETURN_SUCCESS: KernReturn = 0;
const KERNEL_INDEX_SMC: u32 = 2;
const SMC_CMD_READ_BYTES: u8 = 5;
const SMC_CMD_WRITE_BYTES: u8 = 6;
const SMC_CMD_READ_KEYINFO: u8 = 9;

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: MachPort, matching: *mut c_void) -> IoService;
    fn IOServiceOpen(
        service: IoService,
        owning_task: MachPort,
        conn_type: u32,
        connect: *mut IoConnect,
    ) -> KernReturn;
    fn IOServiceClose(connect: IoConnect) -> KernReturn;
    fn IOObjectRelease(object: IoObject) -> KernReturn;
    fn IOConnectCallStructMethod(
        connection: IoConnect,
        selector: u32,
        input_struct: *const c_void,
        input_struct_cnt: usize,
        output_struct: *mut c_void,
        output_struct_cnt: *mut usize,
    ) -> KernReturn;
}

extern "C" {
    static mach_task_self_: MachPort;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyDataVers {
    major: u8,
    minor: u8,
    build: u8,
    reserved: [u8; 1],
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyDataPLimitData {
    version: u16,
    length: u16,
    cpu_p_limit: u32,
    gpu_p_limit: u32,
    mem_p_limit: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmcKeyDataKeyInfo {
    data_size: u32,
    data_type: u32,
    data_attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SmcKeyData {
    key: u32,
    vers: SmcKeyDataVers,
    p_limit_data: SmcKeyDataPLimitData,
    key_info: SmcKeyDataKeyInfo,
    result: u8,
    status: u8,
    data8: u8,
    data32: u32,
    bytes: [u8; 32],
}

impl Default for SmcKeyData {
    fn default() -> Self {
        Self {
            key: 0,
            vers: SmcKeyDataVers::default(),
            p_limit_data: SmcKeyDataPLimitData::default(),
            key_info: SmcKeyDataKeyInfo::default(),
            result: 0,
            status: 0,
            data8: 0,
            data32: 0,
            bytes: [0u8; 32],
        }
    }
}

const _: () = assert!(std::mem::size_of::<SmcKeyData>() == 80);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChargeControlMode {
    Ch0bCh0c,
    Chte,
    Unsupported,
}

impl ChargeControlMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ch0bCh0c => "CH0B/CH0C",
            Self::Chte => "CHTE",
            Self::Unsupported => "unsupported",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterControlMode {
    Ch0i,
    Ch0j,
    Chie,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagSafeLed {
    System,
    Off,
    Green,
    Orange,
}

impl MagSafeLed {
    pub fn to_smc_byte(self) -> u8 {
        match self {
            Self::System => 0x00,
            Self::Off => 0x01,
            Self::Green => 0x03,
            Self::Orange => 0x04,
        }
    }

    pub fn from_smc_byte(b: u8) -> &'static str {
        match b {
            0x00 => "system",
            0x01 => "off",
            0x02 | 0x03 => "green",
            0x04 => "orange",
            _ => "other",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SmcTelemetry {
    pub charging_enabled: Option<bool>,
    pub adapter_enabled: Option<bool>,
    pub ac_physically_connected: Option<bool>,
    pub charge_mode_name: &'static str,
    pub magsafe_led_name: &'static str,
    pub system_watts: Option<f32>,
    pub adapter_watts: Option<f32>,
    pub battery_watts: Option<f32>,
    pub battery_temp_c: Option<f32>,
}

impl Default for SmcTelemetry {
    fn default() -> Self {
        Self {
            charging_enabled: None,
            adapter_enabled: None,
            ac_physically_connected: None,
            charge_mode_name: "unavailable",
            magsafe_led_name: "unavailable",
            system_watts: None,
            adapter_watts: None,
            battery_watts: None,
            battery_temp_c: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct KeyInfo {
    data_size: u32,
    data_type: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SmcCapabilities {
    pub charge_mode: ChargeControlMode,
    pub adapter_mode: AdapterControlMode,
    pub has_magsafe_led: bool,
    pub has_ac_power_key: bool,
}

pub struct SmcClient {
    conn: IoConnect,
    caps: SmcCapabilities,
}

impl Drop for SmcClient {
    fn drop(&mut self) {
        if self.conn != 0 {
            unsafe {
                IOServiceClose(self.conn);
            }
            self.conn = 0;
        }
    }
}

fn key_to_fourcc(key: &[u8; 4]) -> u32 {
    ((key[0] as u32) << 24)
        | ((key[1] as u32) << 16)
        | ((key[2] as u32) << 8)
        | (key[3] as u32)
}

const TYPE_FLT: u32 = ((b'f' as u32) << 24)
    | ((b'l' as u32) << 16)
    | ((b't' as u32) << 8)
    | (b' ' as u32);
const TYPE_SP78: u32 = ((b's' as u32) << 24)
    | ((b'p' as u32) << 16)
    | ((b'7' as u32) << 8)
    | (b'8' as u32);

impl SmcClient {
    pub fn open() -> Result<Self, String> {
        let name = CString::new("AppleSMC").unwrap();
        let service = unsafe {
            let matching = IOServiceMatching(name.as_ptr());
            if matching.is_null() {
                return Err("IOServiceMatching(AppleSMC) returned null".into());
            }
            IOServiceGetMatchingService(K_IO_MAIN_PORT_DEFAULT, matching)
        };
        if service == 0 {
            return Err("AppleSMC service not found".into());
        }

        let mut conn: IoConnect = 0;
        let kr = unsafe { IOServiceOpen(service, mach_task_self_, 0, &mut conn) };
        unsafe {
            IOObjectRelease(service);
        }
        if kr != K_IO_RETURN_SUCCESS || conn == 0 {
            return Err(format!("IOServiceOpen(AppleSMC) failed: 0x{:08x}", kr as u32));
        }

        let mut client = Self {
            conn,
            caps: SmcCapabilities {
                charge_mode: ChargeControlMode::Unsupported,
                adapter_mode: AdapterControlMode::Unsupported,
                has_magsafe_led: false,
                has_ac_power_key: false,
            },
        };
        client.caps = client.probe_capabilities();
        Ok(client)
    }

    pub fn capabilities(&self) -> SmcCapabilities {
        self.caps
    }

    fn call(&self, input: &SmcKeyData) -> Result<SmcKeyData, String> {
        let mut output = SmcKeyData::default();
        let mut out_size = std::mem::size_of::<SmcKeyData>();
        let kr = unsafe {
            IOConnectCallStructMethod(
                self.conn,
                KERNEL_INDEX_SMC,
                input as *const SmcKeyData as *const c_void,
                std::mem::size_of::<SmcKeyData>(),
                &mut output as *mut SmcKeyData as *mut c_void,
                &mut out_size,
            )
        };
        if kr != K_IO_RETURN_SUCCESS {
            return Err(format!("SMC IOKit error 0x{:08x}", kr as u32));
        }
        if output.result != 0 {
            return Err(format!("SMC result error {}", output.result));
        }
        Ok(output)
    }

    fn read_key_info(&self, key: &[u8; 4]) -> Result<KeyInfo, String> {
        let mut input = SmcKeyData::default();
        input.key = key_to_fourcc(key);
        input.data8 = SMC_CMD_READ_KEYINFO;
        let out = self.call(&input)?;
        if out.key_info.data_size == 0 || out.key_info.data_size > 32 {
            return Err(format!(
                "SMC key {:?} invalid dataSize {}",
                std::str::from_utf8(key).unwrap_or("????"),
                out.key_info.data_size
            ));
        }
        Ok(KeyInfo {
            data_size: out.key_info.data_size,
            data_type: out.key_info.data_type,
        })
    }

    fn key_exists(&self, key: &[u8; 4], expected_size: u32) -> bool {
        match self.read_key_info(key) {
            Ok(info) => info.data_size == expected_size,
            Err(_) => false,
        }
    }

    fn probe_capabilities(&self) -> SmcCapabilities {
        let charge_mode = if self.key_exists(b"CH0B", 1) && self.key_exists(b"CH0C", 1) {
            ChargeControlMode::Ch0bCh0c
        } else if self.key_exists(b"CHTE", 4) {
            ChargeControlMode::Chte
        } else {
            ChargeControlMode::Unsupported
        };

        let adapter_mode = if self.key_exists(b"CH0I", 1) {
            AdapterControlMode::Ch0i
        } else if self.key_exists(b"CH0J", 1) {
            AdapterControlMode::Ch0j
        } else if self.key_exists(b"CHIE", 1) {
            AdapterControlMode::Chie
        } else {
            AdapterControlMode::Unsupported
        };

        SmcCapabilities {
            charge_mode,
            adapter_mode,
            has_magsafe_led: self.key_exists(b"ACLC", 1),
            has_ac_power_key: self.key_exists(b"AC-W", 1),
        }
    }

    fn read_bytes(&self, key: &[u8; 4]) -> Result<(KeyInfo, [u8; 32]), String> {
        let info = self.read_key_info(key)?;
        let mut input = SmcKeyData::default();
        input.key = key_to_fourcc(key);
        input.key_info.data_size = info.data_size;
        input.data8 = SMC_CMD_READ_BYTES;
        let out = self.call(&input)?;
        Ok((info, out.bytes))
    }

    fn write_bytes(&self, key: &[u8; 4], data: &[u8]) -> Result<(), String> {
        let info = self.read_key_info(key)?;
        if info.data_size as usize != data.len() {
            return Err(format!(
                "SMC key {:?} size mismatch: expected {}, got {}",
                std::str::from_utf8(key).unwrap_or("????"),
                info.data_size,
                data.len()
            ));
        }
        let mut input = SmcKeyData::default();
        input.key = key_to_fourcc(key);
        input.key_info.data_size = info.data_size;
        input.data8 = SMC_CMD_WRITE_BYTES;
        input.bytes[..data.len()].copy_from_slice(data);
        self.call(&input).map(|_| ())
    }

    fn read_f32(&self, key: &[u8; 4]) -> Option<f32> {
        let (info, bytes) = self.read_bytes(key).ok()?;
        let val = if info.data_type == TYPE_FLT && info.data_size == 4 {
            f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else if info.data_type == TYPE_SP78 && info.data_size == 2 {
            let raw = i16::from_be_bytes([bytes[0], bytes[1]]);
            raw as f32 / 256.0
        } else {
            return None;
        };
        if val.is_finite() {
            Some(val)
        } else {
            None
        }
    }

    pub fn is_charging_enabled(&self) -> Result<bool, String> {
        match self.caps.charge_mode {
            ChargeControlMode::Ch0bCh0c => {
                let (_, bytes) = self.read_bytes(b"CH0B")?;
                Ok(bytes[0] == 0x00)
            }
            ChargeControlMode::Chte => {
                let (_, bytes) = self.read_bytes(b"CHTE")?;
                Ok(bytes[0..4] == [0x00, 0x00, 0x00, 0x00])
            }
            ChargeControlMode::Unsupported => Err("No supported charge-control SMC keys".into()),
        }
    }

    pub fn set_charging(&self, enable: bool) -> Result<(), String> {
        match self.caps.charge_mode {
            ChargeControlMode::Ch0bCh0c => {
                let val: [u8; 1] = if enable { [0x00] } else { [0x02] };
                self.write_bytes(b"CH0B", &val)?;
                self.write_bytes(b"CH0C", &val)?;
                Ok(())
            }
            ChargeControlMode::Chte => {
                let val: [u8; 4] = if enable {
                    [0x00, 0x00, 0x00, 0x00]
                } else {
                    [0x01, 0x00, 0x00, 0x00]
                };
                self.write_bytes(b"CHTE", &val)
            }
            ChargeControlMode::Unsupported => Err("No supported charge-control SMC keys".into()),
        }
    }

    pub fn is_adapter_enabled(&self) -> Result<bool, String> {
        let key = match self.caps.adapter_mode {
            AdapterControlMode::Ch0i => b"CH0I",
            AdapterControlMode::Ch0j => b"CH0J",
            AdapterControlMode::Chie => b"CHIE",
            AdapterControlMode::Unsupported => {
                return Err("No supported adapter-control SMC keys".into())
            }
        };
        let (_, bytes) = self.read_bytes(key)?;
        Ok(bytes[0] == 0x00)
    }

    pub fn set_adapter(&self, enable: bool) -> Result<(), String> {
        match self.caps.adapter_mode {
            AdapterControlMode::Ch0i => {
                let val = if enable { [0x00] } else { [0x01] };
                self.write_bytes(b"CH0I", &val)
            }
            AdapterControlMode::Ch0j => {
                let val = if enable { [0x00] } else { [0x01] };
                self.write_bytes(b"CH0J", &val)
            }
            AdapterControlMode::Chie => {
                let val = if enable { [0x00] } else { [0x08] };
                self.write_bytes(b"CHIE", &val)
            }
            AdapterControlMode::Unsupported => {
                Err("No supported adapter-control SMC keys".into())
            }
        }
    }

    pub fn set_magsafe_led(&self, led: MagSafeLed) -> Result<(), String> {
        if !self.caps.has_magsafe_led {
            return Ok(());
        }
        self.write_bytes(b"ACLC", &[led.to_smc_byte()])
    }

    pub fn read_magsafe_led_name(&self) -> &'static str {
        if !self.caps.has_magsafe_led {
            return "none";
        }
        match self.read_bytes(b"ACLC") {
            Ok((_, bytes)) => MagSafeLed::from_smc_byte(bytes[0]),
            Err(_) => "unknown",
        }
    }

    pub fn is_ac_physically_connected(&self) -> Option<bool> {
        if !self.caps.has_ac_power_key {
            return None;
        }
        let (_, bytes) = self.read_bytes(b"AC-W").ok()?;
        Some((bytes[0] as i8) > 0)
    }

    pub fn read_telemetry(&self) -> SmcTelemetry {
        let temps = [
            self.read_f32(b"TB0T"),
            self.read_f32(b"TB1T"),
            self.read_f32(b"TB2T"),
        ];
        let battery_temp_c = temps
            .into_iter()
            .flatten()
            .filter(|t| *t > -10.0 && *t < 100.0)
            .reduce(f32::max);

        let system_watts = self.read_f32(b"PSTR").filter(|w| *w >= 0.0 && *w < 500.0);
        let adapter_watts = self.read_f32(b"PDTR").filter(|w| *w >= 0.0 && *w < 500.0);
        let battery_watts = self.read_f32(b"PPBR").filter(|w| w.abs() < 500.0);

        SmcTelemetry {
            charging_enabled: self.is_charging_enabled().ok(),
            adapter_enabled: self.is_adapter_enabled().ok(),
            ac_physically_connected: self.is_ac_physically_connected(),
            charge_mode_name: self.caps.charge_mode.as_str(),
            magsafe_led_name: self.read_magsafe_led_name(),
            system_watts,
            adapter_watts,
            battery_watts,
            battery_temp_c,
        }
    }

    pub fn reset_safe(&self) {
        let _ = self.set_adapter(true);
        let _ = self.set_charging(true);
        let _ = self.set_magsafe_led(MagSafeLed::System);
    }
}
