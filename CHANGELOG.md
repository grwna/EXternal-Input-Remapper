# Changelog

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0] - 2026-12-29

Initial release.

- Remaps external USB keyboards and numpads independently from your primary keyboard using Microsoft's `WinUSB` driver, with optional `NumLock` normalization and custom HID aliases.
- Remaps mouse buttons via Raw Input and `WH_MOUSE_LL`.
- Supports hold-through keys and chords (including `F13`-`F24`), independent per-device profiles, `TogglePause`, and local command/script actions.
- Native Win32 UI with a List View, batch `Add Bindings` capture, and an optional Image View for laying out button outlines over a photo of your device.
- Portable by default saving data next to binary, falling back to AppData if the folder is read-only.
- System tray icon, optional Windows startup (`--minimized`), `Ctrl+Alt+Shift+F12` emergency pause hotkey, and CLI diagnostic flags (`--console`, `--debug-input`, `--list-devices`, `--test-remap`).
- Optional GitHub Releases update checker that downloads over HTTPS and verifies checksum before replacing the binary.
