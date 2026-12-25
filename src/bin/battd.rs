use std::env;
use std::ffi::{c_char, c_int, CString};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use battd::battery::read_battery;
use battd::config::{
    CalibrationPhase, Config, OperatingMode, DEFAULT_CONFIG_FILE, DEFAULT_SOCKET_PATH,
    MAX_CALIBRATION_LOW_PCT, MAX_LIMIT_PCT, MIN_CALIBRATION_LOW_PCT, MIN_LIMIT_PCT,
};
use battd::controller::{Controller, EvalInput, SmcAction};
use battd::power_events::{run_event_loop, EventHandler, LoopEvent};
use battd::power_ops::{read_low_power_mode, set_low_power_mode, SleepAssertion};
use battd::protocol::StatusReport;
use battd::schedule::{
    due_schedules, local_clock_from_unix, next_schedule_delay_secs, parse_days, parse_hhmm,
    schedules_to_json, ScheduleAction, ScheduleEntry,
};
use battd::smc::{MagSafeLed, SmcClient};

#[repr(C)]
struct Group {
    gr_name: *mut c_char,
    gr_passwd: *mut c_char,
    gr_gid: u32,
    gr_mem: *mut *mut c_char,
}

extern "C" {
    fn geteuid() -> u32;
    fn getgrnam(name: *const c_char) -> *mut Group;
    fn chown(path: *const c_char, owner: u32, group: u32) -> c_int;
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

struct AppliedSmcState {
    charging_enabled: bool,
    adapter_enabled: bool,
    magsafe_led: MagSafeLed,
}

struct Daemon {
    smc: SmcClient,
    config: Config,
    config_path: PathBuf,
    controller: Controller,
    listener: UnixListener,
    dry_run: bool,
    last_applied: Option<AppliedSmcState>,
    sleep_assertion: SleepAssertion,
    last_schedule_minute_key: Option<u64>,
    auto_low_power_engaged: bool,
    cached_low_power: Option<bool>,
    cached_low_power_unix: u64,
}

impl Daemon {
    fn read_eval_input(&self) -> Result<(battd::battery::BatterySnapshot, battd::smc::SmcTelemetry, EvalInput), String> {
        let bat = read_battery()?;
        let smc_tel = self.smc.read_telemetry();
        let ac_connected = smc_tel
            .ac_physically_connected
            .unwrap_or(bat.external_connected);
        let temp_c = smc_tel.battery_temp_c.or(bat.temperature_c);
        let input = EvalInput {
            soc: bat.current_capacity_pct,
            ac_connected,
            fully_charged: bat.fully_charged,
            amperage_ma: bat.amperage_ma,
            temp_c,
            clamshell_closed: bat.clamshell_closed,
        };
        Ok((bat, smc_tel, input))
    }

    fn apply_smc(&mut self, action: &SmcAction, force: bool) {
        let unchanged = !force
            && self.last_applied.as_ref().is_some_and(|prev| {
                prev.charging_enabled == action.charging_enabled
                    && prev.adapter_enabled == action.adapter_enabled
                    && prev.magsafe_led == action.magsafe_led
            });
        if unchanged {
            return;
        }

        if self.dry_run {
            eprintln!(
                "[battd dry-run] charging={} adapter={} led={:?} ({})",
                action.charging_enabled,
                action.adapter_enabled,
                action.magsafe_led,
                self.controller.status().reason
            );
            self.last_applied = Some(AppliedSmcState {
                charging_enabled: action.charging_enabled,
                adapter_enabled: action.adapter_enabled,
                magsafe_led: action.magsafe_led,
            });
            return;
        }

        // Order matters for safety: when enabling adapter, enable adapter BEFORE charging;
        // when disabling adapter, disable charging BEFORE disabling adapter.
        let mut ok = true;
        if action.adapter_enabled {
            if let Err(e) = self.smc.set_adapter(true) {
                eprintln!("[battd] set_adapter(true) failed: {}", e);
                ok = false;
            }
            if let Err(e) = self.smc.set_charging(action.charging_enabled) {
                eprintln!("[battd] set_charging({}) failed: {}", action.charging_enabled, e);
                ok = false;
            }
        } else {
            if let Err(e) = self.smc.set_charging(false) {
                eprintln!("[battd] set_charging(false) failed: {}", e);
                ok = false;
            }
            if let Err(e) = self.smc.set_adapter(false) {
                eprintln!("[battd] set_adapter(false) failed: {}", e);
                ok = false;
            }
        }

        if let Err(e) = self.smc.set_magsafe_led(action.magsafe_led) {
            eprintln!("[battd] set_magsafe_led({:?}) failed: {}", action.magsafe_led, e);
        }

        if ok {
            self.last_applied = Some(AppliedSmcState {
                charging_enabled: action.charging_enabled,
                adapter_enabled: action.adapter_enabled,
                magsafe_led: action.magsafe_led,
            });
        }
    }

    fn save_config(&self) {
        if let Err(e) = self.config.save(&self.config_path) {
            eprintln!(
                "[battd] failed to save config to {}: {}",
                self.config_path.display(),
                e
            );
        }
    }

    fn process_due_schedules(&mut self, unix_now: u64) -> bool {
        if self.config.schedules.is_empty() {
            return false;
        }
        let clock = local_clock_from_unix(unix_now);
        let due = due_schedules(&self.config.schedules, clock, self.last_schedule_minute_key);
        if due.is_empty() {
            return false;
        }
        self.last_schedule_minute_key = Some(clock.minute_key);
        let mut changed = false;
        for entry in due {
            eprintln!(
                "[battd] schedule #{} fired: {}",
                entry.id,
                entry.action.display_label()
            );
            match entry.action {
                ScheduleAction::TopUp => {
                    self.config.mode = OperatingMode::TopUp;
                    self.controller.reset_runtime_flags();
                    changed = true;
                }
                ScheduleAction::Limit(n) => {
                    self.config.limit = n;
                    self.config.mode = OperatingMode::Normal;
                    self.controller.reset_runtime_flags();
                    changed = true;
                }
                ScheduleAction::Discharge(n) => {
                    self.config.mode = OperatingMode::ForceDischarge { target: n };
                    changed = true;
                }
                ScheduleAction::Calibrate => {
                    self.config.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::ChargingToFull1,
                        phase_started_unix: unix_now,
                    };
                    self.controller.reset_runtime_flags();
                    changed = true;
                }
                ScheduleAction::LowPowerOn => {
                    if set_low_power_mode(true, self.dry_run).is_ok() {
                        self.cached_low_power = Some(true);
                        self.cached_low_power_unix = unix_now;
                    }
                    self.auto_low_power_engaged = false;
                }
                ScheduleAction::LowPowerOff => {
                    if set_low_power_mode(false, self.dry_run).is_ok() {
                        self.cached_low_power = Some(false);
                        self.cached_low_power_unix = unix_now;
                    }
                    self.auto_low_power_engaged = false;
                }
            }
        }
        if changed {
            self.save_config();
        }
        changed
    }

    fn reconcile(&mut self, force_smc: bool) -> Option<u64> {
        let unix_now = now_unix();
        let schedule_fired = self.process_due_schedules(unix_now);

        let (_, _, input) = match self.read_eval_input() {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[battd] telemetry read failed: {}", e);
                return Some(30);
            }
        };

        let action = self.controller.evaluate(&mut self.config, input, unix_now);
        if action.config_changed {
            self.save_config();
        }
        self.apply_smc(&action, force_smc || schedule_fired);

        // Hold or release PreventUserIdleSystemSleep during calibration / force discharge.
        self.sleep_assertion
            .set_active(action.prevent_idle_sleep, "battd calibration/discharge");

        // Auto Low Power Mode (only releases if battd itself engaged it).
        if let Some(want_lpm) = action.auto_low_power {
            if want_lpm && !self.auto_low_power_engaged {
                if set_low_power_mode(true, self.dry_run).is_ok() {
                    self.auto_low_power_engaged = true;
                    self.cached_low_power = Some(true);
                    self.cached_low_power_unix = unix_now;
                }
            } else if !want_lpm && self.auto_low_power_engaged {
                if set_low_power_mode(false, self.dry_run).is_ok() {
                    self.auto_low_power_engaged = false;
                    self.cached_low_power = Some(false);
                    self.cached_low_power_unix = unix_now;
                }
            }
        }

        // Combine policy timer with next scheduled event (0 busy polling!).
        let sched_delay = next_schedule_delay_secs(&self.config.schedules, local_clock_from_unix(unix_now));
        match (action.next_timer_secs, sched_delay) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn read_low_power_cached(&mut self, force: bool) -> Option<bool> {
        let now = now_unix();
        if force || self.cached_low_power.is_none() || now.saturating_sub(self.cached_low_power_unix) >= 15 {
            self.cached_low_power = read_low_power_mode();
            self.cached_low_power_unix = now;
        }
        self.cached_low_power
    }

    fn build_status(&mut self) -> Result<StatusReport, String> {
        let (battery, smc, _) = self.read_eval_input()?;
        let low_power_mode = self.read_low_power_cached(false);
        Ok(StatusReport {
            daemon_running: true,
            dry_run: self.dry_run,
            low_power_mode,
            sleep_prevented: self.sleep_assertion.is_active(),
            battery,
            smc,
            config: self.config.clone(),
            controller: self.controller.status(),
        })
    }

    fn handle_command(&mut self, line: &str) -> (String, Option<u64>) {
        let parts: Vec<&str> = line.trim().split_whitespace().collect();
        if parts.is_empty() {
            return ("ERR empty command\n".into(), None);
        }

        let mut needs_reconcile = false;
        let response = match parts[0] {
            "status" => match self.build_status() {
                Ok(report) => format!("OK {}\n", report.to_json()),
                Err(e) => format!("ERR {}\n", e),
            },
            "config" => {
                let mut resp = String::from("OK\n");
                resp.push_str(&self.config.serialize());
                resp
            }
            "limit" => {
                if parts.len() < 2 {
                    "ERR usage: limit <20..100>\n".into()
                } else if let Ok(v) = parts[1].parse::<u8>() {
                    if (MIN_LIMIT_PCT..=MAX_LIMIT_PCT).contains(&v) {
                        self.config.limit = v;
                        self.config.mode = OperatingMode::Normal;
                        self.controller.reset_runtime_flags();
                        self.save_config();
                        needs_reconcile = true;
                        format!("OK limit set to {}% (normal mode)\n", v)
                    } else {
                        format!("ERR limit must be {}..={}\n", MIN_LIMIT_PCT, MAX_LIMIT_PCT)
                    }
                } else {
                    "ERR invalid integer\n".into()
                }
            }
            "topup" => {
                if parts.get(1).copied() == Some("cancel") || parts.get(1).copied() == Some("off") {
                    self.config.mode = OperatingMode::Normal;
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    format!("OK top-up cancelled; returned to {}% limit\n", self.config.limit)
                } else {
                    self.config.mode = OperatingMode::TopUp;
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    "OK topping up to 100% (resets to normal limit on unplug)\n".into()
                }
            }
            "toggle" => {
                if matches!(self.config.mode, OperatingMode::TopUp) {
                    self.config.mode = OperatingMode::Normal;
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    format!("OK mode=normal limit={}\n", self.config.limit)
                } else {
                    self.config.mode = OperatingMode::TopUp;
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    "OK mode=topup target=100\n".into()
                }
            }
            "discharge" => {
                match parts.get(1).copied() {
                    Some("stop") | Some("off") => {
                        self.config.mode = OperatingMode::Normal;
                        self.save_config();
                        needs_reconcile = true;
                        format!("OK force discharge stopped (limit {}%)\n", self.config.limit)
                    }
                    Some("auto") => match parts.get(2).copied() {
                        Some("on") | Some("true") => {
                            self.config.auto_discharge = true;
                            self.save_config();
                            needs_reconcile = true;
                            "OK auto-discharge enabled\n".into()
                        }
                        Some("off") | Some("false") => {
                            self.config.auto_discharge = false;
                            self.save_config();
                            needs_reconcile = true;
                            "OK auto-discharge disabled\n".into()
                        }
                        _ => "ERR usage: discharge auto <on|off>\n".into(),
                    },
                    Some(num) => match num.parse::<u8>() {
                        Ok(target) if (MIN_LIMIT_PCT..=MAX_LIMIT_PCT).contains(&target) => {
                            self.config.mode = OperatingMode::ForceDischarge { target };
                            self.save_config();
                            needs_reconcile = true;
                            format!("OK force discharging to {}%\n", target)
                        }
                        _ => format!(
                            "ERR usage: discharge [{}..={}|stop|auto on|off]\n",
                            MIN_LIMIT_PCT, MAX_LIMIT_PCT
                        ),
                    },
                    None => {
                        let target = self.config.limit;
                        self.config.mode = OperatingMode::ForceDischarge { target };
                        self.save_config();
                        needs_reconcile = true;
                        format!("OK force discharging to {}%\n", target)
                    }
                }
            }
            "sailing" => match parts.get(1).copied() {
                Some("off") | Some("false") => {
                    self.config.sailing_enabled = false;
                    self.save_config();
                    needs_reconcile = true;
                    "OK sailing disabled\n".into()
                }
                Some("on") | Some("true") => {
                    self.config.sailing_enabled = true;
                    if let Some(delta_s) = parts.get(2) {
                        if let Ok(d) = delta_s.parse::<u8>() {
                            self.config.sailing_delta = d.clamp(1, 30);
                        }
                    }
                    self.save_config();
                    needs_reconcile = true;
                    format!(
                        "OK sailing enabled ({}–{}%)\n",
                        self.config.sailing_lower(),
                        self.config.limit
                    )
                }
                Some(delta_s) => match delta_s.parse::<u8>() {
                    Ok(d) if (1..=30).contains(&d) => {
                        self.config.sailing_enabled = true;
                        self.config.sailing_delta = d;
                        self.save_config();
                        needs_reconcile = true;
                        format!(
                            "OK sailing enabled ({}–{}%)\n",
                            self.config.sailing_lower(),
                            self.config.limit
                        )
                    }
                    _ => "ERR usage: sailing <on|off|1..30>\n".into(),
                },
                None => "ERR usage: sailing <on|off|1..30>\n".into(),
            },
            "heat" => match parts.get(1).copied() {
                Some("off") | Some("false") => {
                    self.config.heat_protection_enabled = false;
                    self.save_config();
                    needs_reconcile = true;
                    "OK heat protection disabled\n".into()
                }
                Some("on") | Some("true") => {
                    self.config.heat_protection_enabled = true;
                    self.save_config();
                    needs_reconcile = true;
                    format!(
                        "OK heat protection enabled (max {:.1}°C)\n",
                        self.config.max_temp_c
                    )
                }
                Some(t_str) => match t_str.parse::<f32>() {
                    Ok(t) if (25.0..=50.0).contains(&t) => {
                        self.config.heat_protection_enabled = true;
                        self.config.max_temp_c = t;
                        self.save_config();
                        needs_reconcile = true;
                        format!("OK heat protection enabled (max {:.1}°C)\n", t)
                    }
                    _ => "ERR usage: heat <on|off|25..50>\n".into(),
                },
                None => "ERR usage: heat <on|off|25..50>\n".into(),
            },
            "magsafe" => match parts.get(1).copied() {
                Some("on") | Some("true") => {
                    self.config.magsafe_led = true;
                    self.save_config();
                    needs_reconcile = true;
                    "OK MagSafe LED control enabled\n".into()
                }
                Some("off") | Some("false") => {
                    self.config.magsafe_led = false;
                    self.save_config();
                    needs_reconcile = true;
                    "OK MagSafe LED set to system default\n".into()
                }
                _ => "ERR usage: magsafe <on|off>\n".into(),
            },
            "lowpower" => match parts.get(1).copied() {
                Some("on") | Some("true") => match set_low_power_mode(true, self.dry_run) {
                    Ok(()) => {
                        self.auto_low_power_engaged = false;
                        self.cached_low_power = Some(true);
                        self.cached_low_power_unix = now_unix();
                        "OK Low Power Mode enabled\n".into()
                    }
                    Err(e) => format!("ERR {}\n", e),
                },
                Some("off") | Some("false") => match set_low_power_mode(false, self.dry_run) {
                    Ok(()) => {
                        self.auto_low_power_engaged = false;
                        self.cached_low_power = Some(false);
                        self.cached_low_power_unix = now_unix();
                        "OK Low Power Mode disabled\n".into()
                    }
                    Err(e) => format!("ERR {}\n", e),
                },
                Some("auto") => match parts.get(2).copied() {
                    Some("off") | Some("none") => {
                        self.config.auto_low_power_below_pct = None;
                        self.auto_low_power_engaged = false;
                        self.save_config();
                        needs_reconcile = true;
                        "OK Auto Low Power Mode disabled\n".into()
                    }
                    Some(pct_s) => match pct_s.parse::<u8>() {
                        Ok(pct) if (5..=80).contains(&pct) => {
                            self.config.auto_low_power_below_pct = Some(pct);
                            self.save_config();
                            needs_reconcile = true;
                            format!("OK Auto Low Power Mode enabled below {}% on battery\n", pct)
                        }
                        _ => "ERR usage: lowpower auto <5..80|off>\n".into(),
                    },
                    None => "ERR usage: lowpower auto <5..80|off>\n".into(),
                },
                None => match read_low_power_mode() {
                    Some(true) => "OK Low Power Mode is ON\n".into(),
                    Some(false) => "OK Low Power Mode is OFF\n".into(),
                    None => "ERR unable to read Low Power Mode\n".into(),
                },
                _ => "ERR usage: lowpower [on|off|auto <5..80|off>]\n".into(),
            },
            "clamshell" => match parts.get(1).copied() {
                Some("on") | Some("true") => {
                    self.config.allow_discharge_in_clamshell = true;
                    self.save_config();
                    needs_reconcile = true;
                    "OK clamshell discharge allowed\n".into()
                }
                Some("off") | Some("false") => {
                    self.config.allow_discharge_in_clamshell = false;
                    self.save_config();
                    needs_reconcile = true;
                    "OK clamshell discharge disabled\n".into()
                }
                _ => "ERR usage: clamshell <on|off>\n".into(),
            },
            "preventsleep" => match parts.get(1).copied() {
                Some("on") | Some("true") => {
                    self.config.prevent_sleep_during_calibration = true;
                    self.save_config();
                    needs_reconcile = true;
                    "OK prevent sleep during calibration/discharge enabled\n".into()
                }
                Some("off") | Some("false") => {
                    self.config.prevent_sleep_during_calibration = false;
                    self.sleep_assertion.set_active(false, "");
                    self.save_config();
                    needs_reconcile = true;
                    "OK prevent sleep during calibration/discharge disabled\n".into()
                }
                _ => "ERR usage: preventsleep <on|off>\n".into(),
            },
            "schedule" => match parts.get(1).copied() {
                Some("list") | None => format!("OK {}\n", schedules_to_json(&self.config.schedules)),
                Some("add") => {
                    if parts.len() < 5 {
                        "ERR usage: schedule add <daily|weekdays|weekends|mon,wed> <HH:MM> <topup|limit:N|discharge:N|calibrate|lowpower:on|lowpower:off>\n".into()
                    } else {
                        match (
                            parse_days(parts[2]),
                            parse_hhmm(parts[3]),
                            ScheduleAction::parse(parts[4]),
                        ) {
                            (Ok(days_mask), Ok((hour, minute)), Ok(action)) => {
                                let id = self.config.next_schedule_id();
                                let entry = ScheduleEntry {
                                    id,
                                    days_mask,
                                    hour,
                                    minute,
                                    action,
                                    enabled: true,
                                };
                                let label = entry.action.display_label();
                                self.config.schedules.push(entry);
                                self.save_config();
                                needs_reconcile = true;
                                format!(
                                    "OK added schedule #{} ({} {:02}:{:02} → {})\n",
                                    id, parts[2], hour, minute, label
                                )
                            }
                            (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
                                format!("ERR {}\n", e)
                            }
                        }
                    }
                }
                Some("remove") | Some("rm") | Some("delete") => match parts.get(2).and_then(|s| s.parse::<u32>().ok()) {
                    Some(id) => {
                        let before = self.config.schedules.len();
                        self.config.schedules.retain(|s| s.id != id);
                        if self.config.schedules.len() < before {
                            self.save_config();
                            needs_reconcile = true;
                            format!("OK removed schedule #{}\n", id)
                        } else {
                            format!("ERR schedule #{} not found\n", id)
                        }
                    }
                    None => "ERR usage: schedule remove <id>\n".into(),
                },
                Some("clear") => {
                    self.config.schedules.clear();
                    self.save_config();
                    needs_reconcile = true;
                    "OK cleared all schedules\n".into()
                }
                _ => "ERR usage: schedule <list|add|remove <id>|clear>\n".into(),
            },
            "calibrate" => match parts.get(1).copied() {
                Some("start") => {
                    if let Some(low_s) = parts.get(2) {
                        if let Ok(low) = low_s.parse::<u8>() {
                            self.config.calibration_low_pct =
                                low.clamp(MIN_CALIBRATION_LOW_PCT, MAX_CALIBRATION_LOW_PCT);
                        }
                    }
                    self.config.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::ChargingToFull1,
                        phase_started_unix: now_unix(),
                    };
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    format!(
                        "OK calibration started (100% → {}% → 100% → hold {}m → {}%)\n",
                        self.config.calibration_low_pct,
                        self.config.calibration_hold_secs / 60,
                        self.config.limit
                    )
                }
                Some("stop") | Some("cancel") => {
                    self.config.mode = OperatingMode::Normal;
                    self.controller.reset_runtime_flags();
                    self.save_config();
                    needs_reconcile = true;
                    format!(
                        "OK calibration stopped; returned to {}% limit\n",
                        self.config.limit
                    )
                }
                _ => "ERR usage: calibrate <start [low_pct]|stop>\n".into(),
            },
            "reset" => {
                self.config = Config::default();
                self.controller.reset_runtime_flags();
                self.save_config();
                needs_reconcile = true;
                "OK config reset to defaults (limit 80%, sailing 75-80%, auto-discharge on, heat 35.0°C)\n"
                    .into()
            }
            _ => format!("ERR unknown command '{}'\n", parts[0]),
        };

        let next_timer = if needs_reconcile {
            self.reconcile(true)
        } else {
            None
        };
        (response, next_timer)
    }

    fn handle_client(&mut self, stream: UnixStream) -> Option<u64> {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() {
            return None;
        }
        let (resp, next) = self.handle_command(&line);
        let mut stream = reader.into_inner();
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        next
    }
}

