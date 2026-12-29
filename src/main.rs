#![allow(linker_messages)]
#![cfg_attr(windows, windows_subsystem = "windows")]

use exir::constants::APP_NAME;

const USAGE: &str = "Usage:
  exir                         Run with config.toml and system tray
  exir --minimized             Run minimized to system tray
  exir --console               Run GUI and system tray with a console log window
  exir --console --debug-input Run GUI and system tray with verbose input logs
  exir --list-devices          List detected keyboards and mice
  exir --debug-input           Log raw and hook input events (CLI only)
  exir --test-remap VID:PID    Isolate one device and apply the built-in test remap
  exir --help                  Show this help

Test remap: mouse XButton1 -> Enter, keyboard Numpad Enter / Numpad 0 -> Ctrl+Shift+S.
Emergency pause toggle: Ctrl+Alt+Shift+F12.";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args
        .iter()
        .any(|a| a != "--minimized" && a != "--after-update")
    {
        attach_or_alloc_console();
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{APP_NAME}\n\n{USAGE}");
        std::process::exit(0);
    }

    let mut do_list = false;
    let mut debug = false;
    let mut minimized = false;
    let mut console = false;
    let mut after_update = false;
    let mut remap: Option<(String, String)> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--list-devices" => do_list = true,
            "--debug-input" => debug = true,
            "--minimized" => minimized = true,
            "--console" => console = true,
            "--after-update" => after_update = true,
            "--test-remap" => {
                let Some(val) = args.get(i + 1) else {
                    eprintln!("--test-remap requires a VID:PID argument, for example 046D:C31C");
                    std::process::exit(2);
                };
                match exir::device::parse_vid_pid_arg(val) {
                    Some(target) => remap = Some(target),
                    None => {
                        eprintln!(
                            "--test-remap requires a VID:PID argument, for example 046D:C31C"
                        );
                        std::process::exit(2);
                    }
                }
                i += 1;
            }
            other => {
                eprintln!("Unknown argument: {other}\n\n{USAGE}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let code = if do_list {
        list_devices()
    } else if remap.is_some() || (debug && !console) {
        run_cli_mode(debug, remap)
    } else {
        run_tray_mode(minimized, debug, after_update)
    };
    std::process::exit(code);
}

#[cfg(windows)]
fn attach_or_alloc_console() {
    use windows::Win32::System::Console::{AllocConsole, AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            let _ = AllocConsole();
        }
    }
}

#[cfg(not(windows))]
fn attach_or_alloc_console() {}

#[cfg(windows)]
fn list_devices() -> i32 {
    println!("Raw Input Devices (mice & standard keyboards):");
    let code = match exir::device::enumerate_devices() {
        Ok(reg) => {
            for d in reg.sorted() {
                println!(
                    "  hDevice=0x{:X} kind={} VID:PID={} path={}",
                    d.hdevice,
                    d.kind.as_str(),
                    d.vid_pid_string(),
                    d.interface_path
                );
            }
            0
        }
        Err(e) => {
            eprintln!("Device enumeration failed: {e}");
            1
        }
    };
    println!("\nWinUSB Devices (isolated external USB keyboards):");
    let winusb_devs = exir::winusb::enumerate_winusb_devices();
    if winusb_devs.is_empty() {
        println!("  (none)");
    } else {
        for d in winusb_devs {
            println!(
                "  VID:PID={} desc=\"{}\" path={}",
                d.vid_pid_string(),
                d.description,
                d.interface_path
            );
        }
    }
    code
}

#[cfg(windows)]
fn run_cli_mode(debug: bool, remap: Option<(String, String)>) -> i32 {
    let cfg = exir::hook::Config {
        debug,
        remap,
        enable_tray: false,
        start_minimized: false,
        config_path: None,
    };
    match exir::hook::run(cfg) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{APP_NAME} failed: {e}");
            1
        }
    }
}

#[cfg(windows)]
struct MutexGuard {
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for MutexGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

#[cfg(windows)]
fn acquire_single_instance(wait_after_update: bool) -> Result<Option<MutexGuard>, String> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name = w!("Local\\exir-single-instance");
    let max_attempts = if wait_after_update { 50 } else { 1 };
    for attempt in 0..max_attempts {
        unsafe {
            let handle =
                CreateMutexW(None, false, name).map_err(|e| format!("CreateMutexW failed: {e}"))?;
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return Ok(Some(MutexGuard { handle }));
            }
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        }
        if attempt + 1 < max_attempts {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    let _ = exir::tray::notify_existing_instance();
    Ok(None)
}

#[cfg(windows)]
fn run_tray_mode(minimized: bool, debug: bool, after_update: bool) -> i32 {
    let _guard = match acquire_single_instance(after_update) {
        Ok(Some(g)) => g,
        Ok(None) => {
            println!("{APP_NAME}: already running.");
            return 0;
        }
        Err(e) => {
            eprintln!("{APP_NAME} failed: {e}");
            return 1;
        }
    };
    exir::updater::cleanup_old_binary(after_update);
    let path = exir::config::config_path();
    println!("{APP_NAME}: loading config from {}", path.display());
    let cfg = exir::hook::Config {
        debug,
        remap: None,
        enable_tray: true,
        start_minimized: minimized,
        config_path: Some(path),
    };
    match exir::hook::run(cfg) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{APP_NAME} failed: {e}");
            1
        }
    }
}

#[cfg(not(windows))]
fn list_devices() -> i32 {
    eprintln!("{APP_NAME}: device discovery is only available on Windows");
    1
}

#[cfg(not(windows))]
fn run_cli_mode(_debug: bool, _remap: Option<(String, String)>) -> i32 {
    eprintln!("{APP_NAME}: input hooks are only available on Windows");
    1
}

#[cfg(not(windows))]
fn run_tray_mode(_minimized: bool, _debug: bool, _after_update: bool) -> i32 {
    eprintln!("{APP_NAME}: tray mode is only available on Windows");
    1
}

#[cfg(test)]
mod tests {
    use super::USAGE;

    #[test]
    fn usage_does_not_leak_internal_phase_names() {
        assert!(!USAGE.contains("Phase 1"));
        assert!(USAGE.contains("--test-remap"));
    }
}
