use crate::config::{
    backup_config_file, is_startup_enabled, load_config, set_startup_enabled, AppConfig,
    ConfigDeviceKind, ConfigSaver, ConfigSaverTrigger, ResolvedAction,
};
use crate::constants::*;
use crate::device::{device_info_for, enumerate_devices, DeviceRegistry};
use crate::input::*;
use crate::tray::{
    open_folder, EventFn, SnapshotFn, TrayDeviceItem, TrayEvent, TrayHandle, TraySnapshot,
};
use crate::ui::{LearnTarget, UiBridge, UiEvent, UiHandle};
use crate::winusb::{
    enumerate_winusb_devices, spawn_winusb_reader, OutputEmitter, UiEventTap, WinUsbMode,
};
use crate::worker::{ShellJob, WorkerHandle};
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::Instant;
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{
    GetLastError, ERROR_INSUFFICIENT_BUFFER, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC_EX, VIRTUAL_KEY,
};
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RAWKEYBOARD, RAWMOUSE, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD,
    RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const LLKHF_INJECTED: u32 = 0x10;
const LLMHF_INJECTED: u32 = 0x01;
const RI_KEY_BREAK: u16 = 0x01;
const GIDC_ARRIVAL: usize = 1;
const GIDC_REMOVAL: usize = 2;
const DBT_DEVNODES_CHANGED: usize = 0x0007;

#[derive(Debug, Clone, Default)]
pub struct Config {
    pub debug: bool,
    // Target device as (VID, PID) for Phase 1 --test-remap
    pub remap: Option<(String, String)>,
    pub enable_tray: bool,
    pub start_minimized: bool,
    pub config_path: Option<PathBuf>,
}

struct Shared {
    options: Config,
    live_config: bool,
    app_config: Arc<RwLock<AppConfig>>,
    config_path: PathBuf,
    has_unsaved_changes: Arc<AtomicBool>,
    has_mouse_config: AtomicBool,
    has_mouse_pause_action: AtomicBool,
    emergency_hotkey_vk: AtomicU16,
    profile_generation: Arc<AtomicU64>,
    start: Instant,
    registry: Mutex<DeviceRegistry>,
    corr: Mutex<CorrelationBuffer>,
    cv: Condvar,
    tracker: Mutex<HeldKeyTracker>,
    paused: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    pause_hotkey_down: AtomicBool,
    hook_thread: AtomicU32,
    log_tx: Mutex<Option<mpsc::Sender<String>>>,
    config_saver: Mutex<Option<ConfigSaver>>,
    config_saver_tx: Option<ConfigSaverTrigger>,
    worker: Mutex<Option<WorkerHandle>>,
    tray: Mutex<Option<TrayHandle>>,
    ui: Mutex<Option<UiHandle>>,
    ui_bypass_lr_mouse: Arc<AtomicBool>,
    ui_capture_events: Arc<AtomicBool>,
    ui_visible: Arc<AtomicBool>,
    popup_visible: Arc<AtomicBool>,
    update_busy: Arc<AtomicBool>,
    update_manual_requested: AtomicBool,
    update_prompt_open: AtomicBool,
    learn_target: Arc<RwLock<Option<LearnTarget>>>,
    detect_active: Arc<AtomicBool>,
    winusb_scan_in_flight: Arc<AtomicBool>,
    winusb_scan_pending: AtomicBool,
    active_winusb_paths: Arc<Mutex<HashSet<String>>>,
    connected_winusb_paths: Arc<RwLock<HashSet<String>>>,
    winusb_handles: Mutex<Vec<thread::JoinHandle<()>>>,
    detect_winusb_handles: Mutex<Vec<thread::JoinHandle<()>>>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn shared() -> &'static Shared {
    SHARED.get().expect("shared state initialised before hooks")
}

impl Shared {
    fn ms(&self) -> u128 {
        self.start.elapsed().as_millis()
    }

