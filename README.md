# input-remapper

> Working title (`input-remapper`). See [docs/gaps.md](docs/gaps.md) for temporary gaps and every place the placeholder name appears.

Native Windows 10/11 input remapper in Rust. Remaps external USB keyboards/numpads and mouse side buttons under independent per-device profiles without kernel filter drivers (`Interception`), DLL injection, or WebView/Electron bloat.

## Features

- Isolates unlimited external USB keyboards/numpads via Microsoft's inbox `WinUSB` driver while leaving your primary keyboard (including its numpad and `NumLock`) untouched.
- Isolates mice via `WM_INPUT` + `WH_MOUSE_LL` with zero driver changes.
- Hold-through `Key / Chord` remapping (including `F13`-`F24`), per-device `ProfileSwitch`, and async `ShellCommand` actions.
- Native Win32 visual mapper: load a photo of your device, draw transparent button outlines, zoom with `-`/`Fit`/`+` or trackpad pinch, and bind keys with **Learn** and **Record**.
- Single ~1.2 MB portable `.exe`. Stores `config.toml` and `assets/` next to the binary when writable, or notifies you and falls back to `%APPDATA%\input-remapper\`.

## Quick start

1. Download `input-remapper-<version>-x86_64-windows.exe` and `SHA256SUMS.txt` from [GitHub Releases](../../releases).
2. Verify the checksum in PowerShell:
   ```powershell
   Get-FileHash .\input-remapper-<version>-x86_64-windows.exe -Algorithm SHA256
   ```
3. Put the `.exe` in its own folder (for example `D:\Tools\input-remapper\`) and run it.
4. To isolate an external USB keyboard/numpad, bind its keyboard USB interface to `WinUSB` once using Zadig. See [docs/manual.md](docs/manual.md) for step-by-step instructions.

## Build and test

```sh
tools/check.sh all
```

See [docs/development.md](docs/development.md) for Linux cross-compile and Windows MSVC setup.

## Documentation

- [User manual](docs/manual.md)
- [Architecture](docs/architecture.md)
- [Design decisions](docs/design-decisions.md)
- [Development](docs/development.md)
- [Testing](docs/testing.md)
- [Releasing](docs/releasing.md)
- [Security](docs/security.md)
- [Temporary gaps](docs/gaps.md)
- [Changelog](CHANGELOG.md)

## License

Licensed under MIT. See [LICENSE](LICENSE).
