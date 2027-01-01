use crate::config::{
    app_data_dir, clear_app_data, is_startup_enabled, load_config, save_config_atomic,
    set_startup_enabled, AppConfig, ConfigDeviceKind,
};
use crate::device::{enumerate_devices, DeviceKind};
use crate::input::{InputTrigger, MouseTrigger};
use crate::ui::UiBridge;
use crate::win32::{load_app_icon, wide, IDI_APP_ICON};
use crate::winusb::enumerate_winusb_devices;
use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, GetSysColor, GetSysColorBrush, MonitorFromWindow, PtInRect, SetBkColor,
    SetBkMode, COLOR_BTNFACE, HDC, HFONT, MONITORINFO, MONITOR_DEFAULTTONEAREST, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW,
    IsWindow, LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON,
    CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, ES_AUTOHSCROLL, GWLP_USERDATA,
    IDC_ARROW, IDYES, LBN_DBLCLK, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MSG, SW_SHOW,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_CTLCOLORSTATIC, WM_NCDESTROY,
    WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const DLG_CLASS: &str = "ExirModalDialog";
pub const WM_APP_DETECT_EVENT: u32 = WM_APP + 20;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

pub const HOTKEY_CHOICES: &[(u16, &str)] = &[
    (0x70, "F1"),
    (0x71, "F2"),
    (0x72, "F3"),
    (0x73, "F4"),
    (0x74, "F5"),
    (0x75, "F6"),
    (0x76, "F7"),
    (0x77, "F8"),
    (0x78, "F9"),
    (0x79, "F10"),
    (0x7A, "F11"),
    (0x7B, "F12"),
    (0x13, "Pause"),
    (0x91, "ScrollLock"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
];

pub fn set_font(hwnd: HWND, font: HFONT) {
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
}

pub fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied.max(0) as usize])
    }
}

