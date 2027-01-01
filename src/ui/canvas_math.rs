use crate::config::RectF;
use crate::input::{Action, InputTrigger, MouseTrigger, ProfileSwitchMode};

pub const MIN_BUTTON_NORM: f32 = 0.02;
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitZone {
    None,
    Body,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

// Centers an image rectangle inside the canvas while keeping aspect ratio
pub fn aspect_fit_rect(canvas_w: i32, canvas_h: i32, img_w: i32, img_h: i32) -> PixelRect {
    if canvas_w <= 0 || canvas_h <= 0 || img_w <= 0 || img_h <= 0 {
        return PixelRect {
            left: 0,
            top: 0,
            right: canvas_w.max(0),
            bottom: canvas_h.max(0),
        };
    }
    let scale = (canvas_w as f64 / img_w as f64).min(canvas_h as f64 / img_h as f64);
    let draw_w = ((img_w as f64 * scale).round() as i32).clamp(1, canvas_w);
    let draw_h = ((img_h as f64 * scale).round() as i32).clamp(1, canvas_h);
    let left = (canvas_w - draw_w) / 2;
    let top = (canvas_h - draw_h) / 2;
    PixelRect {
        left,
        top,
        right: left + draw_w,
        bottom: top + draw_h,
    }
}

fn clamp_zoom(zoom: f32) -> f32 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

// Applies a Ctrl+wheel step only while the image view is visible
pub fn next_wheel_zoom(
    show_image_view: bool,
    current_zoom: f32,
    keys: u32,
    delta: i16,
) -> Option<f32> {
    if !show_image_view || (keys & 0x0008) == 0 {
        return None;
    }
    if delta == 0 {
        return Some(clamp_zoom(current_zoom));
    }
    Some(clamp_zoom(current_zoom + (delta as f32 / 120.0) * 0.15))
}

// Scales the aspect-fit image rect around the canvas center, clamping zoom to 0.25..=2.0
pub fn scaled_fit_rect(
    canvas_w: i32,
    canvas_h: i32,
    img_w: i32,
    img_h: i32,
    zoom: f32,
) -> PixelRect {
    let fit = aspect_fit_rect(canvas_w, canvas_h, img_w, img_h);
    if canvas_w <= 0 || canvas_h <= 0 || img_w <= 0 || img_h <= 0 {
        return fit;
    }
    let z = clamp_zoom(zoom) as f64;
    if (z - 1.0).abs() < 1e-6 {
        return fit;
    }
    let draw_w = ((fit.width() as f64 * z).round() as i32).max(1);
    let draw_h = ((fit.height() as f64 * z).round() as i32).max(1);
    let left = (canvas_w - draw_w) / 2;
    let top = (canvas_h - draw_h) / 2;
    PixelRect {
        left,
        top,
        right: left + draw_w,
        bottom: top + draw_h,
    }
}

pub fn clamp_rect(r: RectF) -> RectF {
    let w = r.w.clamp(MIN_BUTTON_NORM, 1.0);
    let h = r.h.clamp(MIN_BUTTON_NORM, 1.0);
    let x = r.x.clamp(0.0, 1.0 - w);
    let y = r.y.clamp(0.0, 1.0 - h);
    RectF { x, y, w, h }
}

// Places auto-added buttons in a 5x5 normalized grid within 0.03..=0.97
pub fn auto_grid_rect(index: usize) -> RectF {
    const COLS: usize = 5;
    const ROWS: usize = 5;
    const MARGIN: f32 = 0.03;
    const GAP: f32 = 0.02;
    const W: f32 = 0.172;
    const H: f32 = 0.16;
    let col = index % COLS;
    let row = (index / COLS) % ROWS;
    let x = MARGIN + col as f32 * (W + GAP);
    let y = MARGIN + row as f32 * (H + GAP);
    clamp_rect(RectF { x, y, w: W, h: H })
}

pub fn norm_to_px(r: RectF, bounds: PixelRect) -> PixelRect {
    let bw = bounds.width().max(1) as f32;
    let bh = bounds.height().max(1) as f32;
    let left = bounds.left + (r.x * bw).round() as i32;
    let top = bounds.top + (r.y * bh).round() as i32;
    let right = bounds.left + ((r.x + r.w) * bw).round() as i32;
    let bottom = bounds.top + ((r.y + r.h) * bh).round() as i32;
    PixelRect {
        left,
        top,
        right: right.max(left + 1),
        bottom: bottom.max(top + 1),
    }
}

pub fn px_to_norm(px: PixelRect, bounds: PixelRect) -> RectF {
    let bw = bounds.width().max(1) as f32;
    let bh = bounds.height().max(1) as f32;
    let l = px.left.min(px.right);
    let r = px.left.max(px.right);
    let t = px.top.min(px.bottom);
    let b = px.top.max(px.bottom);
    let raw = RectF {
        x: (l - bounds.left) as f32 / bw,
        y: (t - bounds.top) as f32 / bh,
        w: (r - l) as f32 / bw,
        h: (b - t) as f32 / bh,
    };
    clamp_rect(raw)
}

pub fn hit_test_button(px: i32, py: i32, rect: PixelRect, edge_px: i32) -> HitZone {
    let e = edge_px.max(1);
    let outer = PixelRect {
        left: rect.left - e,
        top: rect.top - e,
        right: rect.right + e,
        bottom: rect.bottom + e,
    };
    if !outer.contains(px, py) {
        return HitZone::None;
    }
    let eff_w = rect.width();
    let eff_h = rect.height();
    let ex = e.min((eff_w / 3).max(1));
    let ey = e.min((eff_h / 3).max(1));

    let near_l = (px - rect.left).abs() <= ex && px <= rect.left + ex;
    let near_r = (px - rect.right).abs() <= ex && px >= rect.right - ex;
    let near_t = (py - rect.top).abs() <= ey && py <= rect.top + ey;
    let near_b = (py - rect.bottom).abs() <= ey && py >= rect.bottom - ey;

    if near_t && near_l {
        HitZone::TopLeft
    } else if near_t && near_r {
        HitZone::TopRight
    } else if near_b && near_l {
        HitZone::BottomLeft
    } else if near_b && near_r {
        HitZone::BottomRight
    } else if near_l {
        HitZone::Left
    } else if near_r {
        HitZone::Right
    } else if near_t {
        HitZone::Top
    } else if near_b {
        HitZone::Bottom
    } else if rect.contains(px, py) {
        HitZone::Body
    } else {
        HitZone::None
    }
}

pub fn apply_drag_resize(orig: RectF, zone: HitZone, dx_norm: f32, dy_norm: f32) -> RectF {
    let mut left = orig.x;
    let mut top = orig.y;
    let mut right = orig.x + orig.w;
    let mut bottom = orig.y + orig.h;

    match zone {
        HitZone::None => return orig,
        HitZone::Body => {
            let w = orig.w.clamp(MIN_BUTTON_NORM, 1.0);
            let h = orig.h.clamp(MIN_BUTTON_NORM, 1.0);
            let x = (orig.x + dx_norm).clamp(0.0, 1.0 - w);
            let y = (orig.y + dy_norm).clamp(0.0, 1.0 - h);
            return RectF { x, y, w, h };
        }
        HitZone::Left | HitZone::TopLeft | HitZone::BottomLeft => {
            left = (left + dx_norm).clamp(0.0, (right - MIN_BUTTON_NORM).max(0.0));
        }
        HitZone::Right | HitZone::TopRight | HitZone::BottomRight => {
            right = (right + dx_norm).clamp((left + MIN_BUTTON_NORM).min(1.0), 1.0);
        }
        _ => {}
    }

    match zone {
        HitZone::Top | HitZone::TopLeft | HitZone::TopRight => {
            top = (top + dy_norm).clamp(0.0, (bottom - MIN_BUTTON_NORM).max(0.0));
        }
        HitZone::Bottom | HitZone::BottomLeft | HitZone::BottomRight => {
            bottom = (bottom + dy_norm).clamp((top + MIN_BUTTON_NORM).min(1.0), 1.0);
        }
        _ => {}
    }

    clamp_rect(RectF {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    })
}

pub fn vk_name(vk: u16) -> String {
    match vk {
        0x08 => "Back".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x10 => "Shift".into(),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0x11 => "Ctrl".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0x12 => "Alt".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0x13 => "Pause".into(),
        0x14 => "Caps".into(),
        0x1B => "Esc".into(),
        0x20 => "Space".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2C => "PrtSc".into(),
        0x2D => "Ins".into(),
        0x2E => "Del".into(),
        0x30..=0x39 => ((vk as u8) as char).to_string(),
        0x41..=0x5A => ((vk as u8) as char).to_string(),
        0x5B => "Win".into(),
        0x5C => "RWin".into(),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x6A => "Num*".into(),
        0x6B => "Num+".into(),
        0x6D => "Num-".into(),
        0x6E => "Num.".into(),
        0x6F => "Num/".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x90 => "NumLock".into(),
        0x91 => "ScrLk".into(),
        0xBA => ";".into(),
        0xBB => "=".into(),
        0xBC => ",".into(),
        0xBD => "-".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDB => "[".into(),
        0xDC => "\\".into(),
        0xDD => "]".into(),
        0xDE => "'".into(),
        _ => format!("VK_{vk:02X}"),
    }
}

pub fn scancode_name(sc: u16, extended: bool) -> String {
    match (sc, extended) {
        (0x01, false) => "Esc".into(),
        (0x02..=0x0A, false) => ((b'1' + (sc - 0x02) as u8) as char).to_string(),
        (0x0B, false) => "0".into(),
        (0x0C, false) => "-".into(),
        (0x0D, false) => "=".into(),
        (0x0E, false) => "Back".into(),
        (0x0F, false) => "Tab".into(),
        (0x10, false) => "Q".into(),
        (0x11, false) => "W".into(),
        (0x12, false) => "E".into(),
        (0x13, false) => "R".into(),
        (0x14, false) => "T".into(),
        (0x15, false) => "Y".into(),
        (0x16, false) => "U".into(),
        (0x17, false) => "I".into(),
        (0x18, false) => "O".into(),
        (0x19, false) => "P".into(),
        (0x1A, false) => "[".into(),
        (0x1B, false) => "]".into(),
        (0x1C, false) => "Enter".into(),
        (0x1C, true) => "KP_Ent".into(),
        (0x1D, false) => "LCtrl".into(),
        (0x1D, true) => "RCtrl".into(),
        (0x1E, false) => "A".into(),
        (0x1F, false) => "S".into(),
        (0x20, false) => "D".into(),
        (0x21, false) => "F".into(),
        (0x22, false) => "G".into(),
        (0x23, false) => "H".into(),
        (0x24, false) => "J".into(),
        (0x25, false) => "K".into(),
        (0x26, false) => "L".into(),
        (0x27, false) => ";".into(),
        (0x28, false) => "'".into(),
        (0x29, false) => "`".into(),
        (0x2A, false) => "LShift".into(),
        (0x2B, false) => "\\".into(),
        (0x2C, false) => "Z".into(),
        (0x2D, false) => "X".into(),
        (0x2E, false) => "C".into(),
        (0x2F, false) => "V".into(),
        (0x30, false) => "B".into(),
        (0x31, false) => "N".into(),
        (0x32, false) => "M".into(),
        (0x33, false) => ",".into(),
        (0x34, false) => ".".into(),
        (0x35, false) => "/".into(),
        (0x35, true) => "KP_/".into(),
        (0x36, false) => "RShift".into(),
        (0x37, false) => "KP_*".into(),
        (0x37, true) => "PrtSc".into(),
        (0x38, false) => "LAlt".into(),
        (0x38, true) => "RAlt".into(),
        (0x39, false) => "Space".into(),
        (0x3A, false) => "Caps".into(),
        (0x3B..=0x44, false) => format!("F{}", sc - 0x3A + 1),
        (0x45, false) => "Pause".into(),
        (0x45, true) => "NumLk".into(),
        (0x46, false) => "ScrLk".into(),
        (0x47, false) => "KP_7".into(),
        (0x47, true) => "Home".into(),
        (0x48, false) => "KP_8".into(),
        (0x48, true) => "Up".into(),
        (0x49, false) => "KP_9".into(),
        (0x49, true) => "PgUp".into(),
        (0x4A, false) => "KP_-".into(),
        (0x4B, false) => "KP_4".into(),
        (0x4B, true) => "Left".into(),
        (0x4C, false) => "KP_5".into(),
        (0x4D, false) => "KP_6".into(),
        (0x4D, true) => "Right".into(),
        (0x4E, false) => "KP_+".into(),
        (0x4F, false) => "KP_1".into(),
        (0x4F, true) => "End".into(),
        (0x50, false) => "KP_2".into(),
        (0x50, true) => "Down".into(),
        (0x51, false) => "KP_3".into(),
        (0x51, true) => "PgDn".into(),
        (0x52, false) => "KP_0".into(),
        (0x52, true) => "Ins".into(),
        (0x53, false) => "KP_.".into(),
        (0x53, true) => "Del".into(),
        (0x57, false) => "F11".into(),
        (0x58, false) => "F12".into(),
        (0x5B, true) => "LWin".into(),
        (0x5C, true) => "RWin".into(),
        _ if extended => format!("E0:{sc:02X}"),
        _ => format!("SC:{sc:02X}"),
    }
}

pub fn format_trigger_short(trigger: &InputTrigger) -> String {
    match trigger {
        InputTrigger::Key(k) => scancode_name(k.scancode, k.extended),
        InputTrigger::Mouse(m) => match m {
            MouseTrigger::Left => "LMB".into(),
            MouseTrigger::Right => "RMB".into(),
            MouseTrigger::Middle => "MMB".into(),
            MouseTrigger::XButton1 => "XB1".into(),
            MouseTrigger::XButton2 => "XB2".into(),
            MouseTrigger::WheelUp => "Whl+".into(),
            MouseTrigger::WheelDown => "Whl-".into(),
            MouseTrigger::HWheelLeft => "HWhlL".into(),
            MouseTrigger::HWheelRight => "HWhlR".into(),
        },
    }
}

fn short_command_name(command: &str) -> String {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return "Shell".into();
    }
    let file = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
    if file.is_empty() {
        "Shell".into()
    } else {
        file.to_string()
    }
}

