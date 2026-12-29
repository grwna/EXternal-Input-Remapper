use crate::config::{ButtonConfig, RectF};
use crate::input::{Action, InputTrigger};
use crate::ui::canvas_math::{
    apply_drag_resize, format_action_short, format_trigger_short, hit_test_button, norm_to_px,
    px_to_norm, scaled_fit_rect, HitZone, PixelRect, MAX_ZOOM, MIN_BUTTON_NORM, MIN_ZOOM,
};
use crate::ui::image::LoadedImage;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::{Rc, Weak};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GetDC,
    GetDeviceCaps, GetStockObject, InvalidateRect, Rectangle, ReleaseDC, RoundRect, SelectObject,
    SetBkMode, SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchBlt, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD,
    HALFTONE, HFONT, HGDIOBJ, LOGPIXELSY, NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    PS_DASH, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, VK_DELETE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetClientRect, GetWindowLongPtrW, LoadCursorW, RegisterClassW,
    SetCursor, SetWindowLongPtrW, GWLP_USERDATA, IDC_ARROW, IDC_CROSS, IDC_SIZEALL, IDC_SIZENESW,
    IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, WM_CAPTURECHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY, WM_PAINT,
    WM_SETCURSOR, WNDCLASSW,
};

pub const CANVAS_CLASS: &str = "InputRemapperCanvas";
const EDGE_HIT_PX: i32 = 6;
const PLACEHOLDER_PAD: i32 = 16;
const MK_CONTROL_FLAG: u32 = 0x0008;

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn loword_i16(lparam: LPARAM) -> i32 {
    (lparam.0 & 0xFFFF) as u16 as i16 as i32
}

fn hiword_i16(lparam: LPARAM) -> i32 {
    ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32
}

#[derive(Debug, Clone)]
pub enum CanvasEvent {
    Selected(Option<String>),
    RectChanged { id: String, rect: RectF },
    CreateButton(RectF),
    DeleteSelected,
}

#[derive(Debug, Clone)]
enum DragMode {
    None,
    Move {
        id: String,
        orig: RectF,
        start_x: i32,
        start_y: i32,
        current: RectF,
    },
    Resize {
        id: String,
        zone: HitZone,
        orig: RectF,
        start_x: i32,
        start_y: i32,
        current: RectF,
    },
    Create {
        start_x: i32,
        start_y: i32,
        cur_x: i32,
        cur_y: i32,
    },
}

pub struct CanvasState {
    image: Option<LoadedImage>,
    zoom: f32,
    buttons: Vec<ButtonConfig>,
    actions: BTreeMap<String, Action>,
    selected_id: Option<String>,
    held_triggers: HashSet<InputTrigger>,
    learn_target_id: Option<String>,
    edit_layout: bool,
    drag: DragMode,
    font_title: HFONT,
    font_sub: HFONT,
    on_event: Rc<RefCell<dyn FnMut(CanvasEvent)>>,
}

impl Drop for CanvasState {
    fn drop(&mut self) {
        unsafe {
            if !self.font_title.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_title.0));
            }
            if !self.font_sub.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(self.font_sub.0));
            }
        }
    }
}

impl CanvasState {
    fn content_bounds(&self, cw: i32, ch: i32) -> PixelRect {
        if let Some(img) = &self.image {
            scaled_fit_rect(cw, ch, img.width, img.height, self.zoom)
        } else {
            PixelRect {
                left: PLACEHOLDER_PAD,
                top: PLACEHOLDER_PAD,
                right: (cw - PLACEHOLDER_PAD).max(PLACEHOLDER_PAD + 1),
                bottom: (ch - PLACEHOLDER_PAD).max(PLACEHOLDER_PAD + 1),
            }
        }
    }

    fn hit_test(&self, px: i32, py: i32, bounds: PixelRect) -> Option<(String, HitZone)> {
        for btn in self.buttons.iter().rev() {
            let r = norm_to_px(btn.rect, bounds);
            let zone = hit_test_button(px, py, r, EDGE_HIT_PX);
            if zone != HitZone::None {
                return Some((btn.id.clone(), zone));
            }
        }
        None
    }

    fn preview_rect_for(&self, id: &str, fallback: RectF) -> RectF {
        match &self.drag {
            DragMode::Move {
                id: did, current, ..
            }
            | DragMode::Resize {
                id: did, current, ..
            } if did == id => *current,
            _ => fallback,
        }
    }
}

