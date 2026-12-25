use crate::config::{
    CalibrationPhase, Config, OperatingMode, MIN_CALIBRATION_LOW_PCT, MIN_LIMIT_PCT,
};
use crate::smc::MagSafeLed;

const HEAT_HYSTERESIS_C: f32 = 2.0;
const FULL_STABLE_SECS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EvalInput {
    pub soc: u8,
    pub ac_connected: bool,
    pub fully_charged: bool,
    pub amperage_ma: i32,
    pub temp_c: Option<f32>,
    pub clamshell_closed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmcAction {
    pub charging_enabled: bool,
    pub adapter_enabled: bool,
    pub magsafe_led: MagSafeLed,
    pub next_timer_secs: Option<u64>,
    pub config_changed: bool,
    pub prevent_idle_sleep: bool,
    pub auto_low_power: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ControllerStatus {
    pub heat_paused: bool,
    pub sailing_holding: bool,
    pub calibration_hold_remaining_secs: Option<u32>,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Controller {
    heat_paused: bool,
    sailing_holding: bool,
    full_seen_since_unix: Option<u64>,
    last_status: ControllerStatus,
}

impl Controller {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn status(&self) -> ControllerStatus {
        self.last_status.clone()
    }

    pub fn reset_runtime_flags(&mut self) {
        self.heat_paused = false;
        self.sailing_holding = false;
        self.full_seen_since_unix = None;
    }

    fn update_heat_protection(&mut self, cfg: &Config, input: &EvalInput) -> bool {
        if !cfg.heat_protection_enabled || !input.ac_connected {
            self.heat_paused = false;
            return false;
        }
        let Some(temp) = input.temp_c else {
            return self.heat_paused;
        };
        if temp >= cfg.max_temp_c {
            self.heat_paused = true;
        } else if temp <= cfg.max_temp_c - HEAT_HYSTERESIS_C {
            self.heat_paused = false;
        }
        self.heat_paused
    }

    fn is_calibration_full(&mut self, input: &EvalInput, now_unix: u64) -> bool {
        if input.soc < 100 {
            self.full_seen_since_unix = None;
            return false;
        }
        if input.fully_charged || input.amperage_ma.abs() <= 50 {
            return true;
        }
        let start = *self.full_seen_since_unix.get_or_insert(now_unix);
        now_unix.saturating_sub(start) >= FULL_STABLE_SECS
    }

    pub fn evaluate(&mut self, cfg: &mut Config, input: EvalInput, now_unix: u64) -> SmcAction {
        let mut config_changed = false;
        let mut cal_hold_remaining: Option<u32> = None;

        // 1. Physically unplugged from AC: always restore safe defaults & zero timer wakeups.
        if !input.ac_connected {
            self.heat_paused = false;
            self.full_seen_since_unix = None;
            if input.soc < cfg.sailing_lower() {
                self.sailing_holding = false;
            }
            let reason = match cfg.mode {
                OperatingMode::TopUp => {
                    cfg.mode = OperatingMode::Normal;
                    config_changed = true;
                    format!("Unplugged: Top-Up cleared, returned to {}% limit", cfg.limit)
                }
                OperatingMode::ForceDischarge { .. } => {
                    cfg.mode = OperatingMode::Normal;
                    config_changed = true;
                    String::from("Unplugged: Force discharge cleared")
                }
                OperatingMode::Calibration { .. } => {
                    cfg.mode = OperatingMode::Normal;
                    config_changed = true;
                    String::from("Unplugged: Calibration aborted cleanly")
                }
                OperatingMode::Normal => String::from("On battery (idle, no timer wakeups)"),
            };

            self.last_status = ControllerStatus {
                heat_paused: false,
                sailing_holding: self.sailing_holding,
                calibration_hold_remaining_secs: None,
                reason,
            };

            let auto_lpm = cfg
                .auto_low_power_below_pct
                .map(|threshold| input.soc <= threshold);

            return SmcAction {
                charging_enabled: true,
                adapter_enabled: true,
                magsafe_led: MagSafeLed::System,
                next_timer_secs: None,
                config_changed,
                prevent_idle_sleep: false,
                auto_low_power: auto_lpm,
            };
        }

        // 2. Physically plugged in: update heat protection state.
        let heat_paused = self.update_heat_protection(cfg, &input);

        // 3. Dispatch by mode.
        let mut action = match cfg.mode.clone() {
            OperatingMode::TopUp => {
                self.sailing_holding = false;
                self.full_seen_since_unix = None;
                if heat_paused {
                    self.set_status(
                        true,
                        false,
                        None,
                        format!(
                            "Heat protection: charging paused (>= {:.1}°C)",
                            cfg.max_temp_c
                        ),
                    );
                    SmcAction {
                        charging_enabled: false,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Green,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: false,
                        auto_low_power: None,
                    }
                } else if input.soc >= 100 && input.fully_charged {
                    self.set_status(false, false, None, "Top-Up complete at 100%".into());
                    SmcAction {
                        charging_enabled: true,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Green,
                        next_timer_secs: Some(120),
                        config_changed: false,
                        prevent_idle_sleep: false,
                        auto_low_power: None,
                    }
                } else {
                    self.set_status(false, false, None, "Topping up to 100%".into());
                    SmcAction {
                        charging_enabled: true,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Orange,
                        next_timer_secs: Some(60),
                        config_changed: false,
                        prevent_idle_sleep: false,
                        auto_low_power: None,
                    }
                }
            }

            OperatingMode::ForceDischarge { target } => {
                self.full_seen_since_unix = None;
                let safe_target = target.max(MIN_LIMIT_PCT);
                if input.soc <= safe_target {
                    cfg.mode = OperatingMode::Normal;
                    config_changed = true;
                    self.sailing_holding = true;
                    let mut normal = self.eval_normal(cfg, &input, heat_paused);
                    normal.config_changed = true;
                    self.last_status.reason = format!(
                        "Force discharge reached {}%; holding in normal mode",
                        safe_target
                    );
                    normal
                } else if input.clamshell_closed && !cfg.allow_discharge_in_clamshell {
                    self.set_status(
                        heat_paused,
                        true,
                        None,
                        "Clamshell discharge disabled: holding on AC".into(),
                    );
                    SmcAction {
                        charging_enabled: false,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Green,
                        next_timer_secs: Some(30),
                        config_changed: false,
                        prevent_idle_sleep: false,
                        auto_low_power: None,
                    }
                } else {
                    self.set_status(
                        heat_paused,
                        true,
                        None,
                        format!(
                            "Force discharging {}% → {}% (AC inhibited)",
                            input.soc, safe_target
                        ),
                    );
                    SmcAction {
                        charging_enabled: false,
                        adapter_enabled: false,
                        magsafe_led: MagSafeLed::Off,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                        auto_low_power: None,
                    }
                }
            }

            OperatingMode::Calibration {
                phase,
                phase_started_unix,
            } => self.eval_calibration(
                cfg,
                &input,
                heat_paused,
                phase,
                phase_started_unix,
                now_unix,
                &mut config_changed,
                &mut cal_hold_remaining,
            ),

            OperatingMode::Normal => {
                self.full_seen_since_unix = None;
                self.eval_normal(cfg, &input, heat_paused)
            }
        };

        // On AC power: if auto Low Power Mode was configured, signal release back to normal power.
        if cfg.auto_low_power_below_pct.is_some() {
            action.auto_low_power = Some(false);
        }

        // Respect user MagSafe LED preference.
        if !cfg.magsafe_led {
            action.magsafe_led = MagSafeLed::System;
        }
        action.config_changed = action.config_changed || config_changed;

        // Hard safety invariant: never keep adapter inhibited at critical low SoC.
        if input.soc <= MIN_CALIBRATION_LOW_PCT && !action.adapter_enabled {
            action.adapter_enabled = true;
            action.charging_enabled = true;
            action.magsafe_led = if cfg.magsafe_led {
                MagSafeLed::Orange
            } else {
                MagSafeLed::System
            };
            self.last_status.reason =
                format!("Safety floor reached ({}%): re-enabled AC", input.soc);
        }

        if let Some(rem) = cal_hold_remaining {
            self.last_status.calibration_hold_remaining_secs = Some(rem);
        }

        action
    }

    fn eval_normal(&mut self, cfg: &Config, input: &EvalInput, heat_paused: bool) -> SmcAction {
        if input.soc > cfg.limit {
            self.sailing_holding = true;
            let clamshell_blocks = input.clamshell_closed && !cfg.allow_discharge_in_clamshell;
            if cfg.auto_discharge && input.soc > MIN_LIMIT_PCT && !clamshell_blocks {
                self.set_status(
                    heat_paused,
                    true,
                    None,
                    format!(
                        "Auto-discharging {}% → {}% (AC inhibited)",
                        input.soc, cfg.limit
                    ),
                );
                return SmcAction {
                    charging_enabled: false,
                    adapter_enabled: false,
                    magsafe_led: MagSafeLed::Off,
                    next_timer_secs: Some(15),
                    config_changed: false,
                    prevent_idle_sleep: false,
                    auto_low_power: None,
                };
            }
            self.set_status(
                heat_paused,
                true,
                None,
                if clamshell_blocks && cfg.auto_discharge {
                    format!(
                        "Above {}% limit (clamshell discharge off): holding on AC",
                        cfg.limit
                    )
                } else {
                    format!("Above {}% limit: charging paused, running on AC", cfg.limit)
                },
            );
            return SmcAction {
                charging_enabled: false,
                adapter_enabled: true,
                magsafe_led: MagSafeLed::Green,
                next_timer_secs: Some(120),
                config_changed: false,
                prevent_idle_sleep: false,
                auto_low_power: None,
            };
        }

        if input.soc == cfg.limit {
            self.sailing_holding = true;
            self.set_status(
                heat_paused,
                true,
                None,
                format!("At {}% limit: charging paused, running on AC", cfg.limit),
            );
            return SmcAction {
                charging_enabled: false,
                adapter_enabled: true,
                magsafe_led: MagSafeLed::Green,
                next_timer_secs: Some(120),
                config_changed: false,
                prevent_idle_sleep: false,
                auto_low_power: None,
            };
        }

        // Below limit: check sailing band hysteresis.
        let lower = cfg.sailing_lower();
        if cfg.sailing_enabled && self.sailing_holding && input.soc > lower {
            self.set_status(
                heat_paused,
                true,
                None,
                format!(
                    "Sailing {}–{}% (currently {}%): charging paused",
                    lower, cfg.limit, input.soc
                ),
            );
            return SmcAction {
                charging_enabled: false,
                adapter_enabled: true,
                magsafe_led: MagSafeLed::Green,
                next_timer_secs: Some(120),
                config_changed: false,
                prevent_idle_sleep: false,
                auto_low_power: None,
            };
        }

        self.sailing_holding = false;
        if heat_paused {
            self.set_status(
                true,
                false,
                None,
                format!(
                    "Heat protection: charging paused (>= {:.1}°C)",
                    cfg.max_temp_c
                ),
            );
            return SmcAction {
                charging_enabled: false,
                adapter_enabled: true,
                magsafe_led: MagSafeLed::Green,
                next_timer_secs: Some(15),
                config_changed: false,
                prevent_idle_sleep: false,
                auto_low_power: None,
            };
        }

        self.set_status(
            false,
            false,
            None,
            format!("Charging toward {}% limit", cfg.limit),
        );
        SmcAction {
            charging_enabled: true,
            adapter_enabled: true,
            magsafe_led: MagSafeLed::Orange,
            next_timer_secs: Some(60),
            config_changed: false,
            prevent_idle_sleep: false,
            auto_low_power: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_calibration(
        &mut self,
        cfg: &mut Config,
        input: &EvalInput,
        heat_paused: bool,
        phase: CalibrationPhase,
        phase_started_unix: u64,
        now_unix: u64,
        config_changed: &mut bool,
        cal_hold_remaining: &mut Option<u32>,
    ) -> SmcAction {
        let low_target = cfg.calibration_low_pct.max(MIN_CALIBRATION_LOW_PCT);

        match phase {
            CalibrationPhase::ChargingToFull1 => {
                if self.is_calibration_full(input, now_unix) {
                    self.full_seen_since_unix = None;
                    cfg.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::DischargingToLow,
                        phase_started_unix: now_unix,
                    };
                    *config_changed = true;
                    return self.eval_calibration(
                        cfg,
                        input,
                        heat_paused,
                        CalibrationPhase::DischargingToLow,
                        now_unix,
                        now_unix,
                        config_changed,
                        cal_hold_remaining,
                    );
                }
                if heat_paused {
                    self.set_status(
                        true,
                        false,
                        None,
                        format!(
                            "Calibration 1/5 paused by heat protection (>= {:.1}°C)",
                            cfg.max_temp_c
                        ),
                    );
                    SmcAction {
                        charging_enabled: false,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Green,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                        auto_low_power: None,
                    }
                } else {
                    self.set_status(
                        false,
                        false,
                        None,
                        format!("Calibration 1/5: charging {}% → 100%", input.soc),
                    );
                    SmcAction {
                        charging_enabled: true,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Orange,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                        auto_low_power: None,
                    }
                }
            }

            CalibrationPhase::DischargingToLow => {
                self.full_seen_since_unix = None;
                if input.soc <= low_target {
                    cfg.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::ChargingToFull2,
                        phase_started_unix: now_unix,
                    };
                    *config_changed = true;
                    return self.eval_calibration(
                        cfg,
                        input,
                        heat_paused,
                        CalibrationPhase::ChargingToFull2,
                        now_unix,
                        now_unix,
                        config_changed,
                        cal_hold_remaining,
                    );
                }
                self.set_status(
                    heat_paused,
                    false,
                    None,
                    format!(
                        "Calibration 2/5: discharging {}% → {}% (AC inhibited)",
                        input.soc, low_target
                    ),
                );
                SmcAction {
                    charging_enabled: false,
                    adapter_enabled: false,
                    magsafe_led: MagSafeLed::Off,
                    next_timer_secs: Some(15),
                    config_changed: false,
                    prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                    auto_low_power: None,
                }
            }

            CalibrationPhase::ChargingToFull2 => {
                if self.is_calibration_full(input, now_unix) {
                    self.full_seen_since_unix = None;
                    cfg.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::HoldingFull,
                        phase_started_unix: now_unix,
                    };
                    *config_changed = true;
                    return self.eval_calibration(
                        cfg,
                        input,
                        heat_paused,
                        CalibrationPhase::HoldingFull,
                        now_unix,
                        now_unix,
                        config_changed,
                        cal_hold_remaining,
                    );
                }
                if heat_paused {
                    self.set_status(
                        true,
                        false,
                        None,
                        format!(
                            "Calibration 3/5 paused by heat protection (>= {:.1}°C)",
                            cfg.max_temp_c
                        ),
                    );
                    SmcAction {
                        charging_enabled: false,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Green,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                        auto_low_power: None,
                    }
                } else {
                    self.set_status(
                        false,
                        false,
                        None,
                        format!("Calibration 3/5: recharging {}% → 100%", input.soc),
                    );
                    SmcAction {
                        charging_enabled: true,
                        adapter_enabled: true,
                        magsafe_led: MagSafeLed::Orange,
                        next_timer_secs: Some(15),
                        config_changed: false,
                        prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                        auto_low_power: None,
                    }
                }
            }

            CalibrationPhase::HoldingFull => {
                let elapsed = now_unix.saturating_sub(phase_started_unix);
                if elapsed >= cfg.calibration_hold_secs {
                    cfg.mode = OperatingMode::Calibration {
                        phase: CalibrationPhase::DischargingToLimit,
                        phase_started_unix: now_unix,
                    };
                    *config_changed = true;
                    return self.eval_calibration(
                        cfg,
                        input,
                        heat_paused,
                        CalibrationPhase::DischargingToLimit,
                        now_unix,
                        now_unix,
                        config_changed,
                        cal_hold_remaining,
                    );
                }
                let rem = (cfg.calibration_hold_secs - elapsed).min(u32::MAX as u64) as u32;
                *cal_hold_remaining = Some(rem);
                self.set_status(
                    heat_paused,
                    false,
                    Some(rem),
                    format!(
                        "Calibration 4/5: holding at 100% ({}m remaining)",
                        rem.div_ceil(60)
                    ),
                );
                SmcAction {
                    charging_enabled: !heat_paused,
                    adapter_enabled: true,
                    magsafe_led: MagSafeLed::Green,
                    next_timer_secs: Some(30),
                    config_changed: false,
                    prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                    auto_low_power: None,
                }
            }

            CalibrationPhase::DischargingToLimit => {
                if input.soc <= cfg.limit || !cfg.auto_discharge || input.soc <= MIN_LIMIT_PCT {
                    cfg.mode = OperatingMode::Normal;
                    *config_changed = true;
                    self.sailing_holding = true;
                    let mut action = self.eval_normal(cfg, input, heat_paused);
                    action.config_changed = true;
                    self.last_status.reason =
                        format!("Calibration complete! Returned to {}% limit", cfg.limit);
                    return action;
                }
                self.set_status(
                    heat_paused,
                    true,
                    None,
                    format!(
                        "Calibration 5/5: returning {}% → {}% (AC inhibited)",
                        input.soc, cfg.limit
                    ),
                );
                SmcAction {
                    charging_enabled: false,
                    adapter_enabled: false,
                    magsafe_led: MagSafeLed::Off,
                    next_timer_secs: Some(15),
                    config_changed: false,
                    prevent_idle_sleep: cfg.prevent_sleep_during_calibration,
                    auto_low_power: None,
                }
            }
        }
    }

    pub fn action_before_sleep(&self, cfg: &Config, input: EvalInput) -> SmcAction {
        // Never leave adapter inhibited during sleep (would drain battery overnight on AC).
        let should_block_charge = cfg.disable_charging_before_sleep
            && input.ac_connected
            && matches!(cfg.mode, OperatingMode::Normal)
            && (input.soc >= cfg.limit
                || (cfg.sailing_enabled && self.sailing_holding && input.soc > cfg.sailing_lower()));

        SmcAction {
            charging_enabled: !should_block_charge,
            adapter_enabled: true,
            magsafe_led: if cfg.magsafe_led && should_block_charge {
                MagSafeLed::Green
            } else {
                MagSafeLed::System
            },
            next_timer_secs: None,
            config_changed: false,
            prevent_idle_sleep: false,
            auto_low_power: None,
        }
    }

    fn set_status(
        &mut self,
        heat_paused: bool,
        sailing_holding: bool,
        calibration_hold_remaining_secs: Option<u32>,
        reason: String,
    ) {
        self.last_status = ControllerStatus {
            heat_paused,
            sailing_holding,
            calibration_hold_remaining_secs,
            reason,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugged(soc: u8, temp: f32) -> EvalInput {
        EvalInput {
            soc,
            ac_connected: true,
            fully_charged: soc >= 100,
            amperage_ma: 0,
            temp_c: Some(temp),
            clamshell_closed: false,
        }
    }

    fn unplugged(soc: u8) -> EvalInput {
        EvalInput {
            soc,
            ac_connected: false,
            fully_charged: false,
            amperage_ma: -800,
            temp_c: Some(29.0),
            clamshell_closed: false,
        }
    }

    #[test]
    fn normal_charges_below_limit_and_stops_at_80() {
        let mut cfg = Config::default();
        let mut ctrl = Controller::new();

        let a = ctrl.evaluate(&mut cfg, plugged(60, 28.0), 1000);
        assert!(a.charging_enabled);
        assert!(a.adapter_enabled);
        assert_eq!(a.magsafe_led, MagSafeLed::Orange);

        let a = ctrl.evaluate(&mut cfg, plugged(80, 28.0), 1100);
        assert!(!a.charging_enabled);
        assert!(a.adapter_enabled);
        assert_eq!(a.magsafe_led, MagSafeLed::Green);
    }

    #[test]
    fn sailing_mode_holds_until_lower_bound() {
        let mut cfg = Config::default(); // 80%, sailing delta 5 -> 75..=80
        let mut ctrl = Controller::new();

        // Reach 80%
        let _ = ctrl.evaluate(&mut cfg, plugged(80, 28.0), 1000);
        // Drift down to 76% -> still holding (not charging)
        let a76 = ctrl.evaluate(&mut cfg, plugged(76, 28.0), 1100);
        assert!(!a76.charging_enabled);
        assert!(ctrl.status().sailing_holding);

        // Hit 75% -> resumes charging
        let a75 = ctrl.evaluate(&mut cfg, plugged(75, 28.0), 1200);
        assert!(a75.charging_enabled);
        assert!(!ctrl.status().sailing_holding);

        // At 78% while charging back up -> keeps charging
        let a78 = ctrl.evaluate(&mut cfg, plugged(78, 28.0), 1300);
        assert!(a78.charging_enabled);
    }

    #[test]
    fn auto_discharge_triggers_above_80_and_stops_at_80() {
        let mut cfg = Config::default();
        cfg.auto_discharge = true;
        let mut ctrl = Controller::new();

        let a100 = ctrl.evaluate(&mut cfg, plugged(100, 28.0), 1000);
        assert!(!a100.charging_enabled);
        assert!(!a100.adapter_enabled);
        assert_eq!(a100.magsafe_led, MagSafeLed::Off);

        let a80 = ctrl.evaluate(&mut cfg, plugged(80, 28.0), 1100);
        assert!(!a80.charging_enabled);
        assert!(a80.adapter_enabled);
        assert_eq!(a80.magsafe_led, MagSafeLed::Green);
    }

    #[test]
    fn topup_charges_to_100_and_resets_on_unplug() {
        let mut cfg = Config::default();
        cfg.mode = OperatingMode::TopUp;
        let mut ctrl = Controller::new();

        let a = ctrl.evaluate(&mut cfg, plugged(85, 28.0), 1000);
        assert!(a.charging_enabled);
        assert!(a.adapter_enabled);
        assert_eq!(cfg.mode, OperatingMode::TopUp);

        let a_unplug = ctrl.evaluate(&mut cfg, unplugged(95), 1100);
        assert!(a_unplug.charging_enabled);
        assert!(a_unplug.adapter_enabled);
        assert_eq!(a_unplug.next_timer_secs, None);
        assert!(a_unplug.config_changed);
        assert_eq!(cfg.mode, OperatingMode::Normal);
    }

    #[test]
    fn heat_protection_pauses_and_uses_hysteresis() {
        let mut cfg = Config::default();
        cfg.max_temp_c = 35.0;
        let mut ctrl = Controller::new();

        let hot = ctrl.evaluate(&mut cfg, plugged(50, 35.5), 1000);
        assert!(!hot.charging_enabled);
        assert!(hot.adapter_enabled);
        assert!(ctrl.status().heat_paused);

        // Still paused at 34.0 C (needs <= 33.0 C)
        let warm = ctrl.evaluate(&mut cfg, plugged(50, 34.0), 1030);
        assert!(!warm.charging_enabled);
        assert!(ctrl.status().heat_paused);

        // Resumes at 33.0 C
        let cool = ctrl.evaluate(&mut cfg, plugged(50, 33.0), 1060);
        assert!(cool.charging_enabled);
        assert!(!ctrl.status().heat_paused);
    }

    #[test]
    fn calibration_full_five_phase_lifecycle() {
        let mut cfg = Config::default();
        cfg.calibration_low_pct = 15;
        cfg.calibration_hold_secs = 3600;
        cfg.mode = OperatingMode::Calibration {
            phase: CalibrationPhase::ChargingToFull1,
            phase_started_unix: 1000,
        };
        let mut ctrl = Controller::new();

        // Phase 1: charging to 100%
        let a = ctrl.evaluate(&mut cfg, plugged(80, 28.0), 1010);
        assert!(a.charging_enabled && a.adapter_enabled);

        // Reaches 100% -> transitions immediately to Phase 2 (DischargingToLow)
        let a = ctrl.evaluate(&mut cfg, plugged(100, 28.0), 2000);
        assert!(!a.adapter_enabled);
        assert!(!a.charging_enabled);
        assert!(a.config_changed);
        assert!(matches!(
            cfg.mode,
            OperatingMode::Calibration {
                phase: CalibrationPhase::DischargingToLow,
                ..
            }
        ));

        // Reaches 15% -> transitions immediately to Phase 3 (ChargingToFull2)
        let a = ctrl.evaluate(&mut cfg, plugged(15, 28.0), 5000);
        assert!(a.adapter_enabled && a.charging_enabled);
        assert!(matches!(
            cfg.mode,
            OperatingMode::Calibration {
                phase: CalibrationPhase::ChargingToFull2,
                ..
            }
        ));

        // Reaches 100% again -> transitions to Phase 4 (HoldingFull)
        let a = ctrl.evaluate(&mut cfg, plugged(100, 28.0), 8000);
        assert!(a.adapter_enabled && a.charging_enabled);
        assert!(matches!(
            cfg.mode,
            OperatingMode::Calibration {
                phase: CalibrationPhase::HoldingFull,
                ..
            }
        ));
        assert_eq!(ctrl.status().calibration_hold_remaining_secs, Some(3600));

        // 30 min in -> still holding
        let _ = ctrl.evaluate(&mut cfg, plugged(100, 28.0), 8000 + 1800);
        assert_eq!(ctrl.status().calibration_hold_remaining_secs, Some(1800));

        // 60 min in -> transitions to Phase 5 (DischargingToLimit)
        let a = ctrl.evaluate(&mut cfg, plugged(100, 28.0), 8000 + 3600);
        assert!(!a.adapter_enabled);
        assert!(matches!(
            cfg.mode,
            OperatingMode::Calibration {
                phase: CalibrationPhase::DischargingToLimit,
                ..
            }
        ));

        // Reaches 80% -> returns to Normal
        let a = ctrl.evaluate(&mut cfg, plugged(80, 28.0), 8000 + 5000);
        assert!(a.adapter_enabled && !a.charging_enabled);
        assert_eq!(cfg.mode, OperatingMode::Normal);
    }

    #[test]
    fn sleep_always_reenables_adapter_to_prevent_overnight_drain() {
        let mut cfg = Config::default();
        let mut ctrl = Controller::new();
        let _ = ctrl.evaluate(&mut cfg, plugged(95, 28.0), 1000); // auto-discharging

        let sleep_action = ctrl.action_before_sleep(&cfg, plugged(95, 28.0));
        assert!(sleep_action.adapter_enabled);
        assert!(!sleep_action.charging_enabled);
    }

    #[test]
    fn clamshell_guard_respects_allow_discharge_flag() {
        let mut cfg = Config::default();
        cfg.allow_discharge_in_clamshell = false;
        let mut ctrl = Controller::new();

        let mut input = plugged(95, 28.0);
        input.clamshell_closed = true;

        let blocked = ctrl.evaluate(&mut cfg, input, 1000);
        assert!(blocked.adapter_enabled);
        assert!(!blocked.charging_enabled);

        cfg.allow_discharge_in_clamshell = true;
        let allowed = ctrl.evaluate(&mut cfg, input, 1010);
        assert!(!allowed.adapter_enabled);
    }

    #[test]
    fn auto_low_power_triggers_below_threshold_on_battery_and_clears_on_ac() {
        let mut cfg = Config::default();
        cfg.auto_low_power_below_pct = Some(25);
        let mut ctrl = Controller::new();

        let high = ctrl.evaluate(&mut cfg, unplugged(50), 1000);
        assert_eq!(high.auto_low_power, Some(false));

        let low = ctrl.evaluate(&mut cfg, unplugged(20), 1010);
        assert_eq!(low.auto_low_power, Some(true));

        let ac = ctrl.evaluate(&mut cfg, plugged(20, 28.0), 1020);
        assert_eq!(ac.auto_low_power, Some(false));
    }
}
