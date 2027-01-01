use crate::constants::*;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyTrigger {
    pub scancode: u16,
    pub extended: bool,
}

// Raw Input keyboard flags shared by normalization and tests
pub const RI_KEY_E0: u16 = 0x02;
pub const RI_KEY_E1: u16 = 0x04;

// Normalizes Raw Input keyboard fields into a unified trigger
pub fn normalize_raw_key(make_code: u16, flags: u16, vkey: u16) -> KeyTrigger {
    if flags & RI_KEY_E1 != 0 || vkey == VK_PAUSE {
        KeyTrigger {
            scancode: SC_NUMLOCK,
            extended: false,
        }
    } else if vkey == VK_NUMLOCK {
        KeyTrigger {
            scancode: SC_NUMLOCK,
            extended: true,
        }
    } else {
        KeyTrigger {
            scancode: make_code,
            extended: flags & RI_KEY_E0 != 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MouseTrigger {
    XButton1,
    XButton2,
    Middle,
    WheelUp,
    WheelDown,
    HWheelLeft,
    HWheelRight,
    Left,
    Right,
}

impl MouseTrigger {
    // Wheel triggers have no release event, they behave as taps
    pub fn is_wheel(self) -> bool {
        matches!(
            self,
            MouseTrigger::WheelUp
                | MouseTrigger::WheelDown
                | MouseTrigger::HWheelLeft
                | MouseTrigger::HWheelRight
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InputTrigger {
    Key(KeyTrigger),
    Mouse(MouseTrigger),
}

impl InputTrigger {
    pub fn is_wheel(self) -> bool {
        matches!(self, InputTrigger::Mouse(m) if m.is_wheel())
    }
}

fn default_hide_window() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileSwitchMode {
    NextProfile,
    PrevProfile,
    DirectProfile { name: String },
    TogglePause,
    TogglePopup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    NoChange,
    SingleKey {
        vk: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    ModifierChord {
        modifiers: Vec<u16>,
        key: u16,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    ProfileSwitch {
        mode: ProfileSwitchMode,
        #[serde(default)]
        target_device: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    ShellCommand {
        command: String,
        #[serde(default)]
        args: Option<String>,
        #[serde(default)]
        working_dir: Option<String>,
        #[serde(default = "default_hide_window")]
        hide_window: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
}

impl Action {
    pub fn label(&self) -> Option<&str> {
        match self {
            Action::SingleKey { label, .. }
            | Action::ModifierChord { label, .. }
            | Action::ProfileSwitch { label, .. }
            | Action::ShellCommand { label, .. } => {
                label.as_deref().map(str::trim).filter(|s| !s.is_empty())
            }
            Action::NoChange => None,
        }
    }
}

// Output of the tracker, applied by the platform emitter
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Output {
    KeyDown(u16),
    KeyUp(u16),
    ProfileSwitch {
        mode: ProfileSwitchMode,
        target_device: Option<String>,
    },
    Shell(Action),
}

// Phase 1 verification mapping used by --test-remap
pub fn test_remap_action(trigger: InputTrigger) -> Option<Action> {
    let chord = || Action::ModifierChord {
        modifiers: vec![VK_CONTROL, VK_SHIFT],
        key: VK_S,
        label: None,
    };
    match trigger {
        InputTrigger::Mouse(MouseTrigger::XButton1) => Some(Action::SingleKey {
            vk: VK_RETURN,
            label: None,
        }),
        InputTrigger::Key(KeyTrigger {
            scancode: SC_ENTER,
            extended: true,
        }) => Some(chord()),
        InputTrigger::Key(KeyTrigger {
            scancode: SC_NUMPAD0,
            extended: false,
        }) => Some(chord()),
        _ => None,
    }
}

// Hold-through tracker: maps held triggers to the synthetic keys they pressed
#[derive(Debug, Default)]
pub struct HeldKeyTracker {
    held: Vec<(InputTrigger, Vec<u16>)>,
}

impl HeldKeyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_held(&self, trigger: InputTrigger) -> bool {
        self.held.iter().any(|(t, _)| *t == trigger)
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn on_event(
        &mut self,
        trigger: InputTrigger,
        is_down: bool,
        action: &Action,
    ) -> Vec<Output> {
        if trigger.is_wheel() {
            return if is_down {
                Self::tap(action)
            } else {
                Vec::new()
            };
        }
        if !is_down {
            return match self.held.iter().position(|(t, _)| *t == trigger) {
                Some(i) => {
                    let (_, seq) = self.held.remove(i);
                    seq.into_iter().rev().map(Output::KeyUp).collect()
                }
                None => Vec::new(),
            };
        }
        if self.is_held(trigger) {
            // Auto-repeat: only SingleKey mirrors it
            return match action {
                Action::SingleKey { vk, .. } => vec![Output::KeyDown(*vk)],
                _ => Vec::new(),
            };
        }
        match action {
            Action::NoChange => Vec::new(),
            Action::SingleKey { vk, .. } => {
                self.held.push((trigger, vec![*vk]));
                vec![Output::KeyDown(*vk)]
            }
            Action::ModifierChord { modifiers, key, .. } => {
                let mut seq = modifiers.clone();
                seq.push(*key);
                let out = seq.iter().map(|vk| Output::KeyDown(*vk)).collect();
                self.held.push((trigger, seq));
                out
            }
            Action::ProfileSwitch {
                mode,
                target_device,
                ..
            } => {
                self.held.push((trigger, Vec::new()));
                vec![Output::ProfileSwitch {
                    mode: mode.clone(),
                    target_device: target_device.clone(),
                }]
            }
            Action::ShellCommand { .. } => {
                self.held.push((trigger, Vec::new()));
                vec![Output::Shell(action.clone())]
            }
        }
    }

    fn tap(action: &Action) -> Vec<Output> {
        match action {
            Action::NoChange => Vec::new(),
            Action::SingleKey { vk, .. } => vec![Output::KeyDown(*vk), Output::KeyUp(*vk)],
            Action::ModifierChord { modifiers, key, .. } => {
                let mut out: Vec<Output> = modifiers.iter().map(|m| Output::KeyDown(*m)).collect();
                out.push(Output::KeyDown(*key));
                out.push(Output::KeyUp(*key));
                out.extend(modifiers.iter().rev().map(|m| Output::KeyUp(*m)));
                out
            }
            Action::ProfileSwitch {
                mode,
                target_device,
                ..
            } => vec![Output::ProfileSwitch {
                mode: mode.clone(),
                target_device: target_device.clone(),
            }],
            Action::ShellCommand { .. } => vec![Output::Shell(action.clone())],
        }
    }

    // Key-ups for held synthetic keys, keeping empty fire-once triggers
    pub fn release_all(&mut self) -> Vec<Output> {
        let mut out = Vec::new();
        for (_, seq) in self.held.iter().rev() {
            out.extend(seq.iter().rev().copied().map(Output::KeyUp));
        }
        self.held.retain(|(_, seq)| seq.is_empty());
        out
    }
}

// Raw mouse button flags to triggers (RAWMOUSE usButtonFlags)
pub fn mouse_triggers_from_raw(flags: u16, button_data: i16) -> Vec<(MouseTrigger, bool)> {
    const MAP: [(u16, MouseTrigger, bool); 10] = [
        (0x0001, MouseTrigger::Left, true),
        (0x0002, MouseTrigger::Left, false),
        (0x0004, MouseTrigger::Right, true),
        (0x0008, MouseTrigger::Right, false),
        (0x0010, MouseTrigger::Middle, true),
        (0x0020, MouseTrigger::Middle, false),
        (0x0040, MouseTrigger::XButton1, true),
        (0x0080, MouseTrigger::XButton1, false),
        (0x0100, MouseTrigger::XButton2, true),
        (0x0200, MouseTrigger::XButton2, false),
    ];
    let mut out: Vec<(MouseTrigger, bool)> = MAP
        .iter()
        .filter(|(bit, _, _)| flags & bit != 0)
        .map(|(_, t, d)| (*t, *d))
        .collect();
    if flags & 0x0400 != 0 && button_data != 0 {
        let t = if button_data > 0 {
            MouseTrigger::WheelUp
        } else {
            MouseTrigger::WheelDown
        };
        out.push((t, true));
    }
    if flags & 0x0800 != 0 && button_data != 0 {
        let t = if button_data > 0 {
            MouseTrigger::HWheelRight
        } else {
            MouseTrigger::HWheelLeft
        };
        out.push((t, true));
    }
    out
}

// Low-level mouse hook message to trigger, None for moves and unknown messages
pub fn mouse_trigger_from_hook(msg: u32, mouse_data: u32) -> Option<(MouseTrigger, bool)> {
    let hi = (mouse_data >> 16) as u16;
    let delta = hi as i16;
    match msg {
        0x0201 => Some((MouseTrigger::Left, true)),
        0x0202 => Some((MouseTrigger::Left, false)),
        0x0204 => Some((MouseTrigger::Right, true)),
        0x0205 => Some((MouseTrigger::Right, false)),
        0x0207 => Some((MouseTrigger::Middle, true)),
        0x0208 => Some((MouseTrigger::Middle, false)),
        0x020B | 0x020C => {
            let t = match hi {
                1 => MouseTrigger::XButton1,
                2 => MouseTrigger::XButton2,
                _ => return None,
            };
            Some((t, msg == 0x020B))
        }
        0x020A if delta != 0 => Some((
            if delta > 0 {
                MouseTrigger::WheelUp
            } else {
                MouseTrigger::WheelDown
            },
            true,
        )),
        0x020E if delta != 0 => Some((
            if delta > 0 {
                MouseTrigger::HWheelRight
            } else {
                MouseTrigger::HWheelLeft
            },
            true,
        )),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct RawEvent {
    pub hdevice: isize,
    pub trigger: InputTrigger,
    pub is_down: bool,
    pub timestamp: Instant,
}

#[derive(Debug, Clone, Copy)]
pub struct HookEvent {
    pub trigger: InputTrigger,
    pub is_down: bool,
    pub timestamp: Instant,
}

#[derive(Debug)]
pub struct CorrelationBuffer {
    window: Duration,
    raw: Vec<RawEvent>,
}

impl CorrelationBuffer {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            raw: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.raw.len()
    }

    pub fn is_empty(&self) -> bool {
        self.raw.is_empty()
    }

    pub fn push_raw(&mut self, ev: RawEvent) {
        self.expire(ev.timestamp);
        self.raw.push(ev);
    }

    // Drops raw events older than the window relative to now
    pub fn expire(&mut self, now: Instant) {
        let w = self.window;
        self.raw
            .retain(|r| now.saturating_duration_since(r.timestamp) <= w);
    }

    // Consumes the oldest raw event matching the hook event, returning its hdevice
    pub fn take_match(&mut self, hook: &HookEvent, now: Instant) -> Option<isize> {
        self.expire(now);
        let w = self.window;
        let idx = self.raw.iter().position(|r| {
            r.trigger == hook.trigger
                && r.is_down == hook.is_down
                && abs_diff(r.timestamp, hook.timestamp) <= w
        })?;
        Some(self.raw.remove(idx).hdevice)
    }
}

fn abs_diff(a: Instant, b: Instant) -> Duration {
    if a >= b {
        a - b
    } else {
        b - a
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(sc: u16) -> InputTrigger {
        InputTrigger::Key(KeyTrigger {
            scancode: sc,
            extended: false,
        })
    }

    fn downs(v: &[Output]) -> Vec<Output> {
        v.to_vec()
    }

    #[test]
    fn single_key_hold_through() {
        let mut t = HeldKeyTracker::new();
        let a = Action::SingleKey {
            vk: 0x41,
            label: None,
        };
        assert_eq!(t.on_event(key(1), true, &a), vec![Output::KeyDown(0x41)]);
        assert_eq!(t.on_event(key(1), true, &a), vec![Output::KeyDown(0x41)]);
        assert_eq!(t.on_event(key(1), false, &a), vec![Output::KeyUp(0x41)]);
        assert!(t.is_empty());
        assert!(t.on_event(key(1), false, &a).is_empty());
    }

    #[test]
    fn chord_ignores_repeat_and_releases_reverse() {
        let mut t = HeldKeyTracker::new();
        let a = Action::ModifierChord {
            modifiers: vec![1, 2],
            key: 3,
            label: None,
        };
        assert_eq!(
            t.on_event(key(1), true, &a),
            vec![Output::KeyDown(1), Output::KeyDown(2), Output::KeyDown(3)]
        );
        assert!(t.on_event(key(1), true, &a).is_empty());
        assert_eq!(
            t.on_event(key(1), false, &a),
            vec![Output::KeyUp(3), Output::KeyUp(2), Output::KeyUp(1)]
        );
    }

    #[test]
    fn wheel_is_tap() {
        let mut t = HeldKeyTracker::new();
        let w = InputTrigger::Mouse(MouseTrigger::WheelUp);
        let a = Action::ModifierChord {
            modifiers: vec![1],
            key: 2,
            label: None,
        };
        assert_eq!(
            t.on_event(w, true, &a),
            downs(&[
                Output::KeyDown(1),
                Output::KeyDown(2),
                Output::KeyUp(2),
                Output::KeyUp(1)
            ])
        );
        assert!(t.is_empty());
        let s = Action::SingleKey { vk: 9, label: None };
        assert_eq!(
            t.on_event(w, true, &s),
            vec![Output::KeyDown(9), Output::KeyUp(9)]
        );
    }

    #[test]
    fn fire_once_actions() {
        let mut t = HeldKeyTracker::new();
        let p = Action::ProfileSwitch {
            mode: ProfileSwitchMode::DirectProfile { name: "x".into() },
            target_device: None,
            label: None,
        };
        assert_eq!(t.on_event(key(1), true, &p).len(), 1);
        assert!(t.on_event(key(1), true, &p).is_empty());
        assert!(t.on_event(key(1), false, &p).is_empty());
        let s = Action::ShellCommand {
            command: "c".into(),
            args: None,
            working_dir: None,
            hide_window: true,
            label: None,
        };
        assert_eq!(t.on_event(key(2), true, &s), vec![Output::Shell(s.clone())]);
        assert!(t.on_event(key(2), true, &s).is_empty());
    }

    #[test]
    fn release_all_reverse_order() {
        let mut t = HeldKeyTracker::new();
        t.on_event(
            key(1),
            true,
            &Action::SingleKey {
                vk: 10,
                label: None,
            },
        );
        t.on_event(
            key(2),
            true,
            &Action::ModifierChord {
                modifiers: vec![20],
                key: 21,
                label: None,
            },
        );
        assert_eq!(
            t.release_all(),
            vec![Output::KeyUp(21), Output::KeyUp(20), Output::KeyUp(10)]
        );
        assert!(t.is_empty());
        assert!(t.release_all().is_empty());
    }

    #[test]
    fn fire_once_triggers_survive_release_all_until_up() {
        let mut t = HeldKeyTracker::new();
        let pause_btn = InputTrigger::Mouse(MouseTrigger::XButton1);
        let key_btn = InputTrigger::Mouse(MouseTrigger::XButton2);
        let shell_btn = InputTrigger::Mouse(MouseTrigger::Middle);

        t.on_event(
            pause_btn,
            true,
            &Action::ProfileSwitch {
                mode: ProfileSwitchMode::TogglePause,
                target_device: None,
                label: None,
            },
        );
        t.on_event(
            key_btn,
            true,
            &Action::SingleKey {
                vk: VK_RETURN,
                label: None,
            },
        );
        t.on_event(
            shell_btn,
            true,
            &Action::ShellCommand {
                command: "cmd.exe".into(),
                args: None,
                working_dir: None,
                hide_window: true,
                label: None,
            },
        );

        assert_eq!(t.release_all(), vec![Output::KeyUp(VK_RETURN)]);
        assert!(!t.is_held(key_btn));
        assert!(t.is_held(pause_btn));
        assert!(t.is_held(shell_btn));

        assert!(t.on_event(pause_btn, false, &Action::NoChange).is_empty());
        assert!(t.on_event(shell_btn, false, &Action::NoChange).is_empty());
        assert!(t.is_empty());
    }

    #[test]
    fn raw_mouse_flags() {
        assert_eq!(
            mouse_triggers_from_raw(0x40, 0),
            vec![(MouseTrigger::XButton1, true)]
        );
        assert_eq!(
            mouse_triggers_from_raw(0x200, 0),
            vec![(MouseTrigger::XButton2, false)]
        );
        assert_eq!(
            mouse_triggers_from_raw(0x400, -120),
            vec![(MouseTrigger::WheelDown, true)]
        );
        assert_eq!(
            mouse_triggers_from_raw(0x800, -120),
            vec![(MouseTrigger::HWheelLeft, true)]
        );
        assert!(mouse_triggers_from_raw(0, 0).is_empty());
    }

    #[test]
    fn hook_mouse_messages() {
        assert_eq!(
            mouse_trigger_from_hook(0x020B, 2 << 16),
            Some((MouseTrigger::XButton2, true))
        );
        assert_eq!(
            mouse_trigger_from_hook(0x020C, 1 << 16),
            Some((MouseTrigger::XButton1, false))
        );
        let down = ((-120i16) as u16 as u32) << 16;
        assert_eq!(
            mouse_trigger_from_hook(0x020A, down),
            Some((MouseTrigger::WheelDown, true))
        );
        assert_eq!(mouse_trigger_from_hook(0x0200, 0), None);
    }

    #[test]
    fn correlation_matches_and_expires() {
        let w = Duration::from_millis(20);
        let mut b = CorrelationBuffer::new(w);
        let t0 = Instant::now();
        let trig = key(5);
        b.push_raw(RawEvent {
            hdevice: 7,
            trigger: trig,
            is_down: true,
            timestamp: t0,
        });
        let wrong = HookEvent {
            trigger: trig,
            is_down: false,
            timestamp: t0,
        };
        assert_eq!(b.take_match(&wrong, t0), None);
        let hook = HookEvent {
            trigger: trig,
            is_down: true,
            timestamp: t0 + Duration::from_millis(5),
        };
        assert_eq!(b.take_match(&hook, t0 + Duration::from_millis(5)), Some(7));
        assert!(b.is_empty());

        b.push_raw(RawEvent {
            hdevice: 8,
            trigger: trig,
            is_down: true,
            timestamp: t0,
        });
        let late = t0 + Duration::from_millis(50);
        let hook = HookEvent {
            trigger: trig,
            is_down: true,
            timestamp: late,
        };
        assert_eq!(b.take_match(&hook, late), None);
        assert_eq!(b.len(), 0);
    }

    #[test]
    fn test_remap_table() {
        assert!(test_remap_action(InputTrigger::Mouse(MouseTrigger::XButton1)).is_some());
        assert!(test_remap_action(InputTrigger::Mouse(MouseTrigger::Left)).is_none());
        let np_enter = InputTrigger::Key(KeyTrigger {
            scancode: SC_ENTER,
            extended: true,
        });
        assert!(test_remap_action(np_enter).is_some());
        assert!(test_remap_action(key(SC_ENTER)).is_none());
    }

    #[test]
    fn numlock_and_pause_normalization() {
        let raw_numlock = normalize_raw_key(SC_NUMLOCK, 0, VK_NUMLOCK);
        assert_eq!(
            raw_numlock,
            KeyTrigger {
                scancode: SC_NUMLOCK,
                extended: true
            }
        );

        let raw_pause_e1 = normalize_raw_key(0x1D, RI_KEY_E1, VK_PAUSE);
        let raw_pause_flag = normalize_raw_key(0x1D, RI_KEY_E1, 0);
        assert_eq!(
            raw_pause_e1,
            KeyTrigger {
                scancode: SC_NUMLOCK,
                extended: false
            }
        );
        assert_eq!(raw_pause_flag, raw_pause_e1);
        assert_ne!(raw_numlock, raw_pause_e1);

        let raw_lctrl = normalize_raw_key(0x1D, 0, VK_CONTROL);
        assert_eq!(
            raw_lctrl,
            KeyTrigger {
                scancode: 0x1D,
                extended: false
            }
        );
        assert_ne!(raw_pause_e1, raw_lctrl);
    }

    #[test]
    fn action_label_serde_roundtrip_and_backcompat() {
        let raw = "[SingleKey]\nvk = 65\n";
        let parsed: Action = toml::from_str(raw).unwrap();
        assert_eq!(
            parsed,
            Action::SingleKey {
                vk: 65,
                label: None,
            }
        );
        assert_eq!(parsed.label(), None);

        let serialized = toml::to_string(&parsed).unwrap();
        assert!(!serialized.contains("label"));

        let labeled = Action::SingleKey {
            vk: 65,
            label: Some("App X popup".into()),
        };
        let text = toml::to_string(&labeled).unwrap();
        let back: Action = toml::from_str(&text).unwrap();
        assert_eq!(back, labeled);
        assert_eq!(back.label(), Some("App X popup"));

        let padded = Action::ProfileSwitch {
            mode: ProfileSwitchMode::NextProfile,
            target_device: None,
            label: Some("  Rename  ".into()),
        };
        assert_eq!(padded.label(), Some("Rename"));

        let blank = Action::ShellCommand {
            command: "cmd.exe".into(),
            args: None,
            working_dir: None,
            hide_window: true,
            label: Some("   ".into()),
        };
        assert_eq!(blank.label(), None);
        assert_eq!(Action::NoChange.label(), None);
    }
}