pub fn format_action_short(action: &Action) -> String {
    match action {
        Action::NoChange => "No Change".into(),
        Action::SingleKey { vk, .. } => vk_name(*vk),
        Action::ModifierChord { modifiers, key, .. } => {
            let mut parts: Vec<String> = modifiers.iter().map(|m| vk_name(*m)).collect();
            parts.push(vk_name(*key));
            parts.join("+")
        }
        Action::ProfileSwitch { mode, .. } => match mode {
            ProfileSwitchMode::NextProfile => "Next Prof".into(),
            ProfileSwitchMode::PrevProfile => "Prev Prof".into(),
            ProfileSwitchMode::DirectProfile { name } => {
                if name.is_empty() {
                    "Profile".into()
                } else {
                    name.clone()
                }
            }
            ProfileSwitchMode::TogglePause => "Pause".into(),
            ProfileSwitchMode::TogglePopup => "Popup".into(),
        },
        Action::ShellCommand { command, .. } => short_command_name(command),
    }
}

pub fn format_action_label_or_short(action: &Action) -> String {
    action
        .label()
        .map(str::to_string)
        .unwrap_or_else(|| format_action_short(action))
}

pub fn format_action_list_display(action: &Action) -> String {
    match action.label() {
        Some(label) => format!("{label} ({})", format_action_short(action)),
        None => format_action_short(action),
    }
}