pub fn register_dialog_class(hinst: HINSTANCE) {
    let cls = wide(DLG_CLASS);
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(dlg_wndproc),
            hInstance: hinst,
            hIcon: load_app_icon(Some(hinst), IDI_APP_ICON, true),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            lpszClassName: PCWSTR(cls.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
}

struct ModalHandler {
    on_command: Box<dyn Fn(u16, u16) -> bool>,
    on_custom: Box<dyn Fn(u32) -> bool>,
    done: Rc<Cell<bool>>,
}

unsafe extern "system" fn dlg_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ModalHandler;
    if !ptr.is_null() {
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _owned = Rc::from_raw(ptr);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        Rc::increment_strong_count(ptr);
        let st = Rc::from_raw(ptr);
        match msg {
            WM_COMMAND => {
                let id = (wparam.0 & 0xFFFF) as u16;
                let code = ((wparam.0 >> 16) & 0xFFFF) as u16;
                if (st.on_command)(id, code) {
                    st.done.set(true);
                }
                return LRESULT(0);
            }
            WM_CLOSE => {
                st.done.set(true);
                return LRESULT(0);
            }
            WM_CTLCOLORSTATIC => {
                let hdc = HDC(wparam.0 as *mut _);
                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetBkColor(hdc, COLORREF(GetSysColor(COLOR_BTNFACE)));
                let br = GetSysColorBrush(COLOR_BTNFACE);
                return LRESULT(br.0 as isize);
            }
            m if m == WM_APP_DETECT_EVENT => {
                if (st.on_custom)(m) {
                    st.done.set(true);
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn center_over(owner: HWND, width: i32, height: i32) -> (i32, i32) {
    let mut rc = RECT::default();
    if GetWindowRect(owner, &mut rc).is_ok() {
        let cx = rc.left + ((rc.right - rc.left) - width) / 2;
        let cy = rc.top + ((rc.bottom - rc.top) - height) / 2;
        let hmon = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            let work = mi.rcWork;
            let max_x = (work.right - width).max(work.left);
            let max_y = (work.bottom - height).max(work.top);
            (cx.clamp(work.left, max_x), cy.clamp(work.top, max_y))
        } else {
            (cx, cy)
        }
    } else {
        (100, 100)
    }
}

unsafe fn create_modal_shell(
    hinst: HINSTANCE,
    owner: HWND,
    title: &str,
    width: i32,
    height: i32,
) -> Result<HWND, String> {
    let (x, y) = center_over(owner, width, height);
    let cls = wide(DLG_CLASS);
    let title_w = wide(title);
    CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        PCWSTR(cls.as_ptr()),
        PCWSTR(title_w.as_ptr()),
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        x,
        y,
        width,
        height,
        Some(owner),
        None,
        Some(hinst),
        None,
    )
    .map_err(|e| format!("failed to create modal dialog: {e}"))
}

#[allow(clippy::too_many_arguments)]
unsafe fn create_ctrl(
    hinst: HINSTANCE,
    parent: HWND,
    font: HFONT,
    class: &str,
    text: &str,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: u16,
) -> HWND {
    let cls_w = wide(class);
    let txt_w = wide(text);
    let hwnd = CreateWindowExW(
        ex_style,
        PCWSTR(cls_w.as_ptr()),
        PCWSTR(txt_w.as_ptr()),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        Some(parent),
        Some(windows::Win32::UI::WindowsAndMessaging::HMENU(
            id as usize as *mut _,
        )),
        Some(hinst),
        None,
    )
    .unwrap_or_default();
    set_font(hwnd, font);
    hwnd
}

unsafe fn run_modal_loop(
    dlg: HWND,
    owner: HWND,
    handler: ModalHandler,
    initial_focus: Option<HWND>,
) {
    let done = Rc::clone(&handler.done);
    let raw = Rc::into_raw(Rc::new(handler));
    SetWindowLongPtrW(dlg, GWLP_USERDATA, raw as isize);
    let _ = EnableWindow(owner, false);
    let _ = ShowWindow(dlg, SW_SHOW);
    let _ = SetForegroundWindow(dlg);
    if let Some(focus) = initial_focus {
        let _ = SetFocus(Some(focus));
    }

    let mut msg = MSG::default();
    while !done.get() {
        let ret = GetMessageW(&mut msg, None, 0, 0);
        if ret.0 == 0 {
            PostQuitMessage(msg.wParam.0 as i32);
            break;
        }
        if ret.0 < 0 {
            break;
        }
        if !IsDialogMessageW(dlg, &msg).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let owner_alive = IsWindow(Some(owner)).as_bool();
    if owner_alive {
        let _ = EnableWindow(owner, true);
    }
    if IsWindow(Some(dlg)).as_bool() {
        let _ = DestroyWindow(dlg);
    }
    if owner_alive {
        let _ = SetForegroundWindow(owner);
    }
}

pub fn prompt_text_dialog(
    hinst: HINSTANCE,
    owner: HWND,
    font: HFONT,
    title: &str,
    prompt: &str,
    initial: &str,
) -> Option<String> {
    unsafe {
        let dlg = create_modal_shell(hinst, owner, title, 380, 155).ok()?;
        let _lbl = create_ctrl(
            hinst,
            dlg,
            font,
            "STATIC",
            prompt,
            WINDOW_STYLE(0),
            WINDOW_EX_STYLE(0),
            14,
            14,
            336,
            20,
            0,
        );
        let edit = create_ctrl(
            hinst,
            dlg,
            font,
            "EDIT",
            initial,
            WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            WS_EX_CLIENTEDGE,
            14,
            38,
            336,
            24,
            100,
        );
        let _ok = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "OK",
            WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            184,
            78,
            78,
            26,
            1,
        );
        let _cancel = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Cancel",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            272,
            78,
            78,
            26,
            2,
        );
        let result: std::rc::Rc<std::cell::RefCell<Option<String>>> =
            std::rc::Rc::new(std::cell::RefCell::new(None));
        let res_cb = std::rc::Rc::clone(&result);
        let handler = ModalHandler {
            on_command: Box::new(move |id, code| {
                if code != BN_CLICKED as u16 {
                    return false;
                }
                match id {
                    1 => {
                        let txt = get_window_text(edit).trim().to_string();
                        if !txt.is_empty() {
                            *res_cb.borrow_mut() = Some(txt);
                            true
                        } else {
                            false
                        }
                    }
                    2 => true,
                    _ => false,
                }
            }),
            on_custom: Box::new(|_| false),
            done: Rc::new(Cell::new(false)),
        };
        run_modal_loop(dlg, owner, handler, Some(edit));
        let out = result.borrow().clone();
        out
    }
}

pub struct SettingsOutcome {
    pub saved: bool,
    pub cleared: bool,
    pub check_updates_requested: bool,
}

pub fn settings_dialog(
    hinst: HINSTANCE,
    owner: HWND,
    font: HFONT,
    bridge: &UiBridge,
) -> SettingsOutcome {
    let outcome = std::rc::Rc::new(std::cell::RefCell::new(SettingsOutcome {
        saved: false,
        cleared: false,
        check_updates_requested: false,
    }));
    unsafe {
        let Ok(dlg) = create_modal_shell(hinst, owner, "Settings", 440, 345) else {
            return SettingsOutcome {
                saved: false,
                cleared: false,
                check_updates_requested: false,
            };
        };
        let chk_startup = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Run at startup (--minimized)",
            WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            WINDOW_EX_STYLE(0),
            16,
            18,
            390,
            22,
            201,
        );
        let chk_notify = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Show tray balloon notifications on profile switch",
            WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            WINDOW_EX_STYLE(0),
            16,
            46,
            390,
            22,
            202,
        );
        let chk_updates = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Check for updates on startup",
            WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
            WINDOW_EX_STYLE(0),
            16,
            74,
            240,
            22,
            205,
        );
        let _btn_check_updates = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Check for Updates...",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            266,
            71,
            142,
            26,
            206,
        );
        let _hk_lbl = create_ctrl(
            hinst,
            dlg,
            font,
            "STATIC",
            "Emergency pause hotkey: Ctrl + Alt + Shift +",
            WINDOW_STYLE(0),
            WINDOW_EX_STYLE(0),
            16,
            114,
            260,
            20,
            0,
        );
        let combo_hk = create_ctrl(
            hinst,
            dlg,
            font,
            "COMBOBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
            WINDOW_EX_STYLE(0),
            280,
            110,
            128,
            240,
            203,
        );
        for (_, label) in HOTKEY_CHOICES {
            let lw = wide(label);
            let _ = SendMessageW(
                combo_hk,
                CB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(lw.as_ptr() as isize)),
            );
        }

        let _btn_clear = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Clear Data...",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            16,
            158,
            120,
            28,
            204,
        );
        let _warn_lbl = create_ctrl(
            hinst,
            dlg,
            font,
            "STATIC",
            "Deletes config.toml, copied images, and removes startup entry.",
            WINDOW_STYLE(0),
            WINDOW_EX_STYLE(0),
            144,
            162,
            270,
            32,
            0,
        );
        let info = crate::config::data_dir_info();
        let mode_lbl = if info.is_portable {
            "Portable"
        } else {
            "AppData fallback"
        };
        let storage_text = format!("Data folder ({mode_lbl}): {}", info.path.display());
        let _storage_lbl = create_ctrl(
            hinst,
            dlg,
            font,
            "STATIC",
            &storage_text,
            WINDOW_STYLE(0),
            WINDOW_EX_STYLE(0),
            16,
            202,
            396,
            34,
            0,
        );
        let _btn_save = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Save",
            WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            242,
            258,
            78,
            28,
            1,
        );
        let _btn_cancel = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Cancel",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            330,
            258,
            78,
            28,
            2,
        );

        let load_values = move |cfg: &AppConfig| {
            let startup_state = if is_startup_enabled() {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            };
            let _ = SendMessageW(
                chk_startup,
                BM_SETCHECK,
                Some(WPARAM(startup_state)),
                Some(LPARAM(0)),
            );
            let notify_state = if cfg.settings.tray_notifications {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            };
            let _ = SendMessageW(
                chk_notify,
                BM_SETCHECK,
                Some(WPARAM(notify_state)),
                Some(LPARAM(0)),
            );
            let updates_state = if cfg.settings.check_updates {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            };
            let _ = SendMessageW(
                chk_updates,
                BM_SETCHECK,
                Some(WPARAM(updates_state)),
                Some(LPARAM(0)),
            );
            let idx = HOTKEY_CHOICES
                .iter()
                .position(|(vk, _)| *vk == cfg.settings.emergency_hotkey_vk)
                .unwrap_or(11);
            let _ = SendMessageW(combo_hk, CB_SETCURSEL, Some(WPARAM(idx)), Some(LPARAM(0)));
        };
        if let Ok(cfg) = bridge.config.read() {
            load_values(&cfg);
        }

        let out_cb = std::rc::Rc::clone(&outcome);
        let cfg_arc = Arc::clone(&bridge.config);
        let config_path = bridge.config_path.clone();
        let has_unsaved = Arc::clone(&bridge.has_unsaved_changes);
        let saver = bridge.config_saver.clone();
        let on_applied = Arc::clone(&bridge.on_config_applied);
        let on_cleared = Arc::clone(&bridge.on_config_cleared);
        let handler = ModalHandler {
            on_command: Box::new(move |id, code| {
                if code != BN_CLICKED as u16 {
                    return false;
                }
                match id {
                    206 => {
                        out_cb.borrow_mut().check_updates_requested = true;
                        true
                    }
                    204 => {
                        let ans = MessageBoxW(
                            Some(dlg),
                            w!("This will permanently delete config.toml, all copied device images in assets/, and remove the Windows startup entry.\n\nAre you sure you want to clear all data?"),
                            w!("Confirm Clear Data"),
                            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                        );
                        if ans == IDYES {
                            if let Err(e) = clear_app_data(&app_data_dir()) {
                                let msg_w = wide(&format!("Failed to clear data: {e}"));
                                let _ = MessageBoxW(
                                    Some(dlg),
                                    PCWSTR(msg_w.as_ptr()),
                                    w!("Clear Data Error"),
                                    MB_ICONWARNING,
                                );
                            } else {
                                if let Ok(mut cfg) = cfg_arc.write() {
                                    *cfg = AppConfig::default();
                                }
                                (on_cleared)();
                                out_cb.borrow_mut().cleared = true;
                                load_values(&AppConfig::default());
                            }
                        }
                        false
                    }
                    1 => {
                        let startup = SendMessageW(
                            chk_startup,
                            BM_GETCHECK,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as usize
                            == BST_CHECKED;
                        let notify =
                            SendMessageW(chk_notify, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0)))
                                .0 as usize
                                == BST_CHECKED;
                        let updates = SendMessageW(
                            chk_updates,
                            BM_GETCHECK,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as usize
                            == BST_CHECKED;
                        let sel = SendMessageW(
                            combo_hk,
                            CB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize;
                        let vk = if sel >= 0 && (sel as usize) < HOTKEY_CHOICES.len() {
                            HOTKEY_CHOICES[sel as usize].0
                        } else {
                            0x7B
                        };
                        if let Err(e) = set_startup_enabled(startup) {
                            let msg_w = wide(&format!("Failed to update startup registry: {e}"));
                            let _ = MessageBoxW(
                                Some(dlg),
                                PCWSTR(msg_w.as_ptr()),
                                w!("Startup Error"),
                                MB_ICONWARNING,
                            );
                        }
                        let updated_settings = if let Ok(mut cfg) = cfg_arc.write() {
                            cfg.settings.tray_notifications = notify;
                            cfg.settings.emergency_hotkey_vk = vk;
                            cfg.settings.check_updates = updates;
                            Some(cfg.settings.clone())
                        } else {
                            None
                        };
                        if has_unsaved.load(Ordering::SeqCst) {
                            if let Some(settings) = updated_settings {
                                let mut disk_cfg = load_config(&config_path).unwrap_or_default();
                                disk_cfg.settings = settings;
                                if let Err(e) = save_config_atomic(&config_path, &disk_cfg) {
                                    let msg_w = wide(&format!("Failed to save settings: {e}"));
                                    let _ = MessageBoxW(
                                        Some(dlg),
                                        PCWSTR(msg_w.as_ptr()),
                                        w!("Save Error"),
                                        MB_ICONWARNING,
                                    );
                                }
                            }
                        } else {
                            saver.request_save();
                        }
                        (on_applied)();
                        out_cb.borrow_mut().saved = true;
                        true
                    }
                    2 => true,
                    _ => false,
                }
            }),
            on_custom: Box::new(|_| false),
            done: Rc::new(Cell::new(false)),
        };
        run_modal_loop(dlg, owner, handler, None);
    }
    let o = outcome.borrow();
    SettingsOutcome {
        saved: o.saved,
        cleared: o.cleared,
        check_updates_requested: o.check_updates_requested,
    }
}

