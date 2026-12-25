use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use battd::battery::read_battery;
use battd::config::{Config, DEFAULT_CONFIG_FILE, DEFAULT_SOCKET_PATH};
use battd::controller::ControllerStatus;
use battd::power_ops::{list_top_energy_consumers, read_low_power_mode};
use battd::protocol::StatusReport;
use battd::smc::{SmcClient, SmcTelemetry};

fn send_ipc(socket: &Path, command: &str) -> Result<String, String> {
    let mut stream = UnixStream::connect(socket)
        .map_err(|e| format!("Cannot connect to battd at {}: {}", socket.display(), e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    stream
        .write_all(format!("{}\n", command).as_bytes())
        .map_err(|e| format!("IPC write failed: {}", e))?;
    stream.flush().map_err(|e| format!("IPC flush failed: {}", e))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|e| format!("IPC read failed: {}", e))?;
    Ok(response)
}

fn read_local_status() -> Result<StatusReport, String> {
    let battery = read_battery()?;
    let smc = match SmcClient::open() {
        Ok(c) => c.read_telemetry(),
        Err(_) => SmcTelemetry::default(),
    };
    let config = Config::load(Path::new(DEFAULT_CONFIG_FILE)).unwrap_or_default();
    Ok(StatusReport {
        daemon_running: false,
        dry_run: false,
        low_power_mode: read_low_power_mode(),
        sleep_prevented: false,
        battery,
        smc,
        config,
        controller: ControllerStatus::default(),
    })
}

fn json_field_str<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{}\":", key);
    let idx = json.find(&needle)? + needle.len();
    let rest = &json[idx..];
    if let Some(stripped) = rest.strip_prefix('"') {
        let end = stripped.find('"')?;
        Some(&stripped[..end])
    } else {
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        Some(&rest[..end])
    }
}

fn format_daemon_status_json_human(json: &str) -> String {
    let get = |k: &str| json_field_str(json, k).unwrap_or("n/a");
    let soc = get("soc_pct");
    let raw_cur = get("raw_capacity_mah");
    let raw_max = get("max_capacity_mah");
    let design = get("design_capacity_mah");
    let health = get("health_pct");
    let cycles = get("cycle_count");
    let is_charging = get("is_charging") == "true";
    let fully = get("fully_charged") == "true";
    let ac = get("ac_physically_connected") == "true";
    let smc_adapter = get("smc_adapter_enabled");
    let sys_w = get("system_watts");
    let dc_w = get("adapter_watts");
    let bat_w = get("battery_watts");
    let v = get("voltage_v");
    let a = get("amperage_a");
    let temp = get("temp_c");
    let ad_name = get("adapter_name").trim();
    let ad_rated = get("adapter_rated_watts");
    let mode = get("mode");
    let limit = get("limit");
    let sailing = get("sailing_enabled") == "true";
    let sailing_lower = get("sailing_lower");
    let dry_run = get("dry_run") == "true";
    let smc_mode = get("smc_charge_mode");
    let led = get("smc_magsafe_led");
    let reason = get("reason");
    let cal_step = get("calibration_step");
    let cal_rem = get("calibration_hold_remaining_secs");
    let dis_target = get("discharge_target");
    let lpm = get("low_power_mode");
    let ttf = get("time_to_full_min");
    let tte = get("time_to_empty_min");
    let sched_count = get("schedules_count");
    let sleep_prev = get("sleep_prevented") == "true";

    let charge_state = if is_charging {
        "Charging"
    } else if !ac {
        "On Battery"
    } else if smc_adapter == "false" {
        "Discharging (AC inhibited)"
    } else if fully {
        "Full"
    } else {
        "Holding on AC"
    };

    let mode_desc = match mode {
        "topup" => "Top Up to 100%".to_string(),
        "discharge" => format!("Force Discharge → {}%", dis_target),
        "calibration" => {
            if cal_rem != "null" && cal_rem != "n/a" {
                let mins = cal_rem.parse::<u32>().unwrap_or(0).div_ceil(60);
                format!("Calibration: {} ({}m left)", cal_step, mins)
            } else {
                format!("Calibration: {}", cal_step)
            }
        }
        _ => {
            if sailing {
                format!("Normal (limit {}%, sailing {}–{}%)", limit, sailing_lower, limit)
            } else {
                format!("Normal (limit {}%)", limit)
            }
        }
    };

    let fmt_w = |w: &str| {
        if w == "null" || w == "n/a" {
            "n/a".to_string()
        } else {
            format!("{} W", w)
        }
    };

    let mut out = String::with_capacity(512);
    out.push_str(&format!(
        "Battery:       {}% ({} / {} mAh) — {}\n",
        soc, raw_cur, raw_max, charge_state
    ));
    out.push_str(&format!(
        "Max Capacity:  {}% ({} / {} mAh design) | {} cycles\n",
        health, raw_max, design, cycles
    ));
    out.push_str(&format!(
        "Power:         System {} | Adapter {} | Battery {}\n",
        fmt_w(sys_w),
        fmt_w(dc_w),
        fmt_w(bat_w)
    ));
    out.push_str(&format!(
        "Electrical:    {} V | {} A | Temp {} °C\n",
        v, a, temp
    ));
    if !ad_name.is_empty() && ad_name != "n/a" {
        if ad_rated != "null" && ad_rated != "n/a" {
            out.push_str(&format!("Adapter:       {} ({}W rated)\n", ad_name, ad_rated));
        } else {
            out.push_str(&format!("Adapter:       {}\n", ad_name));
        }
    }
    out.push_str(&format!("Mode:          {}\n", mode_desc));
    if is_charging && ttf != "null" && ttf != "n/a" {
        if let Ok(mins) = ttf.parse::<u32>() {
            out.push_str(&format!("Time to Full:  {}h {:02}m\n", mins / 60, mins % 60));
        }
    } else if !ac && tte != "null" && tte != "n/a" {
        if let Ok(mins) = tte.parse::<u32>() {
            out.push_str(&format!("Time Left:     {}h {:02}m\n", mins / 60, mins % 60));
        }
    }
    let lpm_str = match lpm {
        "true" => "ON",
        "false" => "OFF",
        _ => "n/a",
    };
    out.push_str(&format!(
        "Power Options: Low Power {} | Schedules: {}{}\n",
        lpm_str,
        sched_count,
        if sleep_prev { " | Sleep prevented" } else { "" }
    ));
    out.push_str(&format!(
        "Daemon:        {} | SMC: {} | LED: {}\n",
        if dry_run { "running (dry-run)" } else { "running" },
        smc_mode,
        led
    ));
    if !reason.is_empty() && reason != "n/a" {
        out.push_str(&format!("Policy:        {}\n", reason));
    }
    out
}