pub fn filter_vk_choices(choices: &[(u16, String)], query: &str) -> Vec<(u16, String)> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return choices.to_vec();
    }
    let mut prefix = Vec::new();
    let mut contains = Vec::new();
    for item in choices {
        let name = item.1.to_lowercase();
        if name.starts_with(&q) {
            prefix.push(item.clone());
        } else if name.contains(&q) {
            contains.push(item.clone());
        }
    }
    prefix.extend(contains);
    prefix
}

// Computes the UTF-16 range deleted by Ctrl+Backspace in an edit control
pub fn prev_word_delete_range(units: &[u16], sel_start: usize, sel_end: usize) -> (usize, usize) {
    let start = sel_start.min(units.len());
    let end = sel_end.min(units.len());
    if start != end {
        return (start.min(end), start.max(end));
    }
    if start == 0 {
        return (0, 0);
    }
    let is_ws = |u: u16| char::from_u32(u as u32).is_some_and(char::is_whitespace);
    let is_word =
        |u: u16| char::from_u32(u as u32).is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut i = start;
    while i > 0 && is_ws(units[i - 1]) {
        i -= 1;
    }
    if i > 0 {
        let target_word = is_word(units[i - 1]);
        while i > 0 && !is_ws(units[i - 1]) && is_word(units[i - 1]) == target_word {
            i -= 1;
        }
    }
    (i, start)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{VK_CONTROL, VK_RETURN, VK_S, VK_SHIFT};
    use crate::input::KeyTrigger;

    #[test]
    fn aspect_fit_letterboxes_and_pillarboxes() {
        let wide = aspect_fit_rect(800, 600, 1600, 800);
        assert_eq!(
            wide,
            PixelRect {
                left: 0,
                top: 100,
                right: 800,
                bottom: 500
            }
        );

        let tall = aspect_fit_rect(800, 600, 400, 600);
        assert_eq!(
            tall,
            PixelRect {
                left: 200,
                top: 0,
                right: 600,
                bottom: 600
            }
        );

        let zero = aspect_fit_rect(500, 300, 0, 100);
        assert_eq!(
            zero,
            PixelRect {
                left: 0,
                top: 0,
                right: 500,
                bottom: 300
            }
        );
    }

    #[test]
    fn scaled_fit_rect_respects_zoom_and_clamps() {
        let fit = scaled_fit_rect(800, 600, 1600, 800, 1.0);
        assert_eq!(
            fit,
            PixelRect {
                left: 0,
                top: 100,
                right: 800,
                bottom: 500
            }
        );

        let half = scaled_fit_rect(800, 600, 1600, 800, 0.5);
        assert_eq!(
            half,
            PixelRect {
                left: 200,
                top: 200,
                right: 600,
                bottom: 400
            }
        );

        let double = scaled_fit_rect(800, 600, 1600, 800, 2.0);
        assert_eq!(
            double,
            PixelRect {
                left: -400,
                top: -100,
                right: 1200,
                bottom: 700
            }
        );

        let clamped_low = scaled_fit_rect(800, 600, 1600, 800, 0.05);
        assert_eq!(clamped_low, scaled_fit_rect(800, 600, 1600, 800, MIN_ZOOM));

        let clamped_high = scaled_fit_rect(800, 600, 1600, 800, 5.0);
        assert_eq!(clamped_high, scaled_fit_rect(800, 600, 1600, 800, MAX_ZOOM));

        let nan = scaled_fit_rect(800, 600, 1600, 800, f32::NAN);
        assert_eq!(nan, fit);
    }

    #[test]
    fn norm_and_px_round_trip() {
        let bounds = PixelRect {
            left: 100,
            top: 50,
            right: 500,
            bottom: 250,
        };
        let orig = RectF {
            x: 0.25,
            y: 0.5,
            w: 0.2,
            h: 0.25,
        };
        let px = norm_to_px(orig, bounds);
        assert_eq!(
            px,
            PixelRect {
                left: 200,
                top: 150,
                right: 280,
                bottom: 200
            }
        );
        let back = px_to_norm(px, bounds);
        assert!((back.x - orig.x).abs() < 1e-4);
        assert!((back.y - orig.y).abs() < 1e-4);
        assert!((back.w - orig.w).abs() < 1e-4);
        assert!((back.h - orig.h).abs() < 1e-4);
    }

    #[test]
    fn px_to_norm_clamps_and_orders() {
        let bounds = PixelRect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let swapped = PixelRect {
            left: 120,
            top: 5,
            right: 120,
            bottom: 5,
        };
        let n = px_to_norm(swapped, bounds);
        assert!((n.w - MIN_BUTTON_NORM).abs() < 1e-6);
        assert!((n.h - MIN_BUTTON_NORM).abs() < 1e-6);
        assert!((n.x - (1.0 - MIN_BUTTON_NORM)).abs() < 1e-6);
        assert!((n.y - 0.05).abs() < 1e-6);
    }

    #[test]
    fn hit_test_detects_edges_corners_body_and_none() {
        let r = PixelRect {
            left: 100,
            top: 100,
            right: 200,
            bottom: 160,
        };
        assert_eq!(hit_test_button(150, 130, r, 6), HitZone::Body);
        assert_eq!(hit_test_button(100, 100, r, 6), HitZone::TopLeft);
        assert_eq!(hit_test_button(200, 100, r, 6), HitZone::TopRight);
        assert_eq!(hit_test_button(100, 160, r, 6), HitZone::BottomLeft);
        assert_eq!(hit_test_button(200, 160, r, 6), HitZone::BottomRight);
        assert_eq!(hit_test_button(101, 130, r, 6), HitZone::Left);
        assert_eq!(hit_test_button(199, 130, r, 6), HitZone::Right);
        assert_eq!(hit_test_button(150, 101, r, 6), HitZone::Top);
        assert_eq!(hit_test_button(150, 159, r, 6), HitZone::Bottom);
        assert_eq!(hit_test_button(50, 50, r, 6), HitZone::None);
    }

    #[test]
    fn drag_resize_clamps_bounds_and_min_size() {
        let orig = RectF {
            x: 0.2,
            y: 0.2,
            w: 0.3,
            h: 0.3,
        };
        let moved = apply_drag_resize(orig, HitZone::Body, 0.9, -0.5);
        assert!((moved.x - 0.7).abs() < 1e-6);
        assert!((moved.y - 0.0).abs() < 1e-6);
        assert!((moved.w - 0.3).abs() < 1e-6);

        let shrunk = apply_drag_resize(orig, HitZone::Left, 0.9, 0.0);
        assert!((shrunk.w - MIN_BUTTON_NORM).abs() < 1e-6);
        assert!((shrunk.x + shrunk.w - 0.5).abs() < 1e-6);

        let grown = apply_drag_resize(orig, HitZone::BottomRight, 0.9, 0.9);
        assert!((grown.x - 0.2).abs() < 1e-6);
        assert!((grown.y - 0.2).abs() < 1e-6);
        assert!((grown.w - 0.8).abs() < 1e-6);
        assert!((grown.h - 0.8).abs() < 1e-6);

        assert_eq!(apply_drag_resize(orig, HitZone::None, 0.5, 0.5), orig);
    }

    #[test]
    fn formats_trigger_and_action_labels() {
        let kp_enter = InputTrigger::Key(KeyTrigger {
            scancode: 0x1C,
            extended: true,
        });
        assert_eq!(format_trigger_short(&kp_enter), "KP_Ent");
        let numlk = InputTrigger::Key(KeyTrigger {
            scancode: 0x45,
            extended: true,
        });
        assert_eq!(format_trigger_short(&numlk), "NumLk");
        let pause = InputTrigger::Key(KeyTrigger {
            scancode: 0x45,
            extended: false,
        });
        assert_eq!(format_trigger_short(&pause), "Pause");
        assert_eq!(
            format_trigger_short(&InputTrigger::Mouse(MouseTrigger::XButton1)),
            "XB1"
        );
        assert_eq!(
            format_trigger_short(&InputTrigger::Mouse(MouseTrigger::WheelUp)),
            "Whl+"
        );

        assert_eq!(format_action_short(&Action::NoChange), "No Change");
        assert_eq!(
            format_action_short(&Action::SingleKey {
                vk: VK_RETURN,
                label: None,
            }),
            "Enter"
        );
        assert_eq!(
            format_action_short(&Action::ModifierChord {
                modifiers: vec![VK_CONTROL, VK_SHIFT],
                key: VK_S,
                label: None,
            }),
            "Ctrl+Shift+S"
        );
        assert_eq!(
            format_action_short(&Action::ProfileSwitch {
                mode: ProfileSwitchMode::DirectProfile {
                    name: "Gaming".into()
                },
                target_device: None,
                label: None,
            }),
            "Gaming"
        );
        assert_eq!(
            format_action_short(&Action::ProfileSwitch {
                mode: ProfileSwitchMode::TogglePopup,
                target_device: None,
                label: None,
            }),
            "Popup"
        );
        assert_eq!(
            format_action_short(&Action::ShellCommand {
                command: r"C:\Tools\script.exe".into(),
                args: None,
                working_dir: None,
                hide_window: true,
                label: None,
            }),
            "script.exe"
        );
    }

    #[test]
    fn vk_name_distinguishes_left_right_modifiers() {
        assert_eq!(vk_name(0x10), "Shift");
        assert_eq!(vk_name(0xA0), "LShift");
        assert_eq!(vk_name(0xA1), "RShift");
        assert_eq!(vk_name(0x11), "Ctrl");
        assert_eq!(vk_name(0xA2), "LCtrl");
        assert_eq!(vk_name(0xA3), "RCtrl");
        assert_eq!(vk_name(0x12), "Alt");
        assert_eq!(vk_name(0xA4), "LAlt");
        assert_eq!(vk_name(0xA5), "RAlt");
        assert_eq!(vk_name(0x5B), "Win");
        assert_eq!(vk_name(0x5C), "RWin");
    }

    #[test]
    fn filter_vk_choices_ranks_prefix_before_substring() {
        let choices = vec![
            (0xA0, "LShift".into()),
            (0x10, "Shift".into()),
            (0x20, "Space".into()),
            (0xA1, "RShift".into()),
        ];
        let all = filter_vk_choices(&choices, "   ");
        assert_eq!(all, choices);

        let names = |q: &str| -> Vec<String> {
            filter_vk_choices(&choices, q)
                .into_iter()
                .map(|(_, name)| name)
                .collect()
        };
        assert_eq!(names("sh"), vec!["Shift", "LShift", "RShift"]);
        assert_eq!(names("S"), vec!["Shift", "Space", "LShift", "RShift"]);
    }

    #[test]
    fn format_action_label_display() {
        let unlabeled = Action::SingleKey {
            vk: 0x41,
            label: None,
        };
        assert_eq!(format_action_label_or_short(&unlabeled), "A");
        assert_eq!(format_action_list_display(&unlabeled), "A");

        let labeled = Action::SingleKey {
            vk: 0x41,
            label: Some("  App X popup  ".into()),
        };
        assert_eq!(format_action_label_or_short(&labeled), "App X popup");
        assert_eq!(format_action_list_display(&labeled), "App X popup (A)");

        let blank = Action::SingleKey {
            vk: 0x41,
            label: Some("   ".into()),
        };
        assert_eq!(format_action_label_or_short(&blank), "A");
        assert_eq!(format_action_list_display(&blank), "A");
    }

    #[test]
    fn next_wheel_zoom_requires_image_view_and_control() {
        assert_eq!(next_wheel_zoom(false, 1.0, 0x0008, 120), None);
        assert_eq!(next_wheel_zoom(true, 1.0, 0, 120), None);
    }

    #[test]
    fn next_wheel_zoom_handles_zero_and_clamps() {
        const MK_CONTROL: u32 = 0x0008;
        assert_eq!(next_wheel_zoom(true, 1.5, MK_CONTROL, 0), Some(1.5));
        assert_eq!(next_wheel_zoom(true, 9.0, MK_CONTROL, 0), Some(MAX_ZOOM));
        let zoomed_in = next_wheel_zoom(true, 1.0, MK_CONTROL, 120).unwrap();
        assert!((zoomed_in - 1.15).abs() < 1e-6);
        let zoomed_out = next_wheel_zoom(true, 1.0, MK_CONTROL, -120).unwrap();
        assert!((zoomed_out - 0.85).abs() < 1e-6);
        assert_eq!(next_wheel_zoom(true, 1.95, MK_CONTROL, 120), Some(MAX_ZOOM));
        assert_eq!(next_wheel_zoom(true, 0.3, MK_CONTROL, -120), Some(MIN_ZOOM));
    }

    #[test]
    fn prev_word_delete_range_handles_words_spaces_punctuation_and_selection() {
        let utf16 = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(prev_word_delete_range(&utf16(""), 0, 0), (0, 0));
        assert_eq!(prev_word_delete_range(&utf16("Shift"), 5, 5), (0, 5));
        assert_eq!(
            prev_word_delete_range(&utf16("App X popup"), 11, 11),
            (6, 11)
        );
        assert_eq!(prev_word_delete_range(&utf16("foo   "), 6, 6), (0, 6));
        let path = utf16(r"C:\Tools\app");
        assert_eq!(prev_word_delete_range(&path, 12, 12), (9, 12));
        assert_eq!(prev_word_delete_range(&path, 9, 9), (8, 9));
        assert_eq!(prev_word_delete_range(&utf16("hello world"), 2, 7), (2, 7));
        assert_eq!(prev_word_delete_range(&utf16("hello world"), 7, 2), (2, 7));
    }

    #[test]
    fn auto_grid_rect_stays_in_bounds_and_does_not_overlap() {
        let rects: Vec<RectF> = (0..20).map(auto_grid_rect).collect();
        for r in &rects {
            assert!(r.x >= 0.0 && r.y >= 0.0);
            assert!(r.x + r.w <= 1.0 && r.y + r.h <= 1.0);
            assert!(r.w > 0.0 && r.h > 0.0);
        }
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = rects[i];
                let b = rects[j];
                let sep_x = a.x + a.w <= b.x || b.x + b.w <= a.x;
                let sep_y = a.y + a.h <= b.y || b.y + b.h <= a.y;
                assert!(sep_x || sep_y, "rects {i} ({a:?}) and {j} ({b:?}) overlap");
            }
        }
    }
}
