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
2. **Load a device photo (optional):** Click **Load Image** and pick a PNG, BMP, or JPG. The file is copied into `assets/`. Use `-`, `Fit`, `+`, `Ctrl + Wheel`, or trackpad pinch to zoom.
3. **Draw buttons:** Click **Edit Layout** (changes to **Done Editing**). Drag empty space to draw a button outline, drag the center to move, drag edges or corners to resize, and press `Delete` to remove a selected box. Click **Done Editing** when finished.
4. **Bind physical inputs:** Select a box, click **Learn**, and press the physical key or mouse button on that device. `NumLock` on `WinUSB` keyboards can be mapped like any other key; if left unmapped or `NoChange`, it is swallowed so your primary keyboard's `NumLock` state never changes.
5. **Choose an action:**
   - `NoChange`: pass through the original key/button.
   - `Key / Chord`: click **Record** (`Esc` cancels) or pick from the **Key** dropdown (includes `F13`-`F24`), and optionally check `Ctrl`, `Shift`, `Alt`, or `Win`.
   - `ProfileSwitch`: `NextProfile`, `PrevProfile`, `DirectProfile`, or `TogglePause` (targets the same device by default, or another configured device).
   - `ShellCommand`: run a local executable, script, or file asynchronously without blocking input.
6. Click **Save Button**, then **Apply**.
7. **Profiles:** Manage independent profiles per device in the left pane (`Add`, `Copy`, `Rename`, `Remove`, `Up`, `Down`).
8. **Close:** Hides the window to the system tray. To quit completely, right-click the tray icon and click **Exit**.

Tip: To give every numpad key its own unique shortcut assignable in OBS, Discord, or games without colliding with normal typing, map keys to `F13`-`F24` (or `Ctrl/Shift/Alt + F13..F24`).

## Emergency Pause & Safety Nets

- **Emergency pause hotkey:** Press `Ctrl + Alt + Shift + F12` (configurable in **Settings**) from any keyboard to pause or resume remapping immediately and release all held keys.
- **Primary mouse button safety:** Binding `Left` or `Right` mouse click prompts for confirmation and is automatically bypassed whenever the `input-remapper` window or its dialogs are active.

## Data Storage & Settings

By default, `config.toml` and `assets/` are stored next to `input-remapper.exe` (portable mode). If that folder is read-only (for example `C:\Program Files\`), the app shows a **Storage Location Notice** and stores data in `%APPDATA%\input-remapper\`.

In **Settings** you can:
- Toggle **Run at startup (`--minimized`)** via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
- Toggle tray balloon notifications on profile switch (disabled by default).
- Change the emergency pause hotkey.
- See the active data folder path, or click **Clear Data...** to wipe `config.toml`, `assets/`, and the startup entry.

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
