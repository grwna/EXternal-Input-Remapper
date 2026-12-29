use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Keyboard,
    Mouse,
}

impl DeviceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DeviceKind::Keyboard => "keyboard",
            DeviceKind::Mouse => "mouse",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    pub hdevice: isize,
    pub kind: DeviceKind,
    pub interface_path: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
}

impl DeviceInfo {
    pub fn vid_pid_string(&self) -> String {
        match (&self.vid, &self.pid) {
            (Some(v), Some(p)) => format!("{v}:{p}"),
            _ => "----:----".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    Exact,
    VidPidFallback,
}

// Extracts upper-cased VID and PID from an interface path
pub fn parse_vid_pid(interface_path: &str) -> (Option<String>, Option<String>) {
    (
        find_hex(interface_path, "VID_"),
        find_hex(interface_path, "PID_"),
    )
}

fn find_hex(path: &str, tag: &str) -> Option<String> {
    let upper = path.to_ascii_uppercase();
    let start = upper.find(tag)? + tag.len();
    let hex: String = upper[start..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    if hex.is_empty() {
        None
    } else {
        Some(hex)
    }
}

// Parses "VID:PID" as typed on the command line
pub fn parse_vid_pid_arg(arg: &str) -> Option<(String, String)> {
    let (v, p) = arg.split_once(':')?;
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_hexdigit());
    if ok(v) && ok(p) {
        Some((v.to_ascii_uppercase(), p.to_ascii_uppercase()))
    } else {
        None
    }
}

#[derive(Debug, Default, Clone)]
pub struct DeviceRegistry {
    devices: HashMap<isize, DeviceInfo>,
}

impl DeviceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, info: DeviceInfo) {
        self.devices.insert(info.hdevice, info);
    }

    pub fn remove(&mut self, hdevice: isize) -> Option<DeviceInfo> {
        self.devices.remove(&hdevice)
    }

    pub fn get(&self, hdevice: isize) -> Option<&DeviceInfo> {
        self.devices.get(&hdevice)
    }

    pub fn len(&self) -> usize {
        self.devices.len()
    }

    pub fn is_empty(&self) -> bool {
        self.devices.is_empty()
    }

    // Devices sorted by kind then hdevice for stable output
    pub fn sorted(&self) -> Vec<&DeviceInfo> {
        let mut v: Vec<&DeviceInfo> = self.devices.values().collect();
        v.sort_by_key(|d| (d.kind as u8, d.hdevice));
        v
    }

    // Exact interface_path first, then VID+PID fallback
    pub fn find(
        &self,
        interface_path: &str,
        vid: Option<&str>,
        pid: Option<&str>,
    ) -> Option<(&DeviceInfo, MatchKind)> {
        if let Some(d) = self
            .devices
            .values()
            .find(|d| d.interface_path.eq_ignore_ascii_case(interface_path))
        {
            return Some((d, MatchKind::Exact));
        }
        let (vid, pid) = (vid?, pid?);
        self.devices
            .values()
            .find(|d| {
                d.vid
                    .as_deref()
                    .is_some_and(|v| v.eq_ignore_ascii_case(vid))
                    && d.pid
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(pid))
            })
            .map(|d| (d, MatchKind::VidPidFallback))
    }

    pub fn hdevice_matches(&self, hdevice: isize, vid: &str, pid: &str) -> bool {
        self.get(hdevice).is_some_and(|d| {
            d.vid
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case(vid))
                && d.pid
                    .as_deref()
                    .is_some_and(|p| p.eq_ignore_ascii_case(pid))
        })
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::UI::Input::{
        GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICEINFO,
        RIDI_DEVICENAME, RID_DEVICE_INFO, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    };

    pub fn device_info_for(handle: HANDLE) -> Option<DeviceInfo> {
        unsafe {
            let mut size = 0u32;
            GetRawInputDeviceInfoW(Some(handle), RIDI_DEVICENAME, None, &mut size);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u16; size as usize];
            let r = GetRawInputDeviceInfoW(
                Some(handle),
                RIDI_DEVICENAME,
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut size,
            );
            if r == u32::MAX {
                return None;
            }
            let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let interface_path = String::from_utf16_lossy(&buf[..end]);

            let mut info = RID_DEVICE_INFO {
                cbSize: size_of::<RID_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            let mut isize_ = info.cbSize;
            let r = GetRawInputDeviceInfoW(
                Some(handle),
                RIDI_DEVICEINFO,
                Some(&mut info as *mut _ as *mut c_void),
                &mut isize_,
            );
            if r == u32::MAX {
                return None;
            }
            let kind = if info.dwType == RIM_TYPEKEYBOARD {
                DeviceKind::Keyboard
            } else if info.dwType == RIM_TYPEMOUSE {
                DeviceKind::Mouse
            } else {
                return None;
            };
            let (vid, pid) = parse_vid_pid(&interface_path);
            Some(DeviceInfo {
                hdevice: handle.0 as isize,
                kind,
                interface_path,
                vid,
                pid,
            })
        }
    }

    pub fn enumerate_devices() -> Result<DeviceRegistry, String> {
        unsafe {
            let stride = size_of::<RAWINPUTDEVICELIST>() as u32;
            let mut count = 0u32;
            if GetRawInputDeviceList(None, &mut count, stride) == u32::MAX {
                return Err("GetRawInputDeviceList (count) failed".into());
            }
            let mut list = vec![RAWINPUTDEVICELIST::default(); count as usize];
            let n = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, stride);
            if n == u32::MAX {
                return Err("GetRawInputDeviceList failed".into());
            }
            let mut reg = DeviceRegistry::new();
            for d in list.iter().take(n as usize) {
                if let Some(info) = device_info_for(d.hDevice) {
                    reg.insert(info);
                }
            }
            Ok(reg)
        }
    }
}

