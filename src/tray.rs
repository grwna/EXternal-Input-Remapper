use std::cell::RefCell;
use std::mem::size_of;
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::thread;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW, TrackPopupMenu, TranslateMessage,
    GWLP_USERDATA, IDI_APPLICATION, MF_BYCOMMAND, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, MSG, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK,
    WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

pub const TRAY_WINDOW_CLASS: &str = "InputRemapperTrayWindow";
pub const WM_APP_FOCUS_UI: u32 = WM_APP + 1;
const WM_APP_TRAY_CALLBACK: u32 = WM_APP + 2;
const WM_APP_QUIT_TRAY: u32 = WM_APP + 3;
const WM_APP_TRAY_CMD: u32 = WM_APP + 4;
const TRAY_ICON_ID: u32 = 1;

const ID_OPEN_UI: usize = 1000;
const ID_PAUSE_TOGGLE: usize = 1001;
const ID_RELOAD_CONFIG: usize = 1002;
const ID_RUN_AT_STARTUP: usize = 1003;
const ID_OPEN_CONFIG_FOLDER: usize = 1004;
const ID_EXIT: usize = 1005;
const ID_CHECK_UPDATES: usize = 1006;
const ID_PROFILE_BASE: usize = 2000;

#[derive(Debug, Clone)]
pub struct TrayDeviceItem {
    pub id: String,
    pub display_name: String,
    pub active_profile: String,
    pub profiles: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TraySnapshot {
    pub paused: bool,
    pub startup_enabled: bool,
    pub devices: Vec<TrayDeviceItem>,
}

#[derive(Debug, Clone)]
pub enum TrayEvent {
    TogglePause,
    SwitchProfile { device_id: String, profile: String },
    ReloadConfig,
    ToggleStartup,
    OpenConfigFolder,
    CheckUpdates,
    FocusUi,
    Exit,
}

pub type SnapshotFn = Arc<dyn Fn() -> TraySnapshot + Send + Sync>;
pub type EventFn = Arc<dyn Fn(TrayEvent) + Send + Sync>;

enum TrayCommand {
    UpdateTooltip(String),
    ShowBalloon { title: String, body: String },
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct TrayState {
    wm_taskbar_created: u32,
    tooltip: RefCell<String>,
    cmd_rx: mpsc::Receiver<TrayCommand>,
    snapshot_fn: SnapshotFn,
    event_fn: EventFn,
}

pub struct TrayHandle {
    hwnd: isize,
    cmd_tx: mpsc::Sender<TrayCommand>,
    join: Option<thread::JoinHandle<()>>,
}

impl TrayHandle {
    pub fn spawn(snapshot_fn: SnapshotFn, event_fn: EventFn) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<Result<isize, String>>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCommand>();
        let join = thread::spawn(move || tray_thread(tx, cmd_rx, snapshot_fn, event_fn));
        match rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                cmd_tx,
                join: Some(join),
            }),
            Ok(Err(e)) => {
                let _ = join.join();
                Err(e)
            }
            Err(e) => {
                let _ = join.join();
                Err(e.to_string())
            }
        }
    }

    pub fn update_tooltip(&self, text: &str) {
        if self
            .cmd_tx
            .send(TrayCommand::UpdateTooltip(text.to_string()))
            .is_ok()
        {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_TRAY_CMD,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn show_balloon(&self, title: &str, body: &str) {
        let cmd = TrayCommand::ShowBalloon {
            title: title.to_string(),
            body: body.to_string(),
        };
        if self.cmd_tx.send(cmd).is_ok() {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_TRAY_CMD,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    pub fn shutdown(mut self) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_APP_QUIT_TRAY,
                WPARAM(0),
                LPARAM(0),
            );
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

pub fn notify_existing_instance() -> bool {
    let class_w: Vec<u16> = TRAY_WINDOW_CLASS.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null()) {
            let _ = PostMessageW(Some(hwnd), WM_APP_FOCUS_UI, WPARAM(0), LPARAM(0));
            return true;
        }
    }
    false
}

pub fn open_folder(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let path_w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn copy_utf16_fixed<const N: usize>(dst: &mut [u16; N], text: &str) {
    dst.fill(0);
    for (slot, code) in dst.iter_mut().take(N - 1).zip(text.encode_utf16()) {
        *slot = code;
    }
}

fn base_nid(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    }
}

unsafe fn add_tray_icon(hwnd: HWND, tooltip: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY_CALLBACK;
    if let Ok(icon) = LoadIconW(None, IDI_APPLICATION) {
        nid.hIcon = icon;
    }
    copy_utf16_fixed(&mut nid.szTip, tooltip);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = base_nid(hwnd);
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn apply_tooltip(hwnd: HWND, text: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_TIP;
    copy_utf16_fixed(&mut nid.szTip, text);
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn apply_balloon(hwnd: HWND, title: &str, body: &str) {
    let mut nid = base_nid(hwnd);
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    copy_utf16_fixed(&mut nid.szInfoTitle, title);
    copy_utf16_fixed(&mut nid.szInfo, body);
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn show_context_menu(hwnd: HWND, state: &TrayState) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let snapshot = (state.snapshot_fn)();

    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_UI, w!("Open UI"));
    let _ = SetMenuDefaultItem(menu, ID_OPEN_UI as u32, 0);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

    let (pause_label, pause_flag) = if snapshot.paused {
        (w!("Resume Remapping"), MF_STRING | MF_CHECKED)
    } else {
        (w!("Pause Remapping"), MF_STRING | MF_UNCHECKED)
    };
    let _ = AppendMenuW(menu, pause_flag, ID_PAUSE_TOGGLE, pause_label);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

    let mut profile_map: Vec<(usize, String, String)> = Vec::new();
    let mut next_id = ID_PROFILE_BASE;

    for dev in &snapshot.devices {
        if let Ok(sub) = CreatePopupMenu() {
            if dev.profiles.is_empty() {
                let _ = AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, w!("(No profiles)"));
            } else {
                let first_id = next_id as u32;
                let mut active_id: Option<u32> = None;
                for profile in &dev.profiles {
                    let id = next_id;
                    next_id += 1;
                    let label = wide(profile);
                    let _ = AppendMenuW(sub, MF_STRING, id, PCWSTR(label.as_ptr()));
                    if profile == &dev.active_profile {
                        active_id = Some(id as u32);
                    }
                    profile_map.push((id, dev.id.clone(), profile.clone()));
                }
                let last_id = (next_id - 1) as u32;
                if let Some(check_id) = active_id {
                    let _ = CheckMenuRadioItem(sub, first_id, last_id, check_id, MF_BYCOMMAND.0);
                }
            }
            let title = wide(&dev.display_name);
            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(title.as_ptr()));
        }
    }
    if !snapshot.devices.is_empty() {
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    }

    let _ = AppendMenuW(menu, MF_STRING, ID_RELOAD_CONFIG, w!("Reload Config"));
    let startup_flag = if snapshot.startup_enabled {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING | MF_UNCHECKED
    };
    let _ = AppendMenuW(menu, startup_flag, ID_RUN_AT_STARTUP, w!("Run at Startup"));
    let _ = AppendMenuW(
        menu,
        MF_STRING,
        ID_OPEN_CONFIG_FOLDER,
        w!("Open Config Folder"),
    );
    let _ = AppendMenuW(menu, MF_STRING, ID_CHECK_UPDATES, w!("Check for Updates"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w!("Exit"));

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        None,
        hwnd,
        None,
    );
    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);

    let chosen = cmd.0 as usize;
    if chosen == 0 {
        return;
    }
    match chosen {
        ID_OPEN_UI => (state.event_fn)(TrayEvent::FocusUi),
        ID_PAUSE_TOGGLE => (state.event_fn)(TrayEvent::TogglePause),
        ID_RELOAD_CONFIG => (state.event_fn)(TrayEvent::ReloadConfig),
        ID_RUN_AT_STARTUP => (state.event_fn)(TrayEvent::ToggleStartup),
        ID_OPEN_CONFIG_FOLDER => (state.event_fn)(TrayEvent::OpenConfigFolder),
        ID_CHECK_UPDATES => (state.event_fn)(TrayEvent::CheckUpdates),
        ID_EXIT => (state.event_fn)(TrayEvent::Exit),
        id if id >= ID_PROFILE_BASE => {
            if let Some((_, device_id, profile)) =
                profile_map.into_iter().find(|(k, _, _)| *k == id)
            {
                (state.event_fn)(TrayEvent::SwitchProfile { device_id, profile });
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
    if !ptr.is_null() {
        let state = &*ptr;
        if state.wm_taskbar_created != 0 && msg == state.wm_taskbar_created {
            let tip = state.tooltip.borrow().clone();
            add_tray_icon(hwnd, &tip);
            return LRESULT(0);
        }
        match msg {
            WM_APP_TRAY_CMD => {
                while let Ok(cmd) = state.cmd_rx.try_recv() {
                    match cmd {
                        TrayCommand::UpdateTooltip(text) => {
                            *state.tooltip.borrow_mut() = text.clone();
                            apply_tooltip(hwnd, &text);
                        }
                        TrayCommand::ShowBalloon { title, body } => {
                            apply_balloon(hwnd, &title, &body);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_APP_TRAY_CALLBACK => {
                let mouse_msg = (lparam.0 & 0xFFFF) as u32;
                if mouse_msg == WM_RBUTTONUP || mouse_msg == WM_CONTEXTMENU {
                    show_context_menu(hwnd, state);
                } else if mouse_msg == WM_LBUTTONDBLCLK {
                    (state.event_fn)(TrayEvent::FocusUi);
                }
                return LRESULT(0);
            }
            WM_APP_FOCUS_UI => {
                (state.event_fn)(TrayEvent::FocusUi);
                return LRESULT(0);
            }
            WM_APP_QUIT_TRAY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn tray_thread(
    ready: mpsc::Sender<Result<isize, String>>,
    cmd_rx: mpsc::Receiver<TrayCommand>,
    snapshot_fn: SnapshotFn,
    event_fn: EventFn,
) {
    let _com = ComGuard::init_sta();
    unsafe {
        let hinst = match GetModuleHandleW(None) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        let class_w = wide(TRAY_WINDOW_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wndproc),
            hInstance: hinst.into(),
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            let _ = ready.send(Err("RegisterClassW failed for tray window".into()));
            return;
        }
        // Hidden top-level window (no HWND_MESSAGE) so WM_TASKBARCREATED broadcasts arrive
        let hwnd = match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_w.as_ptr()),
            w!("input-remapper"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(format!("CreateWindowExW failed for tray window: {e}")));
                return;
            }
        };

        let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let state = Box::new(TrayState {
            wm_taskbar_created,
            tooltip: RefCell::new("input-remapper".to_string()),
            cmd_rx,
            snapshot_fn,
            event_fn,
        });
        let state_ptr = Box::into_raw(state);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);

        add_tray_icon(hwnd, "input-remapper");
        let _ = ready.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(state_ptr));
    }
}
