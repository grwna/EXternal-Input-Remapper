# Testing

## Automated tests (Linux & Windows)

Platform-independent logic is unit-tested via `cargo test --locked`:
- `src/input.rs` — `HeldKeyTracker` hold-through/repeat/reverse-release, fire-once orphan-up suppression, `NumLock`/`Pause` normalization, `CorrelationBuffer` matching/expiry, mouse message decoding.
- `src/hid.rs` — 8-byte and 9-byte USB HID boot report diffing, `canonicalize_numpad` and `hid_aliases` normalization, modifier bitmasks, rollover ignore, Usage ID to scancode/VK/name mapping.
- `src/device.rs` — `VID`/`PID` parsing, CLI arg parsing, and hot-plug handle registry.
- `src/config.rs` — TOML round-trip (including `canonicalize_numpad`, `hid_aliases`, `check_updates`), atomic save/replace, unreadable config backup, coalescing `ConfigSaver`, presence-aware `VID:PID` fallback, profile cycling & `DirectProfile` rename propagation, `swallow_unmapped`, portable-first + AppData fallback notice, `clear_app_data`.
- `src/updater.rs` — strict semver comparison, GitHub Release JSON parsing, trusted HTTPS URL and asset filename validation, in-memory pure-Rust SHA-256 against NIST and block-boundary vectors, and `SHA256SUMS.txt` verification.
- `src/worker.rs` — async worker submit/shutdown, `.ps1` PowerShell invocation, `ShellExecuteW` routing, and quoted command-line building.
- `src/ui/canvas_math.rs` & `src/ui/mod.rs` — aspect-fit, zoom clamping (including `Ctrl+Wheel` gating in Image View), auto-grid placement, normalized/pixel round-trip, hit-testing, drag-resize clamping, label formatting, Learn target matching.
- `src/main.rs` — CLI `--help` usage text regression check.
- `tools/test_release_notes.py` — `python3 -m unittest discover -s tools -p 'test_*.py'` verifying changelog extraction and verification-block assembly in `tools/release_notes.py` (run manually; not executed by `.github/workflows/ci.yml` or `tools/check.sh`).

## CI coverage

`.github/workflows/ci.yml` runs on every push to `main` and every pull request:
- `check-linux-gnu` (`ubuntu-24.04`): runs `tools/check.sh all`, i.e. `cargo fmt --check`, `cargo clippy --locked --target x86_64-pc-windows-gnu --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --locked --release --target x86_64-pc-windows-gnu`.
- `check-windows-msvc` (`windows-latest`): `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --locked --release` on native MSVC.

## Manual Windows hardware checklist

Win32 hooks, `WinUSB` hardware reads, WIC rendering, and tray interactions cannot run in headless Linux CI. Before cutting a release, verify on Windows 10/11:

1. **Launch & storage:** Double-click `exir.exe` (no console window); check **Settings** shows `Data folder (Portable): ...`; verify single-instance refocuses the window on second launch; verify `--console` and `--console --debug-input`.
2. **List View, Add/Remove Bindings & Image View:** On a device without an image, verify it opens in **List View**; click **Add Bindings**, tap several keys/buttons, click **Finish Adding**, verify live green highlight feedback (without Windows bell), test A-Z / Z-A sort toggle and up/down reorder buttons, and test batch **Remove Bindings** -> **Finish Removing**; then **Load Image**, toggle **List View / Image View**, test `-`/`Fit`/`+` and trackpad pinch zoom, and toggle **Edit Layout** -> **Done Editing** to move/resize boxes.
3. **`WinUSB` keyboard:** Detect device, **Learn** keys including `NumLock`, verify live green outline highlight, test **Ignore NumLock** (`canonicalize_numpad`, including `LWin+Arrow` corner keys) and `hid_aliases`, test **Pause Remap** checkbox sync with tray/hotkey, test `Key / Chord` hold-through + `F13`-`F24`, `ShellCommand`, `Swallow Unmapped`, unplug/replug reconnect, and confirm the primary keyboard's numpad and `NumLock` stay untouched.
4. **Mouse:** Detect mouse, **Learn** `XButton1`/`XButton2`, remap to `Enter`, confirm no Browser Back leak on mouse-up, confirm `Left`/`Right` click warning and automatic UI bypass.
5. **Profiles, tray, pause, popup, Clear Data, updates:** Add/copy/rename/reorder/remove profiles, test `NextProfile`, `TogglePause` (including unpausing while paused), and `TogglePopup` (including while paused), test `Ctrl+Alt+Shift+F12`, left/right/double-click tray behavior, popup profile dropdown switching (dropdown must not dismiss the popup), `Esc`/outside-click dismissal, **Pause**/**Resume** and **Open Window** buttons, newline-separated tray tooltip, and mouse-click bypass while the popup is open; test tray menu + **Run at Startup** + **Clear Data...**, and verify **Check for Updates** (Settings & tray) plus toggling **Check for updates on startup**.