#[cfg(windows)]
pub use win::{device_info_for, enumerate_devices};

#[cfg(test)]
mod tests {
    use super::*;

    const KB: &str =
        r"\\?\HID#VID_046d&PID_C31C#7&abc&0&0000#{884b96c3-56ef-11d1-bc8c-00a0c91405dd}";

    fn dev(h: isize, path: &str) -> DeviceInfo {
        let (vid, pid) = parse_vid_pid(path);
        DeviceInfo {
            hdevice: h,
            kind: DeviceKind::Keyboard,
            interface_path: path.into(),
            vid,
            pid,
        }
    }

    #[test]
    fn parses_vid_pid_case_insensitive() {
        assert_eq!(
            parse_vid_pid(KB),
            (Some("046D".into()), Some("C31C".into()))
        );
        assert_eq!(
            parse_vid_pid(r"\\?\hid#vid_1a2b&pid_00ff#x"),
            (Some("1A2B".into()), Some("00FF".into()))
        );
        assert_eq!(parse_vid_pid(r"\\?\ACPI#PNP0303#4"), (None, None));
        assert_eq!(parse_vid_pid("VID_&PID_"), (None, None));
    }

    #[test]
    fn parses_cli_arg() {
        assert_eq!(
            parse_vid_pid_arg("046d:c31c"),
            Some(("046D".into(), "C31C".into()))
        );
        assert_eq!(parse_vid_pid_arg("zz:1"), None);
        assert_eq!(parse_vid_pid_arg("046d"), None);
    }

    #[test]
    fn registry_exact_then_fallback() {
        let mut r = DeviceRegistry::new();
        r.insert(dev(1, KB));
        let (d, k) = r.find(KB, None, None).unwrap();
        assert_eq!((d.hdevice, k), (1, MatchKind::Exact));

        let other = r"\\?\HID#VID_046D&PID_C31C#9&zzz&0&0000#{x}";
        let (d, k) = r.find(other, Some("046d"), Some("c31c")).unwrap();
        assert_eq!((d.hdevice, k), (1, MatchKind::VidPidFallback));
        assert!(r.find(other, Some("0000"), Some("c31c")).is_none());
        assert!(r.find(other, None, None).is_none());
    }

    #[test]
    fn registry_hotplug_and_match() {
        let mut r = DeviceRegistry::new();
        r.insert(dev(1, KB));
        assert!(r.hdevice_matches(1, "046D", "c31c"));
        assert!(!r.hdevice_matches(2, "046D", "C31C"));
        assert!(r.remove(1).is_some());
        assert!(r.is_empty());
    }
}
