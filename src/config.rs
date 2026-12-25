use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::schedule::ScheduleEntry;

pub const DEFAULT_SOCKET_PATH: &str = "/var/run/battd.sock";
pub const DEFAULT_CONFIG_DIR: &str = "/Library/Application Support/battd";
pub const DEFAULT_CONFIG_FILE: &str = "/Library/Application Support/battd/config.conf";

pub const MIN_LIMIT_PCT: u8 = 20;
pub const MAX_LIMIT_PCT: u8 = 100;
pub const MIN_CALIBRATION_LOW_PCT: u8 = 15;
pub const MAX_CALIBRATION_LOW_PCT: u8 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalibrationPhase {
    ChargingToFull1,
    DischargingToLow,
    ChargingToFull2,
    HoldingFull,
    DischargingToLimit,
}

impl CalibrationPhase {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ChargingToFull1 => "charging_to_100_initial",
            Self::DischargingToLow => "discharging_to_low",
            Self::ChargingToFull2 => "charging_to_100_final",
            Self::HoldingFull => "holding_at_100",
            Self::DischargingToLimit => "discharging_to_limit",
        }
    }

    pub fn display_step(&self) -> &'static str {
        match self {
            Self::ChargingToFull1 => "1/5 Charging to 100%",
            Self::DischargingToLow => "2/5 Discharging to low target",
            Self::ChargingToFull2 => "3/5 Recharging to 100%",
            Self::HoldingFull => "4/5 Holding at 100% (cell balancing)",
            Self::DischargingToLimit => "5/5 Returning to charge limit",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "charging_to_100_initial" => Some(Self::ChargingToFull1),
            "discharging_to_low" => Some(Self::DischargingToLow),
            "charging_to_100_final" => Some(Self::ChargingToFull2),
            "holding_at_100" => Some(Self::HoldingFull),
            "discharging_to_limit" => Some(Self::DischargingToLimit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OperatingMode {
    Normal,
    TopUp,
    ForceDischarge { target: u8 },
    Calibration {
        phase: CalibrationPhase,
        phase_started_unix: u64,
    },
}

impl OperatingMode {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::TopUp => "topup",
            Self::ForceDischarge { .. } => "discharge",
            Self::Calibration { .. } => "calibration",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub limit: u8,
    pub sailing_enabled: bool,
    pub sailing_delta: u8,
    pub auto_discharge: bool,
    pub heat_protection_enabled: bool,
    pub max_temp_c: f32,
    pub magsafe_led: bool,
    pub disable_charging_before_sleep: bool,
    pub allow_discharge_in_clamshell: bool,
    pub prevent_sleep_during_calibration: bool,
    pub auto_low_power_below_pct: Option<u8>,
    pub calibration_low_pct: u8,
    pub calibration_hold_secs: u64,
    pub schedules: Vec<ScheduleEntry>,
    pub mode: OperatingMode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            limit: 80,
            sailing_enabled: true,
            sailing_delta: 5,
            auto_discharge: true,
            heat_protection_enabled: true,
            max_temp_c: 35.0,
            magsafe_led: true,
            disable_charging_before_sleep: true,
            allow_discharge_in_clamshell: true,
            prevent_sleep_during_calibration: true,
            auto_low_power_below_pct: None,
            calibration_low_pct: 15,
            calibration_hold_secs: 3600,
            schedules: Vec::new(),
            mode: OperatingMode::Normal,
        }
    }
}

impl Config {
    pub fn next_schedule_id(&self) -> u32 {
        self.schedules.iter().map(|s| s.id).max().unwrap_or(0) + 1
    }
    pub fn sailing_lower(&self) -> u8 {
        if self.sailing_enabled {
            self.limit.saturating_sub(self.sailing_delta).max(MIN_LIMIT_PCT)
        } else {
            self.limit
        }
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        Ok(Self::parse(&content))
    }

