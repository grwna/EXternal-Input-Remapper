# Testing

## Automated tests (Linux & Windows)

Platform-independent logic is unit-tested via `cargo test --locked`:
- `src/input.rs` — `HeldKeyTracker` hold-through/repeat/reverse-release, fire-once orphan-up suppression, `NumLock`/`Pause` normalization, `CorrelationBuffer` matching/expiry, mouse message decoding.
- `src/hid.rs` — 8-byte and 9-byte USB HID boot report diffing, `canonicalize_numpad` and `hid_aliases` normalization, modifier bitmasks, rollover ignore, Usage ID to scancode/VK/name mapping.
- `src/device.rs` — `VID`/`PID` parsing, exact path + `VID:PID` fallback registry, hot-plug tracking.
- `src/config.rs` — TOML round-trip (including `canonicalize_numpad`, `hid_aliases`, `check_updates`), atomic save/replace, coalescing `ConfigSaver`, profile cycling, `swallow_unmapped`, portable-first + AppData fallback notice, `clear_app_data`.
- `src/updater.rs` — strict semver comparison, GitHub Release JSON parsing, trusted HTTPS URL and asset filename validation, pure-Rust SHA-256 against NIST vectors, and `SHA256SUMS.txt` verification.
- `src/worker.rs` — async worker submit and clean shutdown.
- `src/ui/canvas_math.rs` & `src/ui/mod.rs` — aspect-fit, zoom clamping, normalized/pixel round-trip, hit-testing, drag-resize clamping, label formatting, Learn target matching.

## CI coverage

`.github/workflows/ci.yml` runs on every push to `main` and every pull request:
- `check-linux-gnu` (`ubuntu-24.04`): `cargo fmt --check`, `cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings`, `cargo test --locked`, and `cargo build --locked --release --target x86_64-pc-windows-gnu`.
- `check-windows-msvc` (`windows-latest`): `cargo clippy`, `cargo test`, and `cargo build --release` on native MSVC.

## Manual Windows hardware checklist

Win32 hooks, `WinUSB` hardware reads, WIC rendering, and tray interactions cannot run in headless Linux CI. Before cutting a release, verify on Windows 10/11:

1. **Launch & storage:** Double-click `input-remapper.exe` (no console window); check **Settings** shows `Data folder (Portable): ...`; verify single-instance refocuses the window on second launch; verify `--console` and `--console --debug-input`.
2. **Visual mapper:** Load a PNG/BMP/JPG image, test `-`/`Fit`/`+` and trackpad pinch zoom, toggle **Edit Layout** -> **Done Editing**, draw/move/resize/delete transparent outline boxes.
3. **`WinUSB` keyboard:** Detect device, **Learn** keys including `NumLock`, verify live green outline highlight, test **Ignore NumLock (Numpad)** (`canonicalize_numpad`) and `hid_aliases`, test `Key / Chord` hold-through + `F13`-`F24`, `ShellCommand`, `Swallow Unmapped`, unplug/replug reconnect, and confirm the primary keyboard's numpad and `NumLock` stay untouched.
4. **Mouse:** Detect mouse, **Learn** `XButton1`/`XButton2`, remap to `Enter`, confirm no Browser Back leak on mouse-up, confirm `Left`/`Right` click warning and automatic UI bypass.
5. **Profiles, tray, pause, Clear Data, updates:** Add/copy/rename/reorder/remove profiles, test `NextProfile` and `TogglePause` (including unpausing while paused), test `Ctrl+Alt+Shift+F12`, test tray menu + **Run at Startup** + **Clear Data...**, and verify **Check for Updates** (Settings & tray) plus toggling **Check for updates on startup**.
