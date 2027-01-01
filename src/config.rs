use crate::constants::{APP_NAME, VK_F12};
use crate::input::{Action, InputTrigger, ProfileSwitchMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);
static DATA_DIR_INFO: OnceLock<DataDirInfo> = OnceLock::new();
static FALLBACK_NOTIFIED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDirInfo {
    pub path: PathBuf,
    pub is_portable: bool,
    pub fallback_notice: Option<String>,
}

fn default_emergency_hotkey_vk() -> u16 {
    VK_F12
}

fn default_check_updates() -> bool {
    true
}

fn default_profile_name() -> String {
    "Default".to_string()
}

fn platform_appdata_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join(APP_NAME);
        }
        std::env::temp_dir().join(APP_NAME)
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg).join(APP_NAME);
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join(APP_NAME);
        }
        std::env::temp_dir().join(APP_NAME)
    }
}

pub(crate) fn probe_dir_writable(dir: &Path) -> bool {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe = dir.join(format!(
        ".{APP_NAME}-probe.{}.{seq}.tmp",
        std::process::id()
    ));
    match File::create(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn resolve_data_dir(exe_dir: Option<&Path>, fallback_dir: PathBuf) -> DataDirInfo {
    if let Some(dir) = exe_dir {
        if probe_dir_writable(dir) {
            return DataDirInfo {
                path: dir.to_path_buf(),
                is_portable: true,
                fallback_notice: None,
            };
        }
        let notice = format!(
            "Portable folder ({}) is not writable.\nUsing AppData folder instead:\n{}",
            dir.display(),
            fallback_dir.display()
        );
        return DataDirInfo {
            path: fallback_dir,
            is_portable: false,
            fallback_notice: Some(notice),
        };
    }
    let notice = format!(
        "Could not determine executable folder.\nUsing AppData folder instead:\n{}",
        fallback_dir.display()
    );
    DataDirInfo {
        path: fallback_dir,
        is_portable: false,
        fallback_notice: Some(notice),
    }
}

pub fn data_dir_info() -> &'static DataDirInfo {
    DATA_DIR_INFO.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf));
        resolve_data_dir(exe_dir.as_deref(), platform_appdata_dir())
    })
}

pub fn take_fallback_notice() -> Option<String> {
    let notice = data_dir_info().fallback_notice.as_ref()?;
    if FALLBACK_NOTIFIED.swap(true, Ordering::SeqCst) {
        None
    } else {
        Some(notice.clone())
    }
}

pub fn app_data_dir() -> PathBuf {
    data_dir_info().path.clone()
}

pub fn config_path() -> PathBuf {
    app_data_dir().join("config.toml")
}

pub fn assets_dir() -> PathBuf {
    app_data_dir().join("assets")
}