    pub fn parse(content: &str) -> Self {
        let mut cfg = Self::default();
        let mut mode_str = String::from("normal");
        let mut discharge_target: u8 = 80;
        let mut cal_phase: Option<CalibrationPhase> = None;
        let mut cal_started: u64 = 0;

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "limit" => {
                    if let Ok(n) = v.parse::<u8>() {
                        cfg.limit = n.clamp(MIN_LIMIT_PCT, MAX_LIMIT_PCT);
                    }
                }
                "sailing_enabled" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.sailing_enabled = b;
                    }
                }
                "sailing_delta" => {
                    if let Ok(n) = v.parse::<u8>() {
                        cfg.sailing_delta = n.clamp(1, 30);
                    }
                }
                "auto_discharge" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.auto_discharge = b;
                    }
                }
                "heat_protection_enabled" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.heat_protection_enabled = b;
                    }
                }
                "max_temp_c" => {
                    if let Ok(t) = v.parse::<f32>() {
                        if t.is_finite() {
                            cfg.max_temp_c = t.clamp(25.0, 50.0);
                        }
                    }
                }
                "magsafe_led" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.magsafe_led = b;
                    }
                }
                "disable_charging_before_sleep" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.disable_charging_before_sleep = b;
                    }
                }
                "allow_discharge_in_clamshell" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.allow_discharge_in_clamshell = b;
                    }
                }
                "prevent_sleep_during_calibration" => {
                    if let Ok(b) = v.parse::<bool>() {
                        cfg.prevent_sleep_during_calibration = b;
                    }
                }
                "auto_low_power_below_pct" => {
                    if v == "none" || v == "off" || v.is_empty() {
                        cfg.auto_low_power_below_pct = None;
                    } else if let Ok(n) = v.parse::<u8>() {
                        cfg.auto_low_power_below_pct = Some(n.clamp(5, 80));
                    }
                }
                "schedule" => {
                    if let Some(entry) = ScheduleEntry::parse_serialized(v) {
                        cfg.schedules.push(entry);
                    }
                }
                "calibration_low_pct" => {
                    if let Ok(n) = v.parse::<u8>() {
                        cfg.calibration_low_pct =
                            n.clamp(MIN_CALIBRATION_LOW_PCT, MAX_CALIBRATION_LOW_PCT);
                    }
                }
                "calibration_hold_secs" => {
                    if let Ok(n) = v.parse::<u64>() {
                        cfg.calibration_hold_secs = n.clamp(60, 14400);
                    }
                }
                "mode" => mode_str = v.to_string(),
                "discharge_target" => {
                    if let Ok(n) = v.parse::<u8>() {
                        discharge_target = n.clamp(MIN_LIMIT_PCT, MAX_LIMIT_PCT);
                    }
                }
                "calibration_phase" => {
                    cal_phase = CalibrationPhase::from_str(v);
                }
                "calibration_phase_started_unix" => {
                    if let Ok(n) = v.parse::<u64>() {
                        cal_started = n;
                    }
                }
                _ => {}
            }
        }

        cfg.mode = match mode_str.as_str() {
            "topup" => OperatingMode::TopUp,
            "discharge" => OperatingMode::ForceDischarge {
                target: discharge_target,
            },
            "calibration" => {
                if let Some(phase) = cal_phase {
                    OperatingMode::Calibration {
                        phase,
                        phase_started_unix: cal_started,
                    }
                } else {
                    OperatingMode::Normal
                }
            }
            _ => OperatingMode::Normal,
        };

        cfg
    }

    pub fn serialize(&self) -> String {
        let mut out = String::with_capacity(512);
        out.push_str("# battd configuration and persisted state\n");
        out.push_str(&format!("limit={}\n", self.limit));
        out.push_str(&format!("sailing_enabled={}\n", self.sailing_enabled));
        out.push_str(&format!("sailing_delta={}\n", self.sailing_delta));
        out.push_str(&format!("auto_discharge={}\n", self.auto_discharge));
        out.push_str(&format!(
            "heat_protection_enabled={}\n",
            self.heat_protection_enabled
        ));
        out.push_str(&format!("max_temp_c={:.1}\n", self.max_temp_c));
        out.push_str(&format!("magsafe_led={}\n", self.magsafe_led));
        out.push_str(&format!(
            "disable_charging_before_sleep={}\n",
            self.disable_charging_before_sleep
        ));
        out.push_str(&format!(
            "allow_discharge_in_clamshell={}\n",
            self.allow_discharge_in_clamshell
        ));
        out.push_str(&format!(
            "prevent_sleep_during_calibration={}\n",
            self.prevent_sleep_during_calibration
        ));
        match self.auto_low_power_below_pct {
            Some(pct) => out.push_str(&format!("auto_low_power_below_pct={}\n", pct)),
            None => out.push_str("auto_low_power_below_pct=none\n"),
        }
        out.push_str(&format!(
            "calibration_low_pct={}\n",
            self.calibration_low_pct
        ));
        out.push_str(&format!(
            "calibration_hold_secs={}\n",
            self.calibration_hold_secs
        ));
        for sched in &self.schedules {
            out.push_str(&format!("schedule={}\n", sched.serialize()));
        }
        out.push_str(&format!("mode={}\n", self.mode.name()));
        match self.mode {
            OperatingMode::ForceDischarge { target } => {
                out.push_str(&format!("discharge_target={}\n", target));
            }
            OperatingMode::Calibration {
                phase,
                phase_started_unix,
            } => {
                out.push_str(&format!("calibration_phase={}\n", phase.as_str()));
                out.push_str(&format!(
                    "calibration_phase_started_unix={}\n",
                    phase_started_unix
                ));
            }
            _ => {}
        }
        out
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let tmp_path: PathBuf = {
            let mut p = path.as_os_str().to_os_string();
            p.push(".tmp");
            PathBuf::from(p)
        };
        fs::write(&tmp_path, self.serialize())?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_default_config() {
        let cfg = Config::default();
        let parsed = Config::parse(&cfg.serialize());
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn roundtrip_calibration_state() {
        let cfg = Config {
            limit: 75,
            sailing_enabled: true,
            sailing_delta: 5,
            auto_discharge: false,
            heat_protection_enabled: true,
            max_temp_c: 36.5,
            magsafe_led: false,
            disable_charging_before_sleep: true,
            allow_discharge_in_clamshell: false,
            prevent_sleep_during_calibration: true,
            auto_low_power_below_pct: Some(25),
            calibration_low_pct: 18,
            calibration_hold_secs: 1800,
            schedules: vec![ScheduleEntry {
                id: 1,
                days_mask: crate::schedule::DAYS_WEEKDAYS,
                hour: 7,
                minute: 30,
                action: crate::schedule::ScheduleAction::TopUp,
                enabled: true,
            }],
            mode: OperatingMode::Calibration {
                phase: CalibrationPhase::HoldingFull,
                phase_started_unix: 1_750_000_000,
            },
        };
        let parsed = Config::parse(&cfg.serialize());
        assert_eq!(cfg, parsed);
    }

    #[test]
    fn clamps_invalid_values() {
        let raw = "limit=5\nsailing_delta=99\nmax_temp_c=99.0\ncalibration_low_pct=2\n";
        let cfg = Config::parse(raw);
        assert_eq!(cfg.limit, MIN_LIMIT_PCT);
        assert_eq!(cfg.sailing_delta, 30);
        assert!((cfg.max_temp_c - 50.0).abs() < 0.01);
        assert_eq!(cfg.calibration_low_pct, MIN_CALIBRATION_LOW_PCT);
    }
}
