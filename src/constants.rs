use std::time::Duration;

pub const APP_NAME: &str = "input-remapper";
pub const GITHUB_REPO: &str = "grwna/input-interceptor-working-title";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// Maximum gap between a Raw Input event and its low-level hook counterpart
pub const CORRELATION_TIMEOUT: Duration = Duration::from_millis(20);

// Virtual key codes shared by platform independent logic
pub const VK_CANCEL: u16 = 0x03;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_PAUSE: u16 = 0x13;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_F12: u16 = 0x7B;
pub const VK_NUMLOCK: u16 = 0x90;
pub const VK_S: u16 = 0x53;

// Scancodes
pub const SC_NUMLOCK: u16 = 0x45;
pub const SC_ENTER: u16 = 0x1C;
pub const SC_NUMPAD0: u16 = 0x52;
