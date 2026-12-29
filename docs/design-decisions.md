# Design Decisions

## 1. `WinUSB` for external keyboards, `WM_INPUT` + `WH_MOUSE_LL` for mice

Testing on Windows 10/11 confirmed an asymmetry in `win32k.sys`:
- For **mice**, `WM_INPUT` arrives before `WH_MOUSE_LL` (1-2 ms correlation), so user-mode isolation works with no driver changes.
- For **keyboards**, `WH_KEYBOARD_LL` runs synchronously before `WM_INPUT` is generated. Waiting inside `WH_KEYBOARD_LL` always times out, and swallowing the key stops `WM_INPUT` from firing at all.

Alternatives considered for keyboards:
- **`Interception` kernel filter driver:** Conflicts with kernel anti-cheats (Vanguard, FACEIT).
- **Global `WH_KEYBOARD` DLL injection (LuaMacros style):** Flagged by anti-cheats and leaks into Raw Input / DirectInput apps.
- **Scancode-only `WH_KEYBOARD_LL`:** Cannot separate an external numpad from the primary keyboard's numpad.

Chosen approach: bind each isolated external USB keyboard to Microsoft's inbox, signed `WinUSB.sys` driver.

Trade-offs:
- Requires a one-time Admin driver swap (Zadig) per isolated USB keyboard (reversible in Device Manager). Daily use runs as standard user (`asInvoker`).
- USB devices only (wired or 2.4 GHz USB dongles); does not cover Bluetooth or PS/2 keyboards.
- While `WinUSB` is bound, that keyboard only emits keys when `EXIR` is running.
- Supports unlimited simultaneous USB keyboards as independent devices, even identical models on different ports.

## 2. Native Win32 UI + WIC + `Shell_NotifyIconW`

The UI uses raw Win32 common controls (`ComCtl32` v6 via embedded manifest), WIC for image decoding, GDI double-buffering for the visual mapper, and native `Shell_NotifyIconW` for the system tray. The tray quick popup is a topmost native tool window on the tray thread using the same light-theme `COLOR_BTNFACE` background, `Segoe UI` fonts, buttons, and profile combo boxes. No Electron, WebView, egui, or `tray-icon` crates. Result: a standalone `.exe` with low idle RAM.

## 3. Portable-first storage with explicit AppData fallback

By default, `config.toml` and `assets/` live next to `exir.exe` so the whole setup travels in one folder. At startup, the app probes writability once. If the executable folder is read-only (such as `C:\Program Files\`), it falls back to `%APPDATA%\EXIR\` and notifies the user via a dialog (or tray balloon when started with `--minimized`).

## 4. Hold-through and repeat semantics

- `SingleKey` mirrors press, repeat, and release.
- `ModifierChord` presses modifiers then the main key on initial press, ignores auto-repeat, and releases in reverse order on release.
- Mouse wheel ticks emit an immediate down+up tap.
- `ProfileSwitch` and `ShellCommand` fire once on initial press.
- Pausing, switching profiles, unplugging a device, or exiting releases all currently held synthetic keys in reverse order.