#[derive(Debug, Clone)]
pub struct DetectedDeviceChoice {
    pub kind: ConfigDeviceKind,
    pub interface_path: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub suggested_name: String,
}

#[derive(Debug, Clone)]
pub struct DetectInputSignal {
    pub kind: ConfigDeviceKind,
    pub interface_path: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
    pub description: Option<String>,
    pub trigger: InputTrigger,
    pub is_down: bool,
}

pub type DetectQueue = Arc<Mutex<VecDeque<DetectInputSignal>>>;
pub type DetectSlot = Arc<Mutex<Option<(isize, DetectQueue)>>>;

struct DetectGuard {
    on_detect_changed: Arc<dyn Fn(bool) + Send + Sync>,
    slot: DetectSlot,
}

impl Drop for DetectGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.slot.lock() {
            *g = None;
        }
        (self.on_detect_changed)(false);
    }
}

fn gather_connected_devices() -> Vec<DetectedDeviceChoice> {
    let mut out = Vec::new();
    for dev in enumerate_winusb_devices() {
        let name = if dev.description.trim().is_empty() {
            format!("WinUSB {}", dev.vid_pid_string())
        } else {
            dev.description.clone()
        };
        out.push(DetectedDeviceChoice {
            kind: ConfigDeviceKind::WinusbKeyboard,
            interface_path: dev.interface_path,
            vid: dev.vid,
            pid: dev.pid,
            suggested_name: name,
        });
    }
    if let Ok(reg) = enumerate_devices() {
        for dev in reg.sorted() {
            if dev.kind == DeviceKind::Mouse {
                out.push(DetectedDeviceChoice {
                    kind: ConfigDeviceKind::Mouse,
                    interface_path: dev.interface_path.clone(),
                    vid: dev.vid.clone(),
                    pid: dev.pid.clone(),
                    suggested_name: format!("Mouse {}", dev.vid_pid_string()),
                });
            }
        }
    }
    out
}

