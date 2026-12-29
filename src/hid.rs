use crate::config::HidAlias;
use crate::constants::*;
use crate::input::KeyTrigger;

// Normalizes an 8-byte boot report or 9-byte Report-ID report, returning None on invalid or rollover frames
pub fn normalize_boot_report(
    buf: &[u8],
    canonicalize_numpad: bool,
    aliases: &[HidAlias],
) -> Option<[u8; 8]> {
    let (orig_mods, orig_keys) = HidReportDiff::parse_boot_report(buf)?;
    if orig_keys.contains(&0x01) {
        return None;
    }

    let mut out = [0u8; 8];
    out[0] = orig_mods;
    out[2..8].copy_from_slice(orig_keys);

    let mut aliased = [false; 6];
    let mut strip_mods = 0u8;

    for (i, &key) in orig_keys.iter().enumerate() {
        if key == 0 {
            continue;
        }
        for alias in aliases {
            if alias.usage == 0 || alias.usage != key {
                continue;
            }
            let mod_matches = if alias.mod_mask == 0 {
                orig_mods == 0
            } else {
                (orig_mods & alias.mod_mask) == alias.mod_mask
            };
            if mod_matches {
                out[2 + i] = alias.to_usage;
                aliased[i] = true;
                strip_mods |= alias.mod_mask;
                break;
            }
        }
    }

    out[0] = orig_mods & !strip_mods;

    if canonicalize_numpad && orig_mods == 0 {
        for (i, slot) in out[2..8].iter_mut().enumerate() {
            if aliased[i] {
                continue;
            }
            *slot = match *slot {
                0x49 => 0x62, // Insert -> KP_0
                0x4D => 0x59, // End -> KP_1
                0x51 => 0x5A, // Down -> KP_2
                0x4E => 0x5B, // PgDn -> KP_3
                0x50 => 0x5C, // Left -> KP_4
                0x4F => 0x5E, // Right -> KP_6
                0x4A => 0x5F, // Home -> KP_7
                0x52 => 0x60, // Up -> KP_8
                0x4B => 0x61, // PgUp -> KP_9
                0x4C => 0x63, // Delete -> KP_Dot
                other => other,
            };
        }
    } else if canonicalize_numpad && orig_mods == 0x08 {
        let mut matched_win_nav = false;
        for (i, slot) in out[2..8].iter_mut().enumerate() {
            if aliased[i] {
                continue;
            }
            let mapped = match *slot {
                0x4F => Some(0x59), // LWin+Right -> KP_1
                0x51 => Some(0x5B), // LWin+Down -> KP_3
                0x50 => Some(0x5F), // LWin+Left -> KP_7
                0x52 => Some(0x61), // LWin+Up -> KP_9
                _ => None,
            };
            if let Some(kp) = mapped {
                *slot = kp;
                matched_win_nav = true;
            }
        }
        if matched_win_nav {
            out[0] &= !0x08;
        }
    }

    Some(out)
}

// Tracks HID Boot Keyboard state and emits (usage, is_down) diffs per report
#[derive(Debug, Default, Clone)]
pub struct HidReportDiff {
    prev_mods: u8,
    prev_keys: Vec<u8>,
}

impl HidReportDiff {
    pub fn new() -> Self {
        Self::default()
    }

    // Parses an 8-byte boot report or a 9-byte report with leading Report ID
    pub fn parse_boot_report(buf: &[u8]) -> Option<(u8, &[u8])> {
        if buf.len() == 8 {
            Some((buf[0], &buf[2..8]))
        } else if buf.len() == 9 && buf[2] == 0 {
            Some((buf[1], &buf[3..9]))
        } else {
            None
        }
    }

