use crate::battery::BatterySnapshot;
use crate::config::{Config, OperatingMode};
use crate::controller::ControllerStatus;
use crate::smc::SmcTelemetry;

#[derive(Debug, Clone, PartialEq)]
pub struct StatusReport {
    pub daemon_running: bool,
    pub dry_run: bool,
    pub low_power_mode: Option<bool>,
    pub sleep_prevented: bool,
    pub battery: BatterySnapshot,
    pub smc: SmcTelemetry,
    pub config: Config,
    pub controller: ControllerStatus,
}

pub fn escape_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn opt_f32_json(v: Option<f32>) -> String {
    match v {
        Some(n) if n.is_finite() => format!("{:.2}", n),
        _ => String::from("null"),
    }
}

fn opt_u32_json(v: Option<u32>) -> String {
    match v {
        Some(n) => n.to_string(),
        None => String::from("null"),
    }
}

fn opt_bool_json(v: Option<bool>) -> String {
    match v {
        Some(true) => String::from("true"),
        Some(false) => String::from("false"),
        None => String::from("null"),
    }
}

impl StatusReport {
    pub fn to_json(&self) -> String {
        let cal_phase_json = match self.config.mode {
            OperatingMode::Calibration { phase, .. } => format!("\"{}\"", phase.as_str()),
            _ => String::from("null"),
        };
        let cal_step_json = match self.config.mode {
            OperatingMode::Calibration { phase, .. } => format!("\"{}\"", phase.display_step()),
            _ => String::from("null"),
        };
        let discharge_target_json = match self.config.mode {
            OperatingMode::ForceDischarge { target } => target.to_string(),
            _ => String::from("null"),
        };

        let effective_temp = self.effective_temp_c();
        let system_watts = self.effective_system_watts();
        let adapter_watts = self.effective_adapter_watts();
        let battery_watts = self.effective_battery_watts();
        let ac_connected = self.effective_ac_connected();

        format!(
            "{{\
\"daemon_running\":{},\
\"dry_run\":{},\
\"soc_pct\":{},\
\"raw_capacity_mah\":{},\
\"max_capacity_mah\":{},\
\"design_capacity_mah\":{},\
\"health_pct\":{:.2},\
\"cycle_count\":{},\
\"is_charging\":{},\
\"fully_charged\":{},\
\"external_connected\":{},\
\"ac_physically_connected\":{},\
\"clamshell_closed\":{},\
\"time_to_full_min\":{},\
\"time_to_empty_min\":{},\
\"low_power_mode\":{},\
\"auto_low_power_below_pct\":{},\
\"allow_discharge_in_clamshell\":{},\
\"prevent_sleep_during_calibration\":{},\
\"sleep_prevented\":{},\
\"schedules_count\":{},\
\"voltage_v\":{:.3},\
\"amperage_a\":{:.3},\
\"temp_c\":{},\
\"system_watts\":{},\
\"adapter_watts\":{},\
\"battery_watts\":{},\
\"adapter_rated_watts\":{},\
\"adapter_name\":\"{}\",\
\"smc_charging_enabled\":{},\
\"smc_adapter_enabled\":{},\
\"smc_charge_mode\":\"{}\",\
\"smc_magsafe_led\":\"{}\",\
\"mode\":\"{}\",\
\"limit\":{},\
\"sailing_enabled\":{},\
\"sailing_lower\":{},\
\"auto_discharge\":{},\
\"heat_protection_enabled\":{},\
\"max_temp_c\":{:.1},\
\"heat_paused\":{},\
\"sailing_holding\":{},\
\"discharge_target\":{},\
\"calibration_phase\":{},\
\"calibration_step\":{},\
\"calibration_hold_remaining_secs\":{},\
\"reason\":\"{}\"\
}}",
            self.daemon_running,
            self.dry_run,
            self.battery.current_capacity_pct,
            self.battery.raw_current_capacity_mah,
            self.battery.raw_max_capacity_mah,
            self.battery.design_capacity_mah,
            self.battery.health_pct(),
            self.battery.cycle_count,
            self.battery.is_charging,
            self.battery.fully_charged,
            self.battery.external_connected,
            ac_connected,
            self.battery.clamshell_closed,
            opt_u32_json(self.battery.time_to_full_min),
            opt_u32_json(self.battery.time_to_empty_min),
            opt_bool_json(self.low_power_mode),
            opt_u32_json(self.config.auto_low_power_below_pct.map(u32::from)),
            self.config.allow_discharge_in_clamshell,
            self.config.prevent_sleep_during_calibration,
            self.sleep_prevented,
            self.config.schedules.len(),
            self.battery.voltage_mv as f64 / 1000.0,
            self.battery.amperage_ma as f64 / 1000.0,
            opt_f32_json(effective_temp),
            opt_f32_json(system_watts),
            opt_f32_json(adapter_watts),
            opt_f32_json(battery_watts),
            opt_u32_json(self.battery.adapter_watts),
            escape_json(&self.battery.adapter_name),
            opt_bool_json(self.smc.charging_enabled),
            opt_bool_json(self.smc.adapter_enabled),
            escape_json(self.smc.charge_mode_name),
            escape_json(self.smc.magsafe_led_name),
            self.config.mode.name(),
            self.config.limit,
            self.config.sailing_enabled,
            self.config.sailing_lower(),
            self.config.auto_discharge,
            self.config.heat_protection_enabled,
            self.config.max_temp_c,
            self.controller.heat_paused,
            self.controller.sailing_holding,
            discharge_target_json,
            cal_phase_json,
            cal_step_json,
            opt_u32_json(self.controller.calibration_hold_remaining_secs),
            escape_json(&self.controller.reason),
        )
    }