fn print_status(socket: &Path, json_out: bool, compact: bool) -> Result<(), String> {
    match send_ipc(socket, "status") {
        Ok(resp) => {
            if let Some(json) = resp.strip_prefix("OK ") {
                let json = json.trim();
                if json_out {
                    println!("{}", json);
                } else if compact {
                    let soc = json_field_str(json, "soc_pct").unwrap_or("?");
                    let health = json_field_str(json, "health_pct").unwrap_or("?");
                    let sys = json_field_str(json, "system_watts").unwrap_or("?");
                    let mode = json_field_str(json, "mode").unwrap_or("?");
                    let limit = json_field_str(json, "limit").unwrap_or("?");
                    let mode_label = match mode {
                        "topup" => "topup (100%)".to_string(),
                        "discharge" => {
                            let target = json_field_str(json, "discharge_target").unwrap_or(limit);
                            format!("discharge ({}%)", target)
                        }
                        "calibration" => {
                            let step = json_field_str(json, "calibration_step").unwrap_or("active");
                            format!("calibration ({})", step)
                        }
                        _ => format!("limit {}%", limit),
                    };
                    println!(
                        "{}% | Health {}% | {}W | {}",
                        soc, health, sys, mode_label
                    );
                } else {
                    print!("{}", format_daemon_status_json_human(json));
                }
                return Ok(());
            }
            Err(resp.trim().to_string())
        }
        Err(_) => {
            // Daemon not running: still provide direct read-only hardware telemetry!
            let report = read_local_status()?;
            if json_out {
                println!("{}", report.to_json());
            } else if compact {
                println!(
                    "{}% | Health {:.1}% | {:.1}W | Daemon stopped",
                    report.battery.current_capacity_pct,
                    report.battery.health_pct(),
                    report.effective_system_watts().unwrap_or(0.0)
                );
            } else {
                print!("{}", report.to_human());
            }
            Ok(())
        }
    }
}