    // Computes (hid_usage, is_down) transitions after optional alias and numpad normalization
    pub fn update_with_normalization(
        &mut self,
        buf: &[u8],
        canonicalize_numpad: bool,
        aliases: &[HidAlias],
    ) -> Vec<(u8, bool)> {
        let Some(norm) = normalize_boot_report(buf, canonicalize_numpad, aliases) else {
            return Vec::new();
        };
        let mods = norm[0];
        let keys = &norm[2..8];

        let mut curr_keys: Vec<u8> = Vec::with_capacity(keys.len());
        for &k in keys {
            if k != 0 && !curr_keys.contains(&k) {
                curr_keys.push(k);
            }
        }

        let mut events = Vec::new();
        let mod_changed = self.prev_mods ^ mods;
        for bit in 0..8u8 {
            if mod_changed & (1 << bit) != 0 {
                let is_down = mods & (1 << bit) != 0;
                events.push((0xE0 + bit, is_down));
            }
        }

        for &prev in &self.prev_keys {
            if !curr_keys.contains(&prev) {
                events.push((prev, false));
            }
        }
        for &curr in &curr_keys {
            if !self.prev_keys.contains(&curr) {
                events.push((curr, true));
            }
        }

        self.prev_mods = mods;
        self.prev_keys = curr_keys;
        events
    }
}

// Maps USB HID Keyboard/Keypad Usage IDs to Windows Set 1 KeyTrigger values
pub fn hid_usage_to_key_trigger(usage: u8) -> Option<KeyTrigger> {
    let (scancode, extended) = match usage {
        0x04 => (0x1E, false), // A
        0x05 => (0x30, false), // B
        0x06 => (0x2E, false), // C
        0x07 => (0x20, false), // D
        0x08 => (0x12, false), // E
        0x09 => (0x21, false), // F
        0x0A => (0x22, false), // G
        0x0B => (0x23, false), // H
        0x0C => (0x17, false), // I
        0x0D => (0x24, false), // J
        0x0E => (0x25, false), // K
        0x0F => (0x26, false), // L
        0x10 => (0x32, false), // M
        0x11 => (0x31, false), // N
        0x12 => (0x18, false), // O
        0x13 => (0x19, false), // P
        0x14 => (0x10, false), // Q
        0x15 => (0x13, false), // R
        0x16 => (0x1F, false), // S
        0x17 => (0x14, false), // T
        0x18 => (0x16, false), // U
        0x19 => (0x2F, false), // V
        0x1A => (0x11, false), // W
        0x1B => (0x2D, false), // X
        0x1C => (0x15, false), // Y
        0x1D => (0x2C, false), // Z
        0x1E => (0x02, false), // 1
        0x1F => (0x03, false), // 2
        0x20 => (0x04, false), // 3
        0x21 => (0x05, false), // 4
        0x22 => (0x06, false), // 5
        0x23 => (0x07, false), // 6
        0x24 => (0x08, false), // 7
        0x25 => (0x09, false), // 8
        0x26 => (0x0A, false), // 9
        0x27 => (0x0B, false), // 0
        0x28 => (SC_ENTER, false),
        0x29 => (0x01, false),       // Escape
        0x2A => (0x0E, false),       // Backspace
        0x2B => (0x0F, false),       // Tab
        0x2C => (0x39, false),       // Space
        0x2D => (0x0C, false),       // -
        0x2E => (0x0D, false),       // =
        0x2F => (0x1A, false),       // [
        0x30 => (0x1B, false),       // ]
        0x31 => (0x2B, false),       // \
        0x32 => (0x2B, false),       // Non-US #
        0x33 => (0x27, false),       // ;
        0x34 => (0x28, false),       // '
        0x35 => (0x29, false),       // `
        0x36 => (0x33, false),       // ,
        0x37 => (0x34, false),       // .
        0x38 => (0x35, false),       // /
        0x39 => (0x3A, false),       // CapsLock
        0x3A => (0x3B, false),       // F1
        0x3B => (0x3C, false),       // F2
        0x3C => (0x3D, false),       // F3
        0x3D => (0x3E, false),       // F4
        0x3E => (0x3F, false),       // F5
        0x3F => (0x40, false),       // F6
        0x40 => (0x41, false),       // F7
        0x41 => (0x42, false),       // F8
        0x42 => (0x43, false),       // F9
        0x43 => (0x44, false),       // F10
        0x44 => (0x57, false),       // F11
        0x45 => (0x58, false),       // F12
        0x46 => (0x37, true),        // PrintScreen
        0x47 => (0x46, false),       // ScrollLock
        0x48 => (SC_NUMLOCK, false), // Pause
        0x49 => (0x52, true),        // Insert
        0x4A => (0x47, true),        // Home
        0x4B => (0x49, true),        // PageUp
        0x4C => (0x53, true),        // Delete
        0x4D => (0x4F, true),        // End
        0x4E => (0x51, true),        // PageDown
        0x4F => (0x4D, true),        // Right
        0x50 => (0x4B, true),        // Left
        0x51 => (0x50, true),        // Down
        0x52 => (0x48, true),        // Up
        0x53 => (SC_NUMLOCK, true),  // NumLock
        0x54 => (0x35, true),        // KP /
        0x55 => (0x37, false),       // KP *
        0x56 => (0x4A, false),       // KP -
        0x57 => (0x4E, false),       // KP +
        0x58 => (SC_ENTER, true),    // KP Enter
        0x59 => (0x4F, false),       // KP 1
        0x5A => (0x50, false),       // KP 2
        0x5B => (0x51, false),       // KP 3
        0x5C => (0x4B, false),       // KP 4
        0x5D => (0x4C, false),       // KP 5
        0x5E => (0x4D, false),       // KP 6
        0x5F => (0x47, false),       // KP 7
        0x60 => (0x48, false),       // KP 8
        0x61 => (0x49, false),       // KP 9
        0x62 => (SC_NUMPAD0, false), // KP 0
        0x63 => (0x53, false),       // KP .
        0xE0 => (0x1D, false),       // LCtrl
        0xE1 => (0x2A, false),       // LShift
        0xE2 => (0x38, false),       // LAlt
        0xE3 => (0x5B, true),        // LGui
        0xE4 => (0x1D, true),        // RCtrl
        0xE5 => (0x36, false),       // RShift
        0xE6 => (0x38, true),        // RAlt
        0xE7 => (0x5C, true),        // RGui
        _ => return None,
    };
    Some(KeyTrigger { scancode, extended })
}

