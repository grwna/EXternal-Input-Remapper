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

Put `exir.exe` in its own folder (such as `D:\Tools\EXIR\`) and launch it.

1. **Add a device:** Click **Detect Device**, then press a key on a `WinUSB` keyboard or click a mouse button (or pick from the list). Use **Rename** to give it a readable name.
2. **Add bindings (no image required):**
   - Devices without an image open directly in **List View**.
   - Click **Add Bindings** (changes to **Finish Adding**), then press every physical key or mouse button on that device that you want to remap—each unique trigger is appended to the list immediately and auto-placed on a grid for **Image View** later. Click **Finish Adding** (or press `Esc`) when done.
   - Click **Remove Bindings** (changes to **Finish Removing**), then press physical keys/buttons on that device or click entries in the list/canvas to remove multiple bindings at once. Click **Finish Removing** (or press `Esc`) when done. You can also press `Delete` in **Image View** while **Edit Layout** is active to remove the selected binding.
   - In **List View**, use the toolbar icons right above the list to toggle sorting bindings between A-Z and Z-A, or move the selected binding up and down. Pressed bindings highlight green in-place without shifting the text.
3. **Optional device photo (`Image View`):**
   - Click **Load Image** to attach a PNG, BMP, or JPG photo (copied into `assets/`) and switch to **Image View**—or click **Image View / List View** at any time to toggle between the two views.
   - In **Image View**, use `-`, `Fit`, `+`, `Ctrl + Wheel`, or trackpad pinch to zoom, and click **Edit Layout** (changes to **Done Editing**) to drag/resize transparent button outlines over your photo or draw new boxes.
4. **Rebind a trigger:** Select a binding and click **Learn** to replace its bound physical key or mouse button (`Esc` cancels **Learn**). `NumLock` on `WinUSB` keyboards can be mapped like any other key; if left unmapped or `NoChange`, it is swallowed so your primary keyboard's `NumLock` state never changes. Per-device, **Swallow Unmapped** blocks unmapped inputs on that device instead of passing them through.
5. **Choose an action:**
   - `NoChange`: pass through the original key/button.
   - `Key / Chord`: click **Record** (`Esc` cancels) or type in / pick from the **Key** box (includes `F13`-`F24` and the bare modifier keys `LCtrl`, `RCtrl`, `LShift`, `RShift`, `LAlt`, `RAlt`, `Win`, and `RWin`), and optionally check `Ctrl`, `Shift`, `Alt`, or `Win`. The **Key** box is editable and filters keys live by substring as you type (prefix matches first). In **Record** mode, tapping (pressing and releasing) a modifier key records that modifier directly as a single key.
   - `Label:`: shown for non-`NoChange` actions, this optional field adds a human-readable reminder to any active binding (`SingleKey`, `ModifierChord`, `ProfileSwitch`, `ShellCommand`). In **List View** it appears as `Trigger -> Label (Action)`; in **Image View** the label replaces the action text. Labels are saved with the binding in `config.toml`.
   - `ProfileSwitch`: `NextProfile`, `PrevProfile`, and `DirectProfile` target the same device by default (or another configured device). `TogglePause` toggles global remapping pause/resume. `TogglePopup` opens or hides the tray quick popup and still works while remapping is paused.
   - `ShellCommand`: run a local executable, `.ps1` PowerShell script, batch file, or document asynchronously without blocking input. Optional fields set `Args`, `Working Dir`, and `Hide window` (enabled by default), and URLs or `ms-settings:` targets are opened through the shell.
6. **Save:** Main-window edits take effect immediately in memory so you can test bindings live. Click **Apply** (`Apply*` when there are unsaved changes) to write them permanently to `config.toml`, or **Revert Changes** to discard them. See [Saving & Reverting Changes](#saving--reverting-changes).
7. **Profiles:** Manage independent profiles per device in the left pane (`Add`, `Copy`, `Rename`, `Remove`, `Hide` / `Unhide`, `Up`, `Down`). Renaming a profile automatically updates any `DirectProfile` buttons targeting it. Clicking **Hide** marks the selected profile with a hidden-eye icon and changes the button to **Unhide**; hidden profiles are skipped by `NextProfile` / `PrevProfile` quick-swap cycling and are omitted from the tray menu and tray quick popup. Hidden profiles remain accessible in the main window and via `DirectProfile` bindings. If a hidden profile is currently active, its name stays in the tray quick popup dropdown until you switch away.
8. **Tray popup:** Left-click the tray icon to toggle the quick popup; double-click it to open the main window, and right-click it for the context menu. The popup shows **Active** / **PAUSED** with a **Pause** / **Resume** button, each device's **Connected** / **Disconnected** state and profile dropdown, and an **Open Window** button. Press `Esc` or click outside the popup to dismiss it.
9. **Close:** Hides the window to the system tray while keeping live edits active. To quit completely, right-click the tray icon and click **Exit**; exiting without clicking **Apply** discards unsaved edits.

Tip: To give every numpad key its own unique shortcut assignable in OBS, Discord, or games without colliding with normal typing, map keys to `F13`-`F24` (or `Ctrl/Shift/Alt + F13..F24`).

## Saving & Reverting Changes

- Main-window edits (action fields, bindings, profiles, device checkboxes, layout) take effect immediately in memory so you can test bindings live.
- Click **Apply** (shown as **Apply*** while there are unsaved changes) to write your changes permanently to `config.toml`.
- Click **Revert Changes** to discard unsaved edits and reload the last saved `config.toml`. Exiting EXIR from the tray without clicking **Apply** also discards unsaved edits.
- Click **`?`** next to **Apply** for a quick reminder of this workflow.
- Closing the window hides EXIR to the system tray while keeping your live edits active until you save, revert, or exit.

## Numpad Normalization & Custom HID Aliases (`WinUSB`)

Some external USB numpads change the HID usages they transmit when their internal `NumLock` state is toggled off (for example, sending `Insert`/`End`/`Down` navigation keys or modifier combos instead of keypad usages). Two per-device normalization options handle this before **Learn**, live highlighting, and remapping:

1. **Ignore NumLock (`canonicalize_numpad`):**
   - Select your `WinUSB` keyboard in the UI and check **Ignore NumLock**; the change takes effect immediately in memory and is written to `config.toml` when you click **Apply**. If you set `canonicalize_numpad = true` under `[devices.<id>]` in `config.toml` manually, reload via **Tray -> Reload Config** (or edit while `EXIR` is closed). Do not click **Apply** after a manual edit unless you reloaded first, because **Apply** saves the in-memory UI state and overwrites on-disk manual edits.
   - Any unmodified (HID modifier byte `0x00`, regardless of Windows `NumLock` state) standard USB HID navigation usage (`Insert`, `End`, `Down`, `PgDn`, `Left`, `Right`, `Home`, `Up`, `PgUp`, `Delete`) is normalized to its matching keypad usage (`KP_0`–`KP_4`, `KP_6`–`KP_9`, `KP_Dot`), and `LGui + Arrow` corner-key combinations (`LWin+Right/Down/Left/Up` -> `KP_1/KP_3/KP_7/KP_9`) emitted by some wireless numpads when `NumLock` is off are also normalized while stripping `LWin`. `KP_5` has no standard navigation equivalent. Enabling this on a full-size or TKL `WinUSB` keyboard also remaps its dedicated Arrow, Insert, Delete, Home, End, PgUp, and PgDn keys when no modifiers are held.
2. **Custom HID Aliases (`hid_aliases` in `config.toml`):**
   - For keyboards whose firmware sends non-standard modifier+key combinations (for example, `LGui + Arrow` on corner keys when `NumLock` is off), add `[[devices.<id>.hid_aliases]]` entries under that device in `config.toml`. The UI assigns device IDs like `kb_<vid>_<pid>` in lowercase (for example `kb_046d_c31c`, with `_2`, `_3` suffixes on collision), found under `[devices.<id>]` in `config.toml`.
   - Launch with `--console --debug-input` to inspect raw reports. 8-byte boot reports log as `raw=[mod 00 key ...]` and 9-byte reports with a leading Report ID log as `raw=[id mod 00 key ...]` (where `buf[2] == 0`), for example `[1234] WINUSB VID:PID=046D:C31C raw=[08 00 4F 00 00 00 00 00]`.
   - Each alias matches `mod_mask` and `usage` (key byte), rewrites the key to `to_usage`, and strips the matched `mod_mask` bits before diffing. `mod_mask` uses USB HID modifier bits (`0x01` LCtrl, `0x02` LShift, `0x04` LAlt, `0x08` LGui, `0x10` RCtrl, `0x20` RShift, `0x40` RAlt, `0x80` RGui, decimal or `0x` hex `0..=255`). `mod_mask = 0` matches only when no modifiers are held (`orig_mods == 0`). A non-zero `mod_mask` matches when `(orig_mods & mod_mask) == mod_mask` and strips only the matched bits, preserving unrelated modifiers. The first matching alias wins per key slot, aliases do not chain, and `usage = 0` is ignored.
   - `hid_aliases` runs before `canonicalize_numpad` (which skips aliased slots and checks `orig_mods == 0`), and both run before press/release transition tracking, avoiding spurious modifier events.
   - The example below maps `Right (0x4F) -> KP_1 (0x59)` and `Down (0x51) -> KP_3 (0x5B)`, reflecting quirky real-world numpad firmware.
   - Reload manual edits via **Tray -> Reload Config** (or restart). Once loaded, `hid_aliases` are preserved by UI saves, though UI saves re-serialize `config.toml` and drop TOML comments or unknown keys.

```toml
[[devices.kb_046d_c31c.hid_aliases]]
mod_mask = 0x08  # LGui
usage = 0x4F     # Right
to_usage = 0x59  # KP_1

[[devices.kb_046d_c31c.hid_aliases]]
mod_mask = 0x08  # LGui
usage = 0x51     # Down
to_usage = 0x5B  # KP_3
```

## Emergency Pause & Safety Nets

- **Emergency pause hotkey & checkbox:** Check **Pause Remap** in the main window top bar, use the tray menu, or press `Ctrl + Alt + Shift + F12` from any standard Windows keyboard (for example your primary keyboard, not a `WinUSB`-isolated keyboard) to pause or resume remapping immediately and release all held keys. **Settings...** lets you change the final key in `Ctrl + Alt + Shift + <key>`.
- **Primary mouse button safety:** Binding `Left` or `Right` mouse click prompts for confirmation and is automatically bypassed whenever the `EXIR` window, its dialogs, or the tray popup are open and active.

## Data Storage & Settings

By default, `config.toml` and `assets/` are stored next to `exir.exe` (portable mode). If that folder is read-only (for example `C:\Program Files\`), the app shows a **Storage Location Notice** and stores data in `%APPDATA%\EXIR\`. If `config.toml` fails to parse on startup, the app backs it up to `config.toml.bak` and warns you so your file is never silently overwritten. Hidden profiles are stored per device under `[devices.<id>]` as `hidden_profiles = ["Profile Name"]` in `config.toml`.

In **Settings...** you can:
- Toggle **Run at startup (`--minimized`)** via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- Toggle tray balloon notifications on profile switch (disabled by default).
- Toggle **Check for updates on startup** (enabled by default; disable for fully offline operation) or click **Check for Updates...** to check manually.
- Change the final key of the emergency pause hotkey (`Ctrl + Alt + Shift + <key>`).
- See the active data folder path, or click **Clear Data...** to wipe `config.toml`, `assets/`, and the startup entry.

## Updates

When **Check for updates on startup** is enabled (`check_updates = true` under `[settings]` in `config.toml`), `EXIR` queries GitHub Releases once in the background at launch using Windows native `WinHTTP` over HTTPS. You can also check manually at any time via **Settings... -> Check for Updates...** or **Tray -> Check for Updates**.

When a newer version is found:
1. The app asks for confirmation before downloading. When started hidden (`--minimized`), automatic startup checks show a tray balloon directing you to **Tray -> Check for Updates** instead of a modal popup.
2. It downloads both `SHA256SUMS.txt` and the Windows `.exe` release asset over HTTPS (enforcing trusted GitHub hosts on every redirect) and verifies the SHA-256 digest before touching disk.
3. If the current executable folder is writable (portable mode), the running `.exe` is swapped safely (`.old`/`.new` with automatic rollback on error) and you are prompted to restart; leftover `.old` files are cleaned up on the next launch.
4. If the executable folder is read-only, the verified binary is saved atomically into `%APPDATA%\EXIR\` and its path is shown.

## CLI Flags

Invocation: `exir.exe [flags]`

| Flag | Behaviour |
|---|---|
| *(none)* | Open GUI + system tray silently (no console window) |
| `--minimized` | Start hidden in the system tray (can combine with `--console`) |
| `--console` | Open GUI + system tray with a console log window |
| `--console --debug-input` | GUI + tray with verbose per-event input logs in the console, e.g. `[1234] WINUSB VID:PID=046D:C31C raw=[08 00 4F 00 00 00 00 00]` |
| `--list-devices` | Print Raw Input and `WinUSB` devices (CLI only) |
| `--debug-input` | Stream raw and hook events to the console (CLI only) |
| `--test-remap VID:PID` | Test remap mode for one device (CLI only): mouse `XButton1` -> `Enter`, `Numpad Enter` and `Numpad 0` -> `Ctrl + Shift + S`, e.g. `046D:C31C` |
| `--help`, `-h` | Show CLI usage |