// Formats the system tray tooltip with one device per line
pub fn format_tray_tooltip(paused: bool, devices: &[(&str, &str)]) -> String {
    let header = if paused {
        format!("{APP_NAME} (paused)")
    } else {
        APP_NAME.to_string()
    };
    if devices.is_empty() {
        return header;
    }
    let lines: Vec<String> = devices
        .iter()
        .map(|(name, profile)| format!("{name}: {profile}"))
        .collect();
    format!("{header}\n{}", lines.join("\n"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub tray_notifications: bool,
    #[serde(default = "default_emergency_hotkey_vk")]
    pub emergency_hotkey_vk: u16,
    #[serde(default = "default_check_updates")]
    pub check_updates: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            tray_notifications: false,
            emergency_hotkey_vk: VK_F12,
            check_updates: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HidAlias {
    pub mod_mask: u8,
    pub usage: u8,
    pub to_usage: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigDeviceKind {
    WinusbKeyboard,
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ButtonConfig {
    pub id: String,
    pub trigger: InputTrigger,
    pub rect: RectF,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceConfig {
    pub display_name: String,
    pub kind: ConfigDeviceKind,
    pub interface_path: String,
    #[serde(default)]
    pub vid: Option<String>,
    #[serde(default)]
    pub pid: Option<String>,
    #[serde(default)]
    pub image_path: Option<String>,
    #[serde(default)]
    pub swallow_unmapped: bool,
    #[serde(default)]
    pub canonicalize_numpad: bool,
    #[serde(default)]
    pub hid_aliases: Vec<HidAlias>,
    #[serde(default = "default_profile_name")]
    pub active_profile: String,
    #[serde(default)]
    pub profile_order: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_profiles: Vec<String>,
    #[serde(default)]
    pub buttons: Vec<ButtonConfig>,
    #[serde(default)]
    pub profiles: BTreeMap<String, BTreeMap<String, Action>>,
}

impl DeviceConfig {
    // Returns unique profile names honoring profile_order, then remaining map keys
    pub fn ordered_profiles(&self) -> Vec<String> {
        let mut out = Vec::new();
        for name in &self.profile_order {
            if self.profiles.contains_key(name) && !out.contains(name) {
                out.push(name.clone());
            }
        }
        for name in self.profiles.keys() {
            if !out.contains(name) {
                out.push(name.clone());
            }
        }
        out
    }

    pub fn is_profile_hidden(&self, name: &str) -> bool {
        self.hidden_profiles.iter().any(|p| p == name)
    }

    // Toggles profile visibility and returns true when now hidden
    pub fn toggle_profile_hidden(&mut self, name: &str) -> bool {
        if self.is_profile_hidden(name) {
            self.hidden_profiles.retain(|p| p != name);
            false
        } else {
            self.hidden_profiles.push(name.to_string());
            true
        }
    }

    pub fn visible_profiles(&self) -> Vec<String> {
        self.ordered_profiles()
            .into_iter()
            .filter(|p| !self.is_profile_hidden(p))
            .collect()
    }

    // Keeps active profile visible in tray while it is hidden
    pub fn tray_visible_profiles(&self) -> Vec<String> {
        self.ordered_profiles()
            .into_iter()
            .filter(|p| !self.is_profile_hidden(p) || p == &self.active_profile)
            .collect()
    }

    // Sorts buttons A-Z by trigger label, or Z-A when already sorted A-Z
    // Returns Some(ascending) if the order changed
    pub fn toggle_sort_buttons_by_label<F>(&mut self, mut label_fn: F) -> Option<bool>
    where
        F: FnMut(&InputTrigger) -> String,
    {
        if self.buttons.len() < 2 {
            return None;
        }
        let mut keys: Vec<(usize, String, String)> = self
            .buttons
            .iter()
            .enumerate()
            .map(|(i, b)| (i, label_fn(&b.trigger).to_ascii_lowercase(), b.id.clone()))
            .collect();
        let ascending = !keys
            .windows(2)
            .all(|w| (&w[0].1, &w[0].2) <= (&w[1].1, &w[1].2));
        keys.sort_by(|a, b| {
            let ord = a.1.cmp(&b.1).then_with(|| a.2.cmp(&b.2));
            if ascending {
                ord
            } else {
                ord.reverse()
            }
        });
        let changed = keys
            .iter()
            .enumerate()
            .any(|(new_i, (old_i, _, _))| new_i != *old_i);
        if !changed {
            return None;
        }
        let old = std::mem::take(&mut self.buttons);
        self.buttons = keys.into_iter().map(|(i, _, _)| old[i].clone()).collect();
        Some(ascending)
    }

    // Moves a button up (delta < 0) or down (delta > 0) by one position
    pub fn move_button(&mut self, button_id: &str, delta: isize) -> bool {
        let Some(idx) = self.buttons.iter().position(|b| b.id == button_id) else {
            return false;
        };
        if delta < 0 && idx > 0 {
            self.buttons.swap(idx, idx - 1);
            true
        } else if delta > 0 && idx + 1 < self.buttons.len() {
            self.buttons.swap(idx, idx + 1);
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedAction {
    Action(Action),
    SwallowUnmapped,
    PassThrough,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub settings: AppSettings,
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceConfig>,
}

impl AppConfig {
    // Exact case-insensitive interface_path match first, then VID+PID fallback
    pub fn find_device_id(
        &self,
        kind: ConfigDeviceKind,
        interface_path: &str,
        vid: Option<&str>,
        pid: Option<&str>,
    ) -> Option<(String, bool)> {
        self.find_device_id_with_presence(kind, interface_path, vid, pid, |_| false)
    }

    // Skips VID+PID fallback when the configured interface_path is still connected
    pub fn find_device_id_with_presence<F>(
        &self,
        kind: ConfigDeviceKind,
        interface_path: &str,
        vid: Option<&str>,
        pid: Option<&str>,
        is_path_connected: F,
    ) -> Option<(String, bool)>
    where
        F: Fn(&str) -> bool,
    {
        if let Some((id, _)) = self
            .devices
            .iter()
            .find(|(_, d)| d.kind == kind && d.interface_path.eq_ignore_ascii_case(interface_path))
        {
            return Some((id.clone(), false));
        }
        let (vid, pid) = (vid?, pid?);
        self.devices
            .iter()
            .find(|(_, d)| {
                d.kind == kind
                    && d.vid
                        .as_deref()
                        .is_some_and(|v| v.eq_ignore_ascii_case(vid))
                    && d.pid
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(pid))
                    && !is_path_connected(&d.interface_path)
            })
            .map(|(id, _)| (id.clone(), true))
    }

    // Renames a profile and updates DirectProfile references targeting that device
    pub fn rename_profile(&mut self, device_id: &str, old_name: &str, new_name: &str) -> bool {
        if old_name == new_name {
            return false;
        }
        let renamed = if let Some(dev) = self.devices.get_mut(device_id) {
            if dev.profiles.contains_key(new_name) {
                return false;
            }
            if let Some(data) = dev.profiles.remove(old_name) {
                dev.profiles.insert(new_name.to_string(), data);
                for slot in &mut dev.profile_order {
                    if slot == old_name {
                        *slot = new_name.to_string();
                    }
                }
                for hidden in &mut dev.hidden_profiles {
                    if hidden == old_name {
                        *hidden = new_name.to_string();
                    }
                }
                if dev.active_profile == old_name {
                    dev.active_profile = new_name.to_string();
                }
                true
            } else {
                false
            }
        } else {
            false
        };
        if !renamed {
            return false;
        }
        for (src_id, dev) in &mut self.devices {
            for profile in dev.profiles.values_mut() {
                for action in profile.values_mut() {
                    if let Action::ProfileSwitch {
                        mode: ProfileSwitchMode::DirectProfile { name },
                        target_device,
                        ..
                    } = action
                    {
                        let targets_dev = match target_device.as_deref() {
                            Some(td) => td == device_id,
                            None => src_id == device_id,
                        };
                        if targets_dev && name == old_name {
                            *name = new_name.to_string();
                        }
                    }
                }
            }
        }
        true
    }

    pub fn update_interface_path(&mut self, device_id: &str, new_path: &str) -> bool {
        let Some(dev) = self.devices.get_mut(device_id) else {
            return false;
        };
        if dev.interface_path == new_path {
            return false;
        }
        dev.interface_path = new_path.to_string();
        true
    }

    pub fn resolve_action(&self, device_id: &str, trigger: InputTrigger) -> ResolvedAction {
        let Some(dev) = self.devices.get(device_id) else {
            return ResolvedAction::PassThrough;
        };
        if let Some(button) = dev.buttons.iter().find(|b| b.trigger == trigger) {
            if let Some(action) = dev
                .profiles
                .get(&dev.active_profile)
                .and_then(|profile| profile.get(&button.id))
            {
                return ResolvedAction::Action(action.clone());
            }
        }
        if dev.swallow_unmapped {
            ResolvedAction::SwallowUnmapped
        } else {
            ResolvedAction::PassThrough
        }
    }

    pub fn switch_profile(&mut self, device_id: &str, mode: &ProfileSwitchMode) -> Option<String> {
        let dev = self.devices.get_mut(device_id)?;
        match mode {
            ProfileSwitchMode::TogglePause | ProfileSwitchMode::TogglePopup => None,
            ProfileSwitchMode::DirectProfile { name } => {
                if dev.profiles.contains_key(name) {
                    dev.active_profile = name.clone();
                    Some(name.clone())
                } else {
                    None
                }
            }
            ProfileSwitchMode::NextProfile | ProfileSwitchMode::PrevProfile => {
                let order = dev.ordered_profiles();
                if order.is_empty() {
                    return None;
                }
                let len = order.len() as isize;
                let forward = matches!(mode, ProfileSwitchMode::NextProfile);
                let start = match order.iter().position(|p| p == &dev.active_profile) {
                    Some(i) => i as isize,
                    None if forward => -1,
                    None => len,
                };
                let step = if forward { 1 } else { -1 };
                for offset in 1..=len {
                    let idx = (start + step * offset).rem_euclid(len) as usize;
                    let candidate = &order[idx];
                    if !dev.is_profile_hidden(candidate) {
                        dev.active_profile = candidate.clone();
                        return Some(candidate.clone());
                    }
                }
                None
            }
        }
    }
}

pub fn resolve_and_update_device_id<F>(
    config: &RwLock<AppConfig>,
    kind: ConfigDeviceKind,
    interface_path: &str,
    vid: Option<&str>,
    pid: Option<&str>,
    is_path_connected: F,
) -> Option<(String, bool)>
where
    F: Fn(&str) -> bool,
{
    let (id, fallback_used) = {
        let cfg = config.read().ok()?;
        cfg.find_device_id_with_presence(kind, interface_path, vid, pid, &is_path_connected)?
    };
    if !fallback_used {
        return Some((id, false));
    }
    let mut cfg = config.write().ok()?;
    let (id, fallback_used) =
        cfg.find_device_id_with_presence(kind, interface_path, vid, pid, &is_path_connected)?;
    if !fallback_used {
        return Some((id, false));
    }
    let updated = cfg.update_interface_path(&id, interface_path);
    Some((id, updated))
}

pub fn load_config(path: &Path) -> Result<AppConfig, String> {
    if !path.exists() {
        return Ok(AppConfig::default());
    }
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read config {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("failed to parse config {}: {e}", path.display()))
}

// Copies an unreadable config file to a sibling .bak path on a best-effort basis
pub fn backup_config_file(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "config.toml".into());
    name.push(".bak");
    let bak = match path.parent() {
        Some(parent) => parent.join(name),
        None => PathBuf::from(name),
    };
    fs::copy(path, &bak).ok().map(|_| bak)
}

fn temp_sibling_path(path: &Path) -> PathBuf {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut name = path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "config.toml".into());
    name.push(format!(".{}.{}.tmp", std::process::id(), seq));
    match path.parent() {
        Some(parent) => parent.join(name),
        None => PathBuf::from(name),
    }
}

pub fn save_config_atomic(path: &Path, config: &AppConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create dir {}: {e}", parent.display()))?;
        }
    }
    let text =
        toml::to_string_pretty(config).map_err(|e| format!("failed to serialize config: {e}"))?;
    let tmp = temp_sibling_path(path);
    let write_res = (|| -> Result<(), String> {
        let mut file = File::create(&tmp)
            .map_err(|e| format!("failed to create temp file {}: {e}", tmp.display()))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("failed to write temp file {}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("failed to sync temp file {}: {e}", tmp.display()))?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    replace_file(&tmp, path).inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

struct SaveState {
    dirty: bool,
    stop: bool,
}

#[derive(Clone)]
pub struct ConfigSaverTrigger {
    state: Arc<(Mutex<SaveState>, Condvar)>,
}

impl ConfigSaverTrigger {
    pub fn request_save(&self) {
        let (lock, cv) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.dirty = true;
            cv.notify_one();
        }
    }
}

// Coalesces save requests and writes the latest AppConfig off-thread
pub struct ConfigSaver {
    trigger: ConfigSaverTrigger,
    join: Option<thread::JoinHandle<()>>,
}

impl ConfigSaver {
    pub fn spawn(
        config: Arc<RwLock<AppConfig>>,
        path: PathBuf,
        log_tx: Option<mpsc::Sender<String>>,
    ) -> Self {
        let state = Arc::new((
            Mutex::new(SaveState {
                dirty: false,
                stop: false,
            }),
            Condvar::new(),
        ));
        let worker_state = Arc::clone(&state);
        let join = thread::spawn(move || loop {
            let should_save = {
                let (lock, cv) = &*worker_state;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
                while !guard.dirty && !guard.stop {
                    guard = match cv.wait(guard) {
                        Ok(g) => g,
                        Err(e) => e.into_inner(),
                    };
                }
                if guard.dirty {
                    guard.dirty = false;
                    true
                } else {
                    false
                }
            };
            if !should_save {
                break;
            }
            let snapshot = config.read().ok().map(|c| c.clone());
            if let Some(cfg) = snapshot {
                if let Err(e) = save_config_atomic(&path, &cfg) {
                    if let Some(tx) = &log_tx {
                        let _ = tx.send(format!("[config] save failed: {e}"));
                    }
                }
            }
        });
        Self {
            trigger: ConfigSaverTrigger { state },
            join: Some(join),
        }
    }

    pub fn trigger(&self) -> ConfigSaverTrigger {
        self.trigger.clone()
    }

    pub fn shutdown(mut self) {
        self.signal_stop();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }

    fn signal_stop(&self) {
        let (lock, cv) = &*self.trigger.state;
        if let Ok(mut guard) = lock.lock() {
            guard.stop = true;
            cv.notify_one();
        }
    }
}

impl Drop for ConfigSaver {
    fn drop(&mut self) {
        self.signal_stop();
    }
}

#[cfg(windows)]
fn replace_file(tmp: &Path, dst: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let tmp_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        MoveFileExW(
            PCWSTR(tmp_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .map_err(|e| {
            format!(
                "MoveFileExW failed ({} -> {}): {e}",
                tmp.display(),
                dst.display()
            )
        })
    }
}

#[cfg(not(windows))]
fn replace_file(tmp: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(tmp, dst).map_err(|e| {
        format!(
            "rename failed ({} -> {}): {e}",
            tmp.display(),
            dst.display()
        )
    })
}

#[cfg(windows)]
mod startup {
    use super::APP_NAME;
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
        REG_SZ, REG_VALUE_TYPE,
    };

    const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    const VALUE_NAME: PCWSTR = w!("EXIR");

    pub fn is_startup_enabled() -> bool {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_READ, &mut hkey) != ERROR_SUCCESS
            {
                return false;
            }
            let mut reg_type = REG_VALUE_TYPE(0);
            let mut size = 0u32;
            let status = RegQueryValueExW(
                hkey,
                VALUE_NAME,
                None,
                Some(&mut reg_type),
                None,
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            status == ERROR_SUCCESS && reg_type == REG_SZ && size > 2
        }
    }

    pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
        unsafe {
            if enabled {
                let exe = std::env::current_exe()
                    .map_err(|e| format!("failed to locate {APP_NAME} executable: {e}"))?;
                let cmd = format!("\"{}\" --minimized", exe.display());
                let wide: Vec<u16> = cmd.encode_utf16().chain(Some(0)).collect();
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                let mut hkey = HKEY::default();
                let status = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    RUN_KEY,
                    None,
                    None,
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut hkey,
                    None,
                );
                if status != ERROR_SUCCESS {
                    return Err(format!("RegCreateKeyExW failed: {}", status.0));
                }
                let set_status = RegSetValueExW(hkey, VALUE_NAME, None, REG_SZ, Some(bytes));
                let _ = RegCloseKey(hkey);
                if set_status != ERROR_SUCCESS {
                    return Err(format!("RegSetValueExW failed: {}", set_status.0));
                }
                Ok(())
            } else {
                let mut hkey = HKEY::default();
                let status =
                    RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut hkey);
                if status == ERROR_FILE_NOT_FOUND {
                    return Ok(());
                }
                if status != ERROR_SUCCESS {
                    return Err(format!("RegOpenKeyExW failed: {}", status.0));
                }
                let del_status = RegDeleteValueW(hkey, VALUE_NAME);
                let _ = RegCloseKey(hkey);
                if del_status == ERROR_SUCCESS || del_status == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    Err(format!("RegDeleteValueW failed: {}", del_status.0))
                }
            }
        }
    }
}

#[cfg(windows)]
pub use startup::{is_startup_enabled, set_startup_enabled};

pub fn clear_app_data(dir: &Path) -> Result<(), String> {
    #[cfg(all(windows, not(test)))]
    {
        let _ = set_startup_enabled(false);
    }
    let cfg = dir.join("config.toml");
    if cfg.exists() {
        fs::remove_file(&cfg).map_err(|e| format!("failed to remove {}: {e}", cfg.display()))?;
    }
    let assets = dir.join("assets");
    if assets.exists() {
        fs::remove_dir_all(&assets)
            .map_err(|e| format!("failed to remove {}: {e}", assets.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{VK_CONTROL, VK_RETURN, VK_S, VK_SHIFT};
    use crate::input::{KeyTrigger, MouseTrigger};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("exir-test-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_config() -> AppConfig {
        let mut kb_default = BTreeMap::new();
        kb_default.insert(
            "btn_a".into(),
            Action::SingleKey {
                vk: VK_RETURN,
                label: None,
            },
        );
        kb_default.insert(
            "btn_b".into(),
            Action::ModifierChord {
                modifiers: vec![VK_CONTROL, VK_SHIFT],
                key: VK_S,
                label: None,
            },
        );
        kb_default.insert(
            "btn_c".into(),
            Action::ShellCommand {
                command: "notepad.exe".into(),
                args: Some("notes.txt".into()),
                working_dir: None,
                hide_window: true,
                label: None,
            },
        );

        let mut kb_gaming = BTreeMap::new();
        kb_gaming.insert(
            "btn_a".into(),
            Action::ProfileSwitch {
                mode: ProfileSwitchMode::NextProfile,
                target_device: None,
                label: None,
            },
        );
        kb_gaming.insert(
            "btn_b".into(),
            Action::ProfileSwitch {
                mode: ProfileSwitchMode::DirectProfile {
                    name: "Default".into(),
                },
                target_device: Some("mouse_1".into()),
                label: None,
            },
        );
        kb_gaming.insert("btn_c".into(), Action::NoChange);

        let mut kb_profiles = BTreeMap::new();
        kb_profiles.insert("Default".into(), kb_default);
        kb_profiles.insert("Gaming".into(), kb_gaming);
        kb_profiles.insert("Extra".into(), BTreeMap::new());

        let kb = DeviceConfig {
            display_name: "USB Numpad".into(),
            kind: ConfigDeviceKind::WinusbKeyboard,
            interface_path: r"\\?\usb#vid_046d&pid_c31c#port1".into(),
            vid: Some("046D".into()),
            pid: Some("C31C".into()),
            image_path: Some("assets/numpad.png".into()),
            swallow_unmapped: true,
            canonicalize_numpad: true,
            hid_aliases: vec![HidAlias {
                mod_mask: 0x08,
                usage: 0x4F,
                to_usage: 0x59,
            }],
            active_profile: "Default".into(),
            profile_order: vec!["Default".into(), "Gaming".into()],
            hidden_profiles: Vec::new(),
            buttons: vec![
                ButtonConfig {
                    id: "btn_a".into(),
                    trigger: InputTrigger::Key(KeyTrigger {
                        scancode: 0x1C,
                        extended: true,
                    }),
                    rect: RectF {
                        x: 0.1,
                        y: 0.2,
                        w: 0.3,
                        h: 0.4,
                    },
                },
                ButtonConfig {
                    id: "btn_b".into(),
                    trigger: InputTrigger::Key(KeyTrigger {
                        scancode: 0x52,
                        extended: false,
                    }),
                    rect: RectF {
                        x: 0.5,
                        y: 0.2,
                        w: 0.2,
                        h: 0.2,
                    },
                },
                ButtonConfig {
                    id: "btn_c".into(),
                    trigger: InputTrigger::Key(KeyTrigger {
                        scancode: 0x4F,
                        extended: false,
                    }),
                    rect: RectF {
                        x: 0.1,
                        y: 0.6,
                        w: 0.2,
                        h: 0.2,
                    },
                },
            ],
            profiles: kb_profiles,
        };

        let mut mouse_profiles = BTreeMap::new();
        let mut mouse_default = BTreeMap::new();
        mouse_default.insert(
            "side_1".into(),
            Action::ProfileSwitch {
                mode: ProfileSwitchMode::TogglePause,
                target_device: None,
                label: None,
            },
        );
        mouse_profiles.insert("Default".into(), mouse_default);

        let mouse = DeviceConfig {
            display_name: "Gaming Mouse".into(),
            kind: ConfigDeviceKind::Mouse,
            interface_path: r"\\?\hid#vid_1532&pid_0084#slot1".into(),
            vid: Some("1532".into()),
            pid: Some("0084".into()),
            image_path: None,
            swallow_unmapped: false,
            canonicalize_numpad: false,
            hid_aliases: Vec::new(),
            active_profile: "Default".into(),
            profile_order: vec!["Default".into()],
            hidden_profiles: Vec::new(),
            buttons: vec![ButtonConfig {
                id: "side_1".into(),
                trigger: InputTrigger::Mouse(MouseTrigger::XButton1),
                rect: RectF {
                    x: 0.0,
                    y: 0.0,
                    w: 0.5,
                    h: 0.5,
                },
            }],
            profiles: mouse_profiles,
        };

        let mut devices = BTreeMap::new();
        devices.insert("kb_1".into(), kb);
        devices.insert("mouse_1".into(), mouse);

        AppConfig {
            settings: AppSettings {
                tray_notifications: true,
                emergency_hotkey_vk: VK_F12,
                check_updates: false,
            },
            devices,
        }
    }

    #[test]
    fn toml_round_trip_and_atomic_replace() {
        let dir = temp_dir("roundtrip");
        let path = dir.join("config.toml");

        let empty = load_config(&path).unwrap();
        assert_eq!(empty, AppConfig::default());
        assert!(!empty.settings.tray_notifications);
        assert_eq!(empty.settings.emergency_hotkey_vk, VK_F12);
        assert!(empty.settings.check_updates);

        let cfg = sample_config();
        save_config_atomic(&path, &cfg).unwrap();
        let loaded = load_config(&path).unwrap();
        assert_eq!(loaded, cfg);
        assert!(loaded.devices["kb_1"].canonicalize_numpad);
        assert_eq!(
            loaded.devices["kb_1"].hid_aliases,
            vec![HidAlias {
                mod_mask: 0x08,
                usage: 0x4F,
                to_usage: 0x59,
            }]
        );
        assert!(!loaded.settings.check_updates);

        let mut updated = loaded.clone();
        updated.settings.tray_notifications = false;
        save_config_atomic(&path, &updated).unwrap();
        let reloaded = load_config(&path).unwrap();
        assert_eq!(reloaded, updated);
        let has_tmp = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!has_tmp);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_saver_flushes_latest_on_shutdown() {
        let dir = temp_dir("saver");
        let path = dir.join("config.toml");
        let cfg = Arc::new(RwLock::new(sample_config()));
        let saver = ConfigSaver::spawn(Arc::clone(&cfg), path.clone(), None);
        let trig = saver.trigger();

        cfg.write().unwrap().settings.tray_notifications = false;
        trig.request_save();
        cfg.write().unwrap().settings.emergency_hotkey_vk = 0x7A;
        trig.request_save();
        saver.shutdown();

        let loaded = load_config(&path).unwrap();
        assert!(!loaded.settings.tray_notifications);
        assert_eq!(loaded.settings.emergency_hotkey_vk, 0x7A);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn shell_command_hide_window_defaults_true() {
        let raw = r#"
[ShellCommand]
command = "cmd.exe"
"#;
        let action: Action = toml::from_str(raw).unwrap();
        assert_eq!(
            action,
            Action::ShellCommand {
                command: "cmd.exe".into(),
                args: None,
                working_dir: None,
                hide_window: true,
                label: None,
            }
        );
    }

    #[test]
    fn find_device_exact_then_vid_pid_fallback() {
        let mut cfg = sample_config();
        assert_eq!(
            cfg.find_device_id(
                ConfigDeviceKind::WinusbKeyboard,
                r"\\?\USB#VID_046D&PID_C31C#PORT1",
                Some("046D"),
                Some("C31C"),
            ),
            Some(("kb_1".into(), false))
        );
        assert_eq!(
            cfg.find_device_id(
                ConfigDeviceKind::Mouse,
                r"\\?\USB#VID_046D&PID_C31C#PORT1",
                Some("046D"),
                Some("C31C"),
            ),
            None
        );
        let moved = r"\\?\usb#vid_046d&pid_c31c#port2";
        assert_eq!(
            cfg.find_device_id(
                ConfigDeviceKind::WinusbKeyboard,
                moved,
                Some("046d"),
                Some("c31c"),
            ),
            Some(("kb_1".into(), true))
        );
        assert!(cfg.update_interface_path("kb_1", moved));
        assert_eq!(
            cfg.find_device_id(ConfigDeviceKind::WinusbKeyboard, moved, None, None),
            Some(("kb_1".into(), false))
        );
    }

    #[test]
    fn resolve_action_and_swallow_unmapped() {
        let cfg = sample_config();
        let mapped_kb = InputTrigger::Key(KeyTrigger {
            scancode: 0x1C,
            extended: true,
        });
        let unmapped_kb = InputTrigger::Key(KeyTrigger {
            scancode: 0x1E,
            extended: false,
        });
        let unmapped_mouse = InputTrigger::Mouse(MouseTrigger::Middle);

        assert_eq!(
            cfg.resolve_action("kb_1", mapped_kb),
            ResolvedAction::Action(Action::SingleKey {
                vk: VK_RETURN,
                label: None,
            })
        );
        assert_eq!(
            cfg.resolve_action("kb_1", unmapped_kb),
            ResolvedAction::SwallowUnmapped
        );
        assert_eq!(
            cfg.resolve_action("mouse_1", unmapped_mouse),
            ResolvedAction::PassThrough
        );
        assert_eq!(
            cfg.resolve_action("missing", mapped_kb),
            ResolvedAction::PassThrough
        );
    }

    #[test]
    fn profile_switching_cycles_and_direct() {
        let mut cfg = sample_config();
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Gaming".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Extra".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Default".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::PrevProfile),
            Some("Extra".into())
        );
        assert_eq!(
            cfg.switch_profile(
                "kb_1",
                &ProfileSwitchMode::DirectProfile {
                    name: "Gaming".into()
                },
            ),
            Some("Gaming".into())
        );
        assert_eq!(
            cfg.switch_profile(
                "kb_1",
                &ProfileSwitchMode::DirectProfile {
                    name: "Missing".into()
                },
            ),
            None
        );
        assert_eq!(cfg.devices["kb_1"].active_profile, "Gaming");
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::TogglePause),
            None
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::TogglePopup),
            None
        );
    }

    #[test]
    fn clear_app_data_removes_config_and_assets() {
        let dir = temp_dir("clear");
        let cfg_file = dir.join("config.toml");
        let assets = dir.join("assets");
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("pad.png"), b"png").unwrap();
        save_config_atomic(&cfg_file, &AppConfig::default()).unwrap();

        clear_app_data(&dir).unwrap();
        assert!(!cfg_file.exists());
        assert!(!assets.exists());

        clear_app_data(&dir).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_data_dir_prefers_writable_portable_and_falls_back_with_notice() {
        let writable = temp_dir("portable_ok");
        let fallback = temp_dir("portable_fb");
        let ok = resolve_data_dir(Some(&writable), fallback.clone());
        assert!(ok.is_portable);
        assert_eq!(ok.path, writable);
        assert!(ok.fallback_notice.is_none());

        let missing = writable.join("does_not_exist_dir");
        let fb = resolve_data_dir(Some(&missing), fallback.clone());
        assert!(!fb.is_portable);
        assert_eq!(fb.path, fallback);
        assert!(fb
            .fallback_notice
            .as_deref()
            .unwrap_or("")
            .contains("not writable"));

        let _ = fs::remove_dir_all(&writable);
        let _ = fs::remove_dir_all(&fallback);
    }

    #[test]
    fn find_device_blocks_vid_pid_fallback_when_configured_path_connected() {
        let cfg = sample_config();
        let configured = r"\\?\hid#vid_1532&pid_0084#slot1";
        let sibling = r"\\?\hid#vid_1532&pid_0084#slot2";
        assert_eq!(
            cfg.find_device_id_with_presence(
                ConfigDeviceKind::Mouse,
                sibling,
                Some("1532"),
                Some("0084"),
                |p| p.eq_ignore_ascii_case(configured),
            ),
            None
        );
        assert_eq!(
            cfg.find_device_id_with_presence(
                ConfigDeviceKind::Mouse,
                sibling,
                Some("1532"),
                Some("0084"),
                |_| false,
            ),
            Some(("mouse_1".into(), true))
        );
    }

    const KB_PATH_1: &str = r"\\?\usb#vid_046d&pid_c31c#port1";
    const KB_PATH_2: &str = r"\\?\usb#vid_046d&pid_c31c#port2";
    const KB_PATH_3: &str = r"\\?\usb#vid_046d&pid_c31c#port3";
    const KB_PATH_4: &str = r"\\?\usb#vid_046d&pid_c31c#port4";

    fn config_with_two_keyboards() -> AppConfig {
        let mut cfg = sample_config();
        let mut kb_2 = cfg.devices["kb_1"].clone();
        kb_2.display_name = "USB Numpad 2".into();
        kb_2.interface_path = KB_PATH_2.into();
        cfg.devices.insert("kb_2".into(), kb_2);
        cfg
    }

    fn is_connected(paths: &[&str], path: &str) -> bool {
        paths.iter().any(|p| p.eq_ignore_ascii_case(path))
    }

    #[test]
    fn resolve_unconfigured_sibling_blocked_while_kb_1_connected() {
        let config = RwLock::new(sample_config());
        let result = resolve_and_update_device_id(
            &config,
            ConfigDeviceKind::WinusbKeyboard,
            KB_PATH_2,
            Some("046D"),
            Some("C31C"),
            |p| is_connected(&[KB_PATH_1, KB_PATH_2], p),
        );
        assert_eq!(result, None);
        assert_eq!(
            config.read().unwrap().devices["kb_1"].interface_path,
            KB_PATH_1
        );
    }

    #[test]
    fn resolve_moved_kb_2_updates_only_kb_2() {
        let config = RwLock::new(config_with_two_keyboards());
        let result = resolve_and_update_device_id(
            &config,
            ConfigDeviceKind::WinusbKeyboard,
            KB_PATH_3,
            Some("046d"),
            Some("c31c"),
            |p| is_connected(&[KB_PATH_1, KB_PATH_3], p),
        );
        assert_eq!(result, Some(("kb_2".into(), true)));
        let cfg = config.read().unwrap();
        assert_eq!(cfg.devices["kb_1"].interface_path, KB_PATH_1);
        assert_eq!(cfg.devices["kb_2"].interface_path, KB_PATH_3);
    }

    #[test]
    fn resolve_deleted_kb_2_returns_none_while_kb_1_connected() {
        let mut cfg = config_with_two_keyboards();
        cfg.devices.remove("kb_2");
        let config = RwLock::new(cfg);
        let result = resolve_and_update_device_id(
            &config,
            ConfigDeviceKind::WinusbKeyboard,
            KB_PATH_2,
            Some("046D"),
            Some("C31C"),
            |p| is_connected(&[KB_PATH_1, KB_PATH_2], p),
        );
        assert_eq!(result, None);
        assert_eq!(
            config.read().unwrap().devices["kb_1"].interface_path,
            KB_PATH_1
        );
    }

    #[test]
    fn resolve_dual_port_move_claims_both_keyboards() {
        let config = RwLock::new(config_with_two_keyboards());
        let connected = |p: &str| is_connected(&[KB_PATH_3, KB_PATH_4], p);
        let first = resolve_and_update_device_id(
            &config,
            ConfigDeviceKind::WinusbKeyboard,
            KB_PATH_3,
            Some("046D"),
            Some("C31C"),
            connected,
        );
        assert_eq!(first, Some(("kb_1".into(), true)));
        let second = resolve_and_update_device_id(
            &config,
            ConfigDeviceKind::WinusbKeyboard,
            KB_PATH_4,
            Some("046D"),
            Some("C31C"),
            connected,
        );
        assert_eq!(second, Some(("kb_2".into(), true)));
        let cfg = config.read().unwrap();
        assert_eq!(cfg.devices["kb_1"].interface_path, KB_PATH_3);
        assert_eq!(cfg.devices["kb_2"].interface_path, KB_PATH_4);
    }

    #[test]
    fn rename_profile_updates_direct_profile_references() {
        let mut cfg = sample_config();
        cfg.devices
            .get_mut("mouse_1")
            .unwrap()
            .profiles
            .get_mut("Default")
            .unwrap()
            .insert(
                "side_2".into(),
                Action::ProfileSwitch {
                    mode: ProfileSwitchMode::DirectProfile {
                        name: "Default".into(),
                    },
                    target_device: None,
                    label: None,
                },
            );
        assert!(cfg.rename_profile("mouse_1", "Default", "Work"));
        assert_eq!(cfg.devices["mouse_1"].active_profile, "Work");
        assert_eq!(
            cfg.devices["kb_1"].profiles["Gaming"]["btn_b"],
            Action::ProfileSwitch {
                mode: ProfileSwitchMode::DirectProfile {
                    name: "Work".into(),
                },
                target_device: Some("mouse_1".into()),
                label: None,
            }
        );
        assert_eq!(
            cfg.devices["mouse_1"].profiles["Work"]["side_2"],
            Action::ProfileSwitch {
                mode: ProfileSwitchMode::DirectProfile {
                    name: "Work".into(),
                },
                target_device: None,
                label: None,
            }
        );
        assert!(cfg.devices["kb_1"].profiles.contains_key("Default"));
    }

    #[test]
    fn backup_config_file_copies_unreadable_toml() {
        let dir = temp_dir("backup");
        let path = dir.join("config.toml");
        fs::write(&path, "invalid = [toml").unwrap();
        let bak = backup_config_file(&path).unwrap();
        assert_eq!(bak, dir.join("config.toml.bak"));
        assert_eq!(fs::read_to_string(&bak).unwrap(), "invalid = [toml");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sort_and_move_buttons_preserve_ids_and_report_changes() {
        let mut cfg = sample_config();
        let dev = cfg.devices.get_mut("kb_1").unwrap();
        let rect = RectF {
            x: 0.0,
            y: 0.0,
            w: 0.1,
            h: 0.1,
        };
        dev.buttons = vec![
            ButtonConfig {
                id: "btn_1".into(),
                trigger: InputTrigger::Key(crate::input::KeyTrigger {
                    scancode: 0x47,
                    extended: false,
                }),
                rect,
            },
            ButtonConfig {
                id: "btn_2".into(),
                trigger: InputTrigger::Key(crate::input::KeyTrigger {
                    scancode: 0x0E,
                    extended: false,
                }),
                rect,
            },
            ButtonConfig {
                id: "btn_3".into(),
                trigger: InputTrigger::Key(crate::input::KeyTrigger {
                    scancode: 0x52,
                    extended: false,
                }),
                rect,
            },
        ];
        let label = |t: &InputTrigger| match t {
            InputTrigger::Key(k) if k.scancode == 0x47 => "KP_7".into(),
            InputTrigger::Key(k) if k.scancode == 0x0E => "Back".into(),
            _ => "KP_0".into(),
        };
        assert_eq!(dev.toggle_sort_buttons_by_label(label), Some(true));
        let ids: Vec<&str> = dev.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["btn_2", "btn_3", "btn_1"]);
        assert_eq!(dev.toggle_sort_buttons_by_label(label), Some(false));
        let ids: Vec<&str> = dev.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["btn_1", "btn_3", "btn_2"]);
        assert_eq!(dev.toggle_sort_buttons_by_label(label), Some(true));
        let ids: Vec<&str> = dev.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["btn_2", "btn_3", "btn_1"]);

        assert!(!dev.move_button("btn_2", -1));
        assert!(dev.move_button("btn_1", -1));
        let ids: Vec<&str> = dev.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["btn_2", "btn_1", "btn_3"]);
        assert!(dev.move_button("btn_2", 1));
        let ids: Vec<&str> = dev.buttons.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, vec!["btn_1", "btn_2", "btn_3"]);
        assert!(!dev.move_button("btn_3", 1));
        assert!(!dev.move_button("missing", 1));
    }

    #[test]
    fn hidden_profiles_skip_on_next_and_prev() {
        let mut cfg = sample_config();
        assert!(cfg
            .devices
            .get_mut("kb_1")
            .unwrap()
            .toggle_profile_hidden("Gaming"));
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Extra".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Default".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::PrevProfile),
            Some("Extra".into())
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::PrevProfile),
            Some("Default".into())
        );
    }

    #[test]
    fn hidden_profiles_starting_from_hidden_jumps_to_adjacent_visible() {
        let mut cfg = sample_config();
        {
            let dev = cfg.devices.get_mut("kb_1").unwrap();
            dev.active_profile = "Gaming".into();
            assert!(dev.toggle_profile_hidden("Gaming"));
        }
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            Some("Extra".into())
        );
        cfg.devices.get_mut("kb_1").unwrap().active_profile = "Gaming".into();
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::PrevProfile),
            Some("Default".into())
        );
    }

    #[test]
    fn hidden_profiles_all_hidden_is_noop() {
        let mut cfg = sample_config();
        {
            let dev = cfg.devices.get_mut("kb_1").unwrap();
            for profile in ["Default", "Gaming", "Extra"] {
                assert!(dev.toggle_profile_hidden(profile));
            }
        }
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::NextProfile),
            None
        );
        assert_eq!(
            cfg.switch_profile("kb_1", &ProfileSwitchMode::PrevProfile),
            None
        );
        assert_eq!(cfg.devices["kb_1"].active_profile, "Default");
    }

    #[test]
    fn hidden_profiles_direct_switch_still_works() {
        let mut cfg = sample_config();
        cfg.devices
            .get_mut("kb_1")
            .unwrap()
            .toggle_profile_hidden("Gaming");
        assert_eq!(
            cfg.switch_profile(
                "kb_1",
                &ProfileSwitchMode::DirectProfile {
                    name: "Gaming".into()
                },
            ),
            Some("Gaming".into())
        );
        assert_eq!(cfg.devices["kb_1"].active_profile, "Gaming");
        assert_eq!(
            cfg.switch_profile(
                "kb_1",
                &ProfileSwitchMode::DirectProfile {
                    name: "Extra".into()
                },
            ),
            Some("Extra".into())
        );
    }

    #[test]
    fn hidden_profiles_tray_visible_includes_active_hidden_only() {
        let mut cfg = sample_config();
        {
            let dev = cfg.devices.get_mut("kb_1").unwrap();
            assert!(dev.toggle_profile_hidden("Gaming"));
            assert!(dev.toggle_profile_hidden("Extra"));
            assert_eq!(dev.visible_profiles(), vec!["Default".to_string()]);
            assert_eq!(dev.tray_visible_profiles(), vec!["Default".to_string()]);
        }
        assert_eq!(
            cfg.switch_profile(
                "kb_1",
                &ProfileSwitchMode::DirectProfile {
                    name: "Gaming".into()
                },
            ),
            Some("Gaming".into())
        );
        let dev = &cfg.devices["kb_1"];
        assert_eq!(dev.visible_profiles(), vec!["Default".to_string()]);
        assert_eq!(
            dev.tray_visible_profiles(),
            vec!["Default".to_string(), "Gaming".to_string()]
        );
    }

    #[test]
    fn hidden_profiles_rename_and_serde_backcompat() {
        let mut cfg = sample_config();
        assert!(cfg
            .devices
            .get_mut("kb_1")
            .unwrap()
            .toggle_profile_hidden("Gaming"));
        assert!(cfg.rename_profile("kb_1", "Gaming", "Play"));
        let dev = &cfg.devices["kb_1"];
        assert_eq!(dev.hidden_profiles, vec!["Play".to_string()]);
        assert!(dev.is_profile_hidden("Play"));
        assert!(!dev.is_profile_hidden("Gaming"));
        assert_eq!(
            dev.visible_profiles(),
            vec!["Default".to_string(), "Extra".to_string()]
        );

        let with_hidden = toml::to_string_pretty(&cfg).unwrap();
        assert!(with_hidden.contains("hidden_profiles"));
        let round_tripped: AppConfig = toml::from_str(&with_hidden).unwrap();
        assert_eq!(round_tripped, cfg);

        let plain = sample_config();
        let plain_toml = toml::to_string_pretty(&plain).unwrap();
        assert!(!plain_toml.contains("hidden_profiles"));

        let legacy = r#"
[devices.kb]
display_name = "KB"
kind = "winusb_keyboard"
interface_path = "path"
active_profile = "Default"

[devices.kb.profiles.Default]
"#;
        let parsed: AppConfig = toml::from_str(legacy).unwrap();
        assert!(parsed.devices["kb"].hidden_profiles.is_empty());
        assert!(!parsed.devices["kb"].is_profile_hidden("Default"));
    }

    #[test]
    fn tray_tooltip_uses_newline_separated_device_lines() {
        assert_eq!(format_tray_tooltip(false, &[]), "EXIR");
        assert_eq!(format_tray_tooltip(true, &[]), "EXIR (paused)");
        assert_eq!(
            format_tray_tooltip(false, &[("Keyboard", "Default"), ("Mouse", "Gaming")]),
            "EXIR\nKeyboard: Default\nMouse: Gaming"
        );
        assert_eq!(
            format_tray_tooltip(true, &[("Keyboard", "Default")]),
            "EXIR (paused)\nKeyboard: Default"
        );
    }
}
