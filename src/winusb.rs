use crate::config::{
    resolve_and_update_device_id, AppConfig, ConfigDeviceKind, ConfigSaverTrigger, ResolvedAction,
};
use crate::device::parse_vid_pid;
use crate::hid::{hid_usage_name, hid_usage_to_key_trigger, hid_usage_to_vk, HidReportDiff};
use crate::input::{
    test_remap_action, Action, HeldKeyTracker, InputTrigger, Output, ProfileSwitchMode,
};
use std::collections::HashSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::Instant;
use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceInterfaceDetailW,
    SetupDiGetDeviceRegistryPropertyW, SetupDiOpenDevRegKey, DICS_FLAG_GLOBAL, DIGCF_ALLCLASSES,
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, DIREG_DEV, HDEVINFO, SETUP_DI_REGISTRY_PROPERTY,
    SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME, SPDRP_SERVICE, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Usb::{
    UsbdPipeTypeInterrupt, WinUsb_ControlTransfer, WinUsb_Free, WinUsb_Initialize,
    WinUsb_QueryInterfaceSettings, WinUsb_QueryPipe, WinUsb_ReadPipe, WinUsb_SetPipePolicy,
    GUID_DEVINTERFACE_USB_DEVICE, PIPE_TRANSFER_TIMEOUT, USB_INTERFACE_DESCRIPTOR,
    WINUSB_INTERFACE_HANDLE, WINUSB_PIPE_INFORMATION, WINUSB_SETUP_PACKET,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BAD_COMMAND, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE,
    ERROR_OPERATION_ABORTED, ERROR_SEM_TIMEOUT, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE, HANDLE,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegQueryValueExW, HKEY, KEY_READ, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE,
};

const HID_USAGE_NUMLOCK: u8 = 0x53;
const PIPE_TIMEOUT_MS: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WinUsbDeviceInfo {
    pub interface_path: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub description: String,
}

impl WinUsbDeviceInfo {
    pub fn vid_pid_string(&self) -> String {
        match (&self.vid, &self.pid) {
            (Some(v), Some(p)) => format!("{v}:{p}"),
            _ => "----:----".to_string(),
        }
    }

    pub fn matches_vid_pid(&self, vid: &str, pid: &str) -> bool {
        self.vid
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case(vid))
            && self
                .pid
                .as_deref()
                .is_some_and(|p| p.eq_ignore_ascii_case(pid))
    }
}

pub type OutputEmitter = Arc<dyn Fn(Option<&str>, &[Output]) + Send + Sync>;
pub type UiEventTap = Arc<dyn Fn(crate::ui::UiEvent) + Send + Sync>;

pub enum WinUsbMode {
    DebugOnly,
    TestRemap,
    DetectOnly {
        active: Arc<AtomicBool>,
        ui_tap: UiEventTap,
    },
    LiveConfig {
        config: Arc<RwLock<AppConfig>>,
        config_saver: ConfigSaverTrigger,
        has_unsaved_changes: Arc<AtomicBool>,
        profile_generation: Arc<AtomicU64>,
        learn_target: Arc<RwLock<Option<crate::ui::LearnTarget>>>,
        connected_paths: Arc<RwLock<HashSet<String>>>,
        ui_tap: Option<UiEventTap>,
    },
}

struct ActivePathGuard {
    active: Option<Arc<Mutex<HashSet<String>>>>,
    key: String,
}

impl Drop for ActivePathGuard {
    fn drop(&mut self) {
        if let Some(set) = &self.active {
            if let Ok(mut guard) = set.lock() {
                guard.remove(&self.key);
            }
        }
    }
}

fn decode_utf16_z(bytes: &[u8]) -> String {
    let words: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
    String::from_utf16_lossy(&words[..end])
}

fn decode_multi_sz(bytes: &[u8]) -> Vec<String> {
    let words: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < words.len() {
        let rel_end = words[start..]
            .iter()
            .position(|&w| w == 0)
            .unwrap_or(words.len() - start);
        if rel_end == 0 {
            break;
        }
        out.push(String::from_utf16_lossy(&words[start..start + rel_end]));
        start += rel_end + 1;
    }
    out
}