pub fn register_canvas_class(hinst: HINSTANCE) -> Result<(), String> {
    let class_w = wide(CANVAS_CLASS);
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(canvas_wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
    }
    Ok(())
}

pub struct CanvasControl {
    pub hwnd: HWND,
    state: Weak<RefCell<CanvasState>>,
}

impl CanvasControl {
    pub fn set_image(&self, image: Option<LoadedImage>) {
        if let Some(rc) = self.state.upgrade() {
            rc.borrow_mut().image = image;
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    pub fn set_zoom(&self, zoom: f32) {
        if let Some(rc) = self.state.upgrade() {
            let clamped = if zoom.is_finite() {
                zoom.clamp(MIN_ZOOM, MAX_ZOOM)
            } else {
                1.0
            };
            rc.borrow_mut().zoom = clamped;
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    pub fn zoom(&self) -> f32 {
        self.state
            .upgrade()
            .map(|rc| rc.borrow().zoom)
            .unwrap_or(1.0)
    }

    pub fn set_data(
        &self,
        buttons: Vec<ButtonConfig>,
        actions: BTreeMap<String, Action>,
        selected_id: Option<String>,
    ) {
        if let Some(rc) = self.state.upgrade() {
            {
                let mut st = rc.borrow_mut();
                st.buttons = buttons;
                st.actions = actions;
                st.selected_id = selected_id;
                st.drag = DragMode::None;
            }
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    pub fn set_edit_layout(&self, enabled: bool) {
        if let Some(rc) = self.state.upgrade() {
            {
                let mut st = rc.borrow_mut();
                st.edit_layout = enabled;
                if !enabled {
                    st.drag = DragMode::None;
                }
            }
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    pub fn set_learn_target(&self, id: Option<String>) {
        if let Some(rc) = self.state.upgrade() {
            rc.borrow_mut().learn_target_id = id;
            unsafe {
                let _ = InvalidateRect(Some(self.hwnd), None, false);
            }
        }
    }

    pub fn set_trigger_held(&self, trigger: InputTrigger, held: bool) {
        if let Some(rc) = self.state.upgrade() {
            let changed = {
                let mut st = rc.borrow_mut();
                if held {
                    st.held_triggers.insert(trigger)
                } else {
                    st.held_triggers.remove(&trigger)
                }
            };
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                }
            }
        }
    }

    pub fn clear_held(&self) {
        if let Some(rc) = self.state.upgrade() {
            let changed = {
                let mut st = rc.borrow_mut();
                if !st.held_triggers.is_empty() {
                    st.held_triggers.clear();
                    true
                } else {
                    false
                }
            };
            if changed {
                unsafe {
                    let _ = InvalidateRect(Some(self.hwnd), None, false);
                }
            }
        }
    }

    pub fn destroy(&self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

pub fn create_canvas(
    parent: HWND,
    hinst: HINSTANCE,
    on_event: Rc<RefCell<dyn FnMut(CanvasEvent)>>,
) -> Result<CanvasControl, String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, WINDOW_EX_STYLE, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_VISIBLE,
    };
    let class_w = wide(CANVAS_CLASS);
    unsafe {
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_w.as_ptr()),
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
            0,
            0,
            100,
            100,
            Some(parent),
            None,
            Some(hinst),
            None,
        )
        .map_err(|e| format!("failed to create canvas: {e}"))?;

        let hdc = GetDC(None);
        let dpi_y = if !hdc.is_invalid() {
            let d = GetDeviceCaps(Some(hdc), LOGPIXELSY);
            let _ = ReleaseDC(None, hdc);
            d.max(96)
        } else {
            96
        };
        let h_title = -((9 * dpi_y) / 72);
        let h_sub = -((8 * dpi_y) / 72);
        let font_title = CreateFontW(
            h_title,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Segoe UI"),
        );
        let font_sub = CreateFontW(
            h_sub,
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
            w!("Segoe UI"),
        );

        let state_rc = Rc::new(RefCell::new(CanvasState {
            image: None,
            zoom: 1.0,
            buttons: Vec::new(),
            actions: BTreeMap::new(),
            selected_id: None,
            held_triggers: HashSet::new(),
            learn_target_id: None,
            edit_layout: false,
            drag: DragMode::None,
            font_title,
            font_sub,
            on_event,
        }));
        let state_weak = Rc::downgrade(&state_rc);
        let state_raw = Rc::into_raw(state_rc);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_raw as isize);
        Ok(CanvasControl {
            hwnd,
            state: state_weak,
        })
    }
}

unsafe fn paint_canvas(hwnd: HWND, st: &CanvasState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let cw = (client.right - client.left).max(1);
    let ch = (client.bottom - client.top).max(1);

    let mem_dc = CreateCompatibleDC(Some(hdc));
    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
    let old_bmp = SelectObject(mem_dc, HGDIOBJ(mem_bmp.0));

    let bg = CreateSolidBrush(rgb(236, 239, 244));
    let _ = FillRect(mem_dc, &client, bg);
    let _ = DeleteObject(HGDIOBJ(bg.0));

    let bounds = st.content_bounds(cw, ch);
    if let Some(img) = &st.image {
        let img_dc = CreateCompatibleDC(Some(hdc));
        let old_img = SelectObject(img_dc, HGDIOBJ(img.hbitmap.0));
        let _ = SetStretchBltMode(mem_dc, HALFTONE);
        let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
        let _ = StretchBlt(
            mem_dc,
            bounds.left,
            bounds.top,
            bounds.width(),
            bounds.height(),
            Some(img_dc),
            0,
            0,
            img.width,
            img.height,
            SRCCOPY,
        );
        let _ = SelectObject(img_dc, old_img);
        let _ = DeleteDC(img_dc);
    } else {
        let frame_br = CreateSolidBrush(rgb(248, 250, 252));
        let frame_rc = RECT {
            left: bounds.left,
            top: bounds.top,
            right: bounds.right,
            bottom: bounds.bottom,
        };
        let _ = FillRect(mem_dc, &frame_rc, frame_br);
        let _ = DeleteObject(HGDIOBJ(frame_br.0));

        let border_pen = CreatePen(PS_DASH, 1, rgb(148, 163, 184));
        let old_pen = SelectObject(mem_dc, HGDIOBJ(border_pen.0));
        let null_br = GetStockObject(NULL_BRUSH);
        let old_br = SelectObject(mem_dc, null_br);
        let _ = Rectangle(mem_dc, bounds.left, bounds.top, bounds.right, bounds.bottom);
        let _ = SelectObject(mem_dc, old_br);
        let _ = SelectObject(mem_dc, old_pen);
        let _ = DeleteObject(HGDIOBJ(border_pen.0));

        if st.buttons.is_empty() {
            let old_font = SelectObject(mem_dc, HGDIOBJ(st.font_title.0));
            let _ = SetBkMode(mem_dc, TRANSPARENT);
            let _ = SetTextColor(mem_dc, rgb(100, 116, 139));
            let mut msg: Vec<u16> =
                "No device image loaded.\nUse \"Load Image\" to attach a PNG, BMP, or JPG photo."
                    .encode_utf16()
                    .collect();
            let mut tr = RECT {
                left: bounds.left + 12,
                top: bounds.top + (bounds.height() / 2) - 24,
                right: bounds.right - 12,
                bottom: bounds.top + (bounds.height() / 2) + 24,
            };
            DrawTextW(
                mem_dc,
                &mut msg,
                &mut tr,
                DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
            );
            let _ = SelectObject(mem_dc, old_font);
        }
    }

    let _ = SetBkMode(mem_dc, TRANSPARENT);
    for btn in &st.buttons {
        let rect_norm = st.preview_rect_for(&btn.id, btn.rect);
        let r = norm_to_px(rect_norm, bounds);
        let is_selected = st.selected_id.as_deref() == Some(btn.id.as_str());
        let is_learn = st.learn_target_id.as_deref() == Some(btn.id.as_str());
        let is_held = st.held_triggers.contains(&btn.trigger);

        let (border_col, pen_w, pill_col) = if is_held {
            (rgb(34, 197, 94), 3, rgb(20, 83, 45))
        } else if is_learn {
            (rgb(220, 38, 38), 3, rgb(127, 29, 29))
        } else if is_selected {
            (rgb(2, 132, 199), 3, rgb(12, 74, 110))
        } else {
            (rgb(51, 65, 85), 2, rgb(15, 23, 42))
        };

        let null_br = GetStockObject(NULL_BRUSH);
        let pen = CreatePen(PS_SOLID, pen_w, border_col);
        let old_br = SelectObject(mem_dc, null_br);
        let old_pen = SelectObject(mem_dc, pen.into());
        let _ = RoundRect(mem_dc, r.left, r.top, r.right, r.bottom, 6, 6);
        let _ = SelectObject(mem_dc, old_br);
        let _ = SelectObject(mem_dc, old_pen);
        let _ = DeleteObject(HGDIOBJ(pen.0));

        if is_held && r.width() > 6 && r.height() > 6 {
            let glow_pen = CreatePen(PS_SOLID, 1, rgb(134, 239, 172));
            let old_br2 = SelectObject(mem_dc, null_br);
            let old_pen2 = SelectObject(mem_dc, glow_pen.into());
            let _ = RoundRect(
                mem_dc,
                r.left + 2,
                r.top + 2,
                r.right - 2,
                r.bottom - 2,
                4,
                4,
            );
            let _ = SelectObject(mem_dc, old_br2);
            let _ = SelectObject(mem_dc, old_pen2);
            let _ = DeleteObject(HGDIOBJ(glow_pen.0));
        }

        let trig_str = format_trigger_short(&btn.trigger);
        let action_str = st
            .actions
            .get(&btn.id)
            .map(format_action_short)
            .unwrap_or_else(|| "No Change".into());

        let mut top_buf: Vec<u16> = trig_str.encode_utf16().collect();
        let mut bot_buf: Vec<u16> = action_str.encode_utf16().collect();
        let mut top_meas = RECT::default();
        let mut bot_meas = RECT::default();
        let old_font = SelectObject(mem_dc, HGDIOBJ(st.font_title.0));
        DrawTextW(
            mem_dc,
            &mut top_buf,
            &mut top_meas,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = SelectObject(mem_dc, HGDIOBJ(st.font_sub.0));
        DrawTextW(
            mem_dc,
            &mut bot_buf,
            &mut bot_meas,
            DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
        );

        let top_h = (top_meas.bottom - top_meas.top).max(1);
        let bot_h = (bot_meas.bottom - bot_meas.top).max(1);
        let max_pill_w = (r.width() - 4).max(1);
        let pill_w = ((top_meas.right - top_meas.left).max(bot_meas.right - bot_meas.left) + 8)
            .min(max_pill_w);
        let pill_h = (top_h + bot_h + 2).min((r.height() - 2).max(1));
        let pill_l = r.left + (r.width() - pill_w) / 2;
        let pill_t = r.top + (r.height() - pill_h) / 2;
        let pill_r = pill_l + pill_w;
        let pill_b = pill_t + pill_h;
        let split_y = pill_t + (pill_h * top_h) / (top_h + bot_h);

        let pill_br = CreateSolidBrush(pill_col);
        let null_pen = GetStockObject(NULL_PEN);
        let old_pbr = SelectObject(mem_dc, HGDIOBJ(pill_br.0));
        let old_ppen = SelectObject(mem_dc, null_pen);
        let _ = RoundRect(mem_dc, pill_l, pill_t, pill_r + 1, pill_b + 1, 5, 5);
        let _ = SelectObject(mem_dc, old_pbr);
        let _ = SelectObject(mem_dc, old_ppen);
        let _ = DeleteObject(HGDIOBJ(pill_br.0));

        let _ = SelectObject(mem_dc, HGDIOBJ(st.font_title.0));
        let _ = SetTextColor(mem_dc, rgb(255, 255, 255));
        let mut top_rc = RECT {
            left: pill_l + 2,
            top: pill_t,
            right: (pill_r - 2).max(pill_l + 3),
            bottom: split_y.max(pill_t + 1),
        };
        DrawTextW(
            mem_dc,
            &mut top_buf,
            &mut top_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        let _ = SelectObject(mem_dc, HGDIOBJ(st.font_sub.0));
        let _ = SetTextColor(mem_dc, rgb(226, 232, 240));
        let mut bot_rc = RECT {
            left: pill_l + 2,
            top: split_y,
            right: (pill_r - 2).max(pill_l + 3),
            bottom: pill_b.max(split_y + 1),
        };
        DrawTextW(
            mem_dc,
            &mut bot_buf,
            &mut bot_rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        let _ = SelectObject(mem_dc, old_font);

        if st.edit_layout && is_selected {
            let hbr = CreateSolidBrush(border_col);
            let pts = [
                (r.left, r.top),
                (r.right, r.top),
                (r.left, r.bottom),
                (r.right, r.bottom),
            ];
            for (hx, hy) in pts {
                let hrc = RECT {
                    left: hx - 3,
                    top: hy - 3,
                    right: hx + 4,
                    bottom: hy + 4,
                };
                let _ = FillRect(mem_dc, &hrc, hbr);
            }
            let _ = DeleteObject(HGDIOBJ(hbr.0));
        }
    }

    if let DragMode::Create {
        start_x,
        start_y,
        cur_x,
        cur_y,
    } = st.drag
    {
        let preview = RECT {
            left: start_x.min(cur_x),
            top: start_y.min(cur_y),
            right: start_x.max(cur_x),
            bottom: start_y.max(cur_y),
        };
        let pbr = CreateSolidBrush(rgb(2, 102, 204));
        let _ = FrameRect(mem_dc, &preview, pbr);
        let _ = DeleteObject(HGDIOBJ(pbr.0));
    }

    let _ = BitBlt(hdc, 0, 0, cw, ch, Some(mem_dc), 0, 0, SRCCOPY);
    let _ = SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(HGDIOBJ(mem_bmp.0));
    let _ = DeleteDC(mem_dc);
    let _ = EndPaint(hwnd, &ps);
}

fn cursor_for_zone(zone: HitZone, edit_layout: bool) -> PCWSTR {
    if !edit_layout {
        return IDC_ARROW;
    }
    match zone {
        HitZone::TopLeft | HitZone::BottomRight => IDC_SIZENWSE,
        HitZone::TopRight | HitZone::BottomLeft => IDC_SIZENESW,
        HitZone::Left | HitZone::Right => IDC_SIZEWE,
        HitZone::Top | HitZone::Bottom => IDC_SIZENS,
        HitZone::Body => IDC_SIZEALL,
        HitZone::None => IDC_CROSS,
    }
}

unsafe extern "system" fn canvas_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<CanvasState>;
    if !ptr.is_null() {
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _owned = Rc::from_raw(ptr);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        Rc::increment_strong_count(ptr);
        let rc = Rc::from_raw(ptr);
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let st = rc.borrow();
                paint_canvas(hwnd, &st);
                return LRESULT(0);
            }
            WM_SETCURSOR => {
                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);
                let mut pt = windows::Win32::Foundation::POINT::default();
                if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt).is_ok() {
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                    let cid = {
                        let st = rc.borrow();
                        let bounds = st.content_bounds(client.right, client.bottom);
                        let zone = st
                            .hit_test(pt.x, pt.y, bounds)
                            .map(|(_, z)| z)
                            .unwrap_or(HitZone::None);
                        cursor_for_zone(zone, st.edit_layout)
                    };
                    if let Ok(cur) = LoadCursorW(None, cid) {
                        SetCursor(Some(cur));
                        return LRESULT(1);
                    }
                }
            }
            WM_LBUTTONDOWN => {
                // Focus before borrowing in case focus loss triggers re-entrant messages
                let _ = SetFocus(Some(hwnd));
                let x = loword_i16(lparam);
                let y = hiword_i16(lparam);
                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);
                let (on_event, event_to_emit, need_capture) = {
                    let mut st = rc.borrow_mut();
                    let bounds = st.content_bounds(client.right, client.bottom);
                    let hit = st.hit_test(x, y, bounds);
                    let cb = Rc::clone(&st.on_event);
                    if !st.edit_layout {
                        let new_sel = hit.map(|(id, _)| id);
                        st.selected_id = new_sel.clone();
                        (cb, Some(CanvasEvent::Selected(new_sel)), false)
                    } else {
                        match hit {
                            Some((id, zone)) => {
                                let orig = st
                                    .buttons
                                    .iter()
                                    .find(|b| b.id == id)
                                    .map(|b| b.rect)
                                    .unwrap_or(RectF {
                                        x: 0.1,
                                        y: 0.1,
                                        w: 0.1,
                                        h: 0.1,
                                    });
                                st.selected_id = Some(id.clone());
                                st.drag = if zone == HitZone::Body {
                                    DragMode::Move {
                                        id: id.clone(),
                                        orig,
                                        start_x: x,
                                        start_y: y,
                                        current: orig,
                                    }
                                } else {
                                    DragMode::Resize {
                                        id: id.clone(),
                                        zone,
                                        orig,
                                        start_x: x,
                                        start_y: y,
                                        current: orig,
                                    }
                                };
                                (cb, Some(CanvasEvent::Selected(Some(id))), true)
                            }
                            None => {
                                st.drag = DragMode::Create {
                                    start_x: x,
                                    start_y: y,
                                    cur_x: x,
                                    cur_y: y,
                                };
                                (cb, None, true)
                            }
                        }
                    }
                };
                if need_capture {
                    SetCapture(hwnd);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                if let Some(ev) = event_to_emit {
                    (on_event.borrow_mut())(ev);
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let changed = {
                    let mut st = rc.borrow_mut();
                    if matches!(st.drag, DragMode::None) {
                        false
                    } else {
                        let x = loword_i16(lparam);
                        let y = hiword_i16(lparam);
                        let mut client = RECT::default();
                        let _ = GetClientRect(hwnd, &mut client);
                        let bounds = st.content_bounds(client.right, client.bottom);
                        let bw = bounds.width().max(1) as f32;
                        let bh = bounds.height().max(1) as f32;

                        match &mut st.drag {
                            DragMode::Move {
                                orig,
                                start_x,
                                start_y,
                                current,
                                ..
                            } => {
                                let dx = (x - *start_x) as f32 / bw;
                                let dy = (y - *start_y) as f32 / bh;
                                *current = apply_drag_resize(*orig, HitZone::Body, dx, dy);
                            }
                            DragMode::Resize {
                                zone,
                                orig,
                                start_x,
                                start_y,
                                current,
                                ..
                            } => {
                                let dx = (x - *start_x) as f32 / bw;
                                let dy = (y - *start_y) as f32 / bh;
                                *current = apply_drag_resize(*orig, *zone, dx, dy);
                            }
                            DragMode::Create { cur_x, cur_y, .. } => {
                                *cur_x = x;
                                *cur_y = y;
                            }
                            DragMode::None => {}
                        }
                        true
                    }
                };
                if changed {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);
                let (drag, bounds, on_event) = {
                    let mut st = rc.borrow_mut();
                    let drag = std::mem::replace(&mut st.drag, DragMode::None);
                    let bounds = st.content_bounds(client.right, client.bottom);
                    let cb = Rc::clone(&st.on_event);
                    (drag, bounds, cb)
                };
                if !matches!(drag, DragMode::None) {
                    let _ = ReleaseCapture();
                    let mut event_to_emit = None;
                    match drag {
                        DragMode::Move {
                            id, orig, current, ..
                        }
                        | DragMode::Resize {
                            id, orig, current, ..
                        } => {
                            if current != orig {
                                {
                                    let mut st = rc.borrow_mut();
                                    if let Some(b) = st.buttons.iter_mut().find(|b| b.id == id) {
                                        b.rect = current;
                                    }
                                }
                                event_to_emit =
                                    Some(CanvasEvent::RectChanged { id, rect: current });
                            }
                        }
                        DragMode::Create {
                            start_x,
                            start_y,
                            cur_x,
                            cur_y,
                        } => {
                            if (cur_x - start_x).abs() >= 8 && (cur_y - start_y).abs() >= 8 {
                                let px = PixelRect {
                                    left: start_x,
                                    top: start_y,
                                    right: cur_x,
                                    bottom: cur_y,
                                };
                                let rect = px_to_norm(px, bounds);
                                if rect.w >= MIN_BUTTON_NORM && rect.h >= MIN_BUTTON_NORM {
                                    event_to_emit = Some(CanvasEvent::CreateButton(rect));
                                }
                            }
                        }
                        DragMode::None => {}
                    }
                    if let Some(ev) = event_to_emit {
                        (on_event.borrow_mut())(ev);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                let changed = {
                    let mut st = rc.borrow_mut();
                    if !matches!(st.drag, DragMode::None) {
                        st.drag = DragMode::None;
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let keys = (wparam.0 & 0xFFFF) as u32;
                if keys & MK_CONTROL_FLAG != 0 {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                    if delta != 0 {
                        let step = (delta as f32 / 120.0) * 0.15;
                        let mut st = rc.borrow_mut();
                        st.zoom = (st.zoom + step).clamp(MIN_ZOOM, MAX_ZOOM);
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    return LRESULT(0);
                }
            }
            WM_KEYDOWN => {
                let on_event = {
                    let st = rc.borrow();
                    if st.edit_layout && wparam.0 as u16 == VK_DELETE.0 && st.selected_id.is_some()
                    {
                        Some(Rc::clone(&st.on_event))
                    } else {
                        None
                    }
                };
                if let Some(cb) = on_event {
                    (cb.borrow_mut())(CanvasEvent::DeleteSelected);
                    return LRESULT(0);
                }
            }
            _ => {}
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