// Maps USB HID Keyboard/Keypad Usage IDs to Windows Virtual-Key codes
pub fn hid_usage_to_vk(usage: u8) -> Option<u16> {
    let vk = match usage {
        0x04..=0x1D => 0x41 + (usage - 0x04) as u16, // A..Z
        0x1E..=0x26 => 0x31 + (usage - 0x1E) as u16, // 1..9
        0x27 => 0x30,                                // 0
        0x28 => VK_RETURN,
        0x29 => 0x1B,                                // VK_ESCAPE
        0x2A => 0x08,                                // VK_BACK
        0x2B => 0x09,                                // VK_TAB
        0x2C => 0x20,                                // VK_SPACE
        0x2D => 0xBD,                                // VK_OEM_MINUS
        0x2E => 0xBB,                                // VK_OEM_PLUS
        0x2F => 0xDB,                                // VK_OEM_4
        0x30 => 0xDD,                                // VK_OEM_6
        0x31 | 0x32 => 0xDC,                         // VK_OEM_5
        0x33 => 0xBA,                                // VK_OEM_1
        0x34 => 0xDE,                                // VK_OEM_7
        0x35 => 0xC0,                                // VK_OEM_3
        0x36 => 0xBC,                                // VK_OEM_COMMA
        0x37 => 0xBE,                                // VK_OEM_PERIOD
        0x38 => 0xBF,                                // VK_OEM_2
        0x39 => 0x14,                                // VK_CAPITAL
        0x3A..=0x45 => 0x70 + (usage - 0x3A) as u16, // F1..F12
        0x46 => 0x2C,                                // VK_SNAPSHOT
        0x47 => 0x91,                                // VK_SCROLL
        0x48 => VK_PAUSE,
        0x49 => 0x2D, // VK_INSERT
        0x4A => 0x24, // VK_HOME
        0x4B => 0x21, // VK_PRIOR
        0x4C => 0x2E, // VK_DELETE
        0x4D => 0x23, // VK_END
        0x4E => 0x22, // VK_NEXT
        0x4F => 0x27, // VK_RIGHT
        0x50 => 0x25, // VK_LEFT
        0x51 => 0x28, // VK_DOWN
        0x52 => 0x26, // VK_UP
        0x53 => VK_NUMLOCK,
        0x54 => 0x6F,                                // VK_DIVIDE
        0x55 => 0x6A,                                // VK_MULTIPLY
        0x56 => 0x6D,                                // VK_SUBTRACT
        0x57 => 0x6B,                                // VK_ADD
        0x58 => VK_RETURN,                           // KP Enter
        0x59..=0x61 => 0x61 + (usage - 0x59) as u16, // VK_NUMPAD1..9
        0x62 => 0x60,                                // VK_NUMPAD0
        0x63 => 0x6E,                                // VK_DECIMAL
        0xE0 => 0xA2,                                // VK_LCONTROL
        0xE1 => 0xA0,                                // VK_LSHIFT
        0xE2 => 0xA4,                                // VK_LMENU
        0xE3 => 0x5B,                                // VK_LWIN
        0xE4 => 0xA3,                                // VK_RCONTROL
        0xE5 => 0xA1,                                // VK_RSHIFT
        0xE6 => 0xA5,                                // VK_RMENU
        0xE7 => 0x5C,                                // VK_RWIN
        _ => return None,
    };
    Some(vk)
}