fn run_watch(socket: &Path, interval_secs: u64) -> Result<(), String> {
    let interval = Duration::from_secs(interval_secs.max(1));
    loop {
        print!("\x1b[2J\x1b[H");
        println!("batt live monitor (Ctrl+C to quit)\n");
        print_status(socket, false, false)?;
        let _ = std::io::stdout().flush();
        thread::sleep(interval);
    }
}

fn print_help() {
    println!(
        "batt - control battd (ultra-low-RAM Apple Silicon battery manager)\n\n\
         USAGE:\n\
           batt [--socket PATH] <command> [args]\n\n\
         COMMANDS:\n\
           status [--json|--compact]       Show charge %, max capacity, live watts & mode\n\
           watch [seconds]                 Live power consumption monitor (default: 2s)\n\
           limit <20..100>                 Set normal charge limit (default: 80)\n\
           topup [cancel]                  Charge to 100% until unplugged (or cancel)\n\
           toggle                          Flip between normal limit (80%) and Top Up (100%)\n\
           discharge [target|stop]         Force discharge to target % while plugged in\n\
           discharge auto <on|off>         Toggle auto-discharge when plugged in above limit\n\
           sailing <on|off|1..30>          Configure sailing band delta (default: 5%)\n\
           heat <on|off|25..50>            Configure heat protection max °C (default: 35°C)\n\
           magsafe <on|off>                Toggle MagSafe LED control\n\
           lowpower [on|off|auto <%|off>]  Toggle macOS Low Power Mode (no sudo prompt)\n\
           clamshell <on|off>              Allow/block discharge when lid is closed\n\
           preventsleep <on|off>           Keep Mac awake during calibration/discharge\n\
           schedule list                   List scheduled charging rules\n\
           schedule add <days> <HH:MM> <act> Add schedule (e.g. weekdays 07:30 topup)\n\
           schedule remove <id> | clear    Remove a schedule or clear all\n\
           energy [limit]                  Show top energy-consuming apps right now\n\
           calibrate <start [low%]|stop>   Run 5-phase calibration cycle (100→15→100→1h→limit)\n\
           config                          Show daemon persisted configuration\n\
           reset                           Reset settings to defaults"
    );
}

fn main() {
    let mut socket_path = PathBuf::from(DEFAULT_SOCKET_PATH);
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut args: Vec<&str> = Vec::new();

    let mut i = 0;
    while i < raw_args.len() {
        if raw_args[i] == "--socket" && i + 1 < raw_args.len() {
            socket_path = PathBuf::from(&raw_args[i + 1]);
            i += 2;
            continue;
        }
        args.push(raw_args[i].as_str());
        i += 1;
    }

    if args.is_empty() || matches!(args[0], "-h" | "--help" | "help") {
        print_help();
        return;
    }

    let result: Result<(), String> = match args[0] {
        "status" => {
            let json = args.iter().any(|&a| a == "--json");
            let compact = args.iter().any(|&a| a == "--compact");
            print_status(&socket_path, json, compact)
        }
        "watch" => {
            let secs = args
                .get(1)
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(2);
            run_watch(&socket_path, secs)
        }
        "energy" => {
            let limit = args
                .get(1)
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(8);
            let apps = list_top_energy_consumers(limit);
            if apps.is_empty() {
                println!("No high-energy user apps currently active.");
            } else {
                println!("{:<24} {:>7} {:>9} {:>6}", "APP", "CPU", "RAM", "PROCS");
                for app in apps {
                    println!(
                        "{:<24} {:>6.1}% {:>6} MB {:>6}",
                        app.name, app.cpu_pct, app.memory_mb, app.proc_count
                    );
                }
            }
            Ok(())
        }
        _ => {
            let cmd = args.join(" ");
            match send_ipc(&socket_path, &cmd) {
                Ok(resp) => {
                    if let Some(rest) = resp.strip_prefix("OK ") {
                        println!("{}", rest.trim());
                        Ok(())
                    } else if let Some(rest) = resp.strip_prefix("OK\n") {
                        print!("{}", rest);
                        Ok(())
                    } else if let Some(err) = resp.strip_prefix("ERR ") {
                        Err(err.trim().to_string())
                    } else {
                        print!("{}", resp);
                        Ok(())
                    }
                }
                Err(e) => Err(e),
            }
        }
    };

    if let Err(e) = result {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}