fn format_choice_line(c: &DetectedDeviceChoice) -> String {
    let kind = match c.kind {
        ConfigDeviceKind::WinusbKeyboard => "WinUSB Keyboard",
        ConfigDeviceKind::Mouse => "Mouse",
    };
    let vp = match (&c.vid, &c.pid) {
        (Some(v), Some(p)) => format!("{v}:{p}"),
        _ => "----:----".into(),
    };
    format!("[{kind}] {} ({vp})", c.suggested_name)
}

pub fn detect_device_dialog(
    hinst: HINSTANCE,
    owner: HWND,
    font: HFONT,
    bridge: &UiBridge,
    detect_slot: DetectSlot,
) -> Option<DetectedDeviceChoice> {
    let result: std::rc::Rc<std::cell::RefCell<Option<DetectedDeviceChoice>>> =
        std::rc::Rc::new(std::cell::RefCell::new(None));
    let choices: std::rc::Rc<std::cell::RefCell<Vec<DetectedDeviceChoice>>> =
        std::rc::Rc::new(std::cell::RefCell::new(gather_connected_devices()));
    let queue: Arc<Mutex<VecDeque<DetectInputSignal>>> = Arc::new(Mutex::new(VecDeque::new()));

    unsafe {
        let dlg = create_modal_shell(hinst, owner, "Detect Device", 500, 340).ok()?;
        let _lbl = create_ctrl(
            hinst,
            dlg,
            font,
            "STATIC",
            "Press a key on a WinUSB keyboard or click a mouse button to auto-detect,\nor select a connected device below:",
            WINDOW_STYLE(0),
            WINDOW_EX_STYLE(0),
            14,
            12,
            458,
            34,
            0,
        );
        let list = create_ctrl(
            hinst,
            dlg,
            font,
            "LISTBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE((LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32),
            WS_EX_CLIENTEDGE,
            14,
            52,
            458,
            190,
            301,
        );
        let _btn_refresh = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Refresh",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            14,
            254,
            84,
            28,
            302,
        );
        let _btn_select = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Select",
            WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            306,
            254,
            78,
            28,
            1,
        );
        let _btn_cancel = create_ctrl(
            hinst,
            dlg,
            font,
            "BUTTON",
            "Cancel",
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            WINDOW_EX_STYLE(0),
            394,
            254,
            78,
            28,
            2,
        );

        let populate = |list_hwnd: HWND, items: &[DetectedDeviceChoice]| {
            let _ = SendMessageW(list_hwnd, LB_RESETCONTENT, Some(WPARAM(0)), Some(LPARAM(0)));
            for item in items {
                let lw = wide(&format_choice_line(item));
                let _ = SendMessageW(
                    list_hwnd,
                    LB_ADDSTRING,
                    Some(WPARAM(0)),
                    Some(LPARAM(lw.as_ptr() as isize)),
                );
            }
            if !items.is_empty() {
                let _ = SendMessageW(list_hwnd, LB_SETCURSEL, Some(WPARAM(0)), Some(LPARAM(0)));
            }
        };
        populate(list, &choices.borrow());

        if let Ok(mut g) = detect_slot.lock() {
            *g = Some((dlg.0 as isize, Arc::clone(&queue)));
        }
        (bridge.on_detect_changed)(true);
        let _guard = DetectGuard {
            on_detect_changed: Arc::clone(&bridge.on_detect_changed),
            slot: detect_slot,
        };

        let choices_cmd = std::rc::Rc::clone(&choices);
        let res_cmd = std::rc::Rc::clone(&result);
        let res_ev = std::rc::Rc::clone(&result);
        let q_ev = Arc::clone(&queue);
        let choices_ev = std::rc::Rc::clone(&choices);

        let handler = ModalHandler {
            on_command: Box::new(move |id, code| {
                if id == 301 && code == LBN_DBLCLK as u16 {
                    let sel = SendMessageW(list, LB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0
                        as isize;
                    if sel >= 0 {
                        if let Some(c) = choices_cmd.borrow().get(sel as usize) {
                            *res_cmd.borrow_mut() = Some(c.clone());
                            return true;
                        }
                    }
                    return false;
                }
                if code != BN_CLICKED as u16 {
                    return false;
                }
                match id {
                    302 => {
                        let fresh = gather_connected_devices();
                        populate(list, &fresh);
                        *choices_cmd.borrow_mut() = fresh;
                        false
                    }
                    1 => {
                        let sel = SendMessageW(list, LB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0)))
                            .0 as isize;
                        if sel >= 0 {
                            if let Some(c) = choices_cmd.borrow().get(sel as usize) {
                                *res_cmd.borrow_mut() = Some(c.clone());
                                return true;
                            }
                        }
                        false
                    }
                    2 => true,
                    _ => false,
                }
            }),
            on_custom: Box::new(move |m| {
                if m != WM_APP_DETECT_EVENT {
                    return false;
                }
                let mut found = None;
                if let Ok(mut q) = q_ev.lock() {
                    while let Some(sig) = q.pop_front() {
                        if !sig.is_down {
                            continue;
                        }
                        if matches!(sig.trigger, InputTrigger::Mouse(MouseTrigger::Left)) {
                            let mut pt = POINT::default();
                            let mut dlg_rc = RECT::default();
                            if GetCursorPos(&mut pt).is_ok()
                                && GetWindowRect(dlg, &mut dlg_rc).is_ok()
                                && PtInRect(&dlg_rc, pt).as_bool()
                            {
                                continue;
                            }
                        }
                        if let Some(existing) = choices_ev.borrow().iter().find(|c| {
                            c.kind == sig.kind
                                && c.interface_path.eq_ignore_ascii_case(&sig.interface_path)
                        }) {
                            found = Some(existing.clone());
                        } else {
                            let vp = match (&sig.vid, &sig.pid) {
                                (Some(v), Some(p)) => format!("{v}:{p}"),
                                _ => "----:----".into(),
                            };
                            let suggested_name = sig
                                .description
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| match sig.kind {
                                    ConfigDeviceKind::WinusbKeyboard => format!("WinUSB {vp}"),
                                    ConfigDeviceKind::Mouse => format!("Mouse {vp}"),
                                });
                            found = Some(DetectedDeviceChoice {
                                kind: sig.kind,
                                interface_path: sig.interface_path,
                                vid: sig.vid,
                                pid: sig.pid,
                                suggested_name,
                            });
                        }
                        break;
                    }
                }
                if let Some(choice) = found {
                    *res_ev.borrow_mut() = Some(choice);
                    return true;
                }
                false
            }),
            done: Rc::new(Cell::new(false)),
        };
        run_modal_loop(dlg, owner, handler, None);
    }
    let out = result.borrow().clone();
    out
}

pub fn post_detect_event(hwnd_raw: isize, queue: &DetectQueue, sig: DetectInputSignal) {
    if let Ok(mut q) = queue.lock() {
        q.push_back(sig);
    }
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd_raw as *mut _)),
            WM_APP_DETECT_EVENT,
            WPARAM(0),
            LPARAM(0),
        );
    }
}