impl EventHandler for Daemon {
    fn on_event(&mut self, event: LoopEvent) -> Option<u64> {
        match event {
            LoopEvent::PowerSourceChanged => self.reconcile(false),
            LoopEvent::TimerFired => self.reconcile(false),
            LoopEvent::DidWake => {
                self.last_applied = None;
                self.reconcile(true)
            }
            LoopEvent::WillSleep => {
                self.sleep_assertion.set_active(false, "");
                if let Ok((_, _, input)) = self.read_eval_input() {
                    let sleep_action = self.controller.action_before_sleep(&self.config, input);
                    self.apply_smc(&sleep_action, true);
                }
                None
            }
            LoopEvent::SocketReadable => {
                let mut latest_timer: Option<u64> = None;
                let mut had_command_change = false;
                loop {
                    match self.listener.accept() {
                        Ok((stream, _)) => {
                            if let Some(t) = self.handle_client(stream) {
                                latest_timer = Some(t);
                                had_command_change = true;
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(e) => {
                            eprintln!("[battd] accept error: {}", e);
                            break;
                        }
                    }
                }
                if had_command_change {
                    latest_timer
                } else {
                    // Keep current policy timer by re-evaluating without forcing SMC write.
                    self.reconcile(false)
                }
            }
        }
    }
}

fn prepare_socket(path: &Path) -> Result<UnixListener, String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {}", parent.display(), e))?;
        }
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_socket() {
            fs::remove_file(path)
                .map_err(|e| format!("Failed removing stale socket {}: {}", path.display(), e))?;
        } else {
            return Err(format!(
                "Refusing to overwrite non-socket path: {}",
                path.display()
            ));
        }
    }

    let listener = UnixListener::bind(path)
        .map_err(|e| format!("Failed binding {}: {}", path.display(), e))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("Failed setting socket nonblocking: {}", e))?;

    // Allow local `staff` group users to talk to the root daemon without sudo.
    if unsafe { geteuid() } == 0 {
        let staff = CString::new("staff").unwrap();
        let grp = unsafe { getgrnam(staff.as_ptr()) };
        if !grp.is_null() {
            let gid = unsafe { (*grp).gr_gid };
            if let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) {
                unsafe {
                    let _ = chown(cpath.as_ptr(), 0, gid);
                }
            }
        }
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o660));
    Ok(listener)
}