    fn log(&self, msg: String) {
        if let Ok(guard) = self.log_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(msg);
            }
        }
    }

    fn clone_log_tx(&self) -> Option<mpsc::Sender<String>> {
        self.log_tx.lock().ok().and_then(|g| g.clone())
    }

    fn shutdown_logger(&self) {
        if let Ok(mut guard) = self.log_tx.lock() {
            let _ = guard.take();
        }
    }

    fn describe(&self, hdevice: Option<isize>) -> String {
        match hdevice {
            Some(h) => {
                let vp = self
                    .registry
                    .lock()
                    .unwrap()
                    .get(h)
                    .map(|d| d.vid_pid_string())
                    .unwrap_or_else(|| "????:????".into());
                format!("hDevice=0x{h:X} VID:PID={vp}")
            }
            None => "hDevice=none VID:PID=none".into(),
        }
    }

    fn sync_config_flags(&self, cfg: &AppConfig) {
        let has_mouse = cfg
            .devices
            .values()
            .any(|d| d.kind == ConfigDeviceKind::Mouse);
        let has_pause_action = config_has_mouse_pause_action(cfg);
        self.has_mouse_config.store(has_mouse, Ordering::Relaxed);
        self.has_mouse_pause_action
            .store(has_pause_action, Ordering::Relaxed);
        self.emergency_hotkey_vk
            .store(cfg.settings.emergency_hotkey_vk, Ordering::Relaxed);
    }

    fn request_config_save(&self) {
        if self.has_unsaved_changes.load(Ordering::SeqCst) {
            return;
        }
        if let Some(tx) = &self.config_saver_tx {
            tx.request_save();
        }
    }

    fn tooltip_text(&self) -> String {
        let devices: Vec<(String, String)> = self
            .app_config
            .read()
            .ok()
            .map(|cfg| {
                cfg.devices
                    .values()
                    .map(|d| (d.display_name.clone(), d.active_profile.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let refs: Vec<(&str, &str)> = devices
            .iter()
            .map(|(name, profile)| (name.as_str(), profile.as_str()))
            .collect();
        crate::config::format_tray_tooltip(self.paused.load(Ordering::SeqCst), &refs)
    }

    fn emit_ui_event(&self, ev: UiEvent) {
        if let Ok(guard) = self.ui.try_lock() {
            if let Some(ui) = guard.as_ref() {
                ui.push_event(ev);
            }
        }
    }

    fn emit_ui_event_reliable(&self, ev: UiEvent) -> bool {
        if let Ok(guard) = self.ui.lock() {
            if let Some(ui) = guard.as_ref() {
                return ui.push_event(ev);
            }
        }
        false
    }

    fn update_tray_tooltip(&self) {
        let tip = self.tooltip_text();
        if let Ok(guard) = self.tray.lock() {
            if let Some(tray) = guard.as_ref() {
                tray.update_tooltip(&tip);
                tray.refresh_popup();
            }
        }
    }

    fn toggle_tray_popup(&self) {
        if let Ok(guard) = self.tray.lock() {
            if let Some(tray) = guard.as_ref() {
                tray.toggle_popup();
            }
        }
    }

    fn maybe_notify(&self, title: &str, body: &str) {
        let enabled = self
            .app_config
            .read()
            .map(|c| c.settings.tray_notifications)
            .unwrap_or(false);
        if !enabled {
            return;
        }
        if let Ok(guard) = self.tray.lock() {
            if let Some(tray) = guard.as_ref() {
                tray.show_balloon(title, body);
            }
        }
    }

    fn bump_profile_generation(&self) {
        self.profile_generation.fetch_add(1, Ordering::SeqCst);
    }

    fn toggle_pause(&self, source: &str) {
        let now_paused = !self.paused.load(Ordering::SeqCst);
        self.paused.store(now_paused, Ordering::SeqCst);
        self.bump_profile_generation();
        release_all_held(self);
        let state = if now_paused { "paused" } else { "resumed" };
        self.log(format!("[{source}] remapping {state}"));
        self.update_tray_tooltip();
        self.emit_ui_event_reliable(UiEvent::Refresh);
        self.maybe_notify(APP_NAME, &format!("Remapping {state}"));
    }

    fn apply_profile_switch(
        &self,
        source_device_id: Option<&str>,
        mode: &ProfileSwitchMode,
        target_device: Option<&str>,
    ) {
        if matches!(mode, ProfileSwitchMode::TogglePause) {
            self.toggle_pause("action");
            return;
        }
        if matches!(mode, ProfileSwitchMode::TogglePopup) {
            self.toggle_tray_popup();
            return;
        }
        let Some(dev_id) = target_device.or(source_device_id) else {
            self.log("[action] profile switch skipped: no target device".into());
            return;
        };
        let result = if let Ok(mut cfg) = self.app_config.write() {
            let switched = cfg.switch_profile(dev_id, mode);
            if switched.is_some() {
                self.sync_config_flags(&cfg);
            }
            switched.map(|profile| {
                let display = cfg
                    .devices
                    .get(dev_id)
                    .map(|d| d.display_name.clone())
                    .unwrap_or_else(|| dev_id.to_string());
                (display, profile)
            })
        } else {
            None
        };
        if let Some((display, profile)) = result {
            self.bump_profile_generation();
            release_all_held(self);
            self.log(format!("[profile] {display} -> {profile}"));
            if self.live_config {
                self.request_config_save();
            }
            self.update_tray_tooltip();
            self.emit_ui_event_reliable(UiEvent::Refresh);
            self.maybe_notify(&display, &format!("Profile: {profile}"));
        } else {
            self.log(format!("[profile] switch failed for device={dev_id}"));
        }
    }

    fn reload_config(&self) -> Result<(), String> {
        if !self.live_config {
            return Ok(());
        }
        match load_config(&self.config_path) {
            Ok(cfg) => {
                self.has_unsaved_changes.store(false, Ordering::SeqCst);
                self.sync_config_flags(&cfg);
                if let Ok(mut guard) = self.app_config.write() {
                    *guard = cfg;
                }
                self.bump_profile_generation();
                release_all_held(self);
                self.spawn_matching_winusb_readers();
                self.update_tray_tooltip();
                self.emit_ui_event_reliable(UiEvent::Refresh);
                self.log(format!("[config] reloaded {}", self.config_path.display()));
                self.maybe_notify(APP_NAME, "Config reloaded");
                Ok(())
            }
            Err(e) => {
                self.log(format!("[config] reload failed: {e}"));
                self.maybe_notify(APP_NAME, &format!("Config reload failed: {e}"));
                Err(e)
            }
        }
    }

    fn spawn_matching_winusb_readers(&self) {
        let Some(log_tx) = self.clone_log_tx() else {
            return;
        };
        let emit: OutputEmitter = Arc::new(|dev_id: Option<&str>, outputs: &[Output]| {
            send_outputs(shared(), dev_id, outputs);
        });
        let ui_tap: UiEventTap = Arc::new(|ev: UiEvent| {
            shared().emit_ui_event(ev);
        });
        let detect_on = self.detect_active.load(Ordering::SeqCst);
        if let Ok(mut list) = self.winusb_handles.lock() {
            list.retain(|h| !h.is_finished());
        }
        if let Ok(mut list) = self.detect_winusb_handles.lock() {
            list.retain(|h| !h.is_finished());
        }
        let devices = enumerate_winusb_devices();
        let connected_set: HashSet<String> = devices
            .iter()
            .map(|d| d.interface_path.to_ascii_lowercase())
            .collect();
        if let Ok(mut guard) = self.connected_winusb_paths.write() {
            *guard = connected_set.clone();
        }
        for dev in devices {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            let mode = if let Some((v, p)) = &self.options.remap {
                if dev.matches_vid_pid(v, p) {
                    Some(WinUsbMode::TestRemap)
                } else if self.options.debug {
                    Some(WinUsbMode::DebugOnly)
                } else {
                    None
                }
            } else if self.live_config {
                let matched = self.app_config.read().ok().is_some_and(|cfg| {
                    cfg.find_device_id_with_presence(
                        ConfigDeviceKind::WinusbKeyboard,
                        &dev.interface_path,
                        dev.vid.as_deref(),
                        dev.pid.as_deref(),
                        |p| connected_set.contains(&p.to_ascii_lowercase()),
                    )
                    .is_some()
                });
                if matched {
                    self.config_saver_tx
                        .clone()
                        .map(|config_saver| WinUsbMode::LiveConfig {
                            config: Arc::clone(&self.app_config),
                            config_saver,
                            has_unsaved_changes: Arc::clone(&self.has_unsaved_changes),
                            profile_generation: Arc::clone(&self.profile_generation),
                            learn_target: Arc::clone(&self.learn_target),
                            connected_paths: Arc::clone(&self.connected_winusb_paths),
                            ui_tap: Some(Arc::clone(&ui_tap)),
                        })
                } else if detect_on {
                    Some(WinUsbMode::DetectOnly {
                        active: Arc::clone(&self.detect_active),
                        ui_tap: Arc::clone(&ui_tap),
                    })
                } else if self.options.debug {
                    Some(WinUsbMode::DebugOnly)
                } else {
                    None
                }
            } else if self.options.debug {
                Some(WinUsbMode::DebugOnly)
            } else {
                None
            };
            if let Some(winusb_mode) = mode {
                let is_detect = matches!(winusb_mode, WinUsbMode::DetectOnly { .. });
                let Some(handle) = spawn_winusb_reader(
                    dev,
                    self.start,
                    Arc::clone(&self.stop),
                    Arc::clone(&self.paused),
                    self.options.debug,
                    winusb_mode,
                    Some(Arc::clone(&self.active_winusb_paths)),
                    log_tx.clone(),
                    Arc::clone(&emit),
                ) else {
                    continue;
                };
                let target = if is_detect {
                    &self.detect_winusb_handles
                } else {
                    &self.winusb_handles
                };
                if let Ok(mut list) = target.lock() {
                    list.push(handle);
                }
            }
        }
    }

    fn tray_snapshot(&self) -> TraySnapshot {
        struct PendingDevice {
            item: TrayDeviceItem,
            kind: ConfigDeviceKind,
            interface_path: String,
            vid: Option<String>,
            pid: Option<String>,
        }
        let pending: Vec<PendingDevice> = self
            .app_config
            .read()
            .ok()
            .map(|cfg| {
                cfg.devices
                    .iter()
                    .map(|(id, d)| PendingDevice {
                        item: TrayDeviceItem {
                            id: id.clone(),
                            display_name: d.display_name.clone(),
                            active_profile: d.active_profile.clone(),
                            profiles: d.tray_visible_profiles(),
                            menu_profiles: d.visible_profiles(),
                            connected: false,
                        },
                        kind: d.kind,
                        interface_path: d.interface_path.clone(),
                        vid: d.vid.clone(),
                        pid: d.pid.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let connected_paths = self
            .connected_winusb_paths
            .read()
            .map(|set| set.clone())
            .unwrap_or_default();
        let connected_mice: Vec<(String, Option<String>, Option<String>)> = self
            .registry
            .lock()
            .map(|reg| {
                reg.sorted()
                    .into_iter()
                    .filter(|d| d.kind == crate::device::DeviceKind::Mouse)
                    .map(|d| (d.interface_path.clone(), d.vid.clone(), d.pid.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let devices = pending
            .into_iter()
            .map(|mut p| {
                p.item.connected = match p.kind {
                    ConfigDeviceKind::WinusbKeyboard => {
                        !p.interface_path.is_empty()
                            && connected_paths.contains(&p.interface_path.to_ascii_lowercase())
                    }
                    ConfigDeviceKind::Mouse => {
                        let path_match = !p.interface_path.is_empty()
                            && connected_mice
                                .iter()
                                .any(|(path, _, _)| path.eq_ignore_ascii_case(&p.interface_path));
                        let vid_pid_match = match (p.vid.as_deref(), p.pid.as_deref()) {
                            (Some(v), Some(pid)) => connected_mice.iter().any(|(_, mv, mp)| {
                                mv.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(v))
                                    && mp.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(pid))
                            }),
                            _ => false,
                        };
                        path_match || vid_pid_match
                    }
                };
                p.item
            })
            .collect();
        TraySnapshot {
            paused: self.paused.load(Ordering::SeqCst),
            startup_enabled: is_startup_enabled(),
            devices,
        }
    }

    fn handle_tray_event(&self, event: TrayEvent) {
        match event {
            TrayEvent::TogglePause => self.toggle_pause("tray"),
            TrayEvent::SwitchProfile { device_id, profile } => {
                self.apply_profile_switch(
                    None,
                    &ProfileSwitchMode::DirectProfile { name: profile },
                    Some(&device_id),
                );
            }
            TrayEvent::ReloadConfig => {
                let _ = self.reload_config();
            }
            TrayEvent::ToggleStartup => {
                let next = !is_startup_enabled();
                match set_startup_enabled(next) {
                    Ok(()) => {
                        self.log(format!(
                            "[startup] {}",
                            if next { "enabled" } else { "disabled" }
                        ));
                    }
                    Err(e) => self.log(format!("[startup] toggle failed: {e}")),
                }
            }
            TrayEvent::OpenConfigFolder => {
                let dir = self
                    .config_path
                    .parent()
                    .map(PathBuf::from)
                    .unwrap_or_else(crate::config::app_data_dir);
                let _ = std::fs::create_dir_all(&dir);
                open_folder(&dir);
            }
            TrayEvent::CheckUpdates => {
                self.spawn_update_check(true);
            }
            TrayEvent::FocusUi => {
                if let Ok(guard) = self.ui.lock() {
                    if let Some(ui) = guard.as_ref() {
                        ui.show_and_focus();
                    }
                }
            }
            TrayEvent::Exit => {
                self.request_exit();
            }
        }
    }

    fn request_exit(&self) {
        let tid = self.hook_thread.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn show_ui_window(&self) {
        if let Ok(guard) = self.ui.lock() {
            if let Some(ui) = guard.as_ref() {
                ui.show_and_focus();
            }
        }
    }

    fn show_tray_balloon(&self, title: &str, body: &str) {
        if let Ok(guard) = self.tray.lock() {
            if let Some(tray) = guard.as_ref() {
                tray.show_balloon(title, body);
            }
        }
    }

    fn finish_update_prompt(&self) {
        if self.update_prompt_open.swap(false, Ordering::SeqCst) {
            self.update_manual_requested.store(false, Ordering::SeqCst);
            self.update_busy.store(false, Ordering::SeqCst);
        }
    }

    fn spawn_update_check(&self, manual: bool) {
        if manual {
            self.update_manual_requested.store(true, Ordering::SeqCst);
        }
        if self
            .update_busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            if manual
                && self
                    .update_busy
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                // Previous check finished right after setting update_manual_requested
            } else {
                if manual {
                    self.log("[update] check or download already in progress".into());
                }
                return;
            }
        }
        let busy = Arc::clone(&self.update_busy);
        thread::spawn(move || {
            let mut guard = BusyFlagGuard::new(busy);
            let sh = shared();
            let result = crate::updater::check_latest_release();
            let effective_manual =
                sh.update_manual_requested.swap(false, Ordering::SeqCst) || manual;
            match result {
                Ok(crate::updater::UpdateCheckResult::UpdateAvailable(info)) => {
                    sh.log(format!("[update] available: {}", info.tag_name));
                    if !effective_manual && !sh.ui_visible.load(Ordering::SeqCst) {
                        sh.show_tray_balloon(
                            "Update Available",
                            &format!(
                                "Update available: {} — click Check for Updates in tray to install",
                                info.tag_name
                            ),
                        );
                    } else {
                        if effective_manual {
                            sh.show_ui_window();
                        }
                        sh.update_prompt_open.store(true, Ordering::SeqCst);
                        if sh.emit_ui_event_reliable(UiEvent::UpdateAvailable {
                            info,
                            manual: effective_manual,
                        }) {
                            guard.disarm();
                        } else {
                            sh.update_prompt_open.store(false, Ordering::SeqCst);
                        }
                    }
                }
                Ok(crate::updater::UpdateCheckResult::UpToDate { current }) => {
                    sh.log(format!("[update] up to date (v{current})"));
                    if effective_manual {
                        sh.show_ui_window();
                        sh.emit_ui_event_reliable(UiEvent::UpdateUpToDate { current });
                    }
                }
                Err(error) => {
                    sh.log(format!("[update] check failed: {error}"));
                    if effective_manual {
                        sh.show_ui_window();
                        sh.emit_ui_event_reliable(UiEvent::UpdateCheckError { error });
                    }
                }
            }
        });
    }

    fn spawn_update_install(&self, info: crate::updater::ReleaseInfo) {
        let from_prompt = self.update_prompt_open.swap(false, Ordering::SeqCst);
        if !from_prompt
            && self
                .update_busy
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            self.log("[update] update already in progress".into());
            return;
        }
        self.update_manual_requested.store(false, Ordering::SeqCst);
        let busy = Arc::clone(&self.update_busy);
        thread::spawn(move || {
            let _guard = BusyFlagGuard::new(busy);
            let sh = shared();
            let version = info.tag_name.clone();
            let outcome = crate::updater::download_and_verify_update(&info);
            match &outcome {
                Ok(crate::updater::InstallOutcome::ReplacedNeedsRestart { version, .. }) => {
                    sh.log(format!("[update] installed {version} (SHA-256 verified)"));
                }
                Ok(crate::updater::InstallOutcome::SavedToDataDir {
                    saved_path,
                    version,
                }) => {
                    sh.log(format!(
                        "[update] saved {version} to {} (SHA-256 verified)",
                        saved_path.display()
                    ));
                }
                Err(e) => {
                    sh.log(format!("[update] install failed for {version}: {e}"));
                }
            }
            sh.show_ui_window();
            sh.emit_ui_event_reliable(UiEvent::UpdateInstallFinished { version, outcome });
        });
    }
}

struct BusyFlagGuard {
    flag: Arc<AtomicBool>,
    armed: bool,
}

impl BusyFlagGuard {
    fn new(flag: Arc<AtomicBool>) -> Self {
        Self { flag, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for BusyFlagGuard {
    fn drop(&mut self) {
        if self.armed {
            self.flag.store(false, Ordering::SeqCst);
        }
    }
}

fn config_has_mouse_pause_action(cfg: &AppConfig) -> bool {
    cfg.devices.values().any(|d| {
        d.kind == ConfigDeviceKind::Mouse
            && d.buttons.iter().any(|b| {
                matches!(
                    d.profiles.get(&d.active_profile).and_then(|p| p.get(&b.id)),
                    Some(Action::ProfileSwitch { mode, .. })
                        if matches!(
                            mode,
                            ProfileSwitchMode::TogglePause | ProfileSwitchMode::TogglePopup
                        )
                )
            })
    })
}

fn shutdown_services(sh: &Shared) {
    let ui = sh.ui.lock().unwrap().take();
    if let Some(u) = ui {
        u.shutdown();
    }
    let tray = sh.tray.lock().unwrap().take();
    if let Some(t) = tray {
        t.shutdown();
    }
    let worker = sh.worker.lock().unwrap().take();
    if let Some(w) = worker {
        w.shutdown();
    }
    let saver = sh.config_saver.lock().unwrap().take();
    if let Some(s) = saver {
        s.shutdown();
    }
}

fn is_extended_vk(vk: u16) -> bool {
    matches!(
        vk,
        0x13 // VK_PAUSE
            | 0x21..=0x28 // PGUP, PGDN, END, HOME, LEFT, UP, RIGHT, DOWN
            | 0x2C // VK_SNAPSHOT
            | 0x2D | 0x2E // VK_INSERT, VK_DELETE
            | 0x5B..=0x5D // VK_LWIN, VK_RWIN, VK_APPS
            | 0x6F // VK_DIVIDE
            | 0x90 // VK_NUMLOCK
            | 0xA3 | 0xA5 // VK_RCONTROL, VK_RMENU
    )
}

fn send_outputs(sh: &Shared, source_device_id: Option<&str>, outputs: &[Output]) {
    let mut inputs = Vec::new();
    let mut deferred_switches = Vec::new();
    let mut deferred_shells = Vec::new();

    for o in outputs {
        let (vk, mut flags) = match o {
            Output::KeyDown(vk) => (*vk, KEYBD_EVENT_FLAGS(0)),
            Output::KeyUp(vk) => (*vk, KEYEVENTF_KEYUP),
            Output::ProfileSwitch {
                mode,
                target_device,
            } => {
                deferred_switches.push((mode.clone(), target_device.clone()));
                continue;
            }
            Output::Shell(action) => {
                if let Some(job) = ShellJob::from_action(action) {
                    deferred_shells.push(job);
                }
                continue;
            }
        };
        let vsc = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX) };
        let scan = (vsc & 0xFF) as u16;
        if (vsc >> 8) == 0xE0 || is_extended_vk(vk) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    if !inputs.is_empty() {
        unsafe {
            SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }
    for job in deferred_shells {
        if let Ok(guard) = sh.worker.lock() {
            if let Some(worker) = guard.as_ref() {
                worker.submit(job);
            }
        }
    }
    for (mode, target_device) in deferred_switches {
        sh.apply_profile_switch(source_device_id, &mode, target_device.as_deref());
    }
}

fn release_all_held(sh: &Shared) {
    let outs = sh.tracker.lock().unwrap().release_all();
    send_outputs(sh, None, &outs);
}

fn wait_for_device(sh: &Shared, ev: &HookEvent) -> Option<isize> {
    let deadline = ev.timestamp + CORRELATION_TIMEOUT;
    let mut guard = sh.corr.lock().unwrap();
    loop {
        let now = Instant::now();
        if let Some(h) = guard.take_match(ev, now) {
            return Some(h);
        }
        if now >= deadline {
            return None;
        }
        guard = sh.cv.wait_timeout(guard, deadline - now).unwrap().0;
    }
}

fn resolve_mouse_live(
    sh: &Shared,
    hdevice: isize,
    trigger: InputTrigger,
) -> Option<(String, ResolvedAction)> {
    let (info, connected_paths) = {
        let reg = sh.registry.lock().ok()?;
        let info = reg.get(hdevice)?.clone();
        let paths: Vec<String> = reg
            .sorted()
            .into_iter()
            .filter(|d| d.kind == crate::device::DeviceKind::Mouse)
            .map(|d| d.interface_path.clone())
            .collect();
        (info, paths)
    };
    let found = sh.app_config.read().ok()?.find_device_id_with_presence(
        ConfigDeviceKind::Mouse,
        &info.interface_path,
        info.vid.as_deref(),
        info.pid.as_deref(),
        |path| connected_paths.iter().any(|p| p.eq_ignore_ascii_case(path)),
    )?;
    let (dev_id, fallback_used) = found;
    if fallback_used {
        let updated = sh
            .app_config
            .write()
            .ok()
            .is_some_and(|mut cfg| cfg.update_interface_path(&dev_id, &info.interface_path));
        if updated {
            sh.log(format!(
                "[mouse] updated interface_path for device={dev_id} via VID:PID fallback"
            ));
            sh.request_config_save();
        }
    }
    let resolved = sh
        .app_config
        .read()
        .ok()
        .map(|cfg| cfg.resolve_action(&dev_id, trigger))
        .unwrap_or(ResolvedAction::PassThrough);
    Some((dev_id, resolved))
}

fn release_held_mouse_trigger(sh: &Shared, trigger: InputTrigger) -> Option<Vec<Output>> {
    let mut tr = sh.tracker.lock().unwrap();
    if tr.is_held(trigger) {
        Some(tr.on_event(trigger, false, &Action::NoChange))
    } else {
        None
    }
}

// Returns true when the hook should swallow the event
fn process(sh: &Shared, ev: HookEvent, detail: &str) -> bool {
    let is_paused = sh.paused.load(Ordering::SeqCst);
    let remap = sh.options.remap.as_ref();
    let test_action = remap.and_then(|_| test_remap_action(ev.trigger));
    let live_mouse = sh.live_config && sh.has_mouse_config.load(Ordering::Relaxed);
    let has_pause_action = sh.live_config && sh.has_mouse_pause_action.load(Ordering::Relaxed);
    let ui_capture = sh.live_config && sh.ui_capture_events.load(Ordering::Relaxed);
    let ui_bypass = (sh.ui_bypass_lr_mouse.load(Ordering::Relaxed)
        || sh.popup_visible.load(Ordering::Relaxed))
        && matches!(
            ev.trigger,
            InputTrigger::Mouse(MouseTrigger::Left | MouseTrigger::Right)
        );
    let tracked_release = !ev.is_down
        && (live_mouse || remap.is_some() || sh.live_config)
        && sh.tracker.lock().unwrap().is_held(ev.trigger);

    if is_paused && !has_pause_action && !tracked_release && !ui_capture {
        return false;
    }

    let candidate = sh.options.debug
        || tracked_release
        || ui_capture
        || (!is_paused && remap.is_some() && test_action.is_some())
        || (!is_paused && live_mouse)
        || (is_paused && has_pause_action);
    if !candidate {
        return false;
    }
    let hdevice = wait_for_device(sh, &ev);
    let dev_info = hdevice.and_then(|h| sh.registry.lock().ok().and_then(|r| r.get(h).cloned()));
    if ui_capture {
        if let Some(info) = &dev_info {
            sh.emit_ui_event(UiEvent::Input {
                kind: ConfigDeviceKind::Mouse,
                interface_path: info.interface_path.clone(),
                vid: info.vid.clone(),
                pid: info.pid.clone(),
                description: None,
                trigger: ev.trigger,
                is_down: ev.is_down,
            });
        }
    }
    if ui_bypass && !tracked_release {
        return false;
    }
    let is_learn_target = dev_info.as_ref().is_some_and(|info| {
        sh.learn_target.read().ok().is_some_and(|lt| {
            lt.as_ref().is_some_and(|t| {
                t.matches(
                    ConfigDeviceKind::Mouse,
                    &info.interface_path,
                    info.vid.as_deref(),
                    info.pid.as_deref(),
                )
            })
        })
    });
    if is_learn_target {
        if !ev.is_down {
            if let Some(pending_outs) = release_held_mouse_trigger(sh, ev.trigger) {
                if !pending_outs.is_empty() {
                    send_outputs(sh, None, &pending_outs);
                }
            }
        }
        return true;
    }
    let mut swallow = false;
    let mut emit_dev_id: Option<String> = None;
    let mut pending_outs: Vec<Output> = Vec::new();

    if is_paused {
        if !ev.is_down {
            if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                pending_outs = outs;
                swallow = true;
            }
        } else if has_pause_action {
            if let Some(h) = hdevice {
                if let Some((dev_id, ResolvedAction::Action(act))) =
                    resolve_mouse_live(sh, h, ev.trigger)
                {
                    let pause_action = matches!(
                        &act,
                        Action::ProfileSwitch { mode, .. }
                            if matches!(
                                mode,
                                ProfileSwitchMode::TogglePause | ProfileSwitchMode::TogglePopup
                            )
                    );
                    if pause_action {
                        let mut tr = sh.tracker.lock().unwrap();
                        pending_outs = tr.on_event(ev.trigger, true, &act);
                        emit_dev_id = Some(dev_id);
                        swallow = true;
                    }
                }
            }
        }
    } else if let Some((vid, pid)) = remap {
        if let Some(h) = hdevice {
            if sh.registry.lock().unwrap().hdevice_matches(h, vid, pid) {
                if let Some(a) = &test_action {
                    let mut tr = sh.tracker.lock().unwrap();
                    if ev.is_down || tr.is_held(ev.trigger) {
                        pending_outs = tr.on_event(ev.trigger, ev.is_down, a);
                        swallow = true;
                    }
                }
            }
        } else if !ev.is_down && test_action.is_some() {
            if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                pending_outs = outs;
                swallow = true;
            }
        }
    } else if live_mouse {
        if let Some(h) = hdevice {
            if let Some((dev_id, resolved)) = resolve_mouse_live(sh, h, ev.trigger) {
                emit_dev_id = Some(dev_id);
                match resolved {
                    ResolvedAction::Action(Action::NoChange) | ResolvedAction::PassThrough => {
                        if !ev.is_down {
                            if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                                pending_outs = outs;
                                swallow = true;
                            }
                        }
                    }
                    ResolvedAction::Action(act) => {
                        let mut tr = sh.tracker.lock().unwrap();
                        if ev.is_down || tr.is_held(ev.trigger) {
                            pending_outs = tr.on_event(ev.trigger, ev.is_down, &act);
                            swallow = true;
                        }
                    }
                    ResolvedAction::SwallowUnmapped => {
                        if !ev.is_down {
                            if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                                pending_outs = outs;
                            }
                        }
                        swallow = true;
                    }
                }
            } else if !ev.is_down {
                if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                    pending_outs = outs;
                    swallow = true;
                }
            }
        } else if !ev.is_down {
            if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
                pending_outs = outs;
                swallow = true;
            }
        }
    } else if tracked_release {
        if let Some(outs) = release_held_mouse_trigger(sh, ev.trigger) {
            pending_outs = outs;
            swallow = true;
        }
    }

    if !pending_outs.is_empty() {
        send_outputs(sh, emit_dev_id.as_deref(), &pending_outs);
    }

    if sh.options.debug {
        sh.log(format!(
            "[{}] HOOK {} {} is_down={} matched={} swallowed={}",
            sh.ms(),
            sh.describe(hdevice),
            detail,
            ev.is_down,
            hdevice.is_some(),
            swallow
        ));
    }
    swallow
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let sh = shared();
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if kb.flags.0 & LLKHF_INJECTED != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let msg = wparam.0 as u32;
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let vk = kb.vkCode as u16;
    let hotkey_vk = sh.emergency_hotkey_vk.load(Ordering::Relaxed);

    // Emergency toggle, never remappable (0 ms return for all other keys)
    if vk == hotkey_vk {
        let held = |k: u16| GetAsyncKeyState(k as i32) as u16 & 0x8000 != 0;
        let combo = held(VK_CONTROL) && held(VK_MENU) && held(VK_SHIFT);
        let was_down = sh.pause_hotkey_down.load(Ordering::SeqCst);
        if combo || was_down {
            if is_down {
                if !sh.pause_hotkey_down.swap(true, Ordering::SeqCst) {
                    sh.toggle_pause("hotkey");
                }
            } else {
                sh.pause_hotkey_down.store(false, Ordering::SeqCst);
            }
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 || wparam.0 as u32 == WM_MOUSEMOVE {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let sh = shared();
    let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
    if ms.flags & LLMHF_INJECTED != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if let Some((mt, is_down)) = mouse_trigger_from_hook(wparam.0 as u32, ms.mouseData) {
        let ev = HookEvent {
            trigger: InputTrigger::Mouse(mt),
            is_down,
            timestamp: Instant::now(),
        };
        let detail = format!("mouse trigger={mt:?} flags=0x{:X}", ms.flags);
        if process(sh, ev, &detail) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

fn push_raw(sh: &Shared, hdevice: isize, trigger: InputTrigger, is_down: bool, detail: String) {
    let ev = RawEvent {
        hdevice,
        trigger,
        is_down,
        timestamp: Instant::now(),
    };
    sh.corr.lock().unwrap().push_raw(ev);
    sh.cv.notify_all();
    if sh.options.debug {
        sh.log(format!(
            "[{}] RAW  {} {} is_down={}",
            sh.ms(),
            sh.describe(Some(hdevice)),
            detail,
            is_down
        ));
    }
}

unsafe fn handle_wm_input(sh: &Shared, lparam: LPARAM) {
    let hdr = size_of::<RAWINPUTHEADER>() as u32;
    let handle = HRAWINPUT(lparam.0 as *mut c_void);
    let mut stack_buf = [0u64; 16];
    let mut size = std::mem::size_of_val(&stack_buf) as u32;
    let mut r = GetRawInputData(
        handle,
        RID_INPUT,
        Some(stack_buf.as_mut_ptr() as *mut c_void),
        &mut size,
        hdr,
    );
    let mut heap_buf: Vec<u64> = Vec::new();
    let buf_ptr = if r != u32::MAX {
        stack_buf.as_ptr() as *const u8
    } else {
        if GetLastError() != ERROR_INSUFFICIENT_BUFFER {
            return;
        }
        let mut needed = 0u32;
        if GetRawInputData(handle, RID_INPUT, None, &mut needed, hdr) == u32::MAX || needed == 0 {
            return;
        }
        heap_buf.resize(
            (needed as usize)
                .max(size_of::<RAWINPUT>())
                .div_ceil(size_of::<u64>()),
            0,
        );
        size = (heap_buf.len() * size_of::<u64>()) as u32;
        r = GetRawInputData(
            handle,
            RID_INPUT,
            Some(heap_buf.as_mut_ptr() as *mut c_void),
            &mut size,
            hdr,
        );
        if r == u32::MAX {
            return;
        }
        heap_buf.as_ptr() as *const u8
    };
    if (r as usize) < size_of::<RAWINPUTHEADER>() {
        return;
    }
    let ri = &*(buf_ptr as *const RAWINPUT);
    if ri.header.hDevice.0.is_null() {
        return;
    }
    let hdevice = ri.header.hDevice.0 as isize;
    if ri.header.dwType == RIM_TYPEKEYBOARD.0 {
        if (r as usize) < size_of::<RAWINPUTHEADER>() + size_of::<RAWKEYBOARD>() {
            return;
        }
        let k = ri.data.keyboard;
        if k.VKey == 0xFF
            || (k.MakeCode == 0 && k.VKey != VK_PAUSE && k.Flags & crate::input::RI_KEY_E1 == 0)
        {
            return;
        }
        if sh.options.debug {
            let kt = normalize_raw_key(k.MakeCode, k.Flags, k.VKey);
            sh.log(format!(
                "[{}] RAW  {} kb scancode=0x{:X} extended={} vk=0x{:X} flags=0x{:X} is_down={}",
                sh.ms(),
                sh.describe(Some(hdevice)),
                k.MakeCode,
                kt.extended,
                k.VKey,
                k.Flags,
                k.Flags & RI_KEY_BREAK == 0
            ));
        }
    } else if ri.header.dwType == RIM_TYPEMOUSE.0 {
        if (r as usize) < size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>() {
            return;
        }
        let m = ri.data.mouse.Anonymous.Anonymous;
        for (mt, is_down) in mouse_triggers_from_raw(m.usButtonFlags, m.usButtonData as i16) {
            let detail = format!("mouse trigger={mt:?} flags=0x{:X}", m.usButtonFlags);
            push_raw(sh, hdevice, InputTrigger::Mouse(mt), is_down, detail);
        }
    }
}

unsafe extern "system" fn raw_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_INPUT => {
            handle_wm_input(shared(), lparam);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_INPUT_DEVICE_CHANGE => {
            let sh = shared();
            let handle = HANDLE(lparam.0 as *mut c_void);
            match wparam.0 {
                GIDC_ARRIVAL => {
                    if let Some(info) = device_info_for(handle) {
                        sh.log(format!(
                            "[device] arrived hDevice=0x{:X} {}",
                            info.hdevice,
                            info.vid_pid_string()
                        ));
                        sh.registry.lock().unwrap().insert(info);
                    }
                }
                GIDC_REMOVAL => {
                    let removed = sh.registry.lock().unwrap().remove(handle.0 as isize);
                    if let Some(info) = removed {
                        sh.log(format!(
                            "[device] removed hDevice=0x{:X}",
                            handle.0 as isize
                        ));
                        if sh.live_config {
                            release_all_held(sh);
                        } else if let Some((vid, pid)) = &sh.options.remap {
                            if info
                                .vid_pid_string()
                                .eq_ignore_ascii_case(&format!("{vid}:{pid}"))
                            {
                                release_all_held(sh);
                            }
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DEVICECHANGE => {
            if wparam.0 == DBT_DEVNODES_CHANGED {
                let sh = shared();
                if !sh.stop.load(Ordering::SeqCst) {
                    sh.winusb_scan_pending.store(true, Ordering::SeqCst);
                    if sh
                        .winusb_scan_in_flight
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        let in_flight = Arc::clone(&sh.winusb_scan_in_flight);
                        thread::spawn(move || {
                            let mut guard = BusyFlagGuard::new(in_flight);
                            let s = shared();
                            loop {
                                while s.winusb_scan_pending.swap(false, Ordering::SeqCst) {
                                    if s.stop.load(Ordering::SeqCst) {
                                        return;
                                    }
                                    s.spawn_matching_winusb_readers();
                                }
                                s.winusb_scan_in_flight.store(false, Ordering::SeqCst);
                                if s.stop.load(Ordering::SeqCst)
                                    || !s.winusb_scan_pending.load(Ordering::SeqCst)
                                    || s.winusb_scan_in_flight
                                        .compare_exchange(
                                            false,
                                            true,
                                            Ordering::SeqCst,
                                            Ordering::SeqCst,
                                        )
                                        .is_err()
                                {
                                    guard.disarm();
                                    break;
                                }
                            }
                        });
                    }
                }
            }
            LRESULT(1)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn raw_input_thread(debug: bool, ready: mpsc::Sender<Result<u32, String>>) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let setup = || -> Result<HWND, String> {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = w!("ExirRawInput");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(raw_wndproc),
                hInstance: hinst.into(),
                lpszClassName: class,
                ..Default::default()
            };
            if RegisterClassW(&wc) == 0 {
                return Err("RegisterClassW failed".into());
            }
            // Hidden top-level window (no HWND_MESSAGE) so WM_DEVICECHANGE broadcasts arrive
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class,
                w!("EXIR"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let flags = RIDEV_INPUTSINK | RIDEV_DEVNOTIFY;
            let mouse_dev = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 2,
                dwFlags: flags,
                hwndTarget: hwnd,
            };
            if debug {
                let kb_dev = RAWINPUTDEVICE {
                    usUsagePage: 1,
                    usUsage: 6,
                    dwFlags: flags,
                    hwndTarget: hwnd,
                };
                RegisterRawInputDevices(&[kb_dev, mouse_dev], size_of::<RAWINPUTDEVICE>() as u32)
                    .map_err(|e| e.to_string())?;
            } else {
                RegisterRawInputDevices(&[mouse_dev], size_of::<RAWINPUTDEVICE>() as u32)
                    .map_err(|e| e.to_string())?;
            }
            Ok(hwnd)
        };
        match setup() {
            Ok(hwnd) => {
                let _ = ready.send(Ok(GetCurrentThreadId()));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            }
            Err(e) => {
                let _ = ready.send(Err(e));
            }
        }
    }
}

unsafe extern "system" fn ctrl_handler(_kind: u32) -> BOOL {
    let tid = shared().hook_thread.load(Ordering::SeqCst);
    if tid != 0 {
        let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
    }
    BOOL(1)
}

pub fn run(options: Config) -> Result<(), String> {
    let registry = enumerate_devices()?;
    let live_config = options.remap.is_none() && options.config_path.is_some();
    let config_path = options
        .config_path
        .clone()
        .unwrap_or_else(crate::config::config_path);
    let (loaded, mut config_load_error) = if live_config {
        match load_config(&config_path) {
            Ok(c) => (c, None),
            Err(e) => {
                let bak = backup_config_file(&config_path);
                let msg = match bak {
                    Some(bak_path) => format!(
                        "Failed to load config:\n{e}\n\nA backup was saved to:\n{}\n\nDefault settings are active.",
                        bak_path.display()
                    ),
                    None => format!(
                        "Failed to load config:\n{e}\n\nFailed to create a backup copy.\n\nDefault settings are active."
                    ),
                };
                eprintln!("[config] {msg}");
                (AppConfig::default(), Some(msg))
            }
        }
    } else {
        (AppConfig::default(), None)
    };

    let has_mouse = loaded
        .devices
        .values()
        .any(|d| d.kind == ConfigDeviceKind::Mouse);
    let has_pause_action = config_has_mouse_pause_action(&loaded);
    let emergency_vk = loaded.settings.emergency_hotkey_vk;
    let check_updates_on_startup = loaded.settings.check_updates;
    let enable_tray = options.enable_tray;
    let start_minimized = options.start_minimized;

    let (log_tx, log_rx) = mpsc::channel::<String>();
    let app_config = Arc::new(RwLock::new(loaded));
    let config_saver = if live_config {
        Some(ConfigSaver::spawn(
            Arc::clone(&app_config),
            config_path.clone(),
            Some(log_tx.clone()),
        ))
    } else {
        None
    };
    let config_saver_tx = config_saver.as_ref().map(ConfigSaver::trigger);
    let paused = Arc::new(AtomicBool::new(false));
    let stop = Arc::new(AtomicBool::new(false));
    let init = Shared {
        options,
        live_config,
        app_config,
        config_path,
        has_unsaved_changes: Arc::new(AtomicBool::new(false)),
        has_mouse_config: AtomicBool::new(has_mouse),
        has_mouse_pause_action: AtomicBool::new(has_pause_action),
        emergency_hotkey_vk: AtomicU16::new(emergency_vk),
        profile_generation: Arc::new(AtomicU64::new(0)),
        start: Instant::now(),
        registry: Mutex::new(registry),
        corr: Mutex::new(CorrelationBuffer::new(CORRELATION_TIMEOUT)),
        cv: Condvar::new(),
        tracker: Mutex::new(HeldKeyTracker::new()),
        paused,
        stop,
        pause_hotkey_down: AtomicBool::new(false),
        hook_thread: AtomicU32::new(0),
        log_tx: Mutex::new(Some(log_tx.clone())),
        config_saver: Mutex::new(config_saver),
        config_saver_tx,
        worker: Mutex::new(Some(WorkerHandle::spawn())),
        tray: Mutex::new(None),
        ui: Mutex::new(None),
        ui_bypass_lr_mouse: Arc::new(AtomicBool::new(false)),
        ui_capture_events: Arc::new(AtomicBool::new(false)),
        ui_visible: Arc::new(AtomicBool::new(enable_tray && !start_minimized)),
        popup_visible: Arc::new(AtomicBool::new(false)),
        update_busy: Arc::new(AtomicBool::new(false)),
        update_manual_requested: AtomicBool::new(false),
        update_prompt_open: AtomicBool::new(false),
        learn_target: Arc::new(RwLock::new(None)),
        detect_active: Arc::new(AtomicBool::new(false)),
        winusb_scan_in_flight: Arc::new(AtomicBool::new(false)),
        winusb_scan_pending: AtomicBool::new(false),
        active_winusb_paths: Arc::new(Mutex::new(HashSet::new())),
        connected_winusb_paths: Arc::new(RwLock::new(HashSet::new())),
        winusb_handles: Mutex::new(Vec::new()),
        detect_winusb_handles: Mutex::new(Vec::new()),
    };
    if SHARED.set(init).is_err() {
        return Err("hooks already running".into());
    }
    let sh = shared();

    // Force message queue creation before tray can post WM_QUIT
    unsafe {
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        sh.hook_thread.store(GetCurrentThreadId(), Ordering::SeqCst);
    }

    let log_handle = thread::spawn(move || {
        while let Ok(line) = log_rx.recv() {
            println!("{line}");
        }
    });

    if enable_tray {
        let snapshot_fn: SnapshotFn = Arc::new(|| shared().tray_snapshot());
        let event_fn: EventFn = Arc::new(|ev| shared().handle_tray_event(ev));
        match TrayHandle::spawn(snapshot_fn, event_fn, Arc::clone(&sh.popup_visible)) {
            Ok(tray) => {
                tray.update_tooltip(&sh.tooltip_text());
                if start_minimized {
                    if let Some(notice) = crate::config::take_fallback_notice() {
                        tray.show_balloon("Storage Location Notice", &notice);
                    }
                    if let Some(err) = config_load_error.take() {
                        tray.show_balloon("Config Load Error", &err);
                    }
                }
                if let Ok(mut guard) = sh.tray.lock() {
                    *guard = Some(tray);
                }
            }
            Err(e) => {
                sh.log(format!("[tray] failed to create tray icon: {e}"));
            }
        }
        if let Some(config_saver) = sh.config_saver_tx.clone() {
            let bridge = UiBridge {
                config: Arc::clone(&sh.app_config),
                config_path: sh.config_path.clone(),
                config_saver,
                has_unsaved_changes: Arc::clone(&sh.has_unsaved_changes),
                config_load_error,
                paused: Arc::clone(&sh.paused),
                ui_bypass_lr_mouse: Arc::clone(&sh.ui_bypass_lr_mouse),
                ui_capture_events: Arc::clone(&sh.ui_capture_events),
                ui_visible: Arc::clone(&sh.ui_visible),
                learn_target: Arc::clone(&sh.learn_target),
                on_revert_config: Arc::new(|| shared().reload_config()),
                on_config_applied: Arc::new(|| {
                    let s = shared();
                    if let Ok(cfg) = s.app_config.read() {
                        s.sync_config_flags(&cfg);
                    }
                    s.bump_profile_generation();
                    release_all_held(s);
                    s.spawn_matching_winusb_readers();
                    s.update_tray_tooltip();
                }),
                on_live_edit: Arc::new(|| {
                    let s = shared();
                    if let Ok(cfg) = s.app_config.read() {
                        s.sync_config_flags(&cfg);
                    }
                    s.bump_profile_generation();
                    release_all_held(s);
                    s.update_tray_tooltip();
                }),
                on_config_cleared: Arc::new(|| {
                    let s = shared();
                    if let Ok(cfg) = s.app_config.read() {
                        s.sync_config_flags(&cfg);
                    }
                    s.bump_profile_generation();
                    release_all_held(s);
                    s.update_tray_tooltip();
                    s.log("[config] cleared all app data".into());
                }),
                on_detect_changed: Arc::new(|active: bool| {
                    let s = shared();
                    s.detect_active.store(active, Ordering::SeqCst);
                    if active {
                        s.ui_capture_events.store(true, Ordering::SeqCst);
                        s.spawn_matching_winusb_readers();
                    } else {
                        // Join DetectOnly readers before LiveConfig tries to open the same device
                        let handles: Vec<_> =
                            s.detect_winusb_handles.lock().unwrap().drain(..).collect();
                        for h in handles {
                            let _ = h.join();
                        }
                    }
                }),
                on_check_updates: Arc::new(|| {
                    shared().spawn_update_check(true);
                }),
                on_start_update_install: Arc::new(|info| {
                    shared().spawn_update_install(info);
                }),
                on_update_prompt_done: Arc::new(|| {
                    shared().finish_update_prompt();
                }),
                on_request_exit: Arc::new(|| {
                    shared().request_exit();
                }),
                on_toggle_pause: Arc::new(|| {
                    shared().toggle_pause("ui");
                }),
            };
            match UiHandle::spawn(bridge, !start_minimized) {
                Ok(ui) => {
                    if let Ok(mut guard) = sh.ui.lock() {
                        *guard = Some(ui);
                    }
                }
                Err(e) => {
                    sh.log(format!("[ui] failed to create UI window: {e}"));
                }
            }
        }
        if check_updates_on_startup {
            sh.spawn_update_check(false);
        }
    }

    let (tx, rx) = mpsc::channel();
    let raw_debug = sh.options.debug;
    let raw_handle = thread::spawn(move || raw_input_thread(raw_debug, tx));
    let raw_tid = match rx.recv() {
        Ok(Ok(tid)) => tid,
        Ok(Err(e)) => {
            shutdown_services(sh);
            drop(log_tx);
            let _ = raw_handle.join();
            sh.shutdown_logger();
            let _ = log_handle.join();
            return Err(e);
        }
        Err(e) => {
            shutdown_services(sh);
            drop(log_tx);
            let _ = raw_handle.join();
            sh.shutdown_logger();
            let _ = log_handle.join();
            return Err(e.to_string());
        }
    };

    sh.spawn_matching_winusb_readers();
    drop(log_tx);

    let result = unsafe {
        let setup = (|| -> Result<(HHOOK, HHOOK), String> {
            SetConsoleCtrlHandler(Some(ctrl_handler), true).map_err(|e| e.to_string())?;
            let hinst = match GetModuleHandleW(None) {
                Ok(h) => h,
                Err(e) => {
                    let _ = SetConsoleCtrlHandler(Some(ctrl_handler), false);
                    return Err(e.to_string());
                }
            };
            let kb =
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(hinst.into()), 0)
                {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = SetConsoleCtrlHandler(Some(ctrl_handler), false);
                        return Err(e.to_string());
                    }
                };
            let ms = match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(hinst.into()), 0) {
                Ok(h) => h,
                Err(e) => {
                    let _ = UnhookWindowsHookEx(kb);
                    let _ = SetConsoleCtrlHandler(Some(ctrl_handler), false);
                    return Err(e.to_string());
                }
            };
            Ok((kb, ms))
        })();

        match setup {
            Ok((kb, ms)) => {
                println!(
                    "{APP_NAME}: hooks active. Ctrl+Alt+Shift+F12 toggles pause, Ctrl+C exits."
                );

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                sh.stop.store(true, Ordering::SeqCst);
                release_all_held(sh);
                let _ = UnhookWindowsHookEx(kb);
                let _ = UnhookWindowsHookEx(ms);
                let _ = SetConsoleCtrlHandler(Some(ctrl_handler), false);
                Ok(())
            }
            Err(e) => Err(e),
        }
    };

    sh.stop.store(true, Ordering::SeqCst);
    let detect_handles: Vec<_> = sh.detect_winusb_handles.lock().unwrap().drain(..).collect();
    for h in detect_handles {
        let _ = h.join();
    }
    let handles: Vec<_> = sh.winusb_handles.lock().unwrap().drain(..).collect();
    for h in handles {
        let _ = h.join();
    }
    shutdown_services(sh);
    unsafe {
        let _ = PostThreadMessageW(raw_tid, WM_QUIT, WPARAM(0), LPARAM(0));
    }
    let _ = raw_handle.join();
    sh.shutdown_logger();
    let _ = log_handle.join();
    result?;
    println!("{APP_NAME}: shut down cleanly.");
    Ok(())
}