    pub fn effective_temp_c(&self) -> Option<f32> {
        self.smc.battery_temp_c.or(self.battery.temperature_c)
    }

    pub fn effective_system_watts(&self) -> Option<f32> {
        self.smc
            .system_watts
            .or(self.battery.telemetry_system_load_w)
    }

    pub fn effective_adapter_watts(&self) -> Option<f32> {
        self.smc
            .adapter_watts
            .or(self.battery.telemetry_system_power_in_w)
    }

    pub fn effective_battery_watts(&self) -> Option<f32> {
        // Signed wattage from battery V * I is most informative (+ charging, - discharging)
        let vi_w = (self.battery.voltage_mv as f64 * self.battery.amperage_ma as f64) / 1_000_000.0;
        if vi_w.abs() >= 0.05 {
            Some(vi_w as f32)
        } else {
            self.battery
                .telemetry_battery_power_w
                .or(self.smc.battery_watts)
                .or(Some(0.0))
        }
    }

    pub fn effective_ac_connected(&self) -> bool {
        self.smc
            .ac_physically_connected
            .unwrap_or(self.battery.external_connected)
    }

    pub fn to_human(&self) -> String {
        let mut s = String::with_capacity(512);
        let ac = self.effective_ac_connected();
        let charge_state = if self.battery.is_charging {
            "Charging"
        } else if !ac {
            "On Battery"
        } else if self.smc.adapter_enabled == Some(false) {
            "Discharging (AC inhibited)"
        } else if self.battery.fully_charged {
            "Full"
        } else {
            "Holding on AC"
        };

        let mode_desc = match self.config.mode {
            OperatingMode::Normal => {
                if self.config.sailing_enabled {
                    format!(
                        "Normal (limit {}%, sailing {}–{}%)",
                        self.config.limit,
                        self.config.sailing_lower(),
                        self.config.limit
                    )
                } else {
                    format!("Normal (limit {}%)", self.config.limit)
                }
            }
            OperatingMode::TopUp => String::from("Top Up to 100%"),
            OperatingMode::ForceDischarge { target } => {
                format!("Force Discharge → {}%", target)
            }
            OperatingMode::Calibration { phase, .. } => {
                if let Some(rem) = self.controller.calibration_hold_remaining_secs {
                    format!("Calibration: {} ({}m left)", phase.display_step(), rem.div_ceil(60))
                } else {
                    format!("Calibration: {}", phase.display_step())
                }
            }
        };

        s.push_str(&format!(
            "Battery:       {}% ({} / {} mAh) — {}\n",
            self.battery.current_capacity_pct,
            self.battery.raw_current_capacity_mah,
            self.battery.raw_max_capacity_mah,
            charge_state
        ));
        s.push_str(&format!(
            "Max Capacity:  {:.1}% ({} / {} mAh design) | {} cycles\n",
            self.battery.health_pct(),
            self.battery.raw_max_capacity_mah,
            self.battery.design_capacity_mah,
            self.battery.cycle_count
        ));

        let sys_w = self
            .effective_system_watts()
            .map(|w| format!("{:.2} W", w))
            .unwrap_or_else(|| "n/a".into());
        let dc_w = self
            .effective_adapter_watts()
            .map(|w| format!("{:.2} W", w))
            .unwrap_or_else(|| "n/a".into());
        let bat_w = self
            .effective_battery_watts()
            .map(|w| format!("{:+.2} W", w))
            .unwrap_or_else(|| "n/a".into());
        s.push_str(&format!(
            "Power:         System {} | Adapter {} | Battery {}\n",
            sys_w, dc_w, bat_w
        ));

        let temp = self
            .effective_temp_c()
            .map(|t| format!("{:.1} °C", t))
            .unwrap_or_else(|| "n/a".into());
        s.push_str(&format!(
            "Electrical:    {:.2} V | {:+.2} A | Temp {}\n",
            self.battery.voltage_mv as f64 / 1000.0,
            self.battery.amperage_ma as f64 / 1000.0,
            temp
        ));

        if !self.battery.adapter_name.is_empty() {
            if let Some(w) = self.battery.adapter_watts {
                s.push_str(&format!(
                    "Adapter:       {} ({}W rated)\n",
                    self.battery.adapter_name.trim(),
                    w
                ));
            } else {
                s.push_str(&format!("Adapter:       {}\n", self.battery.adapter_name.trim()));
            }
        }

        s.push_str(&format!("Mode:          {}\n", mode_desc));
        let daemon_str = if !self.daemon_running {
            "not running (read-only snapshot)"
        } else if self.dry_run {
            "running (dry-run)"
        } else {
            "running"
        };
        s.push_str(&format!(
            "Daemon:        {} | SMC: {} | LED: {}\n",
            daemon_str, self.smc.charge_mode_name, self.smc.magsafe_led_name
        ));
        if self.daemon_running && !self.controller.reason.is_empty() {
            s.push_str(&format!("Policy:        {}\n", self.controller.reason));
        }
        s
    }
}