fn main() {
    let mut socket_path = PathBuf::from(DEFAULT_SOCKET_PATH);
    let mut config_path = PathBuf::from(DEFAULT_CONFIG_FILE);
    let mut dry_run = false;

    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--socket" => {
                i += 1;
                if i < args.len() {
                    socket_path = PathBuf::from(&args[i]);
                }
            }
            "--config" => {
                i += 1;
                if i < args.len() {
                    config_path = PathBuf::from(&args[i]);
                }
            }
            "--dry-run" => {
                dry_run = true;
            }
            "--help" | "-h" => {
                println!(
                    "battd - ultra-low-RAM Apple Silicon battery daemon\n\n\
                     Usage: battd [--socket PATH] [--config PATH] [--dry-run]"
                );
                return;
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                std::process::exit(2);
            }
        }
        i += 1;
    }

    if !dry_run && unsafe { geteuid() } != 0 {
        eprintln!(
            "battd requires root privileges to write AppleSMC keys. Run via launchd/sudo, or use --dry-run for testing."
        );
        std::process::exit(1);
    }

    let smc = match SmcClient::open() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[battd] failed to open AppleSMC: {}", e);
            std::process::exit(1);
        }
    };
    let caps = smc.capabilities();
    eprintln!(
        "[battd] started (dry_run={}, charge={}, adapter={:?}, magsafe={}, ac_key={})",
        dry_run,
        caps.charge_mode.as_str(),
        caps.adapter_mode,
        caps.has_magsafe_led,
        caps.has_ac_power_key
    );

    let config = match Config::load(&config_path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "[battd] failed loading config {}: {} (using defaults)",
                config_path.display(),
                e
            );
            Config::default()
        }
    };

    let listener = match prepare_socket(&socket_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[battd] {}", e);
            std::process::exit(1);
        }
    };
    let listener_fd = listener.as_raw_fd();

    let mut daemon = Daemon {
        smc,
        config,
        config_path,
        controller: Controller::new(),
        listener,
        dry_run,
        last_applied: None,
        sleep_assertion: SleepAssertion::default(),
        last_schedule_minute_key: None,
        auto_low_power_engaged: false,
        cached_low_power: None,
        cached_low_power_unix: 0,
    };

    let initial_timer = daemon.reconcile(true);

    if let Err(e) = run_event_loop(listener_fd, initial_timer, &mut daemon) {
        eprintln!("[battd] event loop error: {}", e);
    }

    // Failsafe shutdown: release sleep assertion, restore normal charging & remove socket.
    eprintln!("[battd] shutting down cleanly...");
    daemon.sleep_assertion.set_active(false, "");
    if !daemon.dry_run {
        daemon.smc.reset_safe();
    }
    let _ = fs::remove_file(&socket_path);
}
