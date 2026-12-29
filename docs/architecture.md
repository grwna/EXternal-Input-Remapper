# Architecture

`EXIR` is a single native Win32 Rust binary with zero external runtime DLLs.

## Input Pipelines

Two separate input paths run side by side:

1. **External USB keyboards (`WinUSB`):**
   - `src/winusb.rs` discovers devices whose Windows service is `WINUSB` via SetupAPI (`DeviceInterfaceGUIDs` and `DeviceInterfaceGUID`, with `GUID_DEVINTERFACE_USB_DEVICE` fallback).
   - Each configured `WinUSB` keyboard gets its own reader thread (`CreateFileW` with `FILE_FLAG_OVERLAPPED`, `WinUsb_Initialize`, best-effort Boot Protocol `SET_PROTOCOL(0)` for HID Boot Keyboard interfaces — class `0x03`, subclass `0x01`, protocol `0x01` — `WinUsb_ReadPipe` sized to `MaximumPacketSize` or 8 bytes when 0, with 100 ms `PIPE_TRANSFER_TIMEOUT`). Temporary reader threads also run for `DetectOnly`, `TestRemap`, and `DebugOnly` modes.
   - `src/hid.rs` normalizes incoming 8-byte and 9-byte (report-ID; `buf[2] == 0`) HID boot reports: rollover error frames (any key byte `0x01`) are ignored, `hid_aliases` runs first (first match per slot, non-chaining; `mod_mask == 0` requires `orig_mods == 0`, otherwise `(orig_mods & mod_mask) == mod_mask` and `mod_mask` is stripped), then `canonicalize_numpad` rewrites unmodified (`orig_mods == 0`) non-aliased slots; it then diffs them into key-down/key-up events and maps HID Usage IDs to canonical `(scancode, extended)` triggers and Windows VKs.
   - `WM_DEVICECHANGE` (`DBT_DEVNODES_CHANGED`) automatically reconnects readers after unplug/replug or USB port swaps.

2. **Mice (`WM_INPUT` + `WH_MOUSE_LL`):**
   - A dedicated Raw Input thread creates a hidden top-level window registered with `RIDEV_INPUTSINK | RIDEV_DEVNOTIFY` and pushes mouse `WM_INPUT` events (`hDevice`, trigger, timestamp) into a shared `CorrelationBuffer`.
   - `WH_MOUSE_LL` skips `WM_MOUSEMOVE` and `LLMHF_INJECTED`, waits up to 20 ms on a `Condvar` for candidate mouse events, fails open on timeout for press/unheld events, and still releases and swallows tracked mouse-up events on timeout to avoid stuck keys or leaks.
   - `WH_KEYBOARD_LL` only checks `LLKHF_INJECTED` and the `Ctrl+Alt+Shift+<hotkey>` emergency pause toggle (0 ms wait for all other keys).

## Module Layout

| File | Responsibility |
|---|---|
| `src/constants.rs` | App name, version, GitHub repo slug, correlation timeout, VK/scancode constants |
| `src/input.rs` | Triggers, `Action` enum, `HeldKeyTracker` (hold-through & reverse release), `CorrelationBuffer` |
| `src/hid.rs` | USB HID boot report normalization (`canonicalize_numpad`, `hid_aliases`), differ, and Usage ID <-> scancode/VK tables |
| `src/device.rs` | Raw Input enumeration, `VID`/`PID` parsing, and connected `hDevice` registry |
| `src/win32.rs` | Shared Win32 helpers (`ComGuard`, UTF-16 `wide`, `win32_error_code`) |
| `src/winusb.rs` | SetupAPI `WinUSB` enumeration and per-device USB HID reader threads |
| `src/hook.rs` | Raw Input thread, `WH_KEYBOARD_LL` / `WH_MOUSE_LL`, `SendInput` emitter, async hot-plug reconnect |
| `src/config.rs` | `config.toml` schema, portable-first + AppData fallback resolver, backup on parse error, coalescing atomic saver, startup registry, Clear Data |
| `src/worker.rs` | Background thread executing `ShellCommand` via `CreateProcessW` (including `.ps1` via PowerShell) / COM-initialized `ShellExecuteW` |
| `src/updater.rs` | Native `WinHTTP` GitHub Releases checker, HTTPS/host-allowlist downloader, in-memory pure-Rust SHA-256 verifier, atomic `.old`/`.new` binary swap |
| `src/tray.rs` | Native `Shell_NotifyIconW` icon, async command queue, context menu, `WM_TASKBARCREATED` recovery, and the light-theme interactive tray popup |
| `src/ui/canvas_math.rs` | Pure geometry: aspect-fit, zoom scaling, auto-grid layout, normalized/pixel conversion, hit-testing, short labels |
| `src/ui/image.rs` | WIC PNG/BMP/JPG loader (pre-composited PBGRA DIB) and asset copying |
| `src/ui/canvas.rs` | Double-buffered GDI visual mapper control (`ExirCanvas`) |
| `src/ui/dialogs.rs` | Modal text prompt, Settings, and Detect Device dialogs (monitor work-area centered) |
| `src/ui/mod.rs` | Dedicated STA thread hosting the three-pane `ExirMain` window (List View / Image View + batch Add Bindings) |
| `src/main.rs` | CLI parsing, `AttachConsole`/`AllocConsole`, single-instance mutex |

## Threading Rules

- Low-level hook callbacks (`WH_KEYBOARD_LL`, `WH_MOUSE_LL`) never run disk I/O, network I/O, `Shell_NotifyIconW`, or `ShellExecuteW`. Config saves go to a coalescing background saver thread, tray updates go through an async `mpsc` + `PostMessageW` queue, shell commands go to `src/worker.rs`, and update checks/downloads run on short-lived background threads.
- `src/ui/mod.rs` drops `RefCell` borrows before any Win32 call that can synchronously re-enter `WNDPROC` or open a modal loop.
