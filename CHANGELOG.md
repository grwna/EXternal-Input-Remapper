# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **Hide** / **Unhide** toggle in the Profiles pane, marking hidden profiles with a hidden-eye icon. Hidden profiles are skipped by `NextProfile` / `PrevProfile` quick-swap cycling and omitted from the tray menu and tray quick popup (an active hidden profile stays in the popup dropdown until you switch away), but remain accessible in the main window and via `DirectProfile` bindings. Stored per device as `hidden_profiles` in `config.toml`.
- Optional **Label** field in the Action editor for any non-`NoChange` action (`SingleKey`, `ModifierChord`, `ProfileSwitch`, `ShellCommand`), shown as `Trigger -> Label (Action)` in List View and as the label in Image View.
- Bare modifier keys (`LCtrl`, `RCtrl`, `LShift`, `RShift`, `LAlt`, `RAlt`, `Win`, `RWin`) can be mapped directly as a single key via the **Key** box or by tapping the modifier in **Record** mode.
- **Revert Changes** button (enabled when there are unsaved edits) and a **`?`** button next to **Apply** explaining the saving workflow.

### Changed

- Main-window edits (action fields, bindings, profiles, device checkboxes, layout) now take effect immediately in memory so bindings can be tested live. The **Save Button** is removed; click **Apply** (shown as **Apply*** when there are unsaved changes) to write changes permanently to `config.toml`. Closing the window hides EXIR to the tray while keeping live edits active; clicking **Revert Changes** or exiting from the tray without applying discards unsaved edits.
- The **Key** box is now editable and filters key choices live by substring as you type, ranking prefix matches first.
- Tray quick popup now fits the available screen height and shows a `+N more in Open Window` hint when there are more devices than fit.

### Fixed

- Tray quick popup now updates in place instead of rebuilding, eliminating flicker when switching profiles or refreshing pause, connection, and hidden-profile state.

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
