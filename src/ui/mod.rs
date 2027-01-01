use crate::config::ConfigDeviceKind;

pub mod canvas_math;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnTarget {
    pub kind: ConfigDeviceKind,
    pub interface_path: String,
    pub vid: Option<String>,
    pub pid: Option<String>,
}

impl LearnTarget {
    pub fn matches(
        &self,
        kind: ConfigDeviceKind,
        interface_path: &str,
        vid: Option<&str>,
        pid: Option<&str>,
    ) -> bool {
        if self.kind != kind {
            return false;
        }
        if !self.interface_path.is_empty() && !interface_path.is_empty() {
            return self.interface_path.eq_ignore_ascii_case(interface_path);
        }
        match (&self.vid, &self.pid, vid, pid) {
            (Some(sv), Some(sp), Some(v), Some(p)) => {
                sv.eq_ignore_ascii_case(v) && sp.eq_ignore_ascii_case(p)
            }
            _ => false,
        }
    }
}

#[cfg(windows)]
pub mod canvas;
#[cfg(windows)]
pub mod dialogs;
#[cfg(windows)]
pub mod image;

#[cfg(windows)]
mod app {
    use super::LearnTarget;
    use crate::config::{
        app_data_dir, assets_dir, AppConfig, ButtonConfig, ConfigDeviceKind, ConfigSaverTrigger,
        DeviceConfig,
    };
    use crate::constants::{VK_CONTROL, VK_MENU, VK_SHIFT};
    use crate::input::{Action, InputTrigger, MouseTrigger, ProfileSwitchMode};
    use crate::ui::canvas::{create_canvas, register_canvas_class, CanvasControl, CanvasEvent};
    use crate::ui::canvas_math::{
        auto_grid_rect, filter_vk_choices, format_action_list_display, format_trigger_short,
        next_wheel_zoom, prev_word_delete_range, vk_name,
    };
    use crate::ui::dialogs::{
        detect_device_dialog, get_window_text, post_detect_event, prompt_text_dialog,
        register_dialog_class, set_font, settings_dialog, DetectInputSignal, DetectSlot,
    };
    use crate::ui::image::{copy_image_to_assets, load_image_wic};
    use crate::updater::{spawn_relaunch, InstallOutcome, ReleaseInfo};
    use crate::win32::{load_app_icon, wide, ComGuard, IDI_APP_ICON};
    use std::cell::{Cell, RefCell};
    use std::collections::{BTreeMap, HashSet, VecDeque};
    use std::mem::size_of;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
    use std::sync::{mpsc, Arc, Mutex, RwLock};
    use std::thread;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateFontW, CreateSolidBrush, DeleteObject, DrawFocusRect, DrawTextW, FillRect, GetDC,
        GetDeviceCaps, GetSysColor, GetSysColorBrush, InvalidateRect, PtInRect, RedrawWindow,
        ReleaseDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, UpdateWindow,
        CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
        COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT, DEFAULT_CHARSET, DEFAULT_PITCH,
        DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE,
        FW_NORMAL, HDC, HFONT, HGDIOBJ, LOGPIXELSY, OUT_DEFAULT_PRECIS, RDW_ALLCHILDREN, RDW_ERASE,
        RDW_INVALIDATE, TRANSPARENT,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };
    use windows::Win32::UI::Controls::{
        InitCommonControlsEx, DRAWITEMSTRUCT, EM_GETSEL, EM_REPLACESEL, EM_SETSEL,
        ICC_STANDARD_CLASSES, ICC_WIN95_CLASSES, INITCOMMONCONTROLSEX, ODS_FOCUS, ODS_SELECTED,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        EnableWindow, GetFocus, GetKeyState, MapVirtualKeyW, MAPVK_VSC_TO_VK_EX, VK_BACK,
        VK_ESCAPE, VK_RETURN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClassNameW,
        GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextLengthW, GetWindowTextW, IsChild, IsDialogMessageW, IsWindow, KillTimer,
        LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW,
        SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
        ShowWindow, TranslateMessage, BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX,
        BS_PUSHBUTTON, CBN_CLOSEUP, CBN_EDITCHANGE, CBN_KILLFOCUS, CBN_SELCHANGE, CBS_AUTOHSCROLL,
        CBS_DROPDOWN, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_GETEDITSEL, CB_RESETCONTENT,
        CB_SETCURSEL, CB_SETEDITSEL, CB_SHOWDROPDOWN, CS_HREDRAW, CS_VREDRAW, EN_CHANGE,
        ES_AUTOHSCROLL, ES_READONLY, GWLP_USERDATA, HMENU, ICON_BIG, ICON_SMALL, IDC_ARROW, IDYES,
        LBN_SELCHANGE, LBS_HASSTRINGS, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LBS_OWNERDRAWFIXED,
        LB_ADDSTRING, LB_ERR, LB_GETCURSEL, LB_GETITEMRECT, LB_RESETCONTENT, LB_SETCURSEL,
        LB_SETITEMHEIGHT, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
        MINMAXINFO, MNC_CLOSE, MSG, SIZE_MINIMIZED, SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOW,
        WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE,
        WM_COMMAND, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_GETMINMAXINFO, WM_KEYDOWN,
        WM_KEYUP, WM_MENUCHAR, WM_MOUSEWHEEL, WM_NCDESTROY, WM_SETICON, WM_SETREDRAW, WM_SIZE,
        WM_SYSCHAR, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN,
        WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    const MAIN_CLASS: &str = "ExirMain";
    const WM_APP_SHOW_UI: u32 = WM_APP + 10;
    const WM_APP_QUIT_UI: u32 = WM_APP + 11;
    const WM_APP_UI_EVENT: u32 = WM_APP + 12;

    const TIMER_VK_SEARCH: usize = 3;
    const VK_SEARCH_DEBOUNCE_MS: u32 = 120;

    const BST_CHECKED: usize = 1;
    const BST_UNCHECKED: usize = 0;

    // Control IDs
    const ID_DEV_COMBO: u16 = 101;
    const ID_BTN_DETECT: u16 = 102;
    const ID_BTN_RENAME_DEV: u16 = 103;
    const ID_BTN_LOAD_IMG: u16 = 104;
    const ID_CHK_EDIT_LAYOUT: u16 = 105;
    const ID_CHK_SWALLOW: u16 = 106;
    const ID_BTN_ZOOM_OUT: u16 = 107;
    const ID_BTN_ZOOM_FIT: u16 = 108;
    const ID_BTN_ZOOM_IN: u16 = 109;
    const ID_CHK_CANON_NUMPAD: u16 = 110;
    const ID_CHK_PAUSE: u16 = 111;

    const ID_PROF_LIST: u16 = 201;
    const ID_BTN_PROF_ADD: u16 = 202;
    const ID_BTN_PROF_COPY: u16 = 203;
    const ID_BTN_PROF_RENAME: u16 = 204;
    const ID_BTN_PROF_REMOVE: u16 = 205;
    const ID_BTN_PROF_UP: u16 = 206;
    const ID_BTN_PROF_DOWN: u16 = 207;
    const ID_BTN_PROF_HIDE: u16 = 208;

    const ID_BTN_ADD_BINDINGS: u16 = 251;
    const ID_BTN_REMOVE_BINDING: u16 = 252;
    const ID_BTN_TOGGLE_VIEW: u16 = 253;
    const ID_BINDING_LIST: u16 = 254;
    const ID_BTN_BIND_SORT: u16 = 255;
    const ID_BTN_BIND_UP: u16 = 256;
    const ID_BTN_BIND_DOWN: u16 = 257;

    const ID_EDIT_TRIGGER: u16 = 301;
    const ID_BTN_LEARN: u16 = 302;
    const ID_COMBO_ACTION: u16 = 303;
    const ID_BTN_RECORD: u16 = 304;
    const ID_COMBO_VK: u16 = 305;
    const ID_CHK_CTRL: u16 = 306;
    const ID_CHK_SHIFT: u16 = 307;
    const ID_CHK_ALT: u16 = 308;
    const ID_CHK_WIN: u16 = 309;
    const ID_COMBO_PS_MODE: u16 = 310;
    const ID_COMBO_PS_PROFILE: u16 = 311;
    const ID_COMBO_PS_DEVICE: u16 = 312;
    const ID_EDIT_SHELL_CMD: u16 = 313;
    const ID_BTN_SHELL_BROWSE: u16 = 314;
    const ID_EDIT_SHELL_ARGS: u16 = 315;
    const ID_EDIT_SHELL_DIR: u16 = 316;
    const ID_CHK_SHELL_HIDE: u16 = 317;
    const ID_EDIT_ACTION_LABEL: u16 = 319;

    const ID_BTN_SETTINGS: u16 = 401;
    const ID_BTN_APPLY: u16 = 402;
    const ID_BTN_CLOSE: u16 = 403;
    const ID_BTN_REVERT: u16 = 404;
    const ID_BTN_SAVE_HELP: u16 = 405;

    const VK_LWIN: u16 = 0x5B;
    const VK_RWIN: u16 = 0x5C;

    #[derive(Debug, Clone)]
    pub enum UiEvent {
        Input {
            kind: ConfigDeviceKind,
            interface_path: String,
            vid: Option<String>,
            pid: Option<String>,
            description: Option<String>,
            trigger: InputTrigger,
            is_down: bool,
        },
        Refresh,
        UpdateAvailable {
            info: ReleaseInfo,
            manual: bool,
        },
        UpdateUpToDate {
            current: String,
        },
        UpdateCheckError {
            error: String,
        },
        UpdateInstallFinished {
            version: String,
            outcome: Result<InstallOutcome, String>,
        },
    }

    pub struct UiBridge {
        pub config: Arc<RwLock<AppConfig>>,
        pub config_path: PathBuf,
        pub config_saver: ConfigSaverTrigger,
        pub has_unsaved_changes: Arc<AtomicBool>,
        pub config_load_error: Option<String>,
        pub paused: Arc<AtomicBool>,
        pub ui_bypass_lr_mouse: Arc<AtomicBool>,
        pub ui_capture_events: Arc<AtomicBool>,
        pub ui_visible: Arc<AtomicBool>,
        pub learn_target: Arc<RwLock<Option<LearnTarget>>>,
        pub on_config_applied: Arc<dyn Fn() + Send + Sync>,
        pub on_live_edit: Arc<dyn Fn() + Send + Sync>,
        pub on_revert_config: Arc<dyn Fn() -> Result<(), String> + Send + Sync>,
        pub on_config_cleared: Arc<dyn Fn() + Send + Sync>,
        pub on_detect_changed: Arc<dyn Fn(bool) + Send + Sync>,
        pub on_toggle_pause: Arc<dyn Fn() + Send + Sync>,
        pub on_check_updates: Arc<dyn Fn() + Send + Sync>,
        pub on_start_update_install: Arc<dyn Fn(ReleaseInfo) + Send + Sync>,
        pub on_update_prompt_done: Arc<dyn Fn() + Send + Sync>,
        pub on_request_exit: Arc<dyn Fn() + Send + Sync>,
    }

    pub struct UiHandle {
        hwnd: Arc<AtomicIsize>,
        event_tx: mpsc::Sender<UiEvent>,
        join: Option<thread::JoinHandle<()>>,
    }

    impl UiHandle {
        pub fn spawn(bridge: UiBridge, start_visible: bool) -> Result<Self, String> {
            let (ready_tx, ready_rx) = mpsc::channel::<Result<isize, String>>();
            let (event_tx, event_rx) = mpsc::channel::<UiEvent>();
            let hwnd_cell = Arc::new(AtomicIsize::new(0));
            let hwnd_clone = Arc::clone(&hwnd_cell);
            let join = thread::spawn(move || {
                ui_thread(bridge, start_visible, ready_tx, event_rx, hwnd_clone);
            });
            match ready_rx.recv() {
                Ok(Ok(_)) => Ok(Self {
                    hwnd: hwnd_cell,
                    event_tx,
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

        pub fn show_and_focus(&self) {
            let h = self.hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(h as *mut _)),
                        WM_APP_SHOW_UI,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }

        pub fn push_event(&self, ev: UiEvent) -> bool {
            if self.event_tx.send(ev).is_ok() {
                let h = self.hwnd.load(Ordering::SeqCst);
                if h != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(h as *mut _)),
                            WM_APP_UI_EVENT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                return true;
            }
            false
        }

        pub fn shutdown(mut self) {
            let h = self.hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(h as *mut _)),
                        WM_APP_QUIT_UI,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    fn build_vk_choices() -> Vec<(u16, String)> {
        let mut v = Vec::new();
        for vk in 0x41u16..=0x5A {
            v.push((vk, vk_name(vk)));
        }
        for vk in 0x30u16..=0x39 {
            v.push((vk, vk_name(vk)));
        }
        for vk in 0x70u16..=0x87 {
            v.push((vk, vk_name(vk)));
        }
        for vk in [
            0x0D, 0x1B, 0x09, 0x20, 0x08, 0x2D, 0x2E, 0x24, 0x23, 0x21, 0x22, 0x25, 0x26, 0x27,
            0x28, 0x13, 0x14, 0x90, 0x91, 0x2C,
        ] {
            v.push((vk, vk_name(vk)));
        }
        for vk in 0x60u16..=0x6F {
            if vk != 0x6C {
                v.push((vk, vk_name(vk)));
            }
        }
        for vk in [
            0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE,
        ] {
            v.push((vk, vk_name(vk)));
        }
        for vk in [0xA2, 0xA3, 0xA0, 0xA1, 0xA4, 0xA5, 0x5B, 0x5C] {
            v.push((vk, vk_name(vk)));
        }
        v
    }

    fn resolve_modifier_vk(vk: u16, lparam: isize) -> Option<u16> {
        match vk {
            0x10 => {
                let sc = ((lparam >> 16) & 0xFF) as u32;
                let mapped = unsafe { MapVirtualKeyW(sc, MAPVK_VSC_TO_VK_EX) } as u16;
                if mapped == 0xA0 || mapped == 0xA1 {
                    Some(mapped)
                } else {
                    Some(0xA0)
                }
            }
            0x11 => Some(if (lparam >> 24) & 1 != 0 { 0xA3 } else { 0xA2 }),
            0x12 => Some(if (lparam >> 24) & 1 != 0 { 0xA5 } else { 0xA4 }),
            0x5B | 0x5C | 0xA0..=0xA5 => Some(vk),
            _ => None,
        }
    }

    struct Controls {
        dev_combo: HWND,
        btn_detect: HWND,
        btn_rename_dev: HWND,
        btn_load_img: HWND,
        btn_zoom_out: HWND,
        btn_zoom_fit: HWND,
        btn_zoom_in: HWND,
        chk_edit_layout: HWND,
        chk_swallow: HWND,
        chk_canon_numpad: HWND,
        chk_pause: HWND,

        lbl_profiles: HWND,
        prof_list: HWND,
        btn_prof_add: HWND,
        btn_prof_copy: HWND,
        btn_prof_rename: HWND,
        btn_prof_remove: HWND,
        btn_prof_up: HWND,
        btn_prof_down: HWND,
        btn_prof_hide: HWND,

        btn_add_bindings: HWND,
        btn_remove_binding: HWND,
        btn_toggle_view: HWND,
        binding_list: HWND,
        btn_bind_sort: HWND,
        btn_bind_up: HWND,
        btn_bind_down: HWND,
        lbl_bind_order: HWND,
        canvas: CanvasControl,

        lbl_action_hdr: HWND,
        lbl_trigger: HWND,
        edit_trigger: HWND,
        btn_learn: HWND,
        lbl_action_type: HWND,
        combo_action: HWND,
        lbl_action_label: HWND,
        edit_action_label: HWND,

        btn_record: HWND,
        lbl_vk: HWND,
        combo_vk: HWND,
        chk_ctrl: HWND,
        chk_shift: HWND,
        chk_alt: HWND,
        chk_win: HWND,

        lbl_ps_mode: HWND,
        combo_ps_mode: HWND,
        lbl_ps_profile: HWND,
        combo_ps_profile: HWND,
        lbl_ps_device: HWND,
        combo_ps_device: HWND,

        lbl_shell_cmd: HWND,
        edit_shell_cmd: HWND,
        btn_shell_browse: HWND,
        lbl_shell_args: HWND,
        edit_shell_args: HWND,
        lbl_shell_dir: HWND,
        edit_shell_dir: HWND,
        chk_shell_hide: HWND,

        lbl_hint: HWND,

        lbl_status: HWND,
        btn_settings: HWND,
        btn_revert: HWND,
        btn_apply: HWND,
        btn_save_help: HWND,
        btn_close: HWND,
    }

    struct PopulatingGuard {
        flag: Rc<Cell<bool>>,
        prev: bool,
    }

    impl PopulatingGuard {
        fn enter(flag: &Rc<Cell<bool>>) -> Self {
            let prev = flag.replace(true);
            Self {
                flag: Rc::clone(flag),
                prev,
            }
        }
    }

    impl Drop for PopulatingGuard {
        fn drop(&mut self) {
            self.flag.set(self.prev);
        }
    }

    struct MainWindowData {
        state: Rc<RefCell<MainState>>,
        populating: Rc<Cell<bool>>,
    }

    struct MainState {
        hinst: HINSTANCE,
        hwnd: HWND,
        font: HFONT,
        icon_font: HFONT,
        bridge: UiBridge,
        event_rx: mpsc::Receiver<UiEvent>,
        detect_slot: DetectSlot,
        ctrls: Controls,
        vk_choices: Vec<(u16, String)>,
        vk_filtered_choices: Vec<(u16, String)>,
        selected_vk: u16,
        updating_vk_combo: bool,

        device_ids: Vec<String>,
        profile_names: Vec<String>,
        profile_hidden: Vec<bool>,
        binding_ids: Vec<String>,
        binding_triggers: Vec<InputTrigger>,
        binding_labels: Vec<String>,
        ps_device_ids: Vec<Option<String>>,
        ps_profile_names: Vec<String>,

        selected_device: Option<String>,
        selected_button: Option<String>,
        loaded_image_key: Option<(String, String)>,
        held_triggers: HashSet<InputTrigger>,

        visible: bool,
        active: bool,
        minimized: bool,
        dialog_depth: u32,
        pending_update_events: VecDeque<UiEvent>,
        show_image_view: bool,
        edit_layout: bool,
        detect_active: bool,
        learn_active: bool,
        record_active: bool,
        record_pending_mod: Option<u16>,
        add_bindings_active: bool,
        add_bindings_count: usize,
        remove_bindings_active: bool,
        remove_bindings_count: usize,
        populating: Rc<Cell<bool>>,
    }

    fn next_button_id(dev: &DeviceConfig) -> String {
        let mut n = dev.buttons.len() + 1;
        loop {
            let cand = format!("btn_{n}");
            if !dev.buttons.iter().any(|b| b.id == cand) {
                return cand;
            }
            n += 1;
        }
    }

    fn format_binding_row(btn: &ButtonConfig, action: &Action) -> String {
        format!(
            "{}   ->   {}",
            format_trigger_short(&btn.trigger),
            format_action_list_display(action)
        )
    }

    fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
        COLORREF(r as u32 | ((g as u32) << 8) | ((b as u32) << 16))
    }

    impl MainState {
        fn sync_bypass_flags(&self) {
            let dialog_open = self.dialog_depth > 0;
            let bypass = (!self.minimized && self.active)
                || dialog_open
                || (!self.minimized && self.edit_layout)
                || self.learn_active
                || self.record_active
                || self.add_bindings_active
                || self.remove_bindings_active;
            self.bridge
                .ui_bypass_lr_mouse
                .store(bypass, Ordering::SeqCst);
            let selected_is_mouse = self.selected_device.as_deref().is_some_and(|id| {
                self.bridge.config.read().ok().is_some_and(|cfg| {
                    cfg.devices
                        .get(id)
                        .is_some_and(|d| d.kind == ConfigDeviceKind::Mouse)
                })
            });
            let capture = self.detect_active
                || self.add_bindings_active
                || self.remove_bindings_active
                || (self.visible && !self.minimized && selected_is_mouse);
            self.bridge
                .ui_capture_events
                .store(capture, Ordering::SeqCst);
            self.bridge
                .ui_visible
                .store(self.visible && !self.minimized, Ordering::SeqCst);
        }

        fn select_device_default_view(&mut self, dev_id: &str) {
            let has_image = self.bridge.config.read().ok().is_some_and(|cfg| {
                cfg.devices
                    .get(dev_id)
                    .is_some_and(|d| d.image_path.is_some())
            });
            self.show_image_view = has_image;
            if !has_image {
                self.reset_edit_layout();
            }
        }

        fn sync_view_mode(&self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            let show = |h: HWND, vis: bool| unsafe {
                let _ = ShowWindow(h, if vis { SW_SHOW } else { SW_HIDE });
            };
            show(self.ctrls.canvas.hwnd, self.show_image_view);
            show(self.ctrls.binding_list, !self.show_image_view);
            show(self.ctrls.btn_bind_sort, !self.show_image_view);
            show(self.ctrls.btn_bind_up, !self.show_image_view);
            show(self.ctrls.btn_bind_down, !self.show_image_view);
            show(self.ctrls.lbl_bind_order, !self.show_image_view);
            unsafe {
                let toggle_label = if self.show_image_view {
                    w!("List View")
                } else {
                    w!("Image View")
                };
                let _ = SetWindowTextW(self.ctrls.btn_toggle_view, toggle_label);
                let _ = EnableWindow(self.ctrls.chk_edit_layout, self.show_image_view);
                let _ = EnableWindow(self.ctrls.btn_zoom_out, self.show_image_view);
                let _ = EnableWindow(self.ctrls.btn_zoom_fit, self.show_image_view);
                let _ = EnableWindow(self.ctrls.btn_zoom_in, self.show_image_view);
            }
            self.sync_binding_toolbar_state();
        }

        fn sync_binding_toolbar_state(&self) {
            let sel_idx = self
                .selected_button
                .as_deref()
                .and_then(|id| self.binding_ids.iter().position(|b| b == id));
            let can_move = !self.remove_bindings_active;
            unsafe {
                let _ = EnableWindow(
                    self.ctrls.btn_remove_binding,
                    !self.binding_ids.is_empty() || self.remove_bindings_active,
                );
                let _ = EnableWindow(
                    self.ctrls.btn_bind_sort,
                    can_move && self.binding_ids.len() >= 2,
                );
                let _ = EnableWindow(
                    self.ctrls.btn_bind_up,
                    can_move && sel_idx.is_some_and(|i| i > 0),
                );
                let _ = EnableWindow(
                    self.ctrls.btn_bind_down,
                    can_move && sel_idx.is_some_and(|i| i + 1 < self.binding_ids.len()),
                );
            }
        }

        fn reset_edit_layout(&mut self) {
            self.edit_layout = false;
            self.ctrls.canvas.set_edit_layout(false);
            unsafe {
                let _ = SetWindowTextW(self.ctrls.chk_edit_layout, w!("Edit Layout"));
            }
        }

        fn set_hint(&self, text: &str) {
            let w = wide(text);
            unsafe {
                let _ = SetWindowTextW(self.ctrls.lbl_hint, PCWSTR(w.as_ptr()));
            }
        }

        fn sync_unsaved_ui(&self) {
            let dirty = self.bridge.has_unsaved_changes.load(Ordering::SeqCst);
            let label = if dirty { w!("Apply*") } else { w!("Apply") };
            unsafe {
                let _ = SetWindowTextW(self.ctrls.btn_apply, label);
                let _ = EnableWindow(self.ctrls.btn_revert, dirty);
            }
        }

        fn mark_unsaved(&mut self, hint: &str) {
            self.bridge
                .has_unsaved_changes
                .store(true, Ordering::SeqCst);
            self.sync_unsaved_ui();
            self.set_hint(hint);
        }

        fn update_status(&self) {
            let paused = self.bridge.paused.load(Ordering::SeqCst);
            {
                let _pop = PopulatingGuard::enter(&self.populating);
                let pause_state = if paused { BST_CHECKED } else { BST_UNCHECKED };
                unsafe {
                    let _ = SendMessageW(
                        self.ctrls.chk_pause,
                        BM_SETCHECK,
                        Some(WPARAM(pause_state)),
                        Some(LPARAM(0)),
                    );
                }
            }
            let txt = if paused {
                "Status: PAUSED (Ctrl+Alt+Shift+hotkey to resume)".to_string()
            } else if let Some(dev_id) = &self.selected_device {
                self.bridge
                    .config
                    .read()
                    .ok()
                    .and_then(|cfg| {
                        cfg.devices.get(dev_id).map(|d| {
                            format!(
                                "Status: Active  |  {}  |  Profile: {}",
                                d.display_name, d.active_profile
                            )
                        })
                    })
                    .unwrap_or_else(|| "Status: Ready".into())
            } else {
                "Status: No device selected. Click \"Detect Device\" to add one.".into()
            };
            let w = wide(&txt);
            unsafe {
                let _ = SetWindowTextW(self.ctrls.lbl_status, PCWSTR(w.as_ptr()));
            }
        }

        fn stop_modes(&mut self) {
            if self.learn_active {
                self.learn_active = false;
                if let Ok(mut lt) = self.bridge.learn_target.write() {
                    *lt = None;
                }
                self.ctrls.canvas.set_learn_target(None);
                unsafe {
                    let _ = SetWindowTextW(self.ctrls.btn_learn, w!("Learn"));
                }
            }
            if self.record_active {
                self.record_active = false;
                self.record_pending_mod = None;
                unsafe {
                    let _ = SetWindowTextW(self.ctrls.btn_record, w!("Record"));
                }
            }
            if self.add_bindings_active {
                self.add_bindings_active = false;
                self.add_bindings_count = 0;
                if let Ok(mut lt) = self.bridge.learn_target.write() {
                    *lt = None;
                }
                unsafe {
                    let _ = SetWindowTextW(self.ctrls.btn_add_bindings, w!("Add Bindings"));
                }
            }
            if self.remove_bindings_active {
                self.remove_bindings_active = false;
                self.remove_bindings_count = 0;
                if let Ok(mut lt) = self.bridge.learn_target.write() {
                    *lt = None;
                }
                unsafe {
                    let _ = SetWindowTextW(self.ctrls.btn_remove_binding, w!("Remove Bindings"));
                }
            }
            self.sync_binding_toolbar_state();
            self.sync_bypass_flags();
        }

        fn refresh_all(&mut self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            let prev_dev = self.selected_device.clone();
            let (dev_ids, dev_labels): (Vec<String>, Vec<String>) = self
                .bridge
                .config
                .read()
                .ok()
                .map(|cfg| {
                    cfg.devices
                        .iter()
                        .map(|(id, d)| (id.clone(), d.display_name.clone()))
                        .unzip()
                })
                .unwrap_or_default();

            unsafe {
                let _ = SendMessageW(
                    self.ctrls.dev_combo,
                    CB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for label in &dev_labels {
                    let lw = wide(label);
                    let _ = SendMessageW(
                        self.ctrls.dev_combo,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(lw.as_ptr() as isize)),
                    );
                }
            }
            self.device_ids = dev_ids;
            let sel_idx = prev_dev
                .as_deref()
                .and_then(|id| self.device_ids.iter().position(|d| d == id))
                .or(if self.device_ids.is_empty() {
                    None
                } else {
                    Some(0)
                });
            self.selected_device = sel_idx.map(|i| self.device_ids[i].clone());
            if let Some(i) = sel_idx {
                unsafe {
                    let _ = SendMessageW(
                        self.ctrls.dev_combo,
                        CB_SETCURSEL,
                        Some(WPARAM(i)),
                        Some(LPARAM(0)),
                    );
                }
            }
            if self.selected_device != prev_dev {
                self.stop_modes();
                if let Some(dev_id) = self.selected_device.clone() {
                    self.select_device_default_view(&dev_id);
                } else {
                    self.show_image_view = false;
                    self.reset_edit_layout();
                }
            }
            drop(_pop);
            self.refresh_device_view();
        }

        fn refresh_device_view(&mut self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            let (
                swallow,
                canon_numpad,
                is_winusb,
                profiles,
                profile_hidden,
                active_prof,
                active_hidden,
                img_rel,
                buttons,
                actions,
            ) = if let Some(dev_id) = &self.selected_device {
                self.bridge
                    .config
                    .read()
                    .ok()
                    .and_then(|cfg| {
                        cfg.devices.get(dev_id).map(|d| {
                            let acts = d
                                .profiles
                                .get(&d.active_profile)
                                .cloned()
                                .unwrap_or_default();
                            let ord = d.ordered_profiles();
                            let hid: Vec<bool> =
                                ord.iter().map(|p| d.is_profile_hidden(p)).collect();
                            let act_hid = d.is_profile_hidden(&d.active_profile);
                            (
                                d.swallow_unmapped,
                                d.canonicalize_numpad,
                                d.kind == ConfigDeviceKind::WinusbKeyboard,
                                ord,
                                hid,
                                d.active_profile.clone(),
                                act_hid,
                                d.image_path.clone(),
                                d.buttons.clone(),
                                acts,
                            )
                        })
                    })
                    .unwrap_or_default()
            } else {
                (
                    false,
                    false,
                    false,
                    Vec::new(),
                    Vec::new(),
                    String::new(),
                    false,
                    None,
                    Vec::new(),
                    BTreeMap::new(),
                )
            };

            unsafe {
                let sw_state = if swallow { BST_CHECKED } else { BST_UNCHECKED };
                let _ = SendMessageW(
                    self.ctrls.chk_swallow,
                    BM_SETCHECK,
                    Some(WPARAM(sw_state)),
                    Some(LPARAM(0)),
                );
                let canon_state = if is_winusb && canon_numpad {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                };
                let _ = SendMessageW(
                    self.ctrls.chk_canon_numpad,
                    BM_SETCHECK,
                    Some(WPARAM(canon_state)),
                    Some(LPARAM(0)),
                );
                let _ = EnableWindow(self.ctrls.chk_canon_numpad, is_winusb);
                let pause_state = if self.bridge.paused.load(Ordering::SeqCst) {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                };
                let _ = SendMessageW(
                    self.ctrls.chk_pause,
                    BM_SETCHECK,
                    Some(WPARAM(pause_state)),
                    Some(LPARAM(0)),
                );
                let _ = SendMessageW(
                    self.ctrls.prof_list,
                    LB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for p in &profiles {
                    let pw = wide(p);
                    let _ = SendMessageW(
                        self.ctrls.prof_list,
                        LB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(pw.as_ptr() as isize)),
                    );
                }
                if let Some(idx) = profiles.iter().position(|p| p == &active_prof) {
                    let _ = SendMessageW(
                        self.ctrls.prof_list,
                        LB_SETCURSEL,
                        Some(WPARAM(idx)),
                        Some(LPARAM(0)),
                    );
                }
                let hide_label = if active_hidden {
                    w!("Unhide")
                } else {
                    w!("Hide")
                };
                let _ = SetWindowTextW(self.ctrls.btn_prof_hide, hide_label);
                let _ = EnableWindow(self.ctrls.btn_prof_hide, self.selected_device.is_some());
            }
            self.profile_names = profiles;
            self.profile_hidden = profile_hidden;

            if let (Some(dev_id), Some(rel)) = (&self.selected_device, img_rel) {
                let key = (dev_id.clone(), rel.clone());
                if self.loaded_image_key.as_ref() != Some(&key) {
                    let full = resolve_image_path(&rel);
                    match load_image_wic(&full) {
                        Ok(img) => {
                            self.ctrls.canvas.set_image(Some(img));
                            self.loaded_image_key = Some(key);
                        }
                        Err(e) => {
                            self.ctrls.canvas.set_image(None);
                            self.loaded_image_key = None;
                            self.set_hint(&format!("Image error: {e}"));
                        }
                    }
                }
            } else {
                self.ctrls.canvas.set_image(None);
                self.loaded_image_key = None;
            }

            if !buttons
                .iter()
                .any(|b| Some(b.id.as_str()) == self.selected_button.as_deref())
            {
                self.selected_button = buttons.first().map(|b| b.id.clone());
            }
            self.populate_binding_list(&buttons, &actions);
            self.ctrls
                .canvas
                .set_data(buttons, actions, self.selected_button.clone());

            drop(_pop);
            self.sync_view_mode();
            self.refresh_ps_targets();
            self.load_editor_from_selected();
            self.update_status();
            self.sync_bypass_flags();
        }

        fn populate_binding_list(
            &mut self,
            buttons: &[ButtonConfig],
            actions: &BTreeMap<String, Action>,
        ) {
            self.binding_ids.clear();
            self.binding_triggers.clear();
            self.binding_labels.clear();
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.binding_list,
                    LB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for btn in buttons {
                    let action = actions.get(&btn.id).unwrap_or(&Action::NoChange);
                    let label = format_binding_row(btn, action);
                    let row_w = wide(&label);
                    let _ = SendMessageW(
                        self.ctrls.binding_list,
                        LB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(row_w.as_ptr() as isize)),
                    );
                    self.binding_ids.push(btn.id.clone());
                    self.binding_triggers.push(btn.trigger);
                    self.binding_labels.push(label);
                }
                if !self.remove_bindings_active {
                    if let Some(idx) = self
                        .selected_button
                        .as_deref()
                        .and_then(|id| self.binding_ids.iter().position(|b| b == id))
                    {
                        let _ = SendMessageW(
                            self.ctrls.binding_list,
                            LB_SETCURSEL,
                            Some(WPARAM(idx)),
                            Some(LPARAM(0)),
                        );
                    }
                }
            }
            self.sync_binding_toolbar_state();
        }

        fn sync_canvas_selection(&self) {
            let (buttons, actions) = if let Some(dev_id) = &self.selected_device {
                self.bridge
                    .config
                    .read()
                    .ok()
                    .and_then(|cfg| {
                        cfg.devices.get(dev_id).map(|d| {
                            let acts = d
                                .profiles
                                .get(&d.active_profile)
                                .cloned()
                                .unwrap_or_default();
                            (d.buttons.clone(), acts)
                        })
                    })
                    .unwrap_or_default()
            } else {
                (Vec::new(), BTreeMap::new())
            };
            self.ctrls
                .canvas
                .set_data(buttons, actions, self.selected_button.clone());
        }

        fn deselect_binding_list(&self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.binding_list,
                    LB_SETCURSEL,
                    Some(WPARAM((-1isize) as usize)),
                    Some(LPARAM(0)),
                );
            }
        }

        fn sync_binding_list_selection(&self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            let idx = self
                .selected_button
                .as_deref()
                .and_then(|id| self.binding_ids.iter().position(|b| b == id));
            unsafe {
                let target = idx.map(|i| i as isize).unwrap_or(-1);
                let _ = SendMessageW(
                    self.ctrls.binding_list,
                    LB_SETCURSEL,
                    Some(WPARAM(target as usize)),
                    Some(LPARAM(0)),
                );
            }
        }

        fn refresh_binding_list_rows(&mut self) {
            let (buttons, actions) = if let Some(dev_id) = &self.selected_device {
                self.bridge
                    .config
                    .read()
                    .ok()
                    .and_then(|cfg| {
                        cfg.devices.get(dev_id).map(|d| {
                            let acts = d
                                .profiles
                                .get(&d.active_profile)
                                .cloned()
                                .unwrap_or_default();
                            (d.buttons.clone(), acts)
                        })
                    })
                    .unwrap_or_default()
            } else {
                (Vec::new(), BTreeMap::new())
            };
            let _pop = PopulatingGuard::enter(&self.populating);
            self.populate_binding_list(&buttons, &actions);
        }

        fn update_binding_list_trigger_held(&self, trigger: InputTrigger) {
            let list = self.ctrls.binding_list;
            let mut any = false;
            for (idx, t) in self.binding_triggers.iter().enumerate() {
                if *t != trigger {
                    continue;
                }
                unsafe {
                    let mut rc = RECT::default();
                    let res = SendMessageW(
                        list,
                        LB_GETITEMRECT,
                        Some(WPARAM(idx)),
                        Some(LPARAM(&mut rc as *mut RECT as isize)),
                    )
                    .0;
                    if res != LB_ERR as isize {
                        let _ = InvalidateRect(Some(list), Some(&rc), false);
                        any = true;
                    }
                }
            }
            if any {
                unsafe {
                    let _ = UpdateWindow(list);
                }
            }
        }

        fn refresh_ps_targets(&mut self) {
            self.ps_device_ids.clear();
            self.ps_device_ids.push(None);
            let mut labels = vec!["(Same device)".to_string()];
            if let Ok(cfg) = self.bridge.config.read() {
                for (id, d) in &cfg.devices {
                    self.ps_device_ids.push(Some(id.clone()));
                    labels.push(d.display_name.clone());
                }
            }
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.combo_ps_device,
                    CB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for l in &labels {
                    let lw = wide(l);
                    let _ = SendMessageW(
                        self.ctrls.combo_ps_device,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(lw.as_ptr() as isize)),
                    );
                }
                let _ = SendMessageW(
                    self.ctrls.combo_ps_device,
                    CB_SETCURSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
            }
            self.refresh_ps_profile_list(None);
        }

        fn refresh_ps_profile_list(&mut self, target_device_override: Option<&str>) {
            let dev_id = target_device_override.or(self.selected_device.as_deref());
            let profiles = dev_id
                .and_then(|id| {
                    self.bridge
                        .config
                        .read()
                        .ok()
                        .and_then(|cfg| cfg.devices.get(id).map(DeviceConfig::ordered_profiles))
                })
                .unwrap_or_default();
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.combo_ps_profile,
                    CB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for p in &profiles {
                    let pw = wide(p);
                    let _ = SendMessageW(
                        self.ctrls.combo_ps_profile,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(pw.as_ptr() as isize)),
                    );
                }
                if !profiles.is_empty() {
                    let _ = SendMessageW(
                        self.ctrls.combo_ps_profile,
                        CB_SETCURSEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    );
                }
            }
            self.ps_profile_names = profiles;
        }

        fn load_editor_from_selected(&mut self) {
            self.cancel_vk_search_timer();
            let _pop = PopulatingGuard::enter(&self.populating);
            let entry = self
                .selected_device
                .as_deref()
                .zip(self.selected_button.as_deref())
                .and_then(|(dev_id, btn_id)| {
                    self.bridge.config.read().ok().and_then(|cfg| {
                        let d = cfg.devices.get(dev_id)?;
                        let b = d.buttons.iter().find(|b| b.id == btn_id)?.clone();
                        let a = d
                            .profiles
                            .get(&d.active_profile)
                            .and_then(|p| p.get(btn_id))
                            .cloned()
                            .unwrap_or(Action::NoChange);
                        Some((b, a))
                    })
                });

            unsafe {
                if let Some((btn, action)) = entry {
                    let tw = wide(&format_trigger_short(&btn.trigger));
                    let _ = SetWindowTextW(self.ctrls.edit_trigger, PCWSTR(tw.as_ptr()));
                    let _ = SendMessageW(
                        self.ctrls.chk_ctrl,
                        BM_SETCHECK,
                        Some(WPARAM(BST_UNCHECKED)),
                        Some(LPARAM(0)),
                    );
                    let _ = SendMessageW(
                        self.ctrls.chk_shift,
                        BM_SETCHECK,
                        Some(WPARAM(BST_UNCHECKED)),
                        Some(LPARAM(0)),
                    );
                    let _ = SendMessageW(
                        self.ctrls.chk_alt,
                        BM_SETCHECK,
                        Some(WPARAM(BST_UNCHECKED)),
                        Some(LPARAM(0)),
                    );
                    let _ = SendMessageW(
                        self.ctrls.chk_win,
                        BM_SETCHECK,
                        Some(WPARAM(BST_UNCHECKED)),
                        Some(LPARAM(0)),
                    );
                    let _ = SetWindowTextW(self.ctrls.edit_shell_cmd, w!(""));
                    let _ = SetWindowTextW(self.ctrls.edit_shell_args, w!(""));
                    let _ = SetWindowTextW(self.ctrls.edit_shell_dir, w!(""));
                    let lbl_w = wide(action.label().unwrap_or(""));
                    let _ = SetWindowTextW(self.ctrls.edit_action_label, PCWSTR(lbl_w.as_ptr()));
                    let _ = SendMessageW(
                        self.ctrls.chk_shell_hide,
                        BM_SETCHECK,
                        Some(WPARAM(BST_CHECKED)),
                        Some(LPARAM(0)),
                    );
                    let default_vk = self.vk_choices.first().map(|(k, _)| *k).unwrap_or(0x41);
                    let _ = SendMessageW(
                        self.ctrls.combo_ps_mode,
                        CB_SETCURSEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    );

                    let type_idx = match &action {
                        Action::NoChange => {
                            self.select_vk(default_vk);
                            0usize
                        }
                        Action::SingleKey { vk, .. } => {
                            self.select_vk(*vk);
                            1
                        }
                        Action::ModifierChord { modifiers, key, .. } => {
                            self.select_vk(*key);
                            for &m in modifiers {
                                let target = match m {
                                    0x11 | 0xA2 | 0xA3 => Some(self.ctrls.chk_ctrl),
                                    0x10 | 0xA0 | 0xA1 => Some(self.ctrls.chk_shift),
                                    0x12 | 0xA4 | 0xA5 => Some(self.ctrls.chk_alt),
                                    0x5B | 0x5C => Some(self.ctrls.chk_win),
                                    _ => None,
                                };
                                if let Some(chk) = target {
                                    let _ = SendMessageW(
                                        chk,
                                        BM_SETCHECK,
                                        Some(WPARAM(BST_CHECKED)),
                                        Some(LPARAM(0)),
                                    );
                                }
                            }
                            1
                        }
                        Action::ProfileSwitch {
                            mode,
                            target_device,
                            ..
                        } => {
                            self.select_vk(default_vk);
                            let dev_idx = target_device
                                .as_deref()
                                .and_then(|td| {
                                    self.ps_device_ids
                                        .iter()
                                        .position(|opt| opt.as_deref() == Some(td))
                                })
                                .unwrap_or(0);
                            let _ = SendMessageW(
                                self.ctrls.combo_ps_device,
                                CB_SETCURSEL,
                                Some(WPARAM(dev_idx)),
                                Some(LPARAM(0)),
                            );
                            self.refresh_ps_profile_list(target_device.as_deref());
                            let mode_idx = match mode {
                                ProfileSwitchMode::NextProfile => 0usize,
                                ProfileSwitchMode::PrevProfile => 1,
                                ProfileSwitchMode::DirectProfile { name } => {
                                    if let Some(pi) =
                                        self.ps_profile_names.iter().position(|p| p == name)
                                    {
                                        let _ = SendMessageW(
                                            self.ctrls.combo_ps_profile,
                                            CB_SETCURSEL,
                                            Some(WPARAM(pi)),
                                            Some(LPARAM(0)),
                                        );
                                    }
                                    2
                                }
                                ProfileSwitchMode::TogglePause => 3,
                                ProfileSwitchMode::TogglePopup => 4,
                            };
                            let _ = SendMessageW(
                                self.ctrls.combo_ps_mode,
                                CB_SETCURSEL,
                                Some(WPARAM(mode_idx)),
                                Some(LPARAM(0)),
                            );
                            2
                        }
                        Action::ShellCommand {
                            command,
                            args,
                            working_dir,
                            hide_window,
                            ..
                        } => {
                            self.select_vk(default_vk);
                            let cw = wide(command);
                            let aw = wide(args.as_deref().unwrap_or(""));
                            let dw = wide(working_dir.as_deref().unwrap_or(""));
                            let _ = SetWindowTextW(self.ctrls.edit_shell_cmd, PCWSTR(cw.as_ptr()));
                            let _ = SetWindowTextW(self.ctrls.edit_shell_args, PCWSTR(aw.as_ptr()));
                            let _ = SetWindowTextW(self.ctrls.edit_shell_dir, PCWSTR(dw.as_ptr()));
                            let hs = if *hide_window {
                                BST_CHECKED
                            } else {
                                BST_UNCHECKED
                            };
                            let _ = SendMessageW(
                                self.ctrls.chk_shell_hide,
                                BM_SETCHECK,
                                Some(WPARAM(hs)),
                                Some(LPARAM(0)),
                            );
                            3
                        }
                    };
                    let _ = SendMessageW(
                        self.ctrls.combo_action,
                        CB_SETCURSEL,
                        Some(WPARAM(type_idx)),
                        Some(LPARAM(0)),
                    );
                } else {
                    let _ = SetWindowTextW(self.ctrls.edit_trigger, w!("(none)"));
                    let _ = SetWindowTextW(self.ctrls.edit_action_label, w!(""));
                    let _ = SendMessageW(
                        self.ctrls.combo_action,
                        CB_SETCURSEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    );
                    let default_vk = self.vk_choices.first().map(|(k, _)| *k).unwrap_or(0x41);
                    self.select_vk(default_vk);
                    let _ = SendMessageW(
                        self.ctrls.combo_ps_mode,
                        CB_SETCURSEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(0)),
                    );
                }
            }
            drop(_pop);
            self.update_editor_visibility();
        }

        fn set_vk_combo_items(&self, items: &[(u16, String)]) {
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.combo_vk,
                    WM_SETREDRAW,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                let _ = SendMessageW(
                    self.ctrls.combo_vk,
                    CB_RESETCONTENT,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                );
                for (_, label) in items {
                    let lw = wide(label);
                    let _ = SendMessageW(
                        self.ctrls.combo_vk,
                        CB_ADDSTRING,
                        Some(WPARAM(0)),
                        Some(LPARAM(lw.as_ptr() as isize)),
                    );
                }
                let _ = SendMessageW(
                    self.ctrls.combo_vk,
                    WM_SETREDRAW,
                    Some(WPARAM(1)),
                    Some(LPARAM(0)),
                );
                let _ = InvalidateRect(Some(self.ctrls.combo_vk), None, true);
            }
        }

        fn cancel_vk_search_timer(&self) {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_VK_SEARCH);
            }
        }

        fn apply_vk_search_filter(&mut self) -> Option<Arc<dyn Fn() + Send + Sync>> {
            let query = get_window_text(self.ctrls.combo_vk);
            let sel = unsafe {
                SendMessageW(
                    self.ctrls.combo_vk,
                    CB_GETEDITSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                )
                .0
            };
            let sel_start = (sel & 0xFFFF) as usize;
            let sel_end = ((sel >> 16) & 0xFFFF) as usize;
            let filtered = filter_vk_choices(&self.vk_choices, &query);
            let show_dropdown = if filtered.is_empty() { 0 } else { 1 };
            self.updating_vk_combo = true;
            {
                let _pop = PopulatingGuard::enter(&self.populating);
                self.set_vk_combo_items(&filtered);
                let qw = wide(&query);
                unsafe {
                    let _ = SendMessageW(
                        self.ctrls.combo_vk,
                        CB_SHOWDROPDOWN,
                        Some(WPARAM(show_dropdown)),
                        Some(LPARAM(0)),
                    );
                    let _ = SetWindowTextW(self.ctrls.combo_vk, PCWSTR(qw.as_ptr()));
                    let _ = SendMessageW(
                        self.ctrls.combo_vk,
                        CB_SETEDITSEL,
                        Some(WPARAM(0)),
                        Some(LPARAM(((sel_end << 16) | sel_start) as isize)),
                    );
                    if let Ok(cur) = LoadCursorW(None, IDC_ARROW) {
                        let _ = SetCursor(Some(cur));
                    }
                }
            }
            self.updating_vk_combo = false;
            self.vk_filtered_choices = filtered;
            if let Some((vk, _)) = self
                .vk_filtered_choices
                .iter()
                .find(|(_, lbl)| lbl.eq_ignore_ascii_case(query.trim()))
            {
                let changed = self.selected_vk != *vk;
                self.selected_vk = *vk;
                if changed && self.selected_button.is_some() {
                    return self.commit_current_button_to_memory(true);
                }
            }
            None
        }

        fn select_vk(&mut self, vk: u16) {
            self.cancel_vk_search_timer();
            let _pop = PopulatingGuard::enter(&self.populating);
            if vk == 0 {
                return;
            }
            let mut choices_changed = false;
            if !self.vk_choices.iter().any(|(k, _)| *k == vk) {
                self.vk_choices.push((vk, vk_name(vk)));
                choices_changed = true;
            }
            self.selected_vk = vk;
            let needs_repopulate = choices_changed || self.vk_filtered_choices != self.vk_choices;
            if needs_repopulate {
                self.vk_filtered_choices = self.vk_choices.clone();
            }
            let idx = self
                .vk_filtered_choices
                .iter()
                .position(|(k, _)| *k == vk)
                .unwrap_or(0);
            self.updating_vk_combo = true;
            if needs_repopulate {
                self.set_vk_combo_items(&self.vk_filtered_choices);
            }
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.combo_vk,
                    CB_SETCURSEL,
                    Some(WPARAM(idx)),
                    Some(LPARAM(0)),
                );
            }
            self.updating_vk_combo = false;
        }

        fn current_action_type_idx(&self) -> isize {
            unsafe {
                SendMessageW(
                    self.ctrls.combo_action,
                    CB_GETCURSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                )
                .0
            }
        }

        fn current_ps_mode_idx(&self) -> isize {
            unsafe {
                SendMessageW(
                    self.ctrls.combo_ps_mode,
                    CB_GETCURSEL,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                )
                .0
            }
        }

        fn update_editor_visibility(&self) {
            let _pop = PopulatingGuard::enter(&self.populating);
            let show = |h: HWND, vis: bool| unsafe {
                let _ = ShowWindow(h, if vis { SW_SHOW } else { SW_HIDE });
            };
            let t = self.current_action_type_idx();
            let is_key = t == 1;
            let is_ps = t == 2;
            let is_shell = t == 3;
            let is_direct = is_ps && self.current_ps_mode_idx() == 2;
            let show_label = self.selected_button.is_some() && t != 0;

            show(self.ctrls.lbl_action_label, show_label);
            show(self.ctrls.edit_action_label, show_label);

            show(self.ctrls.btn_record, is_key);
            show(self.ctrls.lbl_vk, is_key);
            show(self.ctrls.combo_vk, is_key);
            show(self.ctrls.chk_ctrl, is_key);
            show(self.ctrls.chk_shift, is_key);
            show(self.ctrls.chk_alt, is_key);
            show(self.ctrls.chk_win, is_key);

            show(self.ctrls.lbl_ps_mode, is_ps);
            show(self.ctrls.combo_ps_mode, is_ps);
            show(self.ctrls.lbl_ps_profile, is_direct);
            show(self.ctrls.combo_ps_profile, is_direct);
            show(self.ctrls.lbl_ps_device, is_ps);
            show(self.ctrls.combo_ps_device, is_ps);

            show(self.ctrls.lbl_shell_cmd, is_shell);
            show(self.ctrls.edit_shell_cmd, is_shell);
            show(self.ctrls.btn_shell_browse, is_shell);
            show(self.ctrls.lbl_shell_args, is_shell);
            show(self.ctrls.edit_shell_args, is_shell);
            show(self.ctrls.lbl_shell_dir, is_shell);
            show(self.ctrls.edit_shell_dir, is_shell);
            show(self.ctrls.chk_shell_hide, is_shell);
        }

        fn layout(&self, cw: i32, ch: i32) {
            let pad = 8;
            let top_h = 38;
            let bot_h = 38;
            let left_w = 185;
            let right_w = 290;
            let mv = |h: HWND, x: i32, y: i32, w: i32, ht: i32| unsafe {
                let _ = SetWindowPos(h, None, x, y, w.max(10), ht.max(10), SWP_NOZORDER);
            };

            // Top bar
            let dev_w = (cw - 640).clamp(160, 360);
            let mut tx = pad;
            mv(self.ctrls.dev_combo, tx, 8, dev_w, 220);
            tx += dev_w + 6;
            mv(self.ctrls.btn_detect, tx, 7, 96, 26);
            tx += 102;
            mv(self.ctrls.btn_rename_dev, tx, 7, 64, 26);
            tx += 70;
            mv(self.ctrls.btn_load_img, tx, 7, 80, 26);
            tx += 90;
            mv(self.ctrls.chk_swallow, tx, 9, 128, 22);
            tx += 134;
            mv(self.ctrls.chk_canon_numpad, tx, 9, 112, 22);
            tx += 118;
            mv(self.ctrls.chk_pause, tx, 9, 98, 22);

            let body_y = top_h + 4;
            let body_h = (ch - top_h - bot_h - 12).max(160);

            // Left pane: profiles
            let lx = pad;
            mv(self.ctrls.lbl_profiles, lx, body_y, left_w, 18);
            let btns_h = 4 * 28 + 3 * 6;
            let list_h = (body_h - 24 - btns_h - 8).max(80);
            mv(self.ctrls.prof_list, lx, body_y + 22, left_w, list_h);
            let bw = (left_w - 6) / 2;
            let mut by = body_y + 22 + list_h + 8;
            mv(self.ctrls.btn_prof_add, lx, by, bw, 26);
            mv(self.ctrls.btn_prof_copy, lx + bw + 6, by, bw, 26);
            by += 32;
            mv(self.ctrls.btn_prof_rename, lx, by, bw, 26);
            mv(self.ctrls.btn_prof_remove, lx + bw + 6, by, bw, 26);
            by += 32;
            mv(self.ctrls.btn_prof_up, lx, by, bw, 26);
            mv(self.ctrls.btn_prof_down, lx + bw + 6, by, bw, 26);
            by += 32;
            mv(self.ctrls.btn_prof_hide, lx, by, left_w, 26);

            // Center pane toolbar and stacked canvas/list
            let cx = lx + left_w + pad;
            let canvas_w = (cw - left_w - right_w - pad * 4).max(200);
            let mut cbx = cx;
            mv(self.ctrls.btn_add_bindings, cbx, body_y, 100, 26);
            cbx += 106;
            mv(self.ctrls.btn_remove_binding, cbx, body_y, 110, 26);
            cbx += 116;
            mv(self.ctrls.btn_toggle_view, cbx, body_y, 82, 26);
            cbx += 92;
            mv(self.ctrls.chk_edit_layout, cbx, body_y, 92, 26);
            cbx += 98;
            mv(self.ctrls.btn_zoom_out, cbx, body_y, 26, 26);
            cbx += 29;
            mv(self.ctrls.btn_zoom_fit, cbx, body_y, 34, 26);
            cbx += 37;
            mv(self.ctrls.btn_zoom_in, cbx, body_y, 26, 26);
            let center_y = body_y + 32;
            let center_h = (body_h - 32).max(120);
            mv(self.ctrls.canvas.hwnd, cx, center_y, canvas_w, center_h);
            let bar_y = body_y + 32;
            mv(self.ctrls.btn_bind_sort, cx, bar_y, 28, 24);
            mv(self.ctrls.btn_bind_up, cx + 32, bar_y, 28, 24);
            mv(self.ctrls.btn_bind_down, cx + 64, bar_y, 28, 24);
            mv(self.ctrls.lbl_bind_order, cx + 98, body_y + 36, 140, 18);
            let list_y = body_y + 60;
            let list_h = (body_h - 60).max(120);
            mv(self.ctrls.binding_list, cx, list_y, canvas_w, list_h);

            // Right pane: action editor
            let rx = cx + canvas_w + pad;
            let mut ry = body_y;
            mv(self.ctrls.lbl_action_hdr, rx, ry, right_w, 20);
            ry += 24;
            mv(self.ctrls.lbl_trigger, rx, ry + 3, 56, 20);
            mv(self.ctrls.edit_trigger, rx + 58, ry, right_w - 134, 24);
            mv(self.ctrls.btn_learn, rx + right_w - 70, ry - 1, 70, 26);
            ry += 32;
            mv(self.ctrls.lbl_action_type, rx, ry + 3, 76, 20);
            mv(self.ctrls.combo_action, rx + 80, ry, right_w - 80, 220);
            ry += 34;
            mv(self.ctrls.lbl_action_label, rx, ry + 3, 76, 20);
            mv(self.ctrls.edit_action_label, rx + 80, ry, right_w - 80, 24);
            ry += 30;

            // Dynamic section shared origin
            let dy = ry;
            mv(self.ctrls.btn_record, rx, dy, right_w, 28);
            mv(self.ctrls.lbl_vk, rx, dy + 39, 76, 20);
            mv(self.ctrls.combo_vk, rx + 80, dy + 36, right_w - 80, 260);
            mv(self.ctrls.chk_ctrl, rx, dy + 72, 60, 22);
            mv(self.ctrls.chk_shift, rx + 66, dy + 72, 62, 22);
            mv(self.ctrls.chk_alt, rx + 134, dy + 72, 54, 22);
            mv(self.ctrls.chk_win, rx + 194, dy + 72, 60, 22);

            mv(self.ctrls.lbl_ps_mode, rx, dy + 3, 76, 20);
            mv(self.ctrls.combo_ps_mode, rx + 80, dy, right_w - 80, 180);
            mv(self.ctrls.lbl_ps_profile, rx, dy + 37, 76, 20);
            mv(
                self.ctrls.combo_ps_profile,
                rx + 80,
                dy + 34,
                right_w - 80,
                220,
            );
            mv(self.ctrls.lbl_ps_device, rx, dy + 71, 76, 20);
            mv(
                self.ctrls.combo_ps_device,
                rx + 80,
                dy + 68,
                right_w - 80,
                220,
            );

            mv(self.ctrls.lbl_shell_cmd, rx, dy, right_w, 18);
            mv(self.ctrls.edit_shell_cmd, rx, dy + 20, right_w - 76, 24);
            mv(
                self.ctrls.btn_shell_browse,
                rx + right_w - 70,
                dy + 19,
                70,
                26,
            );
            mv(self.ctrls.lbl_shell_args, rx, dy + 50, right_w, 18);
            mv(self.ctrls.edit_shell_args, rx, dy + 70, right_w, 24);
            mv(self.ctrls.lbl_shell_dir, rx, dy + 100, right_w, 18);
            mv(self.ctrls.edit_shell_dir, rx, dy + 120, right_w, 24);
            mv(self.ctrls.chk_shell_hide, rx, dy + 152, right_w, 22);

            mv(self.ctrls.lbl_hint, rx, body_y + body_h - 42, right_w, 38);

            // Bottom bar
            let by_bar = ch - bot_h + 4;
            let right_edge = cw - pad;
            let x_close = right_edge - 76;
            let x_help = x_close - 6 - 26;
            let x_apply = x_help - 6 - 76;
            let x_revert = x_apply - 6 - 108;
            let x_settings = x_revert - 6 - 82;
            mv(
                self.ctrls.lbl_status,
                pad,
                by_bar + 5,
                (x_settings - pad * 2).max(120),
                22,
            );
            mv(self.ctrls.btn_settings, x_settings, by_bar, 82, 28);
            mv(self.ctrls.btn_revert, x_revert, by_bar, 108, 28);
            mv(self.ctrls.btn_apply, x_apply, by_bar, 76, 28);
            mv(self.ctrls.btn_save_help, x_help, by_bar, 26, 28);
            mv(self.ctrls.btn_close, x_close, by_bar, 76, 28);

            unsafe {
                let _ = RedrawWindow(
                    Some(self.hwnd),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
                );
            }
        }

        fn commit_current_button_to_memory(
            &mut self,
            refresh_list_and_canvas: bool,
        ) -> Option<Arc<dyn Fn() + Send + Sync>> {
            let (Some(dev_id), Some(btn_id)) =
                (self.selected_device.clone(), self.selected_button.clone())
            else {
                return None;
            };
            let checked = |h: HWND| unsafe {
                SendMessageW(h, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 as usize
                    == BST_CHECKED
            };
            let label_raw = get_window_text(self.ctrls.edit_action_label);
            let label_trimmed = label_raw.trim();
            let label = if label_trimmed.is_empty() {
                None
            } else {
                Some(label_trimmed.to_string())
            };
            let selected_vk = || -> u16 {
                let query = get_window_text(self.ctrls.combo_vk);
                self.vk_choices
                    .iter()
                    .find(|(_, lbl)| lbl.eq_ignore_ascii_case(query.trim()))
                    .map(|(k, _)| *k)
                    .unwrap_or(self.selected_vk)
            };

            let action = match self.current_action_type_idx() {
                0 => Action::NoChange,
                1 => {
                    let mut modifiers = Vec::new();
                    if checked(self.ctrls.chk_ctrl) {
                        modifiers.push(VK_CONTROL);
                    }
                    if checked(self.ctrls.chk_shift) {
                        modifiers.push(VK_SHIFT);
                    }
                    if checked(self.ctrls.chk_alt) {
                        modifiers.push(VK_MENU);
                    }
                    if checked(self.ctrls.chk_win) {
                        modifiers.push(VK_LWIN);
                    }
                    let key = selected_vk();
                    if modifiers.is_empty() {
                        Action::SingleKey { vk: key, label }
                    } else {
                        Action::ModifierChord {
                            modifiers,
                            key,
                            label,
                        }
                    }
                }
                2 => {
                    let dev_idx = unsafe {
                        SendMessageW(
                            self.ctrls.combo_ps_device,
                            CB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize
                    };
                    let target_device = self
                        .ps_device_ids
                        .get(dev_idx.max(0) as usize)
                        .and_then(|o| o.clone());
                    let mode = match self.current_ps_mode_idx() {
                        0 => ProfileSwitchMode::NextProfile,
                        1 => ProfileSwitchMode::PrevProfile,
                        2 => {
                            let pi = unsafe {
                                SendMessageW(
                                    self.ctrls.combo_ps_profile,
                                    CB_GETCURSEL,
                                    Some(WPARAM(0)),
                                    Some(LPARAM(0)),
                                )
                                .0 as isize
                            };
                            let name = self
                                .ps_profile_names
                                .get(pi.max(0) as usize)
                                .cloned()
                                .unwrap_or_else(|| "Default".into());
                            ProfileSwitchMode::DirectProfile { name }
                        }
                        3 => ProfileSwitchMode::TogglePause,
                        4 => ProfileSwitchMode::TogglePopup,
                        _ => ProfileSwitchMode::TogglePause,
                    };
                    Action::ProfileSwitch {
                        mode,
                        target_device,
                        label,
                    }
                }
                3 => {
                    let cmd = get_window_text(self.ctrls.edit_shell_cmd)
                        .trim()
                        .to_string();
                    let args = get_window_text(self.ctrls.edit_shell_args);
                    let dir = get_window_text(self.ctrls.edit_shell_dir);
                    Action::ShellCommand {
                        command: cmd,
                        args: if args.trim().is_empty() {
                            None
                        } else {
                            Some(args)
                        },
                        working_dir: if dir.trim().is_empty() {
                            None
                        } else {
                            Some(dir)
                        },
                        hide_window: checked(self.ctrls.chk_shell_hide),
                        label,
                    }
                }
                _ => Action::NoChange,
            };

            if let Ok(mut cfg) = self.bridge.config.write() {
                if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                    let prof = dev.active_profile.clone();
                    dev.profiles.entry(prof).or_default().insert(btn_id, action);
                }
            }
            self.mark_unsaved("Updated (unsaved - click Apply to save).");
            if refresh_list_and_canvas {
                self.refresh_binding_list_rows();
                self.sync_canvas_selection();
            }
            Some(Arc::clone(&self.bridge.on_live_edit))
        }

        fn apply_config(&self) {
            self.bridge
                .has_unsaved_changes
                .store(false, Ordering::SeqCst);
            self.bridge.config_saver.request_save();
            self.sync_unsaved_ui();
            self.set_hint("Changes saved to config.toml.");
        }

        fn delete_selected_button(&mut self) -> Option<Arc<dyn Fn() + Send + Sync>> {
            self.stop_modes();
            let (Some(dev_id), Some(btn_id)) =
                (self.selected_device.clone(), self.selected_button.clone())
            else {
                return None;
            };
            if let Ok(mut cfg) = self.bridge.config.write() {
                if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                    dev.buttons.retain(|b| b.id != btn_id);
                    for profile in dev.profiles.values_mut() {
                        profile.remove(&btn_id);
                    }
                }
            }
            self.selected_button = None;
            self.mark_unsaved("Removed button (unsaved - click Apply to save).");
            let cb = Arc::clone(&self.bridge.on_config_applied);
            self.refresh_device_view();
            Some(cb)
        }

        fn remove_binding_by_id(&mut self, btn_id: &str) -> Option<Arc<dyn Fn() + Send + Sync>> {
            let dev_id = self.selected_device.clone()?;
            let removed = if let Ok(mut cfg) = self.bridge.config.write() {
                let dev = cfg.devices.get_mut(&dev_id)?;
                let before = dev.buttons.len();
                dev.buttons.retain(|b| b.id != btn_id);
                if dev.buttons.len() == before {
                    return None;
                }
                for profile in dev.profiles.values_mut() {
                    profile.remove(btn_id);
                }
                true
            } else {
                false
            };
            if !removed {
                return None;
            }
            self.remove_bindings_count += 1;
            let cb = Arc::clone(&self.bridge.on_config_applied);
            self.mark_unsaved(&format!(
                "Removed binding ({} removed, unsaved - click Apply to save).",
                self.remove_bindings_count
            ));
            self.refresh_device_view();
            self.deselect_binding_list();
            Some(cb)
        }

        fn remove_bindings_matching_trigger(
            &mut self,
            dev_id: &str,
            trigger: InputTrigger,
        ) -> Option<Arc<dyn Fn() + Send + Sync>> {
            let removed = if let Ok(mut cfg) = self.bridge.config.write() {
                let dev = cfg.devices.get_mut(dev_id)?;
                let ids: Vec<String> = dev
                    .buttons
                    .iter()
                    .filter(|b| b.trigger == trigger)
                    .map(|b| b.id.clone())
                    .collect();
                if ids.is_empty() {
                    return None;
                }
                dev.buttons.retain(|b| !ids.iter().any(|id| id == &b.id));
                for profile in dev.profiles.values_mut() {
                    for id in &ids {
                        profile.remove(id);
                    }
                }
                ids.len()
            } else {
                return None;
            };
            self.remove_bindings_count += removed;
            let cb = Arc::clone(&self.bridge.on_config_applied);
            self.mark_unsaved(&format!(
                "Removed {} ({} removed, unsaved - click Apply to save).",
                format_trigger_short(&trigger),
                self.remove_bindings_count
            ));
            self.refresh_device_view();
            self.deselect_binding_list();
            Some(cb)
        }

        fn add_binding_trigger(
            &mut self,
            dev_id: &str,
            trigger: InputTrigger,
        ) -> Option<Arc<dyn Fn() + Send + Sync>> {
            let outcome = if let Ok(mut cfg) = self.bridge.config.write() {
                let dev = cfg.devices.get_mut(dev_id)?;
                if let Some(existing) = dev.buttons.iter().find(|b| b.trigger == trigger) {
                    Ok((existing.id.clone(), dev.buttons.len()))
                } else {
                    let id = next_button_id(dev);
                    let rect = auto_grid_rect(dev.buttons.len());
                    dev.buttons.push(ButtonConfig {
                        id: id.clone(),
                        trigger,
                        rect,
                    });
                    Err(id)
                }
            } else {
                return None;
            };
            match outcome {
                Ok((existing_id, total)) => {
                    self.selected_button = Some(existing_id);
                    self.refresh_device_view();
                    self.set_hint(&format!(
                        "Already in list: {} (total: {total})",
                        format_trigger_short(&trigger)
                    ));
                    None
                }
                Err(new_id) => {
                    self.add_bindings_count += 1;
                    self.selected_button = Some(new_id);
                    self.mark_unsaved(&format!(
                        "Added {} ({} added, unsaved). Press more or click Finish Adding.",
                        format_trigger_short(&trigger),
                        self.add_bindings_count
                    ));
                    let cb = Arc::clone(&self.bridge.on_config_applied);
                    self.refresh_device_view();
                    Some(cb)
                }
            }
        }

        fn handle_canvas_event(&mut self, ev: CanvasEvent) -> Option<Arc<dyn Fn() + Send + Sync>> {
            match ev {
                CanvasEvent::Selected(sel) => {
                    if self.remove_bindings_active {
                        if let Some(btn_id) = sel {
                            return self.remove_binding_by_id(&btn_id);
                        }
                        return None;
                    }
                    self.stop_modes();
                    self.selected_button = sel;
                    self.sync_binding_list_selection();
                    self.load_editor_from_selected();
                    self.sync_binding_toolbar_state();
                    None
                }
                CanvasEvent::RectChanged { id, rect } => {
                    if let Some(dev_id) = &self.selected_device {
                        if let Ok(mut cfg) = self.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(dev_id) {
                                if let Some(b) = dev.buttons.iter_mut().find(|b| b.id == id) {
                                    b.rect = rect;
                                }
                            }
                        }
                        self.mark_unsaved("Layout updated (unsaved - click Apply to save).");
                        return Some(Arc::clone(&self.bridge.on_config_applied));
                    }
                    None
                }
                CanvasEvent::CreateButton(rect) => {
                    let Some(dev_id) = self.selected_device.clone() else {
                        self.set_hint("Detect or select a device first.");
                        return None;
                    };
                    let new_id = if let Ok(mut cfg) = self.bridge.config.write() {
                        let dev = cfg.devices.get_mut(&dev_id)?;
                        let id = next_button_id(dev);
                        let default_trigger = match dev.kind {
                            ConfigDeviceKind::WinusbKeyboard => {
                                InputTrigger::Key(crate::input::KeyTrigger {
                                    scancode: 0x00,
                                    extended: false,
                                })
                            }
                            ConfigDeviceKind::Mouse => InputTrigger::Mouse(MouseTrigger::XButton1),
                        };
                        dev.buttons.push(ButtonConfig {
                            id: id.clone(),
                            trigger: default_trigger,
                            rect,
                        });
                        Some(id)
                    } else {
                        None
                    };
                    if let Some(id) = new_id {
                        self.selected_button = Some(id);
                        self.mark_unsaved(
                            "Created button (unsaved - click Apply to save). Click Learn to bind.",
                        );
                        let cb = Arc::clone(&self.bridge.on_config_applied);
                        self.refresh_device_view();
                        return Some(cb);
                    }
                    None
                }
                CanvasEvent::DeleteSelected => self.delete_selected_button(),
            }
        }

        fn handle_record_key_down(
            &mut self,
            vk: u16,
            lparam: isize,
        ) -> (bool, Option<Arc<dyn Fn() + Send + Sync>>) {
            if !self.record_active {
                return (false, None);
            }
            if vk == VK_ESCAPE.0 {
                self.stop_modes();
                self.set_hint("Recording cancelled.");
                return (true, None);
            }
            if let Some(mod_vk) = resolve_modifier_vk(vk, lparam) {
                self.record_pending_mod = Some(mod_vk);
                return (true, None);
            }
            self.record_pending_mod = None;
            let down = |k: u16| unsafe { (GetKeyState(k as i32) as u16 & 0x8000) != 0 };
            let ctrl = down(VK_CONTROL);
            let shift = down(VK_SHIFT);
            let alt = down(VK_MENU);
            let win = down(VK_LWIN) || down(VK_RWIN);

            self.select_vk(vk);
            unsafe {
                let _ = SendMessageW(
                    self.ctrls.combo_action,
                    CB_SETCURSEL,
                    Some(WPARAM(1)),
                    Some(LPARAM(0)),
                );
                let set_chk = |h: HWND, b: bool| {
                    let _ = SendMessageW(
                        h,
                        BM_SETCHECK,
                        Some(WPARAM(if b { BST_CHECKED } else { BST_UNCHECKED })),
                        Some(LPARAM(0)),
                    );
                };
                set_chk(self.ctrls.chk_ctrl, ctrl);
                set_chk(self.ctrls.chk_shift, shift);
                set_chk(self.ctrls.chk_alt, alt);
                set_chk(self.ctrls.chk_win, win);
            }
            self.stop_modes();
            self.update_editor_visibility();
            let cb = self.commit_current_button_to_memory(true);
            self.set_hint(&format!(
                "Recorded {} (unsaved - click Apply to save).",
                vk_name(vk)
            ));
            (true, cb)
        }

        fn handle_record_key_up(
            &mut self,
            vk: u16,
            lparam: isize,
        ) -> (bool, Option<Arc<dyn Fn() + Send + Sync>>) {
            if !self.record_active {
                return (false, None);
            }
            if let (Some(pending), Some(released)) =
                (self.record_pending_mod, resolve_modifier_vk(vk, lparam))
            {
                if pending == released {
                    self.select_vk(pending);
                    unsafe {
                        let _ = SendMessageW(
                            self.ctrls.combo_action,
                            CB_SETCURSEL,
                            Some(WPARAM(1)),
                            Some(LPARAM(0)),
                        );
                        for h in [
                            self.ctrls.chk_ctrl,
                            self.ctrls.chk_shift,
                            self.ctrls.chk_alt,
                            self.ctrls.chk_win,
                        ] {
                            let _ = SendMessageW(
                                h,
                                BM_SETCHECK,
                                Some(WPARAM(BST_UNCHECKED)),
                                Some(LPARAM(0)),
                            );
                        }
                    }
                    self.stop_modes();
                    self.update_editor_visibility();
                    let cb = self.commit_current_button_to_memory(true);
                    self.set_hint(&format!(
                        "Recorded {} (unsaved - click Apply to save).",
                        vk_name(pending)
                    ));
                    return (true, cb);
                }
            }
            (false, None)
        }

        fn build_learn_target(&self) -> Option<LearnTarget> {
            let dev_id = self.selected_device.as_deref()?;
            self.bridge.config.read().ok().and_then(|cfg| {
                cfg.devices.get(dev_id).map(|d| LearnTarget {
                    kind: d.kind,
                    interface_path: d.interface_path.clone(),
                    vid: d.vid.clone(),
                    pid: d.pid.clone(),
                })
            })
        }

        fn apply_learned_trigger(
            &mut self,
            dev_id: &str,
            btn_id: &str,
            trigger: InputTrigger,
        ) -> Arc<dyn Fn() + Send + Sync> {
            if let Ok(mut cfg) = self.bridge.config.write() {
                if let Some(dev) = cfg.devices.get_mut(dev_id) {
                    if let Some(btn) = dev.buttons.iter_mut().find(|b| b.id == btn_id) {
                        btn.trigger = trigger;
                    }
                }
            }
            self.mark_unsaved(&format!(
                "Bound to {} (unsaved - click Apply to save).",
                format_trigger_short(&trigger)
            ));
            let cb = Arc::clone(&self.bridge.on_config_applied);
            self.refresh_device_view();
            cb
        }

        fn set_dialog_open(&mut self, open: bool) {
            if open {
                self.dialog_depth = self.dialog_depth.saturating_add(1);
                self.sync_bypass_flags();
            } else {
                self.dialog_depth = self.dialog_depth.saturating_sub(1);
                self.sync_bypass_flags();
                if self.dialog_depth == 0 && !self.pending_update_events.is_empty() {
                    let hwnd = self.hwnd;
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_APP_UI_EVENT, WPARAM(0), LPARAM(0));
                    }
                }
            }
        }
    }

    fn process_ui_events_dispatch(state: &Rc<RefCell<MainState>>) {
        let (pending_learn, pending_add, deferred_applies, pending_updates, held_list_updates) = {
            let mut st = state.borrow_mut();
            let mut events = Vec::new();
            while let Ok(ev) = st.event_rx.try_recv() {
                events.push(ev);
            }
            let mut captured = None;
            let mut captured_add = None;
            let mut held_list_updates: Vec<InputTrigger> = Vec::new();
            let mut deferred_applies: Vec<Arc<dyn Fn() + Send + Sync>> = Vec::new();
            for ev in events {
                match ev {
                    UiEvent::Refresh => {
                        st.update_status();
                        st.refresh_all();
                        st.sync_unsaved_ui();
                    }
                    u @ (UiEvent::UpdateAvailable { .. }
                    | UiEvent::UpdateUpToDate { .. }
                    | UiEvent::UpdateCheckError { .. }
                    | UiEvent::UpdateInstallFinished { .. }) => {
                        st.pending_update_events.push_back(u);
                    }
                    UiEvent::Input {
                        kind,
                        interface_path,
                        vid,
                        pid,
                        description,
                        trigger,
                        is_down,
                    } => {
                        if let Ok(slot) = st.detect_slot.lock() {
                            if let Some((dlg_hwnd, queue)) = slot.as_ref() {
                                post_detect_event(
                                    *dlg_hwnd,
                                    queue,
                                    DetectInputSignal {
                                        kind,
                                        interface_path: interface_path.clone(),
                                        vid: vid.clone(),
                                        pid: pid.clone(),
                                        description,
                                        trigger,
                                        is_down,
                                    },
                                );
                                continue;
                            }
                        }

                        let matches_selected = st.selected_device.as_deref().is_some_and(|sel| {
                            st.bridge.config.read().ok().is_some_and(|cfg| {
                                cfg.devices.get(sel).is_some_and(|dev| {
                                    if dev.kind != kind {
                                        return false;
                                    }
                                    if !dev.interface_path.is_empty() {
                                        !interface_path.is_empty()
                                            && dev
                                                .interface_path
                                                .eq_ignore_ascii_case(&interface_path)
                                    } else {
                                        match (&dev.vid, &dev.pid, vid.as_deref(), pid.as_deref()) {
                                            (Some(sv), Some(sp), Some(v), Some(p)) => {
                                                sv.eq_ignore_ascii_case(v)
                                                    && sp.eq_ignore_ascii_case(p)
                                            }
                                            _ => false,
                                        }
                                    }
                                })
                            })
                        });
                        if !matches_selected {
                            continue;
                        }

                        let held_changed = if trigger.is_wheel() {
                            false
                        } else if is_down {
                            st.held_triggers.insert(trigger)
                        } else {
                            st.held_triggers.remove(&trigger)
                        };
                        if st.visible && !st.minimized {
                            st.ctrls.canvas.set_trigger_held(trigger, is_down);
                            if held_changed {
                                held_list_updates.push(trigger);
                            }
                        }

                        if st.learn_active && is_down && captured.is_none() {
                            if matches!(trigger, InputTrigger::Mouse(MouseTrigger::Left)) {
                                unsafe {
                                    let mut pt = POINT::default();
                                    let mut btn_rc = RECT::default();
                                    if GetCursorPos(&mut pt).is_ok()
                                        && GetWindowRect(st.ctrls.btn_learn, &mut btn_rc).is_ok()
                                        && PtInRect(&btn_rc, pt).as_bool()
                                    {
                                        continue;
                                    }
                                }
                            }
                            let pair = st.selected_device.clone().zip(st.selected_button.clone());
                            st.stop_modes();
                            if let Some((dev_id, btn_id)) = pair {
                                captured = Some((st.hwnd, dev_id, btn_id, trigger));
                            }
                        } else if st.add_bindings_active
                            && st.dialog_depth == 0
                            && is_down
                            && captured_add.is_none()
                        {
                            if matches!(trigger, InputTrigger::Mouse(MouseTrigger::Left)) {
                                unsafe {
                                    let mut pt = POINT::default();
                                    let mut btn_rc = RECT::default();
                                    if GetCursorPos(&mut pt).is_ok()
                                        && GetWindowRect(st.ctrls.btn_add_bindings, &mut btn_rc)
                                            .is_ok()
                                        && PtInRect(&btn_rc, pt).as_bool()
                                    {
                                        continue;
                                    }
                                }
                            }
                            let Some(dev_id) = st.selected_device.clone() else {
                                continue;
                            };
                            let already_exists = st.bridge.config.read().ok().is_some_and(|cfg| {
                                cfg.devices
                                    .get(&dev_id)
                                    .is_some_and(|d| d.buttons.iter().any(|b| b.trigger == trigger))
                            });
                            if !already_exists
                                && matches!(
                                    trigger,
                                    InputTrigger::Mouse(MouseTrigger::Left | MouseTrigger::Right)
                                )
                            {
                                captured_add = Some((st.hwnd, dev_id, trigger));
                            } else if let Some(cb) = st.add_binding_trigger(&dev_id, trigger) {
                                deferred_applies.push(cb);
                            }
                        } else if st.remove_bindings_active && st.dialog_depth == 0 && is_down {
                            if matches!(trigger, InputTrigger::Mouse(MouseTrigger::Left)) {
                                unsafe {
                                    let mut pt = POINT::default();
                                    let mut rc = RECT::default();
                                    let active_view = if st.show_image_view {
                                        st.ctrls.canvas.hwnd
                                    } else {
                                        st.ctrls.binding_list
                                    };
                                    if GetCursorPos(&mut pt).is_ok()
                                        && ((GetWindowRect(st.ctrls.btn_remove_binding, &mut rc)
                                            .is_ok()
                                            && PtInRect(&rc, pt).as_bool())
                                            || (GetWindowRect(active_view, &mut rc).is_ok()
                                                && PtInRect(&rc, pt).as_bool()))
                                    {
                                        continue;
                                    }
                                }
                            }
                            let Some(dev_id) = st.selected_device.clone() else {
                                continue;
                            };
                            if let Some(cb) = st.remove_bindings_matching_trigger(&dev_id, trigger)
                            {
                                deferred_applies.push(cb);
                            }
                        }
                    }
                }
            }
            let updates = if st.dialog_depth == 0 {
                st.pending_update_events.drain(..).collect()
            } else {
                Vec::new()
            };
            (
                captured,
                captured_add,
                deferred_applies,
                updates,
                held_list_updates,
            )
        };

        if !held_list_updates.is_empty() {
            let st = state.borrow();
            for trigger in held_list_updates {
                st.update_binding_list_trigger_held(trigger);
            }
        }

        for cb in deferred_applies {
            (cb)();
        }

        if !pending_updates.is_empty() {
            handle_update_events_dispatch(state, pending_updates);
        }

        if let Some((hwnd, dev_id, btn_id, trigger)) = pending_learn {
            let apply_cb = if matches!(
                trigger,
                InputTrigger::Mouse(MouseTrigger::Left | MouseTrigger::Right)
            ) {
                state.borrow_mut().set_dialog_open(true);
                let ans = unsafe {
                    MessageBoxW(
                        Some(hwnd),
                        w!("WARNING: You are about to bind Left or Right mouse click.\n\nRemapping primary mouse buttons can make Windows difficult to use if mapped incorrectly. Primary clicks are bypassed while this UI window or its dialogs are active.\n\nDo you want to bind this mouse button?"),
                        w!("Confirm Primary Mouse Binding"),
                        MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                    )
                };
                if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    return;
                }
                let mut st = state.borrow_mut();
                st.set_dialog_open(false);
                if ans != IDYES {
                    st.set_hint("Cancelled primary mouse binding.");
                    return;
                }
                st.apply_learned_trigger(&dev_id, &btn_id, trigger)
            } else {
                state
                    .borrow_mut()
                    .apply_learned_trigger(&dev_id, &btn_id, trigger)
            };
            (apply_cb)();
        }

        if let Some((hwnd, dev_id, trigger)) = pending_add {
            state.borrow_mut().set_dialog_open(true);
            let ans = unsafe {
                MessageBoxW(
                    Some(hwnd),
                    w!("WARNING: You are about to bind Left or Right mouse click.\n\nRemapping primary mouse buttons can make Windows difficult to use if mapped incorrectly. Primary clicks are bypassed while this UI window or its dialogs are active.\n\nDo you want to add this mouse button?"),
                    w!("Confirm Primary Mouse Binding"),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                )
            };
            if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                return;
            }
            let apply_cb = {
                let mut st = state.borrow_mut();
                st.set_dialog_open(false);
                if ans != IDYES {
                    st.set_hint("Cancelled primary mouse binding.");
                    None
                } else if st.add_bindings_active {
                    st.add_binding_trigger(&dev_id, trigger)
                } else {
                    None
                }
            };
            if let Some(cb) = apply_cb {
                (cb)();
            }
        }
    }

    fn open_file_dialog_modal(
        state: &Rc<RefCell<MainState>>,
        filter: &[u16],
        title: &str,
    ) -> Option<PathBuf> {
        let hwnd = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(true);
            st.hwnd
        };
        let mut file_buf = vec![0u16; 1024];
        let title_w = wide(title);
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrTitle: PCWSTR(title_w.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
            ..Default::default()
        };
        let ok = unsafe { GetOpenFileNameW(&mut ofn).as_bool() };
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return None;
        }
        state.borrow_mut().set_dialog_open(false);
        if ok {
            let end = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&file_buf[..end])))
        } else {
            None
        }
    }

    fn handle_update_events_dispatch(state: &Rc<RefCell<MainState>>, events: Vec<UiEvent>) {
        let (hwnd, start_install, on_prompt_done, request_exit) = {
            let st = state.borrow();
            (
                st.hwnd,
                Arc::clone(&st.bridge.on_start_update_install),
                Arc::clone(&st.bridge.on_update_prompt_done),
                Arc::clone(&st.bridge.on_request_exit),
            )
        };
        for ev in events {
            if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                (on_prompt_done)();
                return;
            }
            match ev {
                UiEvent::UpdateAvailable { info, manual: _ } => {
                    let msg = format!(
                        "Update available: {} (current: v{}).\n\nDownload, verify SHA-256 checksum, and install now?",
                        info.tag_name,
                        crate::constants::APP_VERSION
                    );
                    let msg_w = wide(&msg);
                    state.borrow_mut().set_dialog_open(true);
                    let ans = unsafe {
                        MessageBoxW(
                            Some(hwnd),
                            PCWSTR(msg_w.as_ptr()),
                            w!("Update Available"),
                            MB_YESNO | MB_ICONINFORMATION,
                        )
                    };
                    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                        (on_prompt_done)();
                        return;
                    }
                    {
                        let mut st = state.borrow_mut();
                        st.set_dialog_open(false);
                        if ans == IDYES {
                            st.set_hint(&format!("Downloading and verifying {}...", info.tag_name));
                        }
                    }
                    if ans == IDYES {
                        (start_install)(info);
                    } else {
                        (on_prompt_done)();
                    }
                }
                UiEvent::UpdateUpToDate { current } => {
                    let msg_w = wide(&format!("You are up to date (v{current})."));
                    state.borrow_mut().set_dialog_open(true);
                    unsafe {
                        let _ = MessageBoxW(
                            Some(hwnd),
                            PCWSTR(msg_w.as_ptr()),
                            w!("Check for Updates"),
                            MB_OK | MB_ICONINFORMATION,
                        );
                    }
                    if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                        state.borrow_mut().set_dialog_open(false);
                    }
                }
                UiEvent::UpdateCheckError { error } => {
                    let msg_w = wide(&format!("Update check failed: {error}"));
                    state.borrow_mut().set_dialog_open(true);
                    unsafe {
                        let _ = MessageBoxW(
                            Some(hwnd),
                            PCWSTR(msg_w.as_ptr()),
                            w!("Check for Updates"),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                    if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                        state.borrow_mut().set_dialog_open(false);
                    }
                }
                UiEvent::UpdateInstallFinished { version, outcome } => match outcome {
                    Ok(InstallOutcome::ReplacedNeedsRestart {
                        new_exe_path,
                        version,
                    }) => {
                        let msg_w = wide(&format!(
                            "Update {version} verified (SHA-256 OK) and installed. Restart now?"
                        ));
                        state.borrow_mut().set_dialog_open(true);
                        let ans = unsafe {
                            MessageBoxW(
                                Some(hwnd),
                                PCWSTR(msg_w.as_ptr()),
                                w!("Update Installed"),
                                MB_YESNO | MB_ICONINFORMATION,
                            )
                        };
                        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
                            return;
                        }
                        state.borrow_mut().set_dialog_open(false);
                        if ans == IDYES {
                            match spawn_relaunch(&new_exe_path) {
                                Ok(()) => {
                                    (request_exit)();
                                    return;
                                }
                                Err(e) => {
                                    let err_w = wide(&format!(
                                        "Update installed, but failed to relaunch: {e}"
                                    ));
                                    state.borrow_mut().set_dialog_open(true);
                                    unsafe {
                                        let _ = MessageBoxW(
                                            Some(hwnd),
                                            PCWSTR(err_w.as_ptr()),
                                            w!("Relaunch Failed"),
                                            MB_OK | MB_ICONWARNING,
                                        );
                                    }
                                    if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                                        state.borrow_mut().set_dialog_open(false);
                                    }
                                }
                            }
                        } else {
                            state.borrow().set_hint(&format!(
                                "Update {version} installed. Restart to finish."
                            ));
                        }
                    }
                    Ok(InstallOutcome::SavedToDataDir {
                        saved_path,
                        version,
                    }) => {
                        let msg_w = wide(&format!(
                            "Update {version} verified (SHA-256 OK) and saved to:\n{}\n(current folder is read-only).",
                            saved_path.display()
                        ));
                        state.borrow_mut().set_dialog_open(true);
                        unsafe {
                            let _ = MessageBoxW(
                                Some(hwnd),
                                PCWSTR(msg_w.as_ptr()),
                                w!("Update Downloaded"),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                            let mut st = state.borrow_mut();
                            st.set_dialog_open(false);
                            st.set_hint(&format!("Saved {version} to data folder."));
                        }
                    }
                    Err(err) => {
                        let msg_w = wide(&format!("Update {version} failed: {err}"));
                        state.borrow_mut().set_dialog_open(true);
                        unsafe {
                            let _ = MessageBoxW(
                                Some(hwnd),
                                PCWSTR(msg_w.as_ptr()),
                                w!("Update Error"),
                                MB_OK | MB_ICONWARNING,
                            );
                        }
                        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                            let mut st = state.borrow_mut();
                            st.set_dialog_open(false);
                            st.set_hint("Update failed.");
                        }
                    }
                },
                _ => {}
            }
        }
    }

    fn clone_bridge(b: &UiBridge) -> UiBridge {
        UiBridge {
            config: Arc::clone(&b.config),
            config_path: b.config_path.clone(),
            config_saver: b.config_saver.clone(),
            has_unsaved_changes: Arc::clone(&b.has_unsaved_changes),
            config_load_error: b.config_load_error.clone(),
            paused: Arc::clone(&b.paused),
            ui_bypass_lr_mouse: Arc::clone(&b.ui_bypass_lr_mouse),
            ui_capture_events: Arc::clone(&b.ui_capture_events),
            ui_visible: Arc::clone(&b.ui_visible),
            learn_target: Arc::clone(&b.learn_target),
            on_config_applied: Arc::clone(&b.on_config_applied),
            on_live_edit: Arc::clone(&b.on_live_edit),
            on_revert_config: Arc::clone(&b.on_revert_config),
            on_config_cleared: Arc::clone(&b.on_config_cleared),
            on_detect_changed: Arc::clone(&b.on_detect_changed),
            on_toggle_pause: Arc::clone(&b.on_toggle_pause),
            on_check_updates: Arc::clone(&b.on_check_updates),
            on_start_update_install: Arc::clone(&b.on_start_update_install),
            on_update_prompt_done: Arc::clone(&b.on_update_prompt_done),
            on_request_exit: Arc::clone(&b.on_request_exit),
        }
    }

    fn on_detect_device_dispatch(state: &Rc<RefCell<MainState>>) {
        let (hinst, hwnd, font, bridge_snap, slot) = {
            let mut st = state.borrow_mut();
            st.stop_modes();
            st.detect_active = true;
            st.set_dialog_open(true);
            (
                st.hinst,
                st.hwnd,
                st.font,
                clone_bridge(&st.bridge),
                Arc::clone(&st.detect_slot),
            )
        };
        let applied = Arc::clone(&bridge_snap.on_config_applied);
        let choice = detect_device_dialog(hinst, hwnd, font, &bridge_snap, slot);
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        let apply_cb = {
            let mut st = state.borrow_mut();
            st.detect_active = false;
            st.set_dialog_open(false);
            let Some(ch) = choice else {
                return;
            };
            let connected_paths: Vec<String> = match ch.kind {
                ConfigDeviceKind::Mouse => crate::device::enumerate_devices()
                    .map(|reg| {
                        reg.sorted()
                            .into_iter()
                            .filter(|d| d.kind == crate::device::DeviceKind::Mouse)
                            .map(|d| d.interface_path.clone())
                            .collect()
                    })
                    .unwrap_or_default(),
                ConfigDeviceKind::WinusbKeyboard => crate::winusb::enumerate_winusb_devices()
                    .into_iter()
                    .map(|d| d.interface_path)
                    .collect(),
            };
            let chosen_id = if let Ok(mut cfg) = st.bridge.config.write() {
                if let Some((existing_id, fallback)) = cfg.find_device_id_with_presence(
                    ch.kind,
                    &ch.interface_path,
                    ch.vid.as_deref(),
                    ch.pid.as_deref(),
                    |path| connected_paths.iter().any(|p| p.eq_ignore_ascii_case(path)),
                ) {
                    if fallback {
                        cfg.update_interface_path(&existing_id, &ch.interface_path);
                    }
                    existing_id
                } else {
                    let prefix = match ch.kind {
                        ConfigDeviceKind::WinusbKeyboard => "kb",
                        ConfigDeviceKind::Mouse => "mouse",
                    };
                    let vp = match (&ch.vid, &ch.pid) {
                        (Some(v), Some(p)) => {
                            format!("{}_{}", v.to_ascii_lowercase(), p.to_ascii_lowercase())
                        }
                        _ => "dev".into(),
                    };
                    let base = format!("{prefix}_{vp}");
                    let mut id = base.clone();
                    let mut n = 2;
                    while cfg.devices.contains_key(&id) {
                        id = format!("{base}_{n}");
                        n += 1;
                    }
                    let mut profiles = BTreeMap::new();
                    profiles.insert("Default".into(), BTreeMap::new());
                    cfg.devices.insert(
                        id.clone(),
                        DeviceConfig {
                            display_name: ch.suggested_name,
                            kind: ch.kind,
                            interface_path: ch.interface_path,
                            vid: ch.vid,
                            pid: ch.pid,
                            image_path: None,
                            swallow_unmapped: false,
                            canonicalize_numpad: false,
                            hid_aliases: Vec::new(),
                            active_profile: "Default".into(),
                            profile_order: vec!["Default".into()],
                            hidden_profiles: Vec::new(),
                            buttons: Vec::new(),
                            profiles,
                        },
                    );
                    id
                }
            } else {
                return;
            };
            st.selected_device = Some(chosen_id.clone());
            st.selected_button = None;
            st.held_triggers.clear();
            st.ctrls.canvas.clear_held();
            st.select_device_default_view(&chosen_id);
            st.mark_unsaved("Device added (unsaved - click Apply to save).");
            st.refresh_all();
            applied
        };
        (apply_cb)();
    }

    fn on_rename_device_dispatch(state: &Rc<RefCell<MainState>>) {
        let Some((hinst, hwnd, font, dev_id, current)) = ({
            let mut st = state.borrow_mut();
            let Some(dev_id) = st.selected_device.clone() else {
                return;
            };
            let current = st
                .bridge
                .config
                .read()
                .ok()
                .and_then(|cfg| cfg.devices.get(&dev_id).map(|d| d.display_name.clone()))
                .unwrap_or_default();
            st.set_dialog_open(true);
            Some((st.hinst, st.hwnd, st.font, dev_id, current))
        }) else {
            return;
        };
        let next = prompt_text_dialog(
            hinst,
            hwnd,
            font,
            "Rename Device",
            "Enter display name:",
            &current,
        );
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        let apply_cb = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(false);
            if let Some(name) = next {
                if let Ok(mut cfg) = st.bridge.config.write() {
                    if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                        dev.display_name = name;
                    }
                }
                st.mark_unsaved("Device renamed (unsaved - click Apply to save).");
                let cb = Arc::clone(&st.bridge.on_config_applied);
                st.refresh_all();
                Some(cb)
            } else {
                None
            }
        };
        if let Some(cb) = apply_cb {
            (cb)();
        }
    }

    fn on_load_image_dispatch(state: &Rc<RefCell<MainState>>) {
        let Some(dev_id) = ({
            let st = state.borrow();
            let id = st.selected_device.clone();
            if id.is_none() {
                st.set_hint("Select a device before loading an image.");
            }
            id
        }) else {
            return;
        };
        let filter: Vec<u16> =
            "Images (*.png;*.bmp;*.jpg;*.jpeg)\0*.png;*.bmp;*.jpg;*.jpeg\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let Some(src) = open_file_dialog_modal(state, &filter, "Select Device Image") else {
            return;
        };
        match copy_image_to_assets(&src, &assets_dir(), &dev_id) {
            Ok(rel) => {
                let apply_cb = {
                    let mut st = state.borrow_mut();
                    if let Ok(mut cfg) = st.bridge.config.write() {
                        if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                            dev.image_path = Some(rel);
                        }
                    }
                    st.loaded_image_key = None;
                    st.show_image_view = true;
                    st.mark_unsaved("Loaded device image (unsaved - click Apply to save).");
                    let cb = Arc::clone(&st.bridge.on_config_applied);
                    st.refresh_device_view();
                    cb
                };
                (apply_cb)();
            }
            Err(e) => {
                let hwnd = {
                    let mut st = state.borrow_mut();
                    st.set_dialog_open(true);
                    st.hwnd
                };
                let mw = wide(&e);
                unsafe {
                    let _ = MessageBoxW(
                        Some(hwnd),
                        PCWSTR(mw.as_ptr()),
                        w!("Load Image Failed"),
                        MB_OK | MB_ICONWARNING,
                    );
                }
                if unsafe { IsWindow(Some(hwnd)).as_bool() } {
                    state.borrow_mut().set_dialog_open(false);
                }
            }
        }
    }

    fn on_profile_add_dispatch(state: &Rc<RefCell<MainState>>) {
        let Some((hinst, hwnd, font, dev_id)) = ({
            let mut st = state.borrow_mut();
            let Some(dev_id) = st.selected_device.clone() else {
                return;
            };
            st.set_dialog_open(true);
            Some((st.hinst, st.hwnd, st.font, dev_id))
        }) else {
            return;
        };
        let name = prompt_text_dialog(hinst, hwnd, font, "Add Profile", "Profile name:", "");
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        let apply_cb = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(false);
            let Some(name) = name else {
                return;
            };
            let mut added = false;
            if let Ok(mut cfg) = st.bridge.config.write() {
                if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                    if !dev.profiles.contains_key(&name) {
                        dev.profiles.insert(name.clone(), BTreeMap::new());
                        dev.profile_order.push(name.clone());
                        dev.active_profile = name;
                        added = true;
                    }
                }
            }
            if !added {
                return;
            }
            st.mark_unsaved("Profile added (unsaved - click Apply to save).");
            let cb = Arc::clone(&st.bridge.on_config_applied);
            st.refresh_device_view();
            cb
        };
        (apply_cb)();
    }

    fn on_profile_copy_dispatch(state: &Rc<RefCell<MainState>>) {
        let Some((hinst, hwnd, font, dev_id, cur, map)) = ({
            let mut st = state.borrow_mut();
            let Some(dev_id) = st.selected_device.clone() else {
                return;
            };
            let pair = st.bridge.config.read().ok().and_then(|cfg| {
                let d = cfg.devices.get(&dev_id)?;
                Some((
                    d.active_profile.clone(),
                    d.profiles
                        .get(&d.active_profile)
                        .cloned()
                        .unwrap_or_default(),
                ))
            });
            let Some((cur, map)) = pair else {
                return;
            };
            st.set_dialog_open(true);
            Some((st.hinst, st.hwnd, st.font, dev_id, cur, map))
        }) else {
            return;
        };
        let next = prompt_text_dialog(
            hinst,
            hwnd,
            font,
            "Copy Profile",
            "New profile name:",
            &format!("{cur} Copy"),
        );
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        let apply_cb = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(false);
            let Some(name) = next else {
                return;
            };
            let mut copied = false;
            if let Ok(mut cfg) = st.bridge.config.write() {
                if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                    if !dev.profiles.contains_key(&name) {
                        dev.profiles.insert(name.clone(), map);
                        dev.profile_order.push(name.clone());
                        dev.active_profile = name;
                        copied = true;
                    }
                }
            }
            if !copied {
                return;
            }
            st.mark_unsaved("Profile copied (unsaved - click Apply to save).");
            let cb = Arc::clone(&st.bridge.on_config_applied);
            st.refresh_device_view();
            cb
        };
        (apply_cb)();
    }

    fn on_profile_rename_dispatch(state: &Rc<RefCell<MainState>>) {
        let Some((hinst, hwnd, font, dev_id, cur)) = ({
            let mut st = state.borrow_mut();
            let Some(dev_id) = st.selected_device.clone() else {
                return;
            };
            let cur = st
                .bridge
                .config
                .read()
                .ok()
                .and_then(|cfg| cfg.devices.get(&dev_id).map(|d| d.active_profile.clone()))
                .unwrap_or_default();
            if cur.is_empty() {
                return;
            }
            st.set_dialog_open(true);
            Some((st.hinst, st.hwnd, st.font, dev_id, cur))
        }) else {
            return;
        };
        let next = prompt_text_dialog(
            hinst,
            hwnd,
            font,
            "Rename Profile",
            "New profile name:",
            &cur,
        );
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        let apply_cb = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(false);
            let Some(name) = next else {
                return;
            };
            let renamed = st
                .bridge
                .config
                .write()
                .ok()
                .is_some_and(|mut cfg| cfg.rename_profile(&dev_id, &cur, &name));
            if !renamed {
                return;
            }
            st.mark_unsaved("Profile renamed (unsaved - click Apply to save).");
            let cb = Arc::clone(&st.bridge.on_config_applied);
            st.refresh_device_view();
            cb
        };
        (apply_cb)();
    }

    fn on_settings_dispatch(state: &Rc<RefCell<MainState>>) {
        let (hinst, hwnd, font, bridge_snap) = {
            let mut st = state.borrow_mut();
            st.stop_modes();
            st.set_dialog_open(true);
            (st.hinst, st.hwnd, st.font, clone_bridge(&st.bridge))
        };
        let check_cb = Arc::clone(&bridge_snap.on_check_updates);
        let out = settings_dialog(hinst, hwnd, font, &bridge_snap);
        if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
            return;
        }
        {
            let mut st = state.borrow_mut();
            st.set_dialog_open(false);
            if out.cleared {
                st.bridge.has_unsaved_changes.store(false, Ordering::SeqCst);
                st.selected_device = None;
                st.selected_button = None;
                st.loaded_image_key = None;
                st.show_image_view = false;
                st.held_triggers.clear();
                st.reset_edit_layout();
                st.ctrls.canvas.clear_held();
                st.ctrls.canvas.set_image(None);
                st.refresh_all();
                st.sync_unsaved_ui();
                st.set_hint("All data cleared.");
            } else if out.saved {
                st.set_hint("Settings saved.");
            } else if out.check_updates_requested {
                st.set_hint("Checking for updates...");
            }
        }
        if out.check_updates_requested {
            (check_cb)();
        }
    }

    fn hide_to_tray_dispatch(state: &Rc<RefCell<MainState>>) {
        let hwnd = {
            let mut st = state.borrow_mut();
            st.stop_modes();
            st.reset_edit_layout();
            st.visible = false;
            st.active = false;
            st.held_triggers.clear();
            st.ctrls.canvas.clear_held();
            st.sync_bypass_flags();
            st.hwnd
        };
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }

    fn show_and_focus_dispatch(state: &Rc<RefCell<MainState>>) {
        let hwnd = {
            let mut st = state.borrow_mut();
            st.visible = true;
            st.active = true;
            st.minimized = false;
            st.sync_bypass_flags();
            st.hwnd
        };
        unsafe {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
            state.borrow_mut().refresh_all();
            maybe_show_startup_notices(state);
        }
    }

    fn show_notice_box(
        state: &Rc<RefCell<MainState>>,
        title: PCWSTR,
        body: &str,
        flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
    ) {
        let hwnd = {
            let mut st = state.borrow_mut();
            st.set_dialog_open(true);
            st.hwnd
        };
        let text_w = wide(body);
        unsafe {
            let _ = MessageBoxW(Some(hwnd), PCWSTR(text_w.as_ptr()), title, flags);
        }
        if unsafe { IsWindow(Some(hwnd)).as_bool() } {
            state.borrow_mut().set_dialog_open(false);
        }
    }

    fn maybe_show_startup_notices(state: &Rc<RefCell<MainState>>) {
        if let Some(notice) = crate::config::take_fallback_notice() {
            show_notice_box(
                state,
                w!("Storage Location Notice"),
                &notice,
                MB_OK | MB_ICONINFORMATION,
            );
        }
        let cfg_err = state.borrow_mut().bridge.config_load_error.take();
        if let Some(err) = cfg_err {
            show_notice_box(state, w!("Config Load Error"), &err, MB_OK | MB_ICONWARNING);
        }
    }

    fn handle_command_dispatch(state: &Rc<RefCell<MainState>>, id: u16, code: u16) {
        match (id, code) {
            (ID_BTN_DETECT, c) if c == BN_CLICKED as u16 => {
                on_detect_device_dispatch(state);
                return;
            }
            (ID_BTN_RENAME_DEV, c) if c == BN_CLICKED as u16 => {
                on_rename_device_dispatch(state);
                return;
            }
            (ID_BTN_LOAD_IMG, c) if c == BN_CLICKED as u16 => {
                on_load_image_dispatch(state);
                return;
            }
            (ID_BTN_PROF_ADD, c) if c == BN_CLICKED as u16 => {
                on_profile_add_dispatch(state);
                return;
            }
            (ID_BTN_PROF_COPY, c) if c == BN_CLICKED as u16 => {
                on_profile_copy_dispatch(state);
                return;
            }
            (ID_BTN_PROF_RENAME, c) if c == BN_CLICKED as u16 => {
                on_profile_rename_dispatch(state);
                return;
            }
            (ID_BTN_SHELL_BROWSE, c) if c == BN_CLICKED as u16 => {
                let filter: Vec<u16> =
                    "Executables (*.exe;*.cmd;*.bat;*.ps1)\0*.exe;*.cmd;*.bat;*.ps1\0All Files (*.*)\0*.*\0\0"
                        .encode_utf16()
                        .collect();
                if let Some(p) = open_file_dialog_modal(state, &filter, "Select Command") {
                    let apply_cb = {
                        let mut st = state.borrow_mut();
                        let pop = PopulatingGuard::enter(&st.populating);
                        let pw = wide(&p.display().to_string());
                        unsafe {
                            let _ = SetWindowTextW(st.ctrls.edit_shell_cmd, PCWSTR(pw.as_ptr()));
                        }
                        drop(pop);
                        if st.selected_button.is_some() {
                            st.commit_current_button_to_memory(true)
                        } else {
                            None
                        }
                    };
                    if let Some(cb) = apply_cb {
                        (cb)();
                    }
                }
                return;
            }
            (ID_BTN_SETTINGS, c) if c == BN_CLICKED as u16 => {
                on_settings_dispatch(state);
                return;
            }
            (ID_BTN_REVERT, c) if c == BN_CLICKED as u16 => {
                let revert_cb = {
                    let mut st = state.borrow_mut();
                    st.stop_modes();
                    st.reset_edit_layout();
                    Arc::clone(&st.bridge.on_revert_config)
                };
                let result = (revert_cb)();
                let mut st = state.borrow_mut();
                match result {
                    Ok(()) => {
                        st.refresh_all();
                        st.sync_unsaved_ui();
                        st.set_hint("Reverted to last saved config.");
                    }
                    Err(e) => {
                        st.set_hint(&format!("Revert failed: {e}"));
                    }
                }
                return;
            }
            (ID_BTN_SAVE_HELP, c) if c == BN_CLICKED as u16 => {
                show_notice_box(
                    state,
                    w!("Saving & Reverting Changes"),
                    "Changes in this window take effect immediately in memory so you can test bindings right away.\n\nClick Apply to save your changes permanently to config.toml.\n\nClick Revert Changes (or exit EXIR from the tray without clicking Apply) to discard unsaved changes.\n\nClosing this window hides EXIR to the system tray while keeping your live edits active.",
                    MB_OK | MB_ICONINFORMATION,
                );
                return;
            }
            (ID_BTN_APPLY, c) if c == BN_CLICKED as u16 => {
                let apply_cb = {
                    let st = state.borrow();
                    st.apply_config();
                    Arc::clone(&st.bridge.on_config_applied)
                };
                (apply_cb)();
                return;
            }
            (ID_BTN_CLOSE, c) if c == BN_CLICKED as u16 => {
                hide_to_tray_dispatch(state);
                return;
            }
            _ => {}
        }

        let mut deferred_apply: Option<Arc<dyn Fn() + Send + Sync>> = None;
        {
            let mut st = state.borrow_mut();
            match (id, code) {
                (ID_DEV_COMBO, c) if c == CBN_SELCHANGE as u16 => {
                    let idx = unsafe {
                        SendMessageW(
                            st.ctrls.dev_combo,
                            CB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize
                    };
                    if idx >= 0 && (idx as usize) < st.device_ids.len() {
                        let next_id = st.device_ids[idx as usize].clone();
                        st.stop_modes();
                        st.held_triggers.clear();
                        st.ctrls.canvas.clear_held();
                        st.selected_device = Some(next_id.clone());
                        st.selected_button = None;
                        st.select_device_default_view(&next_id);
                        st.refresh_device_view();
                    }
                }
                (ID_BINDING_LIST, c) if c == LBN_SELCHANGE as u16 => {
                    let idx = unsafe {
                        SendMessageW(
                            st.ctrls.binding_list,
                            LB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize
                    };
                    if idx >= 0 {
                        if let Some(btn_id) = st.binding_ids.get(idx as usize).cloned() {
                            if st.remove_bindings_active {
                                deferred_apply = st.remove_binding_by_id(&btn_id);
                            } else if st.selected_button.as_deref() != Some(btn_id.as_str()) {
                                st.stop_modes();
                                st.selected_button = Some(btn_id);
                                st.sync_canvas_selection();
                                st.load_editor_from_selected();
                                st.sync_binding_toolbar_state();
                            }
                        }
                    }
                }
                (ID_BTN_ADD_BINDINGS, c) if c == BN_CLICKED as u16 => {
                    if st.add_bindings_active {
                        let count = st.add_bindings_count;
                        st.stop_modes();
                        st.set_hint(&format!("Finished adding ({count} added)."));
                    } else if st.selected_device.is_some() {
                        st.stop_modes();
                        st.add_bindings_active = true;
                        st.add_bindings_count = 0;
                        if let Ok(mut lt) = st.bridge.learn_target.write() {
                            *lt = st.build_learn_target();
                        }
                        unsafe {
                            let _ = SetWindowTextW(st.ctrls.btn_add_bindings, w!("Finish Adding"));
                        }
                        st.sync_bypass_flags();
                        st.set_hint(
                            "Press keys/buttons on this device to add them. Click Finish Adding (or Esc) when done.",
                        );
                    } else {
                        st.set_hint("Detect or select a device first.");
                    }
                }
                (ID_BTN_REMOVE_BINDING, c) if c == BN_CLICKED as u16 => {
                    if st.remove_bindings_active {
                        let count = st.remove_bindings_count;
                        st.stop_modes();
                        st.set_hint(&format!("Finished removing ({count} removed)."));
                    } else if st.selected_device.is_some() {
                        st.stop_modes();
                        st.remove_bindings_active = true;
                        st.remove_bindings_count = 0;
                        if let Ok(mut lt) = st.bridge.learn_target.write() {
                            *lt = st.build_learn_target();
                        }
                        unsafe {
                            let _ =
                                SetWindowTextW(st.ctrls.btn_remove_binding, w!("Finish Removing"));
                            let _ = SendMessageW(
                                st.ctrls.binding_list,
                                LB_SETCURSEL,
                                Some(WPARAM((-1isize) as usize)),
                                Some(LPARAM(0)),
                            );
                        }
                        st.sync_binding_toolbar_state();
                        st.sync_bypass_flags();
                        st.set_hint(
                            "Press keys/buttons on this device (or click in list) to remove them. Click Finish Removing (or Esc) when done.",
                        );
                    } else {
                        st.set_hint("Detect or select a device first.");
                    }
                }
                (ID_BTN_TOGGLE_VIEW, c) if c == BN_CLICKED as u16 => {
                    st.show_image_view = !st.show_image_view;
                    if !st.show_image_view {
                        st.reset_edit_layout();
                        st.refresh_binding_list_rows();
                    }
                    st.sync_view_mode();
                    st.sync_bypass_flags();
                }
                (ID_PROF_LIST, c) if c == LBN_SELCHANGE as u16 => {
                    let idx = unsafe {
                        SendMessageW(
                            st.ctrls.prof_list,
                            LB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize
                    };
                    if let (Some(dev_id), Some(name)) = (
                        st.selected_device.clone(),
                        st.profile_names.get(idx.max(0) as usize).cloned(),
                    ) {
                        let mut changed = false;
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                if dev.active_profile != name {
                                    dev.active_profile = name;
                                    changed = true;
                                }
                            }
                        }
                        if changed {
                            st.mark_unsaved("Profile switched (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_live_edit));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_COMBO_ACTION, c) if c == CBN_SELCHANGE as u16 => {
                    st.update_editor_visibility();
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_EDIT_ACTION_LABEL, c) if c == EN_CHANGE as u16 => {
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_COMBO_PS_MODE, c) if c == CBN_SELCHANGE as u16 => {
                    st.update_editor_visibility();
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_COMBO_PS_PROFILE, c) if c == CBN_SELCHANGE as u16 => {
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_CHK_CTRL, c)
                | (ID_CHK_SHIFT, c)
                | (ID_CHK_ALT, c)
                | (ID_CHK_WIN, c)
                | (ID_CHK_SHELL_HIDE, c)
                    if c == BN_CLICKED as u16 =>
                {
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_EDIT_SHELL_CMD, c) | (ID_EDIT_SHELL_ARGS, c) | (ID_EDIT_SHELL_DIR, c)
                    if c == EN_CHANGE as u16 =>
                {
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_COMBO_VK, c) if c == CBN_EDITCHANGE as u16 => {
                    if !st.updating_vk_combo && !st.populating.get() {
                        unsafe {
                            let _ = SetTimer(
                                Some(st.hwnd),
                                TIMER_VK_SEARCH,
                                VK_SEARCH_DEBOUNCE_MS,
                                None,
                            );
                        }
                    }
                }
                (ID_COMBO_VK, c) if c == CBN_SELCHANGE as u16 => {
                    if !st.updating_vk_combo {
                        st.cancel_vk_search_timer();
                        let idx = unsafe {
                            SendMessageW(
                                st.ctrls.combo_vk,
                                CB_GETCURSEL,
                                Some(WPARAM(0)),
                                Some(LPARAM(0)),
                            )
                            .0 as isize
                        };
                        if idx >= 0 {
                            if let Some((vk, _)) = st.vk_filtered_choices.get(idx as usize) {
                                st.selected_vk = *vk;
                                if st.selected_button.is_some() {
                                    deferred_apply = st.commit_current_button_to_memory(true);
                                }
                            }
                        }
                    }
                }
                (ID_COMBO_VK, c) if c == CBN_KILLFOCUS as u16 || c == CBN_CLOSEUP as u16 => {
                    if !st.updating_vk_combo {
                        st.cancel_vk_search_timer();
                        let prev_vk = st.selected_vk;
                        let mut matched = false;
                        if c == CBN_CLOSEUP as u16 {
                            let idx = unsafe {
                                SendMessageW(
                                    st.ctrls.combo_vk,
                                    CB_GETCURSEL,
                                    Some(WPARAM(0)),
                                    Some(LPARAM(0)),
                                )
                                .0 as isize
                            };
                            if idx >= 0 {
                                if let Some((vk, _)) = st.vk_filtered_choices.get(idx as usize) {
                                    st.selected_vk = *vk;
                                    matched = true;
                                }
                            }
                        }
                        if !matched {
                            let query = get_window_text(st.ctrls.combo_vk);
                            if let Some((vk, _)) = st
                                .vk_choices
                                .iter()
                                .find(|(_, lbl)| lbl.eq_ignore_ascii_case(query.trim()))
                            {
                                st.selected_vk = *vk;
                            }
                        }
                        let vk = st.selected_vk;
                        st.select_vk(vk);
                        if vk != prev_vk && st.selected_button.is_some() {
                            deferred_apply = st.commit_current_button_to_memory(true);
                        }
                    }
                }
                (ID_COMBO_PS_DEVICE, c) if c == CBN_SELCHANGE as u16 => {
                    let idx = unsafe {
                        SendMessageW(
                            st.ctrls.combo_ps_device,
                            CB_GETCURSEL,
                            Some(WPARAM(0)),
                            Some(LPARAM(0)),
                        )
                        .0 as isize
                    };
                    let target = st
                        .ps_device_ids
                        .get(idx.max(0) as usize)
                        .and_then(|o| o.clone());
                    st.refresh_ps_profile_list(target.as_deref());
                    if st.selected_button.is_some() {
                        deferred_apply = st.commit_current_button_to_memory(true);
                    }
                }
                (ID_BTN_ZOOM_OUT, c) if c == BN_CLICKED as u16 => {
                    let next = st.ctrls.canvas.zoom() - 0.15;
                    st.ctrls.canvas.set_zoom(next);
                }
                (ID_BTN_ZOOM_FIT, c) if c == BN_CLICKED as u16 => {
                    st.ctrls.canvas.set_zoom(1.0);
                }
                (ID_BTN_ZOOM_IN, c) if c == BN_CLICKED as u16 => {
                    let next = st.ctrls.canvas.zoom() + 0.15;
                    st.ctrls.canvas.set_zoom(next);
                }
                (ID_CHK_EDIT_LAYOUT, c) if c == BN_CLICKED as u16 => {
                    let on = !st.edit_layout;
                    st.edit_layout = on;
                    st.ctrls.canvas.set_edit_layout(on);
                    let label = if on {
                        w!("Done Editing")
                    } else {
                        w!("Edit Layout")
                    };
                    unsafe {
                        let _ = SetWindowTextW(st.ctrls.chk_edit_layout, label);
                    }
                    st.sync_bypass_flags();
                }
                (ID_CHK_SWALLOW, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let on = unsafe {
                            SendMessageW(
                                st.ctrls.chk_swallow,
                                BM_GETCHECK,
                                Some(WPARAM(0)),
                                Some(LPARAM(0)),
                            )
                            .0 as usize
                                == BST_CHECKED
                        };
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                dev.swallow_unmapped = on;
                            }
                        }
                        st.mark_unsaved(
                            "Updated Swallow Unmapped (unsaved - click Apply to save).",
                        );
                        deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                    }
                }
                (ID_CHK_PAUSE, c) if c == BN_CLICKED as u16 => {
                    deferred_apply = Some(Arc::clone(&st.bridge.on_toggle_pause));
                }
                (ID_CHK_CANON_NUMPAD, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let on = unsafe {
                            SendMessageW(
                                st.ctrls.chk_canon_numpad,
                                BM_GETCHECK,
                                Some(WPARAM(0)),
                                Some(LPARAM(0)),
                            )
                            .0 as usize
                                == BST_CHECKED
                        };
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                if dev.kind == ConfigDeviceKind::WinusbKeyboard {
                                    dev.canonicalize_numpad = on;
                                }
                            }
                        }
                        st.mark_unsaved("Updated Ignore NumLock (unsaved - click Apply to save).");
                        deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                    }
                }
                (ID_BTN_PROF_REMOVE, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let mut removed = false;
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                if dev.profiles.len() > 1 {
                                    let cur = dev.active_profile.clone();
                                    dev.profiles.remove(&cur);
                                    dev.profile_order.retain(|p| p != &cur);
                                    dev.hidden_profiles.retain(|p| p != &cur);
                                    if let Some(next) = dev.ordered_profiles().first().cloned() {
                                        dev.active_profile = next;
                                    }
                                    removed = true;
                                }
                            }
                        }
                        if removed {
                            st.mark_unsaved("Profile removed (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_live_edit));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_BIND_SORT, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let sorted_asc = if let Ok(mut cfg) = st.bridge.config.write() {
                            cfg.devices.get_mut(&dev_id).and_then(|dev| {
                                dev.toggle_sort_buttons_by_label(format_trigger_short)
                            })
                        } else {
                            None
                        };
                        if let Some(asc) = sorted_asc {
                            let msg = if asc {
                                "Sorted bindings A-Z (unsaved - click Apply to save)."
                            } else {
                                "Sorted bindings Z-A (unsaved - click Apply to save)."
                            };
                            st.mark_unsaved(msg);
                            deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_BIND_UP, c) if c == BN_CLICKED as u16 => {
                    if let (Some(dev_id), Some(btn_id)) =
                        (st.selected_device.clone(), st.selected_button.clone())
                    {
                        let changed = if let Ok(mut cfg) = st.bridge.config.write() {
                            cfg.devices
                                .get_mut(&dev_id)
                                .is_some_and(|dev| dev.move_button(&btn_id, -1))
                        } else {
                            false
                        };
                        if changed {
                            st.mark_unsaved("Reordered bindings (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_BIND_DOWN, c) if c == BN_CLICKED as u16 => {
                    if let (Some(dev_id), Some(btn_id)) =
                        (st.selected_device.clone(), st.selected_button.clone())
                    {
                        let changed = if let Ok(mut cfg) = st.bridge.config.write() {
                            cfg.devices
                                .get_mut(&dev_id)
                                .is_some_and(|dev| dev.move_button(&btn_id, 1))
                        } else {
                            false
                        };
                        if changed {
                            st.mark_unsaved("Reordered bindings (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_PROF_UP, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let mut changed = false;
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                let mut order = dev.ordered_profiles();
                                if let Some(idx) =
                                    order.iter().position(|p| p == &dev.active_profile)
                                {
                                    if idx > 0 {
                                        order.swap(idx, idx - 1);
                                        dev.profile_order = order;
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            st.mark_unsaved("Reordered profiles (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_live_edit));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_PROF_DOWN, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        let mut changed = false;
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                let mut order = dev.ordered_profiles();
                                if let Some(idx) =
                                    order.iter().position(|p| p == &dev.active_profile)
                                {
                                    if idx + 1 < order.len() {
                                        order.swap(idx, idx + 1);
                                        dev.profile_order = order;
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            st.mark_unsaved("Reordered profiles (unsaved - click Apply to save).");
                            deferred_apply = Some(Arc::clone(&st.bridge.on_live_edit));
                            st.refresh_device_view();
                        }
                    }
                }
                (ID_BTN_PROF_HIDE, c) if c == BN_CLICKED as u16 => {
                    if let Some(dev_id) = st.selected_device.clone() {
                        if let Ok(mut cfg) = st.bridge.config.write() {
                            if let Some(dev) = cfg.devices.get_mut(&dev_id) {
                                let cur = dev.active_profile.clone();
                                dev.toggle_profile_hidden(&cur);
                            }
                        }
                        st.mark_unsaved(
                            "Updated profile visibility (unsaved - click Apply to save).",
                        );
                        deferred_apply = Some(Arc::clone(&st.bridge.on_config_applied));
                        st.refresh_device_view();
                    }
                }
                (ID_BTN_LEARN, c) if c == BN_CLICKED as u16 => {
                    if st.learn_active {
                        st.stop_modes();
                        st.set_hint("Learn cancelled.");
                    } else if st.selected_button.is_some() {
                        st.stop_modes();
                        st.learn_active = true;
                        if let Ok(mut lt) = st.bridge.learn_target.write() {
                            *lt = st.build_learn_target();
                        }
                        st.ctrls.canvas.set_learn_target(st.selected_button.clone());
                        unsafe {
                            let _ = SetWindowTextW(st.ctrls.btn_learn, w!("Cancel"));
                        }
                        st.sync_bypass_flags();
                        st.set_hint("Press a key or mouse button (Esc cancels)...");
                    } else {
                        st.set_hint("Select or draw a button first.");
                    }
                }
                (ID_BTN_RECORD, c) if c == BN_CLICKED as u16 => {
                    if st.record_active {
                        st.stop_modes();
                        st.set_hint("Recording cancelled.");
                    } else {
                        st.stop_modes();
                        st.record_active = true;
                        unsafe {
                            let _ = SetWindowTextW(st.ctrls.btn_record, w!("Cancel (Esc)"));
                        }
                        st.sync_bypass_flags();
                        st.set_hint("Press target key or chord (Esc cancels)...");
                    }
                }
                _ => {}
            }
        }
        if let Some(cb) = deferred_apply {
            (cb)();
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn make_ctrl(
        hinst: HINSTANCE,
        parent: HWND,
        font: HFONT,
        class: &str,
        text: &str,
        style: WINDOW_STYLE,
        ex_style: WINDOW_EX_STYLE,
        id: u16,
    ) -> HWND {
        let cls_w = wide(class);
        let txt_w = wide(text);
        let hwnd = CreateWindowExW(
            ex_style,
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(txt_w.as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            10,
            10,
            Some(parent),
            Some(HMENU(id as usize as *mut _)),
            Some(hinst),
            None,
        )
        .unwrap_or_default();
        set_font(hwnd, font);
        hwnd
    }

    unsafe fn create_font(face: PCWSTR, points: i32) -> HFONT {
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
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            face,
        )
    }

    unsafe fn create_ui_font() -> HFONT {
        create_font(w!("Segoe UI"), 9)
    }

    unsafe fn create_icon_font() -> HFONT {
        create_font(w!("Segoe MDL2 Assets"), 10)
    }

    fn is_button_class(hwnd: HWND) -> bool {
        let mut buf = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut buf) };
        if n <= 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&buf[..n as usize]);
        name.eq_ignore_ascii_case("Button")
    }

    unsafe extern "system" fn main_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const MainWindowData;
        if !ptr.is_null() {
            if msg == WM_NCDESTROY {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _owned = Rc::from_raw(ptr);
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            Rc::increment_strong_count(ptr);
            let data = Rc::from_raw(ptr);
            match msg {
                WM_SIZE => {
                    if wparam.0 as u32 == SIZE_MINIMIZED {
                        let mut st = data.state.borrow_mut();
                        st.minimized = true;
                        st.active = false;
                        st.stop_modes();
                        st.held_triggers.clear();
                        st.ctrls.canvas.clear_held();
                        st.refresh_binding_list_rows();
                        st.sync_bypass_flags();
                        return LRESULT(0);
                    }
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    {
                        let mut st = data.state.borrow_mut();
                        st.minimized = false;
                        st.sync_bypass_flags();
                    }
                    data.state.borrow().layout(rc.right, rc.bottom);
                    return LRESULT(0);
                }
                WM_GETMINMAXINFO => {
                    let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
                    mmi.ptMinTrackSize = POINT { x: 1040, y: 560 };
                    return LRESULT(0);
                }
                WM_CTLCOLORSTATIC => {
                    let hdc = HDC(wparam.0 as *mut _);
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let _ = SetBkColor(hdc, COLORREF(GetSysColor(COLOR_BTNFACE)));
                    let br = GetSysColorBrush(COLOR_BTNFACE);
                    return LRESULT(br.0 as isize);
                }
                WM_ACTIVATE => {
                    let active = (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE;
                    let minimized = ((wparam.0 >> 16) & 0xFFFF) != 0;
                    let mut st = data.state.borrow_mut();
                    let became_minimized = minimized && !st.minimized;
                    st.minimized = minimized;
                    st.active = active && !minimized;
                    if became_minimized {
                        st.stop_modes();
                        st.held_triggers.clear();
                        st.ctrls.canvas.clear_held();
                        st.refresh_binding_list_rows();
                    }
                    st.sync_bypass_flags();
                    return LRESULT(0);
                }
                WM_COMMAND => {
                    let id = (wparam.0 & 0xFFFF) as u16;
                    let code = ((wparam.0 >> 16) & 0xFFFF) as u16;
                    // Ignore unrelated control notifications before borrowing RefCell<MainState>
                    if data.populating.get()
                        || (code != BN_CLICKED as u16
                            && code != CBN_SELCHANGE as u16
                            && code != CBN_EDITCHANGE as u16
                            && code != CBN_KILLFOCUS as u16
                            && code != CBN_CLOSEUP as u16
                            && code != EN_CHANGE as u16
                            && code != LBN_SELCHANGE as u16)
                    {
                        return LRESULT(0);
                    }
                    handle_command_dispatch(&data.state, id, code);
                    return LRESULT(0);
                }
                WM_TIMER => {
                    if wparam.0 == TIMER_VK_SEARCH {
                        // Invoke live-edit callback outside RefCell borrow
                        let apply_cb = {
                            let mut st = data.state.borrow_mut();
                            st.cancel_vk_search_timer();
                            let focus = unsafe { GetFocus() };
                            let in_combo_vk = focus == st.ctrls.combo_vk
                                || unsafe { IsChild(st.ctrls.combo_vk, focus) }.as_bool();
                            if in_combo_vk
                                && st.selected_button.is_some()
                                && !st.updating_vk_combo
                                && !st.populating.get()
                            {
                                st.apply_vk_search_filter()
                            } else {
                                None
                            }
                        };
                        if let Some(cb) = apply_cb {
                            (cb)();
                        }
                        return LRESULT(0);
                    }
                }
                WM_MENUCHAR => {
                    return LRESULT((MNC_CLOSE as isize) << 16);
                }
                WM_DRAWITEM => {
                    let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
                    if dis.CtlID == ID_PROF_LIST as u32 && dis.itemID != u32::MAX {
                        let Ok(st) = data.state.try_borrow() else {
                            let _ = InvalidateRect(Some(dis.hwndItem), Some(&dis.rcItem), false);
                            return LRESULT(1);
                        };
                        let idx = dis.itemID as usize;
                        let selected = (dis.itemState.0 & ODS_SELECTED.0) != 0;
                        let hidden = st.profile_hidden.get(idx) == Some(&true);
                        let (bg, fg, icon_fg) = if selected {
                            (
                                COLORREF(GetSysColor(COLOR_HIGHLIGHT)),
                                COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                                COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                            )
                        } else {
                            (
                                COLORREF(GetSysColor(COLOR_WINDOW)),
                                COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                                COLORREF(GetSysColor(COLOR_GRAYTEXT)),
                            )
                        };
                        let label = st.profile_names.get(idx).cloned().unwrap_or_default();
                        let hdc = dis.hDC;
                        unsafe {
                            let brush = CreateSolidBrush(bg);
                            let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
                            let _ = FillRect(hdc, &dis.rcItem, brush);
                            let _ = SelectObject(hdc, old_brush);
                            let _ = DeleteObject(HGDIOBJ(brush.0));
                            let _ = SetBkMode(hdc, TRANSPARENT);
                            let old_text = SetTextColor(hdc, fg);
                            let old_font = SelectObject(hdc, HGDIOBJ(st.font.0));
                            let mut text: Vec<u16> = label.encode_utf16().collect();
                            let dpi_y = GetDeviceCaps(Some(hdc), LOGPIXELSY).max(96);
                            let icon_pad = ((22 * dpi_y) / 96).max(22);
                            let mut rc = dis.rcItem;
                            rc.left += 4;
                            rc.right -= if hidden { icon_pad } else { 4 };
                            let _ = DrawTextW(
                                hdc,
                                &mut text,
                                &mut rc,
                                DT_LEFT
                                    | DT_VCENTER
                                    | DT_SINGLELINE
                                    | DT_NOPREFIX
                                    | DT_END_ELLIPSIS,
                            );
                            if hidden {
                                let _ = SelectObject(hdc, HGDIOBJ(st.icon_font.0));
                                let _ = SetTextColor(hdc, icon_fg);
                                let mut icon: Vec<u16> = "\u{ED1A}".encode_utf16().collect();
                                let mut irc = dis.rcItem;
                                irc.right -= 4;
                                let _ = DrawTextW(
                                    hdc,
                                    &mut icon,
                                    &mut irc,
                                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                                );
                            }
                            let _ = SelectObject(hdc, old_font);
                            let _ = SetTextColor(hdc, old_text);
                            if (dis.itemState.0 & ODS_FOCUS.0) != 0 {
                                let _ = DrawFocusRect(hdc, &dis.rcItem);
                            }
                        }
                        return LRESULT(1);
                    }
                    if dis.CtlID == ID_BINDING_LIST as u32 && dis.itemID != u32::MAX {
                        let Ok(st) = data.state.try_borrow() else {
                            let _ = InvalidateRect(Some(dis.hwndItem), Some(&dis.rcItem), false);
                            return LRESULT(1);
                        };
                        let idx = dis.itemID as usize;
                        let held = st
                            .binding_triggers
                            .get(idx)
                            .is_some_and(|t| st.held_triggers.contains(t));
                        let selected = (dis.itemState.0 & ODS_SELECTED.0) != 0;
                        let (bg, fg) = if held && selected {
                            (rgb(30, 145, 70), rgb(255, 255, 255))
                        } else if held {
                            (rgb(185, 240, 195), rgb(10, 60, 25))
                        } else if selected {
                            (
                                COLORREF(GetSysColor(COLOR_HIGHLIGHT)),
                                COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                            )
                        } else {
                            (
                                COLORREF(GetSysColor(COLOR_WINDOW)),
                                COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                            )
                        };
                        let label = st.binding_labels.get(idx).cloned().unwrap_or_default();
                        let hdc = dis.hDC;
                        unsafe {
                            let brush = CreateSolidBrush(bg);
                            let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
                            let _ = FillRect(hdc, &dis.rcItem, brush);
                            let _ = SelectObject(hdc, old_brush);
                            let _ = DeleteObject(HGDIOBJ(brush.0));
                            let _ = SetBkMode(hdc, TRANSPARENT);
                            let old_text = SetTextColor(hdc, fg);
                            let old_font = SelectObject(hdc, HGDIOBJ(st.font.0));
                            let mut text: Vec<u16> = label.encode_utf16().collect();
                            let mut rc = dis.rcItem;
                            rc.left += 4;
                            rc.right -= 4;
                            let _ = DrawTextW(
                                hdc,
                                &mut text,
                                &mut rc,
                                DT_LEFT
                                    | DT_VCENTER
                                    | DT_SINGLELINE
                                    | DT_NOPREFIX
                                    | DT_END_ELLIPSIS,
                            );
                            let _ = SelectObject(hdc, old_font);
                            let _ = SetTextColor(hdc, old_text);
                            if (dis.itemState.0 & ODS_FOCUS.0) != 0 {
                                let _ = DrawFocusRect(hdc, &dis.rcItem);
                            }
                        }
                        return LRESULT(1);
                    }
                }
                WM_MOUSEWHEEL => {
                    let keys = (wparam.0 & 0xFFFF) as u32;
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                    let next = {
                        let st = data.state.borrow();
                        next_wheel_zoom(st.show_image_view, st.ctrls.canvas.zoom(), keys, delta)
                    };
                    if let Some(next) = next {
                        if delta != 0 {
                            let st = data.state.borrow();
                            st.ctrls.canvas.set_zoom(next);
                        }
                        return LRESULT(0);
                    }
                }
                WM_APP_UI_EVENT => {
                    process_ui_events_dispatch(&data.state);
                    return LRESULT(0);
                }
                WM_APP_SHOW_UI => {
                    show_and_focus_dispatch(&data.state);
                    return LRESULT(0);
                }
                WM_CLOSE => {
                    hide_to_tray_dispatch(&data.state);
                    return LRESULT(0);
                }
                WM_APP_QUIT_UI => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                WM_DESTROY => {
                    let st = data.state.borrow();
                    st.bridge.ui_bypass_lr_mouse.store(false, Ordering::SeqCst);
                    st.bridge.ui_capture_events.store(false, Ordering::SeqCst);
                    st.bridge.ui_visible.store(false, Ordering::SeqCst);
                    if let Ok(mut lt) = st.bridge.learn_target.write() {
                        *lt = None;
                    }
                    drop(st);
                    PostQuitMessage(0);
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    fn ui_thread(
        bridge: UiBridge,
        start_visible: bool,
        ready: mpsc::Sender<Result<isize, String>>,
        event_rx: mpsc::Receiver<UiEvent>,
        hwnd_out: Arc<AtomicIsize>,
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
            if let Err(e) = register_canvas_class(hinst) {
                let _ = ready.send(Err(e));
                return;
            }
            register_dialog_class(hinst);

            let icon_big = load_app_icon(Some(hinst), IDI_APP_ICON, false);
            let icon_small = load_app_icon(Some(hinst), IDI_APP_ICON, true);
            let class_w = wide(MAIN_CLASS);
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(main_wndproc),
                hInstance: hinst,
                hIcon: icon_big,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let hwnd = match CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_w.as_ptr()),
                w!("EXIR - EXternal Input Remapper"),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                80,
                1180,
                720,
                None,
                None,
                Some(hinst),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    let _ = ready.send(Err(format!("failed to create main window: {e}")));
                    return;
                }
            };
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(icon_big.0 as isize)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(icon_small.0 as isize)),
            );

            let font = create_ui_font();
            let icon_font = create_icon_font();
            let state_slot: Rc<RefCell<Option<Rc<RefCell<MainState>>>>> =
                Rc::new(RefCell::new(None));
            let slot_cb = Rc::clone(&state_slot);
            let canvas = match create_canvas(
                hwnd,
                hinst,
                Rc::new(RefCell::new(move |ev| {
                    let cb = slot_cb
                        .borrow()
                        .as_ref()
                        .and_then(|rc| rc.borrow_mut().handle_canvas_event(ev));
                    if let Some(apply) = cb {
                        (apply)();
                    }
                })),
            ) {
                Ok(c) => c,
                Err(e) => {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                    let _ = DeleteObject(HGDIOBJ(icon_font.0));
                    let _ = DestroyWindow(hwnd);
                    let _ = ready.send(Err(e));
                    return;
                }
            };

            let push = WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP;
            let chk = WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP;
            let combo = WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP;
            let combo_vk_style =
                WINDOW_STYLE((CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32) | WS_VSCROLL | WS_TABSTOP;
            let edit = WINDOW_STYLE(ES_AUTOHSCROLL as u32) | WS_TABSTOP;
            let edit_ro = WINDOW_STYLE((ES_AUTOHSCROLL | ES_READONLY) as u32);
            let lb_owner = WINDOW_STYLE(
                (LBS_OWNERDRAWFIXED | LBS_HASSTRINGS | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
            ) | WS_VSCROLL
                | WS_TABSTOP;
            let brd = WS_EX_CLIENTEDGE;
            let none = WINDOW_EX_STYLE(0);

            let ctrls = Controls {
                dev_combo: make_ctrl(hinst, hwnd, font, "COMBOBOX", "", combo, none, ID_DEV_COMBO),
                btn_detect: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Detect Device",
                    push,
                    none,
                    ID_BTN_DETECT,
                ),
                btn_rename_dev: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Rename",
                    push,
                    none,
                    ID_BTN_RENAME_DEV,
                ),
                btn_load_img: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Load Image",
                    push,
                    none,
                    ID_BTN_LOAD_IMG,
                ),
                btn_zoom_out: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "-",
                    push,
                    none,
                    ID_BTN_ZOOM_OUT,
                ),
                btn_zoom_fit: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Fit",
                    push,
                    none,
                    ID_BTN_ZOOM_FIT,
                ),
                btn_zoom_in: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "+",
                    push,
                    none,
                    ID_BTN_ZOOM_IN,
                ),
                chk_edit_layout: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Edit Layout",
                    push,
                    none,
                    ID_CHK_EDIT_LAYOUT,
                ),
                chk_swallow: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Swallow Unmapped",
                    chk,
                    none,
                    ID_CHK_SWALLOW,
                ),
                chk_canon_numpad: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Ignore NumLock",
                    chk,
                    none,
                    ID_CHK_CANON_NUMPAD,
                ),
                chk_pause: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Pause Remap",
                    chk,
                    none,
                    ID_CHK_PAUSE,
                ),

                lbl_profiles: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Profiles",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                prof_list: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "LISTBOX",
                    "",
                    lb_owner,
                    brd,
                    ID_PROF_LIST,
                ),
                btn_prof_add: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Add",
                    push,
                    none,
                    ID_BTN_PROF_ADD,
                ),
                btn_prof_copy: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Copy",
                    push,
                    none,
                    ID_BTN_PROF_COPY,
                ),
                btn_prof_rename: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Rename",
                    push,
                    none,
                    ID_BTN_PROF_RENAME,
                ),
                btn_prof_remove: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Remove",
                    push,
                    none,
                    ID_BTN_PROF_REMOVE,
                ),
                btn_prof_up: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Up",
                    push,
                    none,
                    ID_BTN_PROF_UP,
                ),
                btn_prof_down: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Down",
                    push,
                    none,
                    ID_BTN_PROF_DOWN,
                ),
                btn_prof_hide: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Hide",
                    push,
                    none,
                    ID_BTN_PROF_HIDE,
                ),

                btn_add_bindings: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Add Bindings",
                    push,
                    none,
                    ID_BTN_ADD_BINDINGS,
                ),
                btn_remove_binding: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Remove Bindings",
                    push,
                    none,
                    ID_BTN_REMOVE_BINDING,
                ),
                btn_toggle_view: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Image View",
                    push,
                    none,
                    ID_BTN_TOGGLE_VIEW,
                ),
                binding_list: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "LISTBOX",
                    "",
                    lb_owner,
                    brd,
                    ID_BINDING_LIST,
                ),
                btn_bind_sort: make_ctrl(
                    hinst,
                    hwnd,
                    icon_font,
                    "BUTTON",
                    "\u{E8CB}",
                    push,
                    none,
                    ID_BTN_BIND_SORT,
                ),
                btn_bind_up: make_ctrl(
                    hinst,
                    hwnd,
                    icon_font,
                    "BUTTON",
                    "\u{E74A}",
                    push,
                    none,
                    ID_BTN_BIND_UP,
                ),
                btn_bind_down: make_ctrl(
                    hinst,
                    hwnd,
                    icon_font,
                    "BUTTON",
                    "\u{E74B}",
                    push,
                    none,
                    ID_BTN_BIND_DOWN,
                ),
                lbl_bind_order: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Sort A-Z/Z-A / Move",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                canvas,

                lbl_action_hdr: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Button Action",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                lbl_trigger: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Trigger:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                edit_trigger: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "EDIT",
                    "(none)",
                    edit_ro,
                    brd,
                    ID_EDIT_TRIGGER,
                ),
                btn_learn: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Learn",
                    push,
                    none,
                    ID_BTN_LEARN,
                ),
                lbl_action_type: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Action:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                combo_action: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "COMBOBOX",
                    "",
                    combo,
                    none,
                    ID_COMBO_ACTION,
                ),
                lbl_action_label: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Label:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                edit_action_label: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "EDIT",
                    "",
                    edit,
                    brd,
                    ID_EDIT_ACTION_LABEL,
                ),

                btn_record: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Record",
                    push,
                    none,
                    ID_BTN_RECORD,
                ),
                lbl_vk: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Key:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                combo_vk: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "COMBOBOX",
                    "",
                    combo_vk_style,
                    none,
                    ID_COMBO_VK,
                ),
                chk_ctrl: make_ctrl(hinst, hwnd, font, "BUTTON", "Ctrl", chk, none, ID_CHK_CTRL),
                chk_shift: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Shift",
                    chk,
                    none,
                    ID_CHK_SHIFT,
                ),
                chk_alt: make_ctrl(hinst, hwnd, font, "BUTTON", "Alt", chk, none, ID_CHK_ALT),
                chk_win: make_ctrl(hinst, hwnd, font, "BUTTON", "Win", chk, none, ID_CHK_WIN),

                lbl_ps_mode: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Mode:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                combo_ps_mode: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "COMBOBOX",
                    "",
                    combo,
                    none,
                    ID_COMBO_PS_MODE,
                ),
                lbl_ps_profile: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Profile:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                combo_ps_profile: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "COMBOBOX",
                    "",
                    combo,
                    none,
                    ID_COMBO_PS_PROFILE,
                ),
                lbl_ps_device: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Target:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                combo_ps_device: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "COMBOBOX",
                    "",
                    combo,
                    none,
                    ID_COMBO_PS_DEVICE,
                ),

                lbl_shell_cmd: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Command or Script File:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                edit_shell_cmd: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "EDIT",
                    "",
                    edit,
                    brd,
                    ID_EDIT_SHELL_CMD,
                ),
                btn_shell_browse: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Browse...",
                    push,
                    none,
                    ID_BTN_SHELL_BROWSE,
                ),
                lbl_shell_args: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Args:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                edit_shell_args: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "EDIT",
                    "",
                    edit,
                    brd,
                    ID_EDIT_SHELL_ARGS,
                ),
                lbl_shell_dir: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Working Dir:",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                edit_shell_dir: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "EDIT",
                    "",
                    edit,
                    brd,
                    ID_EDIT_SHELL_DIR,
                ),
                chk_shell_hide: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Hide window",
                    chk,
                    none,
                    ID_CHK_SHELL_HIDE,
                ),

                lbl_hint: make_ctrl(hinst, hwnd, font, "STATIC", "", WINDOW_STYLE(0), none, 0),

                lbl_status: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "STATIC",
                    "Status: Ready",
                    WINDOW_STYLE(0),
                    none,
                    0,
                ),
                btn_settings: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Settings...",
                    push,
                    none,
                    ID_BTN_SETTINGS,
                ),
                btn_revert: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Revert Changes",
                    push,
                    none,
                    ID_BTN_REVERT,
                ),
                btn_apply: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Apply",
                    push,
                    none,
                    ID_BTN_APPLY,
                ),
                btn_save_help: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "?",
                    push,
                    none,
                    ID_BTN_SAVE_HELP,
                ),
                btn_close: make_ctrl(
                    hinst,
                    hwnd,
                    font,
                    "BUTTON",
                    "Close",
                    push,
                    none,
                    ID_BTN_CLOSE,
                ),
            };

            let dpi_y = {
                let hdc = GetDC(None);
                if !hdc.is_invalid() {
                    let d = GetDeviceCaps(Some(hdc), LOGPIXELSY);
                    let _ = ReleaseDC(None, hdc);
                    d.max(96)
                } else {
                    96
                }
            };
            let item_h = ((20 * dpi_y) / 96).max(20) as isize;
            let _ = SendMessageW(
                ctrls.prof_list,
                LB_SETITEMHEIGHT,
                Some(WPARAM(0)),
                Some(LPARAM(item_h)),
            );
            let _ = SendMessageW(
                ctrls.binding_list,
                LB_SETITEMHEIGHT,
                Some(WPARAM(0)),
                Some(LPARAM(item_h)),
            );

            let vk_choices = build_vk_choices();
            for label in ["NoChange", "Key / Chord", "ProfileSwitch", "ShellCommand"] {
                let lw = wide(label);
                let _ = SendMessageW(
                    ctrls.combo_action,
                    CB_ADDSTRING,
                    Some(WPARAM(0)),
                    Some(LPARAM(lw.as_ptr() as isize)),
                );
            }
            for (_, label) in &vk_choices {
                let lw = wide(label);
                let _ = SendMessageW(
                    ctrls.combo_vk,
                    CB_ADDSTRING,
                    Some(WPARAM(0)),
                    Some(LPARAM(lw.as_ptr() as isize)),
                );
            }
            for label in [
                "NextProfile",
                "PrevProfile",
                "DirectProfile",
                "TogglePause",
                "TogglePopup",
            ] {
                let lw = wide(label);
                let _ = SendMessageW(
                    ctrls.combo_ps_mode,
                    CB_ADDSTRING,
                    Some(WPARAM(0)),
                    Some(LPARAM(lw.as_ptr() as isize)),
                );
            }
            let _ = SendMessageW(
                ctrls.combo_vk,
                CB_SETCURSEL,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(
                ctrls.combo_ps_mode,
                CB_SETCURSEL,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );

            let populating = Rc::new(Cell::new(false));
            let vk_filtered_choices = vk_choices.clone();
            let selected_vk = vk_choices.first().map(|(k, _)| *k).unwrap_or(0x41);
            let state = Rc::new(RefCell::new(MainState {
                hinst,
                hwnd,
                font,
                icon_font,
                bridge,
                event_rx,
                detect_slot: Arc::new(Mutex::new(None)),
                ctrls,
                vk_choices,
                vk_filtered_choices,
                selected_vk,
                updating_vk_combo: false,
                device_ids: Vec::new(),
                profile_names: Vec::new(),
                profile_hidden: Vec::new(),
                binding_ids: Vec::new(),
                binding_triggers: Vec::new(),
                binding_labels: Vec::new(),
                ps_device_ids: Vec::new(),
                ps_profile_names: Vec::new(),
                selected_device: None,
                selected_button: None,
                loaded_image_key: None,
                held_triggers: HashSet::new(),
                visible: start_visible,
                active: start_visible,
                minimized: false,
                dialog_depth: 0,
                pending_update_events: VecDeque::new(),
                show_image_view: false,
                edit_layout: false,
                detect_active: false,
                learn_active: false,
                record_active: false,
                record_pending_mod: None,
                add_bindings_active: false,
                add_bindings_count: 0,
                remove_bindings_active: false,
                remove_bindings_count: 0,
                populating: Rc::clone(&populating),
            }));
            *state_slot.borrow_mut() = Some(Rc::clone(&state));
            let win_data = Rc::new(MainWindowData {
                state: Rc::clone(&state),
                populating: Rc::clone(&populating),
            });
            let data_raw = Rc::into_raw(win_data);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, data_raw as isize);

            {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                state.borrow().layout(rc.right, rc.bottom);
                let _pop = PopulatingGuard::enter(&populating);
                let mut st = state.borrow_mut();
                st.refresh_all();
                st.sync_unsaved_ui();
                st.sync_bypass_flags();
            }

            hwnd_out.store(hwnd.0 as isize, Ordering::SeqCst);
            if start_visible {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                maybe_show_startup_notices(&state);
            }
            let _ = ready.send(Ok(hwnd.0 as isize));

            let is_editable_edit = |h: HWND| {
                let st = state.borrow();
                h == st.ctrls.edit_action_label
                    || h == st.ctrls.edit_shell_cmd
                    || h == st.ctrls.edit_shell_args
                    || h == st.ctrls.edit_shell_dir
                    || h == st.ctrls.combo_vk
                    || IsChild(st.ctrls.combo_vk, h).as_bool()
            };
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message == WM_SYSCHAR {
                    continue;
                }
                if msg.message == WM_CHAR
                    && (!is_editable_edit(msg.hwnd)
                        || msg.wParam.0 == 0x0D
                        || msg.wParam.0 == 0x1B
                        || msg.wParam.0 == 0x7F)
                {
                    continue;
                }
                if msg.message == WM_KEYUP || msg.message == WM_SYSKEYUP {
                    let vk = msg.wParam.0 as u16;
                    let (consumed, apply_cb) = {
                        let _pop = PopulatingGuard::enter(&populating);
                        let mut st = state.borrow_mut();
                        if st.record_active {
                            st.handle_record_key_up(vk, msg.lParam.0)
                        } else {
                            (false, None)
                        }
                    };
                    if let Some(cb) = apply_cb {
                        (cb)();
                    }
                    if consumed {
                        continue;
                    }
                }
                if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
                    let vk = msg.wParam.0 as u16;
                    let (consumed, apply_cb) = {
                        let _pop = PopulatingGuard::enter(&populating);
                        let mut st = state.borrow_mut();
                        if st.record_active {
                            st.handle_record_key_down(vk, msg.lParam.0)
                        } else if st.learn_active && vk == VK_ESCAPE.0 {
                            st.stop_modes();
                            st.set_hint("Learn cancelled.");
                            (true, None)
                        } else if st.add_bindings_active && vk == VK_ESCAPE.0 {
                            let count = st.add_bindings_count;
                            st.stop_modes();
                            st.set_hint(&format!("Finished adding ({count} added)."));
                            (true, None)
                        } else if st.remove_bindings_active && vk == VK_ESCAPE.0 {
                            let count = st.remove_bindings_count;
                            st.stop_modes();
                            st.set_hint(&format!("Finished removing ({count} removed)."));
                            (true, None)
                        } else {
                            (false, None)
                        }
                    };
                    if let Some(cb) = apply_cb {
                        (cb)();
                    }
                    if consumed {
                        continue;
                    }
                }
                if msg.message == WM_KEYDOWN {
                    let vk = msg.wParam.0 as u16;
                    if vk == VK_BACK.0
                        && (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0
                        && (GetKeyState(VK_MENU as i32) as u16 & 0x8000) == 0
                    {
                        let focus = GetFocus();
                        if is_editable_edit(focus) {
                            let mut start: u32 = 0;
                            let mut end: u32 = 0;
                            let _ = SendMessageW(
                                focus,
                                EM_GETSEL,
                                Some(WPARAM(&mut start as *mut u32 as usize)),
                                Some(LPARAM(&mut end as *mut u32 as isize)),
                            );
                            let len = GetWindowTextLengthW(focus);
                            let units = if len > 0 {
                                let mut buf = vec![0u16; (len as usize) + 1];
                                let copied = GetWindowTextW(focus, &mut buf) as usize;
                                buf.truncate(copied);
                                buf
                            } else {
                                Vec::new()
                            };
                            let (del_start, del_end) =
                                prev_word_delete_range(&units, start as usize, end as usize);
                            if del_start < del_end {
                                let _ = SendMessageW(
                                    focus,
                                    EM_SETSEL,
                                    Some(WPARAM(del_start)),
                                    Some(LPARAM(del_end as isize)),
                                );
                                let _ = SendMessageW(
                                    focus,
                                    EM_REPLACESEL,
                                    Some(WPARAM(1)),
                                    Some(LPARAM(w!("").as_ptr() as isize)),
                                );
                            }
                            continue;
                        }
                    }
                    if vk == VK_ESCAPE.0 {
                        let focus = GetFocus();
                        let in_combo_vk = {
                            let st = state.borrow();
                            focus == st.ctrls.combo_vk
                                || IsChild(st.ctrls.combo_vk, focus).as_bool()
                        };
                        if in_combo_vk {
                            let _pop = PopulatingGuard::enter(&populating);
                            let mut st = state.borrow_mut();
                            st.cancel_vk_search_timer();
                            let _ = SendMessageW(
                                st.ctrls.combo_vk,
                                CB_SHOWDROPDOWN,
                                Some(WPARAM(0)),
                                Some(LPARAM(0)),
                            );
                            let k = st.selected_vk;
                            st.select_vk(k);
                        }
                        continue;
                    }
                    if vk == VK_RETURN.0 {
                        let focus = GetFocus();
                        let in_combo_vk = {
                            let st = state.borrow();
                            focus == st.ctrls.combo_vk
                                || IsChild(st.ctrls.combo_vk, focus).as_bool()
                        };
                        if in_combo_vk {
                            let apply_cb = {
                                let _pop = PopulatingGuard::enter(&populating);
                                let mut st = state.borrow_mut();
                                st.cancel_vk_search_timer();
                                let prev_vk = st.selected_vk;
                                let query = get_window_text(st.ctrls.combo_vk);
                                let filtered = filter_vk_choices(&st.vk_choices, &query);
                                if let Some((k, _)) = st
                                    .vk_choices
                                    .iter()
                                    .find(|(_, lbl)| lbl.eq_ignore_ascii_case(query.trim()))
                                {
                                    st.selected_vk = *k;
                                } else if filtered.len() == 1 {
                                    st.selected_vk = filtered[0].0;
                                }
                                let _ = SendMessageW(
                                    st.ctrls.combo_vk,
                                    CB_SHOWDROPDOWN,
                                    Some(WPARAM(0)),
                                    Some(LPARAM(0)),
                                );
                                let k = st.selected_vk;
                                st.select_vk(k);
                                if k != prev_vk && st.selected_button.is_some() {
                                    st.commit_current_button_to_memory(true)
                                } else {
                                    None
                                }
                            };
                            if let Some(cb) = apply_cb {
                                (cb)();
                            }
                            continue;
                        }
                        let swallow = {
                            let st = state.borrow();
                            let c = &st.ctrls;
                            !is_button_class(focus)
                                || focus == c.binding_list
                                || focus == c.prof_list
                                || focus == c.edit_trigger
                                || focus == c.edit_action_label
                                || focus == c.edit_shell_cmd
                                || focus == c.edit_shell_args
                                || focus == c.edit_shell_dir
                                || focus == hwnd
                        };
                        if swallow {
                            continue;
                        }
                    }
                }
                if !IsDialogMessageW(hwnd, &msg).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }

            *state_slot.borrow_mut() = None;
            drop(state);
            let _ = DeleteObject(HGDIOBJ(font.0));
            let _ = DeleteObject(HGDIOBJ(icon_font.0));
        }
    }

    fn resolve_image_path(rel: &str) -> PathBuf {
        let p = Path::new(rel);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            app_data_dir().join(p)
        }
    }
}

#[cfg(windows)]
pub use app::{UiBridge, UiEvent, UiHandle};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn learn_target_matches_kind_path_and_vid_pid_fallback() {
        let target = LearnTarget {
            kind: ConfigDeviceKind::Mouse,
            interface_path: r"\\?\HID#VID_1532&PID_0084#slot1".into(),
            vid: Some("1532".into()),
            pid: Some("0084".into()),
        };
        assert!(target.matches(
            ConfigDeviceKind::Mouse,
            r"\\?\hid#vid_1532&pid_0084#SLOT1",
            Some("1532"),
            Some("0084"),
        ));
        assert!(!target.matches(
            ConfigDeviceKind::Mouse,
            r"\\?\hid#vid_1532&pid_0084#slot2",
            Some("1532"),
            Some("0084"),
        ));
        assert!(!target.matches(
            ConfigDeviceKind::WinusbKeyboard,
            r"\\?\hid#vid_1532&pid_0084#slot1",
            Some("1532"),
            Some("0084"),
        ));
        assert!(target.matches(ConfigDeviceKind::Mouse, "", Some("1532"), Some("0084"),));
        assert!(!target.matches(ConfigDeviceKind::Mouse, "", Some("046D"), Some("C31C"),));
    }
}
