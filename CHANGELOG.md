# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-29

### Added

- **Pause Remap** checkbox in the main window top bar, synced with the system tray and emergency pause hotkey.
- List View reorder bar above the bindings list with Windows icon buttons to toggle sorting bindings A-Z / Z-A and move the selected binding up or down.
- **TogglePopup** profile-switch action to open or hide the tray quick popup, including while paused.
- Native light-theme tray quick popup with pause/resume, per-device connection status and profile selectors, and **Open Window**.

### Changed

- Tray tooltip now lists each device on its own newline-separated line.
- Highlight pressed bindings green in-place in List View instead of prefixing `[PRESSED]` text.
- Shortened **Ignore NumLock (Numpad)** to **Ignore NumLock**.
- Changed **Remove Bindings** to a batch toggle mode (`Remove Bindings` / `Finish Removing`) supporting both physical key/button presses and clicking rows/boxes.

### Fixed

- **Ignore NumLock** now also normalizes `LWin + Arrow` corner-key reports (`LWin+Right/Down/Left/Up` -> `KP_1/KP_3/KP_7/KP_9`) sent by some wireless numpads when `NumLock` is off, preventing stray `Win+Arrow` shortcuts from reaching Windows.
- Suppressed Windows system bell sounds when pressing keys while the `EXIR` window is focused.

## [0.1.0] - 2026-12-29

Initial release.

- Remaps external USB keyboards and numpads independently from your primary keyboard using Microsoft's `WinUSB` driver, with optional `NumLock` normalization and custom HID aliases.
- Remaps mouse buttons via Raw Input and `WH_MOUSE_LL`.
- Supports hold-through keys and chords (including `F13`-`F24`), independent per-device profiles, `TogglePause`, and local command/script actions.
- Native Win32 UI with a List View, batch `Add Bindings` capture, and an optional Image View for laying out button outlines over a photo of your device.
- Portable by default saving data next to binary, falling back to AppData if the folder is read-only.
- System tray icon, optional Windows startup (`--minimized`), `Ctrl+Alt+Shift+F12` emergency pause hotkey, and CLI diagnostic flags (`--console`, `--debug-input`, `--list-devices`, `--test-remap`).
- Optional GitHub Releases update checker that downloads over HTTPS and verifies checksum before replacing the binary.
