use crate::constants::APP_NAME;
use crate::win32::{load_app_icon, wide, ComGuard, IDI_APP_ICON, IDI_TRAY_ICON};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, GetDC, GetDeviceCaps, GetSysColor, GetSysColorBrush, RedrawWindow,
    ReleaseDC, SetBkColor, SetBkMode, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE,
    DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, HGDIOBJ,
    LOGPIXELSY, OUT_DEFAULT_PRECIS, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetFocus, VK_ESCAPE};
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetAncestor, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetParent, GetWindow, GetWindowLongPtrW, IsChild, IsDialogMessageW, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SendMessageW,
    SetForegroundWindow, SetMenuDefaultItem, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, SystemParametersInfoW, TrackPopupMenu, TranslateMessage, BN_CLICKED, BS_PUSHBUTTON,
    CBN_SELCHANGE, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CB_SHOWDROPDOWN,
    GA_ROOTOWNER, GWLP_USERDATA, GW_OWNER, HMENU, HWND_TOPMOST, IDC_ARROW, MF_BYCOMMAND,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WA_INACTIVE,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CANCELMODE, WM_CLOSE, WM_COMMAND,
    WM_CONTEXTMENU, WM_CTLCOLORSTATIC, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WM_SETFONT, WM_SETREDRAW, WNDCLASSW, WS_BORDER, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};

pub const TRAY_WINDOW_CLASS: &str = "ExirTrayWindow";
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

const POPUP_WINDOW_CLASS: &str = "ExirTrayPopup";
const POPUP_WIDTH: i32 = 340;
const POPUP_MARGIN: i32 = 8;
const POPUP_PADDING: i32 = 12;
const POPUP_HEADER_HEIGHT: i32 = 26;
const POPUP_ROW_HEIGHT: i32 = 50;
const POPUP_COMBO_HEIGHT: i32 = 180;
const POPUP_HIDE_GUARD_MS: u64 = 250;
const ID_POPUP_PAUSE: u16 = 10;
const ID_POPUP_OPEN: u16 = 11;
const ID_POPUP_COMBO_BASE: u16 = 100;
const SS_RIGHT: u32 = 0x0002;
const SS_NOPREFIX: u32 = 0x0080;
const SS_CENTERIMAGE: u32 = 0x0200;

#[derive(Debug, Clone)]
pub struct TrayDeviceItem {
    pub id: String,
    pub display_name: String,
    pub active_profile: String,
    pub profiles: Vec<String>,
    pub menu_profiles: Vec<String>,
    pub connected: bool,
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
    TogglePopup,
    RefreshPopup,
}

struct PopupCombo {
    ctrl_id: u16,
    hwnd: HWND,
    device_id: String,
    display_name: String,
    profiles: Vec<String>,
    connected: bool,
    connected_hwnd: HWND,
    active_profile: String,
}