// Returns a human-readable label for a USB HID Keyboard/Keypad usage ID
pub fn hid_usage_name(usage: u8) -> String {
    match usage {
        0x04..=0x1D => ((b'A' + (usage - 0x04)) as char).to_string(),
        0x1E..=0x26 => ((b'1' + (usage - 0x1E)) as char).to_string(),
        0x27 => "0".into(),
        0x28 => "Enter".into(),
        0x29 => "Escape".into(),
        0x2A => "Backspace".into(),
        0x2B => "Tab".into(),
        0x2C => "Space".into(),
        0x39 => "CapsLock".into(),
        0x3A..=0x45 => format!("F{}", usage - 0x3A + 1),
        0x46 => "PrintScreen".into(),
        0x47 => "ScrollLock".into(),
        0x48 => "Pause".into(),
        0x49 => "Insert".into(),
        0x4A => "Home".into(),
        0x4B => "PageUp".into(),
        0x4C => "Delete".into(),
        0x4D => "End".into(),
        0x4E => "PageDown".into(),
        0x4F => "Right".into(),
        0x50 => "Left".into(),
        0x51 => "Down".into(),
        0x52 => "Up".into(),
        0x53 => "NumLock".into(),
        0x54 => "KP_Divide".into(),
        0x55 => "KP_Multiply".into(),
        0x56 => "KP_Minus".into(),
        0x57 => "KP_Plus".into(),
        0x58 => "KP_Enter".into(),
        0x59..=0x61 => format!("KP_{}", usage - 0x59 + 1),
        0x62 => "KP_0".into(),
        0x63 => "KP_Dot".into(),
        0xE0 => "LCtrl".into(),
        0xE1 => "LShift".into(),
        0xE2 => "LAlt".into(),
        0xE3 => "LGui".into(),
        0xE4 => "RCtrl".into(),
        0xE5 => "RShift".into(),
        0xE6 => "RAlt".into(),
        0xE7 => "RGui".into(),
        _ => format!("HID:0x{usage:02X}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_report_press_release_and_multi_key() {
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0x04, 0, 0, 0, 0, 0], false, &[]),
            vec![(0x04, true)]
        );
        assert!(d
            .update_with_normalization(&[0, 0, 0x04, 0, 0, 0, 0, 0], false, &[])
            .is_empty());
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0x04, 0x05, 0, 0, 0, 0], false, &[]),
            vec![(0x05, true)]
        );
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0x05, 0x06, 0, 0, 0, 0], false, &[]),
            vec![(0x04, false), (0x06, true)]
        );
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0, 0, 0, 0, 0, 0], false, &[]),
            vec![(0x05, false), (0x06, false)]
        );
    }

    #[test]
    fn boot_report_modifiers() {
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0b0000_0011, 0, 0x16, 0, 0, 0, 0, 0], false, &[]),
            vec![(0xE0, true), (0xE1, true), (0x16, true)]
        );
        assert_eq!(
            d.update_with_normalization(&[0b0000_0010, 0, 0x16, 0, 0, 0, 0, 0], false, &[]),
            vec![(0xE0, false)]
        );
    }

    #[test]
    fn ignores_rollover_error_frame() {
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0x01, 0, 0x04, 0, 0, 0, 0, 0], false, &[]),
            vec![(0xE0, true), (0x04, true)]
        );
        assert!(d
            .update_with_normalization(&[0x00, 0, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01], false, &[])
            .is_empty());
        assert_eq!(
            d.update_with_normalization(&[0x01, 0, 0x04, 0, 0, 0, 0, 0], false, &[]),
            Vec::new()
        );
        assert_eq!(
            d.update_with_normalization(&[0x00, 0, 0, 0, 0, 0, 0, 0], false, &[]),
            vec![(0xE0, false), (0x04, false)]
        );
    }

    #[test]
    fn handles_nine_byte_report_id() {
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0x01, 0x02, 0x00, 0x58, 0, 0, 0, 0, 0], false, &[]),
            vec![(0xE1, true), (0x58, true)]
        );
        assert!(d
            .update_with_normalization(&[0x01, 0x02, 0xFF, 0x58, 0, 0, 0, 0, 0], false, &[])
            .is_empty());
        assert!(d
            .update_with_normalization(&[0x01, 0x02], false, &[])
            .is_empty());
    }

    #[test]
    fn maps_keypad_and_special_usages() {
        assert_eq!(
            hid_usage_to_key_trigger(0x53),
            Some(KeyTrigger {
                scancode: SC_NUMLOCK,
                extended: true
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0x58),
            Some(KeyTrigger {
                scancode: SC_ENTER,
                extended: true
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0x28),
            Some(KeyTrigger {
                scancode: SC_ENTER,
                extended: false
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0x62),
            Some(KeyTrigger {
                scancode: SC_NUMPAD0,
                extended: false
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0x2A),
            Some(KeyTrigger {
                scancode: 0x0E,
                extended: false
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0x45),
            Some(KeyTrigger {
                scancode: 0x58,
                extended: false
            })
        );
        assert_eq!(
            hid_usage_to_key_trigger(0xE4),
            Some(KeyTrigger {
                scancode: 0x1D,
                extended: true
            })
        );
    }

    #[test]
    fn maps_hid_usage_to_vk_and_name() {
        assert_eq!(hid_usage_to_vk(0x04), Some(0x41));
        assert_eq!(hid_usage_to_vk(0x1E), Some(0x31));
        assert_eq!(hid_usage_to_vk(0x27), Some(0x30));
        assert_eq!(hid_usage_to_vk(0x45), Some(VK_F12));
        assert_eq!(hid_usage_to_vk(0x53), Some(VK_NUMLOCK));
        assert_eq!(hid_usage_to_vk(0x58), Some(VK_RETURN));
        assert_eq!(hid_usage_to_vk(0x62), Some(0x60));
        assert_eq!(hid_usage_to_vk(0x2A), Some(0x08));

        assert_eq!(hid_usage_name(0x62), "KP_0");
        assert_eq!(hid_usage_name(0x58), "KP_Enter");
        assert_eq!(hid_usage_name(0x53), "NumLock");
        assert_eq!(hid_usage_name(0x2A), "Backspace");
        assert_eq!(hid_usage_name(0xAA), "HID:0xAA");
    }

    #[test]
    fn canonicalizes_unmodified_nav_keys_to_keypad() {
        let cases = [
            (0x49, 0x62),
            (0x4D, 0x59),
            (0x51, 0x5A),
            (0x4E, 0x5B),
            (0x50, 0x5C),
            (0x4F, 0x5E),
            (0x4A, 0x5F),
            (0x52, 0x60),
            (0x4B, 0x61),
            (0x4C, 0x63),
        ];
        for (nav, kp) in cases {
            assert_eq!(
                normalize_boot_report(&[0, 0, nav, 0, 0, 0, 0, 0], true, &[]),
                Some([0, 0, kp, 0, 0, 0, 0, 0])
            );
            // Disabled flag leaves usage untouched
            assert_eq!(
                normalize_boot_report(&[0, 0, nav, 0, 0, 0, 0, 0], false, &[]),
                Some([0, 0, nav, 0, 0, 0, 0, 0])
            );
        }
        // Nine-byte report with leading Report ID
        assert_eq!(
            normalize_boot_report(&[0x01, 0x00, 0x00, 0x4D, 0, 0, 0, 0, 0], true, &[]),
            Some([0, 0, 0x59, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn canonicalizes_lwin_arrow_corner_keys_to_keypad() {
        let cases = [
            (0x4F, 0x59), // LWin+Right -> KP_1
            (0x51, 0x5B), // LWin+Down -> KP_3
            (0x50, 0x5F), // LWin+Left -> KP_7
            (0x52, 0x61), // LWin+Up -> KP_9
        ];
        for (arrow, kp) in cases {
            assert_eq!(
                normalize_boot_report(&[0x08, 0, arrow, 0, 0, 0, 0, 0], true, &[]),
                Some([0x00, 0, kp, 0, 0, 0, 0, 0])
            );
            assert_eq!(
                normalize_boot_report(&[0x08, 0, arrow, 0, 0, 0, 0, 0], false, &[]),
                Some([0x08, 0, arrow, 0, 0, 0, 0, 0])
            );
        }
        // Explicit hid_aliases still take precedence over built-in corner canonicalization
        let aliases = vec![HidAlias {
            mod_mask: 0x08,
            usage: 0x4F,
            to_usage: 0x62,
        }];
        assert_eq!(
            normalize_boot_report(&[0x08, 0, 0x4F, 0, 0, 0, 0, 0], true, &aliases),
            Some([0x00, 0, 0x62, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn leaves_modified_nav_keys_untouched_without_alias() {
        assert_eq!(
            normalize_boot_report(&[0x02, 0, 0x4F, 0, 0, 0, 0, 0], true, &[]),
            Some([0x02, 0, 0x4F, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            normalize_boot_report(&[0x0A, 0, 0x4F, 0, 0, 0, 0, 0], true, &[]),
            Some([0x0A, 0, 0x4F, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            normalize_boot_report(&[0x08, 0, 0x04, 0, 0, 0, 0, 0], true, &[]),
            Some([0x08, 0, 0x04, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn applies_hid_alias_stripping_mod_and_rewriting_usage() {
        let aliases = vec![HidAlias {
            mod_mask: 0x08,
            usage: 0x4F,
            to_usage: 0x59,
        }];
        assert_eq!(
            normalize_boot_report(&[0x08, 0, 0x4F, 0, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x59, 0, 0, 0, 0, 0])
        );
        // Preserves unrelated modifier bits while stripping alias mask
        assert_eq!(
            normalize_boot_report(&[0x0A, 0, 0x4F, 0, 0, 0, 0, 0], true, &aliases),
            Some([0x02, 0, 0x59, 0, 0, 0, 0, 0])
        );
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0x08, 0, 0x4F, 0, 0, 0, 0, 0], true, &aliases),
            vec![(0x59, true)]
        );
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0, 0, 0, 0, 0, 0], true, &aliases),
            vec![(0x59, false)]
        );
    }

    #[test]
    fn normalization_ignores_rollover_frame() {
        let aliases = vec![HidAlias {
            mod_mask: 0x08,
            usage: 0x4F,
            to_usage: 0x59,
        }];
        assert_eq!(
            normalize_boot_report(
                &[0x08, 0, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01],
                true,
                &aliases
            ),
            None
        );
        let mut d = HidReportDiff::new();
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0x4D, 0, 0, 0, 0, 0], true, &aliases),
            vec![(0x59, true)]
        );
        assert!(d
            .update_with_normalization(&[0, 0, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01], true, &aliases)
            .is_empty());
        assert_eq!(
            d.update_with_normalization(&[0, 0, 0, 0, 0, 0, 0, 0], true, &aliases),
            vec![(0x59, false)]
        );
    }

    #[test]
    fn simultaneous_aliases_sharing_mod_mask() {
        let aliases = vec![
            HidAlias {
                mod_mask: 0x08,
                usage: 0x4F,
                to_usage: 0x59,
            },
            HidAlias {
                mod_mask: 0x08,
                usage: 0x50,
                to_usage: 0x5A,
            },
        ];
        assert_eq!(
            normalize_boot_report(&[0x08, 0, 0x4F, 0x50, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x59, 0x5A, 0, 0, 0, 0])
        );
        assert_eq!(
            normalize_boot_report(&[0x0A, 0, 0x4F, 0x50, 0, 0, 0, 0], true, &aliases),
            Some([0x02, 0, 0x59, 0x5A, 0, 0, 0, 0])
        );
    }

    #[test]
    fn ignores_zero_usage_alias() {
        let aliases = vec![HidAlias {
            mod_mask: 0x00,
            usage: 0x00,
            to_usage: 0x04,
        }];
        assert_eq!(
            normalize_boot_report(&[0x00, 0, 0x05, 0, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x05, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn zero_mod_mask_alias_requires_unmodified_report() {
        let aliases = vec![HidAlias {
            mod_mask: 0x00,
            usage: 0x4F,
            to_usage: 0x59,
        }];
        assert_eq!(
            normalize_boot_report(&[0x00, 0, 0x4F, 0, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x59, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            normalize_boot_report(&[0x02, 0, 0x4F, 0, 0, 0, 0, 0], false, &aliases),
            Some([0x02, 0, 0x4F, 0, 0, 0, 0, 0])
        );
    }

    #[test]
    fn alias_target_not_overwritten_by_canonicalize_numpad() {
        let aliases = vec![HidAlias {
            mod_mask: 0x00,
            usage: 0x04,
            to_usage: 0x4F,
        }];
        assert_eq!(
            normalize_boot_report(&[0x00, 0, 0x04, 0x4D, 0, 0, 0, 0], true, &aliases),
            Some([0x00, 0, 0x4F, 0x59, 0, 0, 0, 0])
        );
    }

    #[test]
    fn aliases_do_not_chain() {
        let aliases = vec![
            HidAlias {
                mod_mask: 0x00,
                usage: 0x04,
                to_usage: 0x05,
            },
            HidAlias {
                mod_mask: 0x00,
                usage: 0x05,
                to_usage: 0x06,
            },
        ];
        assert_eq!(
            normalize_boot_report(&[0x00, 0, 0x04, 0, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x05, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            normalize_boot_report(&[0x00, 0, 0x04, 0x05, 0, 0, 0, 0], false, &aliases),
            Some([0x00, 0, 0x05, 0x06, 0, 0, 0, 0])
        );
    }
}
