# Changelog

All notable user-visible changes to this project are documented in this file.

This project uses [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
[Semantic Versioning](https://semver.org/). See [docs/releasing.md](docs/releasing.md).

## [Unreleased]

### Added

- Per-device USB keyboard isolation over Microsoft's inbox `WinUSB` driver, supporting multiple external keyboards independently of the primary keyboard, with per-device `canonicalize_numpad` (**Ignore NumLock (Numpad)**) and generic `hid_aliases` normalization.
- Per-device mouse remapping via Raw Input (`WM_INPUT`) and `WH_MOUSE_LL` (`XButton1`, `XButton2`, `Middle`, wheel ticks, plus `Left`/`Right` click behind a confirmation warning and UI bypass).
- Hold-through `Key / Chord` remapping (including `F13`-`F24`), independent per-device `ProfileSwitch`, and async `ShellCommand` execution.
- Native Win32 three-pane UI with switchable **List View** and **Image View** (no photo required), continuous batch **Add Bindings** mode, WIC image loader, transparent outline buttons, zoom and trackpad pinch, Learn and Record modes, Settings, and Clear Data.
- Optional native `WinHTTP` auto-update checker (toggleable in Settings, plus manual checks in Settings and tray) with HTTPS-only GitHub Releases download, mandatory `SHA256SUMS.txt` verification, and safe binary replacement.
- Portable-first storage next to `input-remapper.exe` with an explicit fallback notice to `%APPDATA%\input-remapper\` when the folder is read-only.
- Native system tray (`Shell_NotifyIconW`), Windows Startup toggle (`--minimized`), single-instance mutex, and CLI flags (`--console`, `--debug-input`, `--list-devices`, `--test-remap`).
