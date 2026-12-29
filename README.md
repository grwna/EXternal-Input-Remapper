# input-remapper

Native Windows 10/11 input remapper in Rust. Remaps external USB keyboards/numpads (via a one-time `WinUSB` setup, USB only) and mouse buttons under independent per-device profiles without kernel filter drivers (`Interception`) or DLL injection.

## Features

- **External USB keyboards:** Isolates external USB keyboards and numpads using Microsoft's built-in `WinUSB` driver while leaving your primary keyboard untouched, with an **Ignore NumLock** option so numpad bindings stay consistent regardless of NumLock state.
- **Mouse remapping:** Remaps mouse side buttons, middle click, and wheel per device using standard Windows input APIs with zero driver changes.
- **Actions:** Hold-through keys and chords (holding a button keeps the mapped key or shortcut held until released, including `F13`–`F24`), per-device profile switching, and running commands or scripts in the background.
- **Visual mapper:** Lightweight native Windows visual mapper—load a device photo, zoom smoothly, draw transparent button outlines, and bind inputs using **Learn** (detect physical button) and **Record** (capture output key or shortcut).
- **Portable:** Single ~1.2 MB portable `.exe`, data is stored next to the binary if the folder allows writing (otherwise notifies you and falls back to `%APPDATA%\input-remapper\`), with an optional SHA-256 verified update checker.

## Limitations

- **USB keyboards only:** Works with wired USB keyboards and 2.4 GHz USB dongles; Bluetooth and PS/2 keyboards cannot be isolated with `WinUSB`.
- **One-time driver setup per isolated keyboard:** Each isolated USB keyboard requires binding its keyboard interface to `WinUSB` once via Zadig (Administrator rights required; reversible in Device Manager). Daily use runs as a standard user.
- **App must stay running for isolated keyboards:** While bound to `WinUSB`, an isolated keyboard only outputs keys when `input-remapper` is running (including pass-through keys).
- **Elevated windows (UIPI):** Because the app runs as a standard user by default, Windows blocks remapping inside Administrator-elevated windows unless you also run `input-remapper` elevated.

## Quick start

1. Download `input-remapper-<version>-x86_64-windows.exe` and `SHA256SUMS.txt` from [GitHub Releases](https://github.com/grwna/input-interceptor-working-title/releases).
2. *(Optional)* Verify the checksum in PowerShell and compare the output against `SHA256SUMS.txt`:
   ```powershell
   Get-FileHash .\input-remapper-<version>-x86_64-windows.exe -Algorithm SHA256
   ```
3. Put the `.exe` in its own folder (for example `D:\Tools\input-remapper\`) so `config.toml` and `assets/` stay next to the app, then run it.
4. To isolate an external USB keyboard/numpad, bind its keyboard USB interface to `WinUSB` once using Zadig (requires Administrator rights—double-check the USB ID and interface so you do not swap your primary keyboard). Mice need no driver setup. See [docs/manual.md](docs/manual.md) for step-by-step instructions.

## Build and test (from source)

Run in a POSIX shell (**WSL, Git Bash, or Linux**):

```sh
tools/check.sh all
```

See [docs/development.md](docs/development.md) for Linux cross-compile and Windows MSVC setup.

## Documentation

### User guides
- [User manual](docs/manual.md)
- [Changelog](CHANGELOG.md)
- [Security](docs/security.md)

### For contributors
- [Architecture](docs/architecture.md)
- [Design decisions](docs/design-decisions.md)
- [Development](docs/development.md)
- [Testing](docs/testing.md)
- [Releasing](docs/releasing.md)
- [Temporary gaps](docs/gaps.md) 

## Credits

Inspired by:
- [X-Mouse Button Control (XMBC)](https://www.highrez.co.uk/downloads/xmousebuttoncontrol.htm) — native Win32 utility layout and per-button mouse remapping workflow.
- [AutoHotInterception](https://github.com/evilC/AutoHotInterception) — per-device keyboard and mouse isolation on Windows.

## License

Licensed under MIT. See [LICENSE](LICENSE).
