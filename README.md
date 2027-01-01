<p align="center">
  <img src="assets/exir.png" alt="EXIR icon" width="128" />
</p>

<br />

<p align="center">
  <a href="https://github.com/grwna/EXternal-Input-Remapper/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/grwna/EXternal-Input-Remapper/ci.yml?branch=main&style=flat-square&label=build" alt="CI Build" /></a>
  <a href="https://github.com/grwna/EXternal-Input-Remapper/releases/latest"><img src="https://img.shields.io/github/v/release/grwna/EXternal-Input-Remapper?style=flat-square&label=release" alt="Latest Release" /></a>
  <a href="https://github.com/grwna/EXternal-Input-Remapper/releases"><img src="https://img.shields.io/github/downloads/grwna/EXternal-Input-Remapper/total?style=flat-square&label=downloads" alt="Downloads" /></a>
  <br />
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-0078D6?style=flat-square" alt="Platform: Windows 10/11 x64" />
  <a href="LICENSE"><img src="https://img.shields.io/github/license/grwna/EXternal-Input-Remapper?style=flat-square&label=license" alt="License" /></a>
  <img src="https://img.shields.io/badge/written%20in-Rust-DEA584?style=flat-square" alt="Written in Rust" />
  <br />
  <img src="https://img.shields.io/github/languages/code-size/grwna/EXternal-Input-Remapper?style=flat-square&label=code%20size" alt="Code Size" />
  <img src="https://img.shields.io/github/last-commit/grwna/EXternal-Input-Remapper/main?style=flat-square&label=last%20commit" alt="Last Commit" />
  <img src="https://img.shields.io/github/commit-activity/m/grwna/EXternal-Input-Remapper?style=flat-square&label=commit%20activity" alt="Commit Activity" />
</p>

# EXIR - EXternal Input Remapper

Native Windows 10/11 input remapper in Rust. Remaps external USB keyboards/numpads (via a one-time `WinUSB` setup, USB only) and mouse buttons under independent per-device profiles without kernel filter drivers (`Interception`) or DLL injection.

## Why did I make this?

I wanted programmable macros on Windows without paying for a dedicated macropad. The budget workaround was pairing a cheap wireless numpad with the macro side buttons on a non-programmable wireless mouse I already owned.

The tools I tried did not cover that setup well:

- **X-Mouse Button Control (XMBC)** handles remapping mouse side buttons, but cannot isolate or remap a secondary numpad.
- **AutoHotInterception** isolates separate keyboards and mice, but depends on the kernel-level `Interception` driver, which gets flagged by kernel-level anti-cheats.
- **LuaMacros** is unmaintained and unreliable on modern Windows.

I built EXIR to handle both devices in one lightweight app, with profiles per device and no kernel filter drivers or DLL injection.

## Features

- **External USB keyboards:** Isolates external USB keyboards and numpads using Microsoft's built-in `WinUSB` driver while leaving your primary keyboard untouched, with an `Ignore NumLock` option and `hid_aliases` to normalize numpad keys that change when NumLock is off.
- **Mouse remapping:** Remaps mouse side buttons, middle click, and wheel per device using standard Windows input APIs with zero driver changes.
- **Actions:** Hold-through keys and chords (holding a button keeps the mapped key or shortcut held until released, including `F13`-`F24`), per-device profile switching, and running commands or scripts in the background.
- **Native Windows UI:** Starts in a List View with batch `Add Bindings` capture (no photo required), with an optional Image View to place transparent button outlines over a device photo, zoom with buttons or trackpad pinch, and bind inputs with Learn and Record.
- **Portable:** Single portable `.exe`. Data is saved next to the binary when writable; otherwise it notifies you and falls back to `%APPDATA%\EXIR\`. Includes an optional SHA-256 verified update checker.

## Limitations

- **USB keyboards only:** Works with wired USB keyboards and 2.4 GHz USB dongles; Bluetooth and PS/2 keyboards cannot be isolated with `WinUSB`.
- **One-time driver setup per isolated keyboard:** Each isolated USB keyboard requires binding its keyboard interface to `WinUSB` once via Zadig (Administrator rights required; reversible in Device Manager). Daily use runs as a standard user.
- **App must stay running for isolated keyboards:** While bound to `WinUSB`, an isolated keyboard only outputs keys when `EXIR` is running (including pass-through keys).
- **Firmware-silenced keys (`NumLock` off):** `Ignore NumLock` and `hid_aliases` can only normalize keys that the hardware actually sends over USB. Some wireless numpads emit no USB packet at all for certain keys (such as `0` or `5`) while their internal `NumLock` is off, so those keys require keeping the numpad's `NumLock` on.
- **Elevated windows (UIPI):** Because the app runs as a standard user by default, Windows blocks remapping inside Administrator-elevated windows unless you also run `EXIR` elevated.

## Quick start

1. Download `exir-<version>-x86_64-windows.exe` and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/grwna/EXternal-Input-Remapper/releases).
2. *(Optional)* Verify the checksum in PowerShell and compare the output against `SHA256SUMS.txt`:
   ```powershell
   Get-FileHash .\exir-<version>-x86_64-windows.exe -Algorithm SHA256
   ```
3. Put the `.exe` in its own folder (for example `D:\Tools\EXIR\`) so `config.toml` and `assets/` stay next to the app, then run it.
4. To isolate an external USB keyboard/numpad, bind its keyboard USB interface to `WinUSB` once using Zadig (requires Administrator rights; double-check the USB ID and interface so you do not swap your primary keyboard). Mice need no driver setup. See [docs/manual.md](docs/manual.md) for step-by-step instructions.

## Build and test (from source)

Run in a POSIX shell (WSL, Git Bash, or Linux):

```sh
tools/check.sh all
```

On native Windows with MSVC (without MinGW/GNU), pass `CHECK_TARGET=x86_64-pc-windows-msvc tools/check.sh all`. See [docs/development.md](docs/development.md) for Linux cross-compile and Windows MSVC setup.

## Documentation

See the [docs/](docs/) folder for the user manual and contributor guides.

## Credits

Inspired by:
- [X-Mouse Button Control (XMBC)](https://www.highrez.co.uk/downloads/xmousebuttoncontrol.htm) — native Win32 utility layout and per-button mouse remapping workflow.
- [AutoHotInterception](https://github.com/evilC/AutoHotInterception) — per-device keyboard and mouse isolation on Windows.

## License

Licensed under MIT. See [LICENSE](LICENSE).
