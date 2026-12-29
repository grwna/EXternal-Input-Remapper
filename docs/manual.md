# User Manual

## Requirements

- Windows 10 or Windows 11 (x64).
- For isolated external USB keyboards or numpads: [Zadig](https://zadig.akeo.ie/) (one-time admin driver swap to Microsoft's inbox `WinUSB`).
- Mice need no driver changes.

## Setup: External USB Keyboard (`WinUSB`)

Windows does not let user-mode hooks isolate one keyboard from another. To remap an external USB keyboard or numpad independently of your primary keyboard:

1. Plug in your external USB keyboard or 2.4 GHz dongle.
2. Open Zadig as Administrator.
3. Click **Options -> List All Devices** (keep **Ignore Hubs or Composite Parents** checked).
4. Select your external keyboard's USB interface (for composite wireless dongles, pick `Interface 0` / `MI_00`). Do not select your primary keyboard.
5. Set the target driver to **WinUSB** and click **Replace Driver**.

To undo this later: open **Device Manager -> Universal Serial Bus devices**, right-click the device, choose **Uninstall device**, and replug it. Windows restores the default HID keyboard driver.

## Using the UI

Put `input-remapper.exe` in its own folder (such as `D:\Tools\input-remapper\`) and launch it.

1. **Add a device:** Click **Detect Device**, then press a key on a `WinUSB` keyboard or click a mouse button (or pick from the list). Use **Rename** to give it a readable name.
2. **Add bindings (no image required):**
   - Devices without an image open directly in **List View**.
   - Click **Add Bindings** (changes to **Finish Adding**), then press every physical key or mouse button on that device that you want to remap—each unique trigger is appended to the list immediately and auto-placed on a grid for **Image View** later. Click **Finish Adding** (or press `Esc`) when done.
   - Click **Remove Binding** (or press `Delete` in Image View) to remove the selected binding.
3. **Optional device photo (`Image View`):**
   - Click **Load Image** to attach a PNG, BMP, or JPG photo (copied into `assets/`) and switch to **Image View**—or click **Image View / List View** at any time to toggle between the two views.
   - In **Image View**, use `-`, `Fit`, `+`, `Ctrl + Wheel`, or trackpad pinch to zoom, and click **Edit Layout** (changes to **Done Editing**) to drag/resize transparent button outlines over your photo or draw new boxes.
4. **Rebind a trigger:** Select a binding and click **Learn** to replace its bound physical key or mouse button. `NumLock` on `WinUSB` keyboards can be mapped like any other key; if left unmapped or `NoChange`, it is swallowed so your primary keyboard's `NumLock` state never changes.
5. **Choose an action:**
   - `NoChange`: pass through the original key/button.
   - `Key / Chord`: click **Record** (`Esc` cancels) or pick from the **Key** dropdown (includes `F13`-`F24`), and optionally check `Ctrl`, `Shift`, `Alt`, or `Win`.
   - `ProfileSwitch`: `NextProfile`, `PrevProfile`, `DirectProfile`, or `TogglePause` (targets the same device by default, or another configured device).
   - `ShellCommand`: run a local executable, `.ps1` PowerShell script, batch file, or document asynchronously without blocking input.
6. Click **Save Button**, then **Apply**.
7. **Profiles:** Manage independent profiles per device in the left pane (`Add`, `Copy`, `Rename`, `Remove`, `Up`, `Down`). Renaming a profile automatically updates any `DirectProfile` buttons targeting it.
8. **Close:** Hides the window to the system tray. To quit completely, right-click the tray icon and click **Exit**.

Tip: To give every numpad key its own unique shortcut assignable in OBS, Discord, or games without colliding with normal typing, map keys to `F13`-`F24` (or `Ctrl/Shift/Alt + F13..F24`).

## Numpad Normalization & Custom HID Aliases (`WinUSB`)

Some external USB numpads change the HID usages they transmit when their internal `NumLock` state is toggled off (for example, sending `Insert`/`End`/`Down` navigation keys or modifier combos instead of `KP_0`..`KP_9`). Two per-device normalization options handle this before **Learn**, live highlighting, and remapping:

1. **Ignore NumLock (Numpad) (`canonicalize_numpad`):**
   - Select your `WinUSB` keyboard in the UI and check **Ignore NumLock (Numpad)** (or set `canonicalize_numpad = true` in `config.toml`), then click **Apply**.
   - Any unmodified standard USB HID navigation usage (`Insert`, `End`, `Down`, `PgDn`, `Left`, `Right`, `Home`, `Up`, `PgUp`, `Delete`) is normalized to its matching keypad usage (`KP_0`..`KP_9`, `KP_Dot`), so accidental `NumLock` presses do not change your bindings.
2. **Custom HID Aliases (`hid_aliases` in `config.toml`):**
   - For keyboards whose firmware sends non-standard modifier+key combinations (for example, `LGui + Arrow` on corner keys when `NumLock` is off), add `[[devices.<id>.hid_aliases]]` entries under that device in `config.toml`.
   - Launch with `--console --debug-input` to inspect the raw 8-byte boot report (`raw=[mod 00 key ...]`). Each alias matches `mod_mask` (modifier byte `report[0]`) and `usage` (key byte), rewrites the key to `to_usage`, and strips `mod_mask` before diffing:

```toml
[[devices.dev_1.hid_aliases]]
mod_mask = 0x08  # LGui
usage = 0x4F     # Right
to_usage = 0x59  # KP_1

[[devices.dev_1.hid_aliases]]
mod_mask = 0x08  # LGui
usage = 0x51     # Down
to_usage = 0x5B  # KP_3
```

## Emergency Pause & Safety Nets

- **Emergency pause hotkey:** Press `Ctrl + Alt + Shift + F12` (configurable in **Settings**) from any keyboard to pause or resume remapping immediately and release all held keys.
- **Primary mouse button safety:** Binding `Left` or `Right` mouse click prompts for confirmation and is automatically bypassed whenever the `input-remapper` window or its dialogs are active.

## Data Storage & Settings

By default, `config.toml` and `assets/` are stored next to `input-remapper.exe` (portable mode). If that folder is read-only (for example `C:\Program Files\`), the app shows a **Storage Location Notice** and stores data in `%APPDATA%\input-remapper\`. If `config.toml` fails to parse on startup, the app backs it up to `config.toml.bak` and warns you so your file is never silently overwritten.

In **Settings** you can:
- Toggle **Run at startup (`--minimized`)** via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- Toggle tray balloon notifications on profile switch (disabled by default).
- Toggle **Check for updates on startup** (enabled by default; disable for fully offline operation) or click **Check for Updates...** to check manually.
- Change the emergency pause hotkey.
- See the active data folder path, or click **Clear Data...** to wipe `config.toml`, `assets/`, and the startup entry.

## Updates

When **Check for updates on startup** is enabled (`check_updates = true`), `input-remapper` queries GitHub Releases once in the background at launch using Windows native `WinHTTP` over HTTPS. You can also check manually at any time via **Settings -> Check for Updates...** or **Tray -> Check for Updates**.

When a newer version is found:
1. The app asks for confirmation before downloading.
2. It downloads both `SHA256SUMS.txt` and the Windows `.exe` release asset over HTTPS (enforcing trusted GitHub hosts on every redirect) and verifies the SHA-256 digest before touching disk.
3. If the current executable folder is writable (portable mode), the running `.exe` is swapped safely (`.old`/`.new` with automatic rollback on error) and you are prompted to restart; leftover `.old` files are cleaned up on the next launch.
4. If the executable folder is read-only, the verified binary is saved atomically into `%APPDATA%\input-remapper\` and its path is shown.

## CLI Flags

| Flag | Behaviour |
|---|---|
| *(none)* | Open GUI + system tray silently (no console window) |
| `--minimized` | Start hidden in the system tray |
| `--console` | Open GUI + system tray with a console log window |
| `--console --debug-input` | GUI + tray with verbose per-event input logs in the console |
| `--list-devices` | Print Raw Input and `WinUSB` devices (CLI only) |
| `--debug-input` | Stream raw and hook events to the console (CLI only) |
| `--test-remap VID:PID` | Test remap mode for one device (CLI only) |
| `--help` | Show CLI usage |