fn parse_guid(s: &str) -> Option<GUID> {
    let trimmed = s.trim().trim_start_matches('{').trim_end_matches('}');
    if !trimmed.is_ascii() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.len() != 5 {
        return None;
    }
    if parts[0].len() != 8
        || parts[1].len() != 4
        || parts[2].len() != 4
        || parts[3].len() != 4
        || parts[4].len() != 12
    {
        return None;
    }
    let data1 = u32::from_str_radix(parts[0], 16).ok()?;
    let data2 = u16::from_str_radix(parts[1], 16).ok()?;
    let data3 = u16::from_str_radix(parts[2], 16).ok()?;
    let mut data4 = [0u8; 8];
    data4[0] = u8::from_str_radix(&parts[3][0..2], 16).ok()?;
    data4[1] = u8::from_str_radix(&parts[3][2..4], 16).ok()?;
    for i in 0..6 {
        data4[2 + i] = u8::from_str_radix(&parts[4][i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GUID {
        data1,
        data2,
        data3,
        data4,
    })
}

unsafe fn get_registry_property_string(
    dev_info: HDEVINFO,
    dev_data: &SP_DEVINFO_DATA,
    prop: SETUP_DI_REGISTRY_PROPERTY,
) -> Option<String> {
    let mut required = 0u32;
    let _ = SetupDiGetDeviceRegistryPropertyW(
        dev_info,
        dev_data,
        prop,
        None,
        None,
        Some(&mut required),
    );
    if required == 0 {
        return None;
    }
    let mut buf = vec![0u8; required as usize];
    SetupDiGetDeviceRegistryPropertyW(
        dev_info,
        dev_data,
        prop,
        None,
        Some(&mut buf),
        Some(&mut required),
    )
    .ok()?;
    Some(decode_utf16_z(&buf))
}

unsafe fn get_device_instance_id(dev_info: HDEVINFO, dev_data: &SP_DEVINFO_DATA) -> Option<String> {
    let mut required = 0u32;
    let _ = SetupDiGetDeviceInstanceIdW(dev_info, dev_data, None, Some(&mut required));
    if required == 0 {
        return None;
    }
    let mut buf = vec![0u16; required as usize];
    SetupDiGetDeviceInstanceIdW(dev_info, dev_data, Some(&mut buf), Some(&mut required)).ok()?;
    let end = buf.iter().position(|&w| w == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

unsafe fn read_reg_guids(hkey: HKEY) -> Vec<GUID> {
    for name in [w!("DeviceInterfaceGUIDs"), w!("DeviceInterfaceGUID")] {
        let mut reg_type = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        if RegQueryValueExW(hkey, name, None, Some(&mut reg_type), None, Some(&mut size))
            != ERROR_SUCCESS
            || size == 0
        {
            continue;
        }
        let mut buf = vec![0u8; size as usize];
        if RegQueryValueExW(
            hkey,
            name,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        ) != ERROR_SUCCESS
        {
            continue;
        }
        let strings = if reg_type == REG_MULTI_SZ {
            decode_multi_sz(&buf[..size as usize])
        } else if reg_type == REG_SZ {
            vec![decode_utf16_z(&buf[..size as usize])]
        } else {
            Vec::new()
        };
        let guids: Vec<GUID> = strings.iter().filter_map(|s| parse_guid(s)).collect();
        if !guids.is_empty() {
            return guids;
        }
    }
    Vec::new()
}

unsafe fn resolve_interface_paths(guid: &GUID, target_instance_id: &str) -> Vec<String> {
    let Ok(iface_set) = SetupDiGetClassDevsW(
        Some(guid),
        None,
        None,
        DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
    ) else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut iface_data = SP_DEVICE_INTERFACE_DATA {
            cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
            ..Default::default()
        };
        if SetupDiEnumDeviceInterfaces(iface_set, None, guid, idx, &mut iface_data).is_err() {
            break;
        }
        idx += 1;

        let mut required = 0u32;
        let _ = SetupDiGetDeviceInterfaceDetailW(
            iface_set,
            &iface_data,
            None,
            0,
            Some(&mut required),
            None,
        );
        if required < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32 {
            continue;
        }
        let words = (required as usize).div_ceil(size_of::<u32>());
        let mut buf = vec![0u32; words];
        let detail_ptr = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;

        let mut dev_data = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if SetupDiGetDeviceInterfaceDetailW(
            iface_set,
            &iface_data,
            Some(detail_ptr),
            required,
            Some(&mut required),
            Some(&mut dev_data),
        )
        .is_err()
        {
            continue;
        }
        let inst_matches = get_device_instance_id(iface_set, &dev_data)
            .is_some_and(|id| id.eq_ignore_ascii_case(target_instance_id));
        if !inst_matches {
            continue;
        }
        let path_ptr = std::ptr::addr_of!((*detail_ptr).DevicePath) as *const u16;
        let byte_offset = (path_ptr as usize) - (detail_ptr as usize);
        let max_u16 = (required as usize).saturating_sub(byte_offset) / size_of::<u16>();
        let slice = std::slice::from_raw_parts(path_ptr, max_u16);
        let end = slice.iter().position(|&w| w == 0).unwrap_or(slice.len());
        let path = String::from_utf16_lossy(&slice[..end]);
        if !path.is_empty() {
            paths.push(path);
        }
    }
    let _ = SetupDiDestroyDeviceInfoList(iface_set);
    paths
}

pub fn enumerate_winusb_devices() -> Vec<WinUsbDeviceInfo> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    unsafe {
        let Ok(dev_info) = SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
        else {
            return results;
        };
        let mut idx = 0u32;
        loop {
            let mut dev_data = SP_DEVINFO_DATA {
                cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(dev_info, idx, &mut dev_data).is_err() {
                break;
            }
            idx += 1;

            let Some(service) = get_registry_property_string(dev_info, &dev_data, SPDRP_SERVICE)
            else {
                continue;
            };
            if !service.eq_ignore_ascii_case("WINUSB") {
                continue;
            }
            let Some(instance_id) = get_device_instance_id(dev_info, &dev_data) else {
                continue;
            };
            let description = get_registry_property_string(dev_info, &dev_data, SPDRP_FRIENDLYNAME)
                .filter(|s| !s.is_empty())
                .or_else(|| get_registry_property_string(dev_info, &dev_data, SPDRP_DEVICEDESC))
                .unwrap_or_else(|| "WinUSB Device".to_string());

            let Ok(hkey) = SetupDiOpenDevRegKey(
                dev_info,
                &dev_data,
                DICS_FLAG_GLOBAL.0,
                0,
                DIREG_DEV,
                KEY_READ.0,
            ) else {
                continue;
            };
            let mut guids = read_reg_guids(hkey);
            let _ = RegCloseKey(hkey);
            if guids.is_empty() {
                guids.push(GUID_DEVINTERFACE_USB_DEVICE);
            }

            let mut found_path = None;
            for guid in &guids {
                if let Some(path) = resolve_interface_paths(guid, &instance_id)
                    .into_iter()
                    .next()
                {
                    found_path = Some(path);
                    break;
                }
            }
            if found_path.is_none() && !guids.contains(&GUID_DEVINTERFACE_USB_DEVICE) {
                found_path = resolve_interface_paths(&GUID_DEVINTERFACE_USB_DEVICE, &instance_id)
                    .into_iter()
                    .next();
            }
            if let Some(interface_path) = found_path {
                let key = instance_id.to_ascii_lowercase();
                if seen.insert(key) {
                    let (vid, pid) = parse_vid_pid(&interface_path);
                    results.push(WinUsbDeviceInfo {
                        interface_path,
                        vid,
                        pid,
                        description: description.clone(),
                    });
                }
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(dev_info);
    }
    results
}

struct WinUsbSession {
    file: HANDLE,
    winusb: WINUSB_INTERFACE_HANDLE,
    pipe: WINUSB_PIPE_INFORMATION,
}

impl Drop for WinUsbSession {
    fn drop(&mut self) {
        unsafe {
            let _ = WinUsb_Free(self.winusb);
            let _ = CloseHandle(self.file);
        }
    }
}

fn open_winusb_session(
    info: &WinUsbDeviceInfo,
    vp: &str,
    log_tx: &mpsc::Sender<String>,
) -> Option<WinUsbSession> {
    let path_w = crate::win32::wide(&info.interface_path);
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path_w.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
            None,
        )
    };
    let handle = match handle {
        Ok(h) => h,
        Err(e) => {
            let _ = log_tx.send(format!("[winusb] open failed VID:PID={vp}: {e}"));
            return None;
        }
    };

    let mut winusb_handle = WINUSB_INTERFACE_HANDLE::default();
    if let Err(e) = unsafe { WinUsb_Initialize(handle, &mut winusb_handle) } {
        let _ = log_tx.send(format!("[winusb] init failed VID:PID={vp}: {e}"));
        unsafe {
            let _ = CloseHandle(handle);
        }
        return None;
    }

    let mut session = WinUsbSession {
        file: handle,
        winusb: winusb_handle,
        pipe: WINUSB_PIPE_INFORMATION::default(),
    };

    let mut iface_desc = USB_INTERFACE_DESCRIPTOR::default();
    if let Err(e) = unsafe { WinUsb_QueryInterfaceSettings(session.winusb, 0, &mut iface_desc) } {
        let _ = log_tx.send(format!("[winusb] query interface failed VID:PID={vp}: {e}"));
        return None;
    }

    if iface_desc.bInterfaceClass == 0x03
        && iface_desc.bInterfaceSubClass == 0x01
        && iface_desc.bInterfaceProtocol == 0x01
    {
        let setup = WINUSB_SETUP_PACKET {
            RequestType: 0x21,
            Request: 0x0B,
            Value: 0,
            Index: iface_desc.bInterfaceNumber as u16,
            Length: 0,
        };
        let mut transferred = 0u32;
        let _ = unsafe {
            WinUsb_ControlTransfer(session.winusb, setup, None, Some(&mut transferred), None)
        };
    }

    let mut interrupt_in: Option<WINUSB_PIPE_INFORMATION> = None;
    for ep in 0..iface_desc.bNumEndpoints {
        let mut pipe = WINUSB_PIPE_INFORMATION::default();
        if unsafe { WinUsb_QueryPipe(session.winusb, 0, ep, &mut pipe) }.is_ok()
            && pipe.PipeType == UsbdPipeTypeInterrupt
            && (pipe.PipeId & 0x80 != 0)
        {
            interrupt_in = Some(pipe);
            break;
        }
    }
    let Some(pipe) = interrupt_in else {
        let _ = log_tx.send(format!(
            "[winusb] no interrupt IN pipe found VID:PID={vp} path={}",
            info.interface_path
        ));
        return None;
    };

    let timeout = PIPE_TIMEOUT_MS;
    if let Err(e) = unsafe {
        WinUsb_SetPipePolicy(
            session.winusb,
            pipe.PipeId,
            PIPE_TRANSFER_TIMEOUT,
            size_of::<u32>() as u32,
            &timeout as *const u32 as *const c_void,
        )
    } {
        let _ = log_tx.send(format!(
            "[winusb] set pipe timeout failed VID:PID={vp}: {e}"
        ));
        return None;
    }

    session.pipe = pipe;
    Some(session)
}

fn release_passthrough(
    held_passthrough: &mut Vec<(u8, u16)>,
    device_id: Option<&str>,
    emit: &(dyn Fn(Option<&str>, &[Output]) + Send + Sync),
) {
    if !held_passthrough.is_empty() {
        let outs: Vec<Output> = held_passthrough
            .drain(..)
            .rev()
            .map(|(_, vk)| Output::KeyUp(vk))
            .collect();
        emit(device_id, &outs);
    }
}

fn handle_passthrough_press(
    usage: u8,
    held_passthrough: &mut Vec<(u8, u16)>,
    device_id: Option<&str>,
    emit: &(dyn Fn(Option<&str>, &[Output]) + Send + Sync),
) {
    if let Some(vk) = hid_usage_to_vk(usage) {
        if !held_passthrough.iter().any(|&(u, _)| u == usage) {
            held_passthrough.push((usage, vk));
        }
        emit(device_id, &[Output::KeyDown(vk)]);
    }
}

fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_winusb_reader(
    info: WinUsbDeviceInfo,
    start: Instant,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    debug: bool,
    mode: WinUsbMode,
    active_paths: Option<Arc<Mutex<HashSet<String>>>>,
    log_tx: mpsc::Sender<String>,
    emit: OutputEmitter,
) -> Option<std::thread::JoinHandle<()>> {
    let active_key = info.interface_path.to_ascii_lowercase();
    if let Some(set) = &active_paths {
        if let Ok(mut guard) = set.lock() {
            if !guard.insert(active_key.clone()) {
                return None;
            }
        }
    }
    let disconnect_key = active_key.clone();
    Some(std::thread::spawn(move || {
        let _guard = ActivePathGuard {
            active: active_paths,
            key: active_key,
        };
        let vp = info.vid_pid_string();
        let Some(session) = open_winusb_session(&info, &vp, &log_tx) else {
            return;
        };
        let pipe = session.pipe;

        let mode_label = match &mode {
            WinUsbMode::DebugOnly => "debug",
            WinUsbMode::TestRemap => "test-remap",
            WinUsbMode::DetectOnly { .. } => "detect",
            WinUsbMode::LiveConfig { .. } => "live",
        };
        let _ = log_tx.send(format!(
            "[winusb] listening VID:PID={vp} pipe=0x{:02X} max_pkt={} mode={mode_label} desc={}",
            pipe.PipeId, pipe.MaximumPacketSize, info.description
        ));

        let buf_len = if pipe.MaximumPacketSize > 0 {
            pipe.MaximumPacketSize as usize
        } else {
            8
        };
        let mut buf = vec![0u8; buf_len];
        let mut diff = HidReportDiff::new();
        let mut tracker = HeldKeyTracker::new();
        let mut held_passthrough: Vec<(u8, u16)> = Vec::new();
        let mut was_paused = false;
        let mut current_dev_id: Option<String> = None;
        let mut last_gen = match &mode {
            WinUsbMode::LiveConfig {
                profile_generation, ..
            } => profile_generation.load(Ordering::SeqCst),
            _ => 0,
        };
        let remap_enabled = matches!(mode, WinUsbMode::TestRemap | WinUsbMode::LiveConfig { .. });

        let resolve_live_id = |mode: &WinUsbMode| -> Option<String> {
            let WinUsbMode::LiveConfig {
                config,
                config_saver,
                has_unsaved_changes,
                connected_paths,
                ..
            } = mode
            else {
                return None;
            };
            let (id, updated) = resolve_and_update_device_id(
                config,
                ConfigDeviceKind::WinusbKeyboard,
                &info.interface_path,
                info.vid.as_deref(),
                info.pid.as_deref(),
                |p| {
                    connected_paths
                        .read()
                        .ok()
                        .is_some_and(|set| set.contains(&p.to_ascii_lowercase()))
                },
            )?;
            if updated {
                let _ = log_tx.send(format!(
                    "[winusb] updated interface_path for device={id} via VID:PID fallback"
                ));
                if !has_unsaved_changes.load(Ordering::SeqCst) {
                    config_saver.request_save();
                }
            }
            Some(id)
        };

        if let Some(id) = resolve_live_id(&mode) {
            current_dev_id = Some(id);
        }

        while !stop.load(Ordering::SeqCst) {
            if let WinUsbMode::DetectOnly { active, .. } = &mode {
                if !active.load(Ordering::SeqCst) {
                    break;
                }
            }
            if let WinUsbMode::LiveConfig {
                profile_generation, ..
            } = &mode
            {
                let gen = profile_generation.load(Ordering::SeqCst);
                if gen != last_gen {
                    last_gen = gen;
                    let outs = tracker.release_all();
                    emit(current_dev_id.as_deref(), &outs);
                    release_passthrough(
                        &mut held_passthrough,
                        current_dev_id.as_deref(),
                        emit.as_ref(),
                    );
                }
            }

            let mut transferred = 0u32;
            let res = unsafe {
                WinUsb_ReadPipe(
                    session.winusb,
                    pipe.PipeId,
                    Some(&mut buf),
                    Some(&mut transferred),
                    None,
                )
            };
            if let Err(e) = res {
                let code = WIN32_ERROR(crate::win32::win32_error_code(&e));
                if code == ERROR_SEM_TIMEOUT {
                    let is_paused = paused.load(Ordering::SeqCst);
                    if is_paused && !was_paused {
                        let outs = tracker.release_all();
                        emit(current_dev_id.as_deref(), &outs);
                        release_passthrough(
                            &mut held_passthrough,
                            current_dev_id.as_deref(),
                            emit.as_ref(),
                        );
                        was_paused = true;
                    } else if !is_paused {
                        was_paused = false;
                    }
                    continue;
                }
                if code == ERROR_GEN_FAILURE
                    || code == ERROR_DEVICE_NOT_CONNECTED
                    || code == ERROR_BAD_COMMAND
                    || code == ERROR_OPERATION_ABORTED
                {
                    if let WinUsbMode::LiveConfig {
                        connected_paths, ..
                    } = &mode
                    {
                        if let Ok(mut set) = connected_paths.write() {
                            set.remove(&disconnect_key);
                        }
                    }
                    let _ = log_tx.send(format!("[winusb] disconnected VID:PID={vp}"));
                } else {
                    let _ = log_tx.send(format!("[winusb] read error VID:PID={vp}: {e}"));
                }
                break;
            }
            if transferred == 0 {
                continue;
            }
            let is_paused = paused.load(Ordering::SeqCst);
            if is_paused && !was_paused {
                let outs = tracker.release_all();
                emit(current_dev_id.as_deref(), &outs);
                release_passthrough(
                    &mut held_passthrough,
                    current_dev_id.as_deref(),
                    emit.as_ref(),
                );
            }
            was_paused = is_paused;

            let report = &buf[..transferred as usize];
            if debug {
                let _ = log_tx.send(format!(
                    "[{}] WINUSB VID:PID={vp} raw=[{}]",
                    start.elapsed().as_millis(),
                    format_hex(report)
                ));
            }
            let (canon_numpad, aliases) = if let WinUsbMode::LiveConfig { config, .. } = &mode {
                current_dev_id = resolve_live_id(&mode);
                if let Some(id) = &current_dev_id {
                    config
                        .read()
                        .ok()
                        .and_then(|cfg| {
                            cfg.devices
                                .get(id)
                                .map(|d| (d.canonicalize_numpad, d.hid_aliases.clone()))
                        })
                        .unwrap_or((false, Vec::new()))
                } else {
                    (false, Vec::new())
                }
            } else {
                (false, Vec::new())
            };
            let events = diff.update_with_normalization(report, canon_numpad, &aliases);
            if events.is_empty() {
                continue;
            }

            for (usage, is_down) in events {
                let name = hid_usage_name(usage);
                let mut swallowed = false;
                let ui_tap_ref = match &mode {
                    WinUsbMode::DetectOnly { ui_tap, .. } => Some(ui_tap),
                    WinUsbMode::LiveConfig { ui_tap, .. } => ui_tap.as_ref(),
                    _ => None,
                };
                if let (Some(tap), Some(kt)) = (ui_tap_ref, hid_usage_to_key_trigger(usage)) {
                    tap(crate::ui::UiEvent::Input {
                        kind: ConfigDeviceKind::WinusbKeyboard,
                        interface_path: info.interface_path.clone(),
                        vid: info.vid.clone(),
                        pid: info.pid.clone(),
                        description: Some(info.description.clone()),
                        trigger: InputTrigger::Key(kt),
                        is_down,
                    });
                }
                let is_learn_target = match &mode {
                    WinUsbMode::LiveConfig { learn_target, .. } => {
                        learn_target.read().ok().is_some_and(|lt| {
                            lt.as_ref().is_some_and(|t| {
                                t.matches(
                                    ConfigDeviceKind::WinusbKeyboard,
                                    &info.interface_path,
                                    info.vid.as_deref(),
                                    info.pid.as_deref(),
                                )
                            })
                        })
                    }
                    _ => false,
                };
                let released_passthrough = if !is_down && remap_enabled {
                    if let Some(pos) = held_passthrough.iter().position(|&(u, _)| u == usage) {
                        let (_, vk) = held_passthrough.remove(pos);
                        emit(current_dev_id.as_deref(), &[Output::KeyUp(vk)]);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if !released_passthrough && is_learn_target {
                    if let Some(trig) = hid_usage_to_key_trigger(usage).map(InputTrigger::Key) {
                        if !is_down && tracker.is_held(trig) {
                            let outs = tracker.on_event(trig, false, &Action::NoChange);
                            emit(current_dev_id.as_deref(), &outs);
                        }
                    }
                    swallowed = true;
                } else if !released_passthrough {
                    match &mode {
                        WinUsbMode::DebugOnly | WinUsbMode::DetectOnly { .. } => {}
                        WinUsbMode::TestRemap => {
                            if usage == HID_USAGE_NUMLOCK && !is_paused {
                                swallowed = true;
                            } else {
                                let trigger =
                                    hid_usage_to_key_trigger(usage).map(InputTrigger::Key);
                                let action = if is_paused {
                                    None
                                } else {
                                    trigger.and_then(test_remap_action)
                                };
                                if let (Some(trig), Some(act)) = (trigger, action) {
                                    if is_down || tracker.is_held(trig) {
                                        let outs = tracker.on_event(trig, is_down, &act);
                                        emit(None, &outs);
                                        swallowed = true;
                                    }
                                } else if is_down {
                                    handle_passthrough_press(
                                        usage,
                                        &mut held_passthrough,
                                        None,
                                        emit.as_ref(),
                                    );
                                }
                            }
                        }
                        WinUsbMode::LiveConfig { config, .. } => {
                            let trigger = hid_usage_to_key_trigger(usage).map(InputTrigger::Key);
                            let resolved =
                                if let (Some(id), Some(trig)) = (&current_dev_id, trigger) {
                                    let raw_resolved = config
                                        .read()
                                        .map(|cfg| cfg.resolve_action(id, trig))
                                        .unwrap_or(ResolvedAction::PassThrough);
                                    if is_paused {
                                        match raw_resolved {
                                            ResolvedAction::Action(act) => {
                                                let pause_exempt = matches!(
                                                    &act,
                                                    Action::ProfileSwitch { mode, .. }
                                                        if matches!(
                                                            mode,
                                                            ProfileSwitchMode::TogglePause
                                                                | ProfileSwitchMode::TogglePopup
                                                        )
                                                );
                                                if pause_exempt {
                                                    ResolvedAction::Action(act)
                                                } else {
                                                    ResolvedAction::PassThrough
                                                }
                                            }
                                            _ => ResolvedAction::PassThrough,
                                        }
                                    } else {
                                        raw_resolved
                                    }
                                } else {
                                    ResolvedAction::PassThrough
                                };
                            let dev_id_ref = current_dev_id.as_deref();
                            match resolved {
                                ResolvedAction::Action(Action::NoChange) => {
                                    if current_dev_id.is_some()
                                        && usage == HID_USAGE_NUMLOCK
                                        && !is_paused
                                    {
                                        swallowed = true;
                                    } else if is_down {
                                        handle_passthrough_press(
                                            usage,
                                            &mut held_passthrough,
                                            dev_id_ref,
                                            emit.as_ref(),
                                        );
                                    }
                                }
                                ResolvedAction::Action(act) => {
                                    if let Some(trig) = trigger {
                                        if is_down || tracker.is_held(trig) {
                                            let outs = tracker.on_event(trig, is_down, &act);
                                            emit(dev_id_ref, &outs);
                                            swallowed = true;
                                        }
                                    }
                                }
                                ResolvedAction::SwallowUnmapped => {
                                    if let Some(trig) = trigger {
                                        if !is_down && tracker.is_held(trig) {
                                            let outs =
                                                tracker.on_event(trig, false, &Action::NoChange);
                                            emit(dev_id_ref, &outs);
                                        }
                                    }
                                    swallowed = true;
                                }
                                ResolvedAction::PassThrough => {
                                    if let Some(trig) = trigger {
                                        if !is_down && tracker.is_held(trig) {
                                            let outs =
                                                tracker.on_event(trig, false, &Action::NoChange);
                                            emit(dev_id_ref, &outs);
                                            swallowed = true;
                                        } else if current_dev_id.is_some()
                                            && usage == HID_USAGE_NUMLOCK
                                            && !is_paused
                                        {
                                            swallowed = true;
                                        } else if is_down {
                                            handle_passthrough_press(
                                                usage,
                                                &mut held_passthrough,
                                                dev_id_ref,
                                                emit.as_ref(),
                                            );
                                        }
                                    } else if current_dev_id.is_some()
                                        && usage == HID_USAGE_NUMLOCK
                                        && !is_paused
                                    {
                                        swallowed = true;
                                    } else if is_down {
                                        handle_passthrough_press(
                                            usage,
                                            &mut held_passthrough,
                                            dev_id_ref,
                                            emit.as_ref(),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
                if debug {
                    let _ = log_tx.send(format!(
                        "[{}] WINUSB VID:PID={vp} usage=0x{usage:02X} ({name}) is_down={is_down} swallowed={swallowed}",
                        start.elapsed().as_millis()
                    ));
                }
            }
        }

        let outs = tracker.release_all();
        emit(current_dev_id.as_deref(), &outs);
        release_passthrough(
            &mut held_passthrough,
            current_dev_id.as_deref(),
            emit.as_ref(),
        );
    }))
}