struct PopupState {
    hwnd: HWND,
    hinst: HINSTANCE,
    body_font: HFONT,
    header_font: HFONT,
    controls: Vec<HWND>,
    combos: Vec<PopupCombo>,
    paused: bool,
    status_hwnd: HWND,
    pause_btn_hwnd: HWND,
    has_more: bool,
    visible_device_count: usize,
    total_device_count: usize,
    last_activation_hide: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PopupRowLayout {
    id: String,
    display_name: String,
    profiles: Vec<String>,
}

fn popup_visible_plan(device_count: usize, avail_list_h: i32) -> (usize, bool) {
    if device_count == 0 {
        return (0, false);
    }
    let max_rows = (avail_list_h / POPUP_ROW_HEIGHT).max(1) as usize;
    let visible_count = if device_count > max_rows {
        let with_more = ((avail_list_h - 22).max(POPUP_ROW_HEIGHT) / POPUP_ROW_HEIGHT) as usize;
        with_more.clamp(1, device_count)
    } else {
        device_count
    };
    (visible_count, device_count > visible_count)
}

fn popup_layout_matches(
    cached_rows: &[PopupRowLayout],
    cached_visible_count: usize,
    cached_total_count: usize,
    cached_has_more: bool,
    devices: &[TrayDeviceItem],
    visible_count: usize,
    has_more: bool,
) -> bool {
    if cached_visible_count != visible_count
        || cached_total_count != devices.len()
        || cached_has_more != has_more
        || cached_rows.len() != visible_count
        || devices.len() < visible_count
    {
        return false;
    }
    cached_rows
        .iter()
        .zip(devices.iter().take(visible_count))
        .all(|(row, dev)| {
            row.id == dev.id && row.display_name == dev.display_name && row.profiles == dev.profiles
        })
}

struct TrayState {
    wm_taskbar_created: u32,
    tooltip: RefCell<String>,
    cmd_rx: mpsc::Receiver<TrayCommand>,
    snapshot_fn: SnapshotFn,
    event_fn: EventFn,
    popup_visible: Arc<AtomicBool>,
    popup: RefCell<PopupState>,
}

pub struct TrayHandle {
    hwnd: isize,
    cmd_tx: mpsc::Sender<TrayCommand>,
    join: Option<thread::JoinHandle<()>>,
}

impl TrayHandle {
    pub fn spawn(
        snapshot_fn: SnapshotFn,
        event_fn: EventFn,
        popup_visible: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<Result<isize, String>>();
        let (cmd_tx, cmd_rx) = mpsc::channel::<TrayCommand>();
        let join =
            thread::spawn(move || tray_thread(tx, cmd_rx, snapshot_fn, event_fn, popup_visible));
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

    pub fn toggle_popup(&self) {
        if self.cmd_tx.send(TrayCommand::TogglePopup).is_ok() {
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

    pub fn refresh_popup(&self) {
        if self.cmd_tx.send(TrayCommand::RefreshPopup).is_ok() {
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
    nid.hIcon = load_app_icon(None, IDI_TRAY_ICON, true);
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

fn popup_hwnd(state: &TrayState) -> Option<HWND> {
    let popup = state.popup.try_borrow().ok()?;
    if popup.hwnd.0.is_null() {
        None
    } else {
        Some(popup.hwnd)
    }
}

fn popup_recently_activation_hidden(state: &TrayState) -> bool {
    state
        .popup
        .try_borrow()
        .ok()
        .and_then(|popup| popup.last_activation_hide)
        .is_some_and(|t| t.elapsed() < Duration::from_millis(POPUP_HIDE_GUARD_MS))
}

fn note_popup_activation_hide(state: &TrayState) {
    if let Ok(mut popup) = state.popup.try_borrow_mut() {
        popup.last_activation_hide = Some(Instant::now());
    }
}

unsafe fn create_popup_font(weight: i32, points: i32) -> HFONT {
    let hdc = GetDC(None);
    let dpi_y = if !hdc.is_invalid() {
        let d = GetDeviceCaps(Some(hdc), LOGPIXELSY);
        let _ = ReleaseDC(None, hdc);
        d.max(96)
    } else {
        96
    };
    let h = -((points * dpi_y) / 72);
    CreateFontW(
        h,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        w!("Segoe UI"),
    )
}

#[allow(clippy::too_many_arguments)]
unsafe fn make_popup_ctrl(
    hinst: HINSTANCE,
    parent: HWND,
    font: HFONT,
    class: &str,
    text: &str,
    style: WINDOW_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: u16,
) -> HWND {
    let class_w = wide(class);
    let text_w = wide(text);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        PCWSTR(class_w.as_ptr()),
        PCWSTR(text_w.as_ptr()),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        Some(parent),
        Some(HMENU(id as usize as *mut _)),
        Some(hinst),
        None,
    )
    .unwrap_or_default();
    if !hwnd.0.is_null() {
        let _ = SendMessageW(
            hwnd,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
    hwnd
}

unsafe fn popup_clear_controls(state: &TrayState) -> bool {
    let controls = match state.popup.try_borrow_mut() {
        Ok(mut popup) => {
            popup.combos.clear();
            popup.status_hwnd = HWND(std::ptr::null_mut());
            popup.pause_btn_hwnd = HWND(std::ptr::null_mut());
            popup.has_more = false;
            popup.visible_device_count = 0;
            popup.total_device_count = 0;
            std::mem::take(&mut popup.controls)
        }
        Err(_) => return false,
    };
    for child in controls {
        if !child.0.is_null() {
            let _ = DestroyWindow(child);
        }
    }
    true
}

unsafe fn popup_work_area() -> RECT {
    let mut work = RECT::default();
    let work_ok = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut work as *mut RECT as *mut c_void),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    )
    .is_ok();
    if !work_ok || work.right <= work.left || work.bottom <= work.top {
        work = RECT {
            left: 0,
            top: 0,
            right: 1024,
            bottom: 768,
        };
    }
    work
}

unsafe fn popup_avail_list_h() -> i32 {
    let work = popup_work_area();
    let max_h = (work.bottom - work.top - POPUP_MARGIN * 2).max(160);
    let y = 8 + POPUP_HEADER_HEIGHT + 10;
    let footer_reserve = 6 + 28 + POPUP_PADDING;
    (max_h - y - footer_reserve).max(POPUP_ROW_HEIGHT)
}

unsafe fn popup_rebuild(state: &TrayState) -> bool {
    let snapshot = (state.snapshot_fn)();
    popup_rebuild_with_snapshot(state, snapshot)
}

unsafe fn popup_rebuild_with_snapshot(state: &TrayState, snapshot: TraySnapshot) -> bool {
    let Some(popup_hwnd) = popup_hwnd(state) else {
        return false;
    };
    if !popup_clear_controls(state) {
        return false;
    }
    let (hinst, body_font, header_font) = match state.popup.try_borrow() {
        Ok(popup) => (popup.hinst, popup.body_font, popup.header_font),
        Err(_) => return false,
    };

    let work = popup_work_area();
    let max_w = (work.right - work.left - POPUP_MARGIN * 2).max(220);
    let width = POPUP_WIDTH.min(max_w);
    let max_h = (work.bottom - work.top - POPUP_MARGIN * 2).max(160);

    let mut controls: Vec<HWND> = Vec::new();
    let mut combos: Vec<PopupCombo> = Vec::new();
    let push = WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP;
    let pad = POPUP_PADDING;
    let inner_w = width - pad * 2;

    let header_y = 8;
    let title = make_popup_ctrl(
        hinst,
        popup_hwnd,
        header_font,
        "STATIC",
        APP_NAME,
        WINDOW_STYLE(SS_CENTERIMAGE | SS_NOPREFIX),
        pad,
        header_y,
        48,
        POPUP_HEADER_HEIGHT,
        0,
    );
    if !title.0.is_null() {
        controls.push(title);
    }
    let status_text = if snapshot.paused { "PAUSED" } else { "Active" };
    let status = make_popup_ctrl(
        hinst,
        popup_hwnd,
        body_font,
        "STATIC",
        status_text,
        WINDOW_STYLE(SS_CENTERIMAGE | SS_NOPREFIX),
        pad + 52,
        header_y,
        100,
        POPUP_HEADER_HEIGHT,
        0,
    );
    if !status.0.is_null() {
        controls.push(status);
    }
    let pause_label = if snapshot.paused { "Resume" } else { "Pause" };
    let pause_btn = make_popup_ctrl(
        hinst,
        popup_hwnd,
        body_font,
        "BUTTON",
        pause_label,
        push,
        width - pad - 72,
        header_y,
        72,
        POPUP_HEADER_HEIGHT,
        ID_POPUP_PAUSE,
    );
    if !pause_btn.0.is_null() {
        controls.push(pause_btn);
    }

    let mut y = header_y + POPUP_HEADER_HEIGHT + 10;
    let footer_reserve = 6 + 28 + pad;
    let avail_list_h = (max_h - y - footer_reserve).max(POPUP_ROW_HEIGHT);
    let (visible_count, has_more) = popup_visible_plan(snapshot.devices.len(), avail_list_h);
    if snapshot.devices.is_empty() {
        let empty = make_popup_ctrl(
            hinst,
            popup_hwnd,
            body_font,
            "STATIC",
            "No devices configured.",
            WINDOW_STYLE(SS_NOPREFIX),
            pad,
            y,
            inner_w,
            20,
            0,
        );
        if !empty.0.is_null() {
            controls.push(empty);
        }
        y += 28;
    } else {
        for (idx, dev) in snapshot.devices.iter().take(visible_count).enumerate() {
            let name = make_popup_ctrl(
                hinst,
                popup_hwnd,
                body_font,
                "STATIC",
                &dev.display_name,
                WINDOW_STYLE(SS_CENTERIMAGE | SS_NOPREFIX),
                pad,
                y,
                (inner_w - 110).max(60),
                18,
                0,
            );
            if !name.0.is_null() {
                controls.push(name);
            }
            let connected_text = if dev.connected {
                "Connected"
            } else {
                "Disconnected"
            };
            let connected = make_popup_ctrl(
                hinst,
                popup_hwnd,
                body_font,
                "STATIC",
                connected_text,
                WINDOW_STYLE(SS_RIGHT | SS_CENTERIMAGE | SS_NOPREFIX),
                pad + inner_w - 104,
                y,
                104,
                18,
                0,
            );
            if !connected.0.is_null() {
                controls.push(connected);
            }

            let ctrl_id = ID_POPUP_COMBO_BASE.wrapping_add(idx as u16);
            let combo = make_popup_ctrl(
                hinst,
                popup_hwnd,
                body_font,
                "COMBOBOX",
                "",
                WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
                pad,
                y + 20,
                inner_w,
                POPUP_COMBO_HEIGHT,
                ctrl_id,
            );
            if !combo.0.is_null() {
                for profile in &dev.profiles {
                    let profile_w = wide(profile);
                    let _ = SendMessageW(
                        combo,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(profile_w.as_ptr() as isize)),
                    );
                }
                if let Some(active_idx) = dev.profiles.iter().position(|p| p == &dev.active_profile)
                {
                    let _ = SendMessageW(
                        combo,
                        CB_SETCURSEL,
                        Some(WPARAM(active_idx)),
                        Some(LPARAM(0)),
                    );
                }
                combos.push(PopupCombo {
                    ctrl_id,
                    hwnd: combo,
                    device_id: dev.id.clone(),
                    display_name: dev.display_name.clone(),
                    profiles: dev.profiles.clone(),
                    connected: dev.connected,
                    connected_hwnd: connected,
                    active_profile: dev.active_profile.clone(),
                });
                controls.push(combo);
            }
            y += POPUP_ROW_HEIGHT;
        }
        let hidden = snapshot.devices.len().saturating_sub(visible_count);
        if has_more && hidden > 0 {
            let more_text = format!("+{hidden} more in Open Window");
            let more = make_popup_ctrl(
                hinst,
                popup_hwnd,
                body_font,
                "STATIC",
                &more_text,
                WINDOW_STYLE(SS_NOPREFIX),
                pad,
                y,
                inner_w,
                18,
                0,
            );
            if !more.0.is_null() {
                controls.push(more);
            }
            y += 22;
        }
    }

    let footer_y = y + 6;
    let open_btn = make_popup_ctrl(
        hinst,
        popup_hwnd,
        body_font,
        "BUTTON",
        "Open Window",
        push,
        width - pad - 104,
        footer_y,
        104,
        28,
        ID_POPUP_OPEN,
    );
    if !open_btn.0.is_null() {
        controls.push(open_btn);
    }
    let height = (footer_y + 28 + pad).min(max_h);
    let x = (work.right - POPUP_MARGIN - width).max(work.left);
    let pos_y = (work.bottom - POPUP_MARGIN - height).max(work.top);
    let _ = SetWindowPos(
        popup_hwnd,
        Some(HWND_TOPMOST),
        x,
        pos_y,
        width,
        height,
        SWP_NOACTIVATE,
    );

    match state.popup.try_borrow_mut() {
        Ok(mut popup) => {
            popup.controls = controls;
            popup.combos = combos;
            popup.paused = snapshot.paused;
            popup.status_hwnd = status;
            popup.pause_btn_hwnd = pause_btn;
            popup.has_more = has_more;
            popup.visible_device_count = visible_count;
            popup.total_device_count = snapshot.devices.len();
            true
        }
        Err(_) => {
            for child in controls {
                let _ = DestroyWindow(child);
            }
            false
        }
    }
}

unsafe fn popup_show(state: &TrayState) {
    if !popup_rebuild(state) {
        return;
    }
    let Some(hwnd) = popup_hwnd(state) else {
        return;
    };
    if let Ok(mut popup) = state.popup.try_borrow_mut() {
        popup.last_activation_hide = None;
    }
    state.popup_visible.store(true, Ordering::SeqCst);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(Some(hwnd));
}

unsafe fn popup_hide(state: &TrayState, activation_hide: bool) {
    let Some(hwnd) = popup_hwnd(state) else {
        return;
    };
    let was_visible = state.popup_visible.swap(false, Ordering::SeqCst);
    if activation_hide {
        note_popup_activation_hide(state);
    }
    if was_visible {
        let combo_hwnds: Vec<HWND> = state
            .popup
            .try_borrow()
            .ok()
            .map(|p| p.combos.iter().map(|c| c.hwnd).collect())
            .unwrap_or_default();
        for ch in combo_hwnds {
            if !ch.0.is_null() {
                let _ = SendMessageW(ch, CB_SHOWDROPDOWN, Some(WPARAM(0)), Some(LPARAM(0)));
            }
        }
        let _ = SendMessageW(hwnd, WM_CANCELMODE, Some(WPARAM(0)), Some(LPARAM(0)));
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

unsafe fn popup_toggle(state: &TrayState) {
    if state.popup_visible.load(Ordering::SeqCst) {
        popup_hide(state, false);
    } else {
        popup_show(state);
    }
}

unsafe fn popup_refresh_if_visible(state: &TrayState) {
    if !state.popup_visible.load(Ordering::SeqCst) {
        return;
    }
    let Some(pwnd) = popup_hwnd(state) else {
        return;
    };
    let snapshot = (state.snapshot_fn)();
    let avail_list_h = popup_avail_list_h();
    let (visible_count, has_more) = popup_visible_plan(snapshot.devices.len(), avail_list_h);

    let layout_matches = {
        let Ok(popup) = state.popup.try_borrow() else {
            return;
        };
        let cached: Vec<PopupRowLayout> = popup
            .combos
            .iter()
            .map(|combo| PopupRowLayout {
                id: combo.device_id.clone(),
                display_name: combo.display_name.clone(),
                profiles: combo.profiles.clone(),
            })
            .collect();
        popup_layout_matches(
            &cached,
            popup.visible_device_count,
            popup.total_device_count,
            popup.has_more,
            &snapshot.devices,
            visible_count,
            has_more,
        )
    };

    if layout_matches {
        let Ok(mut popup) = state.popup.try_borrow_mut() else {
            return;
        };
        if snapshot.paused != popup.paused {
            let status_text = if snapshot.paused {
                w!("PAUSED")
            } else {
                w!("Active")
            };
            let _ = SetWindowTextW(popup.status_hwnd, status_text);
            let pause_text = if snapshot.paused {
                w!("Resume")
            } else {
                w!("Pause")
            };
            let _ = SetWindowTextW(popup.pause_btn_hwnd, pause_text);
            popup.paused = snapshot.paused;
        }
        for (row, dev) in popup
            .combos
            .iter_mut()
            .zip(snapshot.devices.iter().take(visible_count))
        {
            if dev.connected != row.connected {
                let connected_text = if dev.connected {
                    w!("Connected")
                } else {
                    w!("Disconnected")
                };
                let _ = SetWindowTextW(row.connected_hwnd, connected_text);
                row.connected = dev.connected;
            }
            if dev.active_profile != row.active_profile {
                if let Some(idx) = row.profiles.iter().position(|p| p == &dev.active_profile) {
                    let _ =
                        SendMessageW(row.hwnd, CB_SETCURSEL, Some(WPARAM(idx)), Some(LPARAM(0)));
                }
                row.active_profile = dev.active_profile.clone();
            }
        }
        return;
    }

    let _ = SendMessageW(pwnd, WM_SETREDRAW, Some(WPARAM(0)), Some(LPARAM(0)));
    let _ = popup_rebuild_with_snapshot(state, snapshot);
    let _ = SendMessageW(pwnd, WM_SETREDRAW, Some(WPARAM(1)), Some(LPARAM(0)));
    let _ = RedrawWindow(
        Some(pwnd),
        None,
        None,
        RDW_ERASE | RDW_FRAME | RDW_INVALIDATE | RDW_ALLCHILDREN,
    );
    if GetForegroundWindow() == pwnd || GetActiveWindow() == pwnd {
        let _ = SetFocus(Some(pwnd));
    }
}

unsafe fn is_popup_related_window(popup: HWND, other: HWND) -> bool {
    if other.0.is_null() {
        return false;
    }
    if other == popup || IsChild(popup, other).as_bool() {
        return true;
    }
    let root = GetAncestor(other, GA_ROOTOWNER);
    if !root.0.is_null() && (root == popup || IsChild(popup, root).as_bool()) {
        return true;
    }
    let mut current = other;
    for _ in 0..8 {
        if current.0.is_null() {
            break;
        }
        if current == popup || IsChild(popup, current).as_bool() {
            return true;
        }
        let parent = GetParent(current).ok().filter(|h| !h.0.is_null());
        let owner = GetWindow(current, GW_OWNER).ok().filter(|h| !h.0.is_null());
        let next = match (owner, parent) {
            (Some(h), _) => h,
            (None, Some(h)) => h,
            (None, None) => break,
        };
        if next == current {
            break;
        }
        if next == popup || IsChild(popup, next).as_bool() {
            return true;
        }
        current = next;
    }
    false
}

unsafe extern "system" fn popup_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &*ptr;
    match msg {
        WM_ACTIVATE => {
            let event = (wparam.0 & 0xFFFF) as u32;
            if event == WA_INACTIVE && state.popup_visible.load(Ordering::SeqCst) {
                let next = HWND(lparam.0 as *mut _);
                if !is_popup_related_window(hwnd, next) {
                    popup_hide(state, true);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u16;
            if code == BN_CLICKED as u16 {
                match id {
                    ID_POPUP_PAUSE => (state.event_fn)(TrayEvent::TogglePause),
                    ID_POPUP_OPEN => {
                        popup_hide(state, false);
                        (state.event_fn)(TrayEvent::FocusUi);
                    }
                    _ => {}
                }
            } else if code == CBN_SELCHANGE as u16 {
                let combo_info = state.popup.try_borrow().ok().and_then(|popup| {
                    popup
                        .combos
                        .iter()
                        .find(|combo| combo.ctrl_id == id)
                        .map(|combo| (combo.hwnd, combo.device_id.clone(), combo.profiles.clone()))
                });
                if let Some((combo_hwnd, device_id, profiles)) = combo_info {
                    let selected =
                        SendMessageW(combo_hwnd, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0;
                    if selected >= 0 {
                        if let Some(profile) = profiles.get(selected as usize).cloned() {
                            (state.event_fn)(TrayEvent::SwitchProfile { device_id, profile });
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                popup_hide(state, false);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            popup_hide(state, false);
            LRESULT(0)
        }
        WM_DESTROY => {
            state.popup_visible.store(false, Ordering::SeqCst);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetBkColor(hdc, COLORREF(GetSysColor(COLOR_BTNFACE)));
            let brush = GetSysColorBrush(COLOR_BTNFACE);
            LRESULT(brush.0 as isize)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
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
            if dev.menu_profiles.is_empty() {
                let _ = AppendMenuW(sub, MF_STRING | MF_GRAYED, 0, w!("(All profiles hidden)"));
            } else {
                let first_id = next_id as u32;
                let mut active_id: Option<u32> = None;
                for profile in &dev.menu_profiles {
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
                        TrayCommand::TogglePopup => {
                            popup_toggle(state);
                        }
                        TrayCommand::RefreshPopup => {
                            popup_refresh_if_visible(state);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_APP_TRAY_CALLBACK => {
                let mouse_msg = (lparam.0 & 0xFFFF) as u32;
                match mouse_msg {
                    WM_LBUTTONUP => {
                        if !popup_recently_activation_hidden(state) {
                            popup_toggle(state);
                        }
                    }
                    WM_LBUTTONDBLCLK => {
                        popup_hide(state, false);
                        note_popup_activation_hide(state);
                        (state.event_fn)(TrayEvent::FocusUi);
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => {
                        popup_hide(state, false);
                        show_context_menu(hwnd, state);
                    }
                    _ => {}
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
    popup_visible: Arc<AtomicBool>,
) {
    let _com = ComGuard::init_sta();
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES | ICC_WIN95_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst: HINSTANCE = match GetModuleHandleW(None) {
            Ok(h) => h.into(),
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        let class_w = wide(TRAY_WINDOW_CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wndproc),
            hInstance: hinst,
            hIcon: load_app_icon(Some(hinst), IDI_APP_ICON, false),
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
            w!("EXIR"),
            WS_OVERLAPPEDWINDOW,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = ready.send(Err(format!("CreateWindowExW failed for tray window: {e}")));
                return;
            }
        };

        let popup_class_w = wide(POPUP_WINDOW_CLASS);
        let popup_wc = WNDCLASSW {
            lpfnWndProc: Some(popup_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: PCWSTR(popup_class_w.as_ptr()),
            ..Default::default()
        };
        if RegisterClassW(&popup_wc) == 0 {
            let _ = DestroyWindow(hwnd);
            let _ = ready.send(Err("RegisterClassW failed for tray popup window".into()));
            return;
        }

        let body_font = create_popup_font(FW_NORMAL.0 as i32, 9);
        let header_font = create_popup_font(FW_SEMIBOLD.0 as i32, 9);
        let popup_window = match CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            PCWSTR(popup_class_w.as_ptr()),
            w!("EXIR"),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            POPUP_WIDTH,
            120,
            None,
            None,
            Some(hinst),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                let _ = DeleteObject(HGDIOBJ(body_font.0));
                let _ = DeleteObject(HGDIOBJ(header_font.0));
                let _ = DestroyWindow(hwnd);
                let _ = ready.send(Err(format!(
                    "CreateWindowExW failed for tray popup window: {e}"
                )));
                return;
            }
        };

        let wm_taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        let state = Box::new(TrayState {
            wm_taskbar_created,
            tooltip: RefCell::new(APP_NAME.to_string()),
            cmd_rx,
            snapshot_fn,
            event_fn,
            popup_visible,
            popup: RefCell::new(PopupState {
                hwnd: popup_window,
                hinst,
                body_font,
                header_font,
                controls: Vec::new(),
                combos: Vec::new(),
                paused: false,
                status_hwnd: HWND(std::ptr::null_mut()),
                pause_btn_hwnd: HWND(std::ptr::null_mut()),
                has_more: false,
                visible_device_count: 0,
                total_device_count: 0,
                last_activation_hide: None,
            }),
        });
        let state_ptr = Box::into_raw(state);
        let state_ref: &TrayState = &*state_ptr;
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize);
        SetWindowLongPtrW(popup_window, GWLP_USERDATA, state_ptr as isize);

        add_tray_icon(hwnd, APP_NAME);
        let _ = ready.send(Ok(hwnd.0 as isize));

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.message == WM_KEYDOWN
                && msg.wParam.0 as u16 == VK_ESCAPE.0
                && state_ref.popup_visible.load(Ordering::SeqCst)
            {
                popup_hide(state_ref, false);
                continue;
            }
            if state_ref.popup_visible.load(Ordering::SeqCst) {
                if let Some(popup) = popup_hwnd(state_ref) {
                    if IsDialogMessageW(popup, &msg).as_bool() {
                        continue;
                    }
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        let (popup_window, body_font, header_font) = match state_ref.popup.try_borrow() {
            Ok(popup) => (popup.hwnd, popup.body_font, popup.header_font),
            Err(_) => (
                HWND(std::ptr::null_mut()),
                HFONT(std::ptr::null_mut()),
                HFONT(std::ptr::null_mut()),
            ),
        };
        state_ref.popup_visible.store(false, Ordering::SeqCst);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let _ = DestroyWindow(hwnd);
        if !popup_window.0.is_null() {
            SetWindowLongPtrW(popup_window, GWLP_USERDATA, 0);
            let _ = DestroyWindow(popup_window);
        }
        if !body_font.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(body_font.0));
        }
        if !header_font.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(header_font.0));
        }
        drop(Box::from_raw(state_ptr));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, profiles: &[&str]) -> TrayDeviceItem {
        TrayDeviceItem {
            id: id.to_string(),
            display_name: name.to_string(),
            active_profile: profiles.first().copied().unwrap_or("Default").to_string(),
            profiles: profiles.iter().map(|p| p.to_string()).collect(),
            menu_profiles: profiles.iter().map(|p| p.to_string()).collect(),
            connected: false,
        }
    }

    fn row(dev: &TrayDeviceItem) -> PopupRowLayout {
        PopupRowLayout {
            id: dev.id.clone(),
            display_name: dev.display_name.clone(),
            profiles: dev.profiles.clone(),
        }
    }

    #[test]
    fn layout_matches_identical_visible_slice() {
        let d1 = device("d1", "Keyboard", &["Default", "Gaming"]);
        let mut d2 = device("d2", "Mouse", &["Default", "Gaming"]);
        d2.connected = true;
        d2.active_profile = "Gaming".into();
        let devices = vec![d1.clone(), d2.clone(), device("d3", "Extra", &["Default"])];
        let rows = vec![row(&d1), row(&d2)];
        assert!(popup_layout_matches(&rows, 2, 3, true, &devices, 2, true));
    }

    #[test]
    fn layout_differs_on_row_fields_and_hidden_count() {
        let d1 = device("d1", "Keyboard", &["Default", "Gaming"]);
        let d2 = device("d2", "Mouse", &["Default"]);
        let devices = vec![d1.clone(), d2.clone()];
        let rows = vec![row(&d1), row(&d2)];
        assert!(!popup_layout_matches(&rows, 2, 2, false, &devices, 2, true));
        assert!(!popup_layout_matches(
            &rows, 1, 2, false, &devices, 2, false
        ));
        assert!(!popup_layout_matches(&rows, 2, 2, true, &devices, 2, false));

        // Adding a device beyond the viewport must trigger a rebuild so "+N more" updates
        let more_devices = vec![
            d1.clone(),
            d2.clone(),
            device("d3", "Extra1", &["Default"]),
            device("d4", "Extra2", &["Default"]),
        ];
        assert!(!popup_layout_matches(
            &rows,
            2,
            3,
            true,
            &more_devices,
            2,
            true
        ));

        let mut renamed = rows.clone();
        renamed[0].display_name = "Other".into();
        assert!(!popup_layout_matches(
            &renamed, 2, 2, false, &devices, 2, false
        ));

        let mut reordered = rows.clone();
        reordered.swap(0, 1);
        assert!(!popup_layout_matches(
            &reordered, 2, 2, false, &devices, 2, false
        ));

        let mut profiles_changed = rows.clone();
        profiles_changed[0].profiles = vec!["Default".into()];
        assert!(!popup_layout_matches(
            &profiles_changed,
            2,
            2,
            false,
            &devices,
            2,
            false
        ));

        assert!(!popup_layout_matches(
            &rows,
            2,
            2,
            false,
            &devices[..1],
            2,
            false
        ));
    }

    #[test]
    fn visible_plan_reserves_row_for_more_indicator() {
        assert_eq!(popup_visible_plan(0, 500), (0, false));
        assert_eq!(popup_visible_plan(3, 500), (3, false));
        assert_eq!(popup_visible_plan(3, POPUP_ROW_HEIGHT * 3), (3, false));
        assert_eq!(popup_visible_plan(4, POPUP_ROW_HEIGHT * 3), (2, true));
        assert_eq!(popup_visible_plan(10, POPUP_ROW_HEIGHT * 3), (2, true));
    }
}
