# Security

## Scope & threat model

`EXIR` is a local desktop utility with no telemetry. All configuration and device images stay on disk. Its only network functionality is the optional GitHub Releases update checker (`src/updater.rs`), which uses Windows native `WinHTTP` (no third-party networking crates) and can be disabled in **Settings** (`check_updates = false` under `[settings]` in `config.toml`, enabled by default).

## Update verification

- **HTTPS-only & host allowlist:** Update checks and downloads require TLS 1.2/1.3 (`WinHTTP`) and validate every redirect hop against exact trusted GitHub hosts (`api.github.com` for release metadata, and `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com` for asset downloads).
- **Mandatory SHA-256 check:** Updates are refused if `SHA256SUMS.txt` is missing, malformed, or does not match the downloaded `.exe` digest (constant-time comparison).
- **Explicit user consent:** Automatic startup checks only notify when a newer release exists; downloading and replacing the binary always requires user confirmation.

## Privilege & anti-cheat posture

- **Standard user (`asInvoker`):** The embedded manifest requests `asInvoker`. The app does not require Administrator privileges for daily use. Because of Windows UIPI, standard-user hooks and `SendInput` do not affect elevated (Run as Administrator) foreground windows unless you intentionally run `EXIR` elevated.
- **No kernel filter drivers or DLL injection:** External keyboards use Microsoft's inbox, signed `WinUSB.sys` driver; mice use user-mode `WM_INPUT` + `WH_MOUSE_LL`. There is no `Interception` driver and no cross-process DLL injection.

## Local execution & safety controls

- **`ShellCommand` actions** execute arbitrary local commands configured in `config.toml`. `.ps1` targets are invoked via `powershell.exe -NoProfile -ExecutionPolicy Bypass -File` (`src/worker.rs`). Treat `config.toml` as trusted local configuration; do not load untrusted config files without inspecting `ShellCommand` entries first.
- **Lockout protection:** Binding `Left` or `Right` mouse click requires explicit confirmation and is automatically bypassed while the `EXIR` UI, its dialogs, or the tray quick popup are active. Pressing `Ctrl+Alt+Shift+F12` (the default emergency pause hotkey; the final key is configurable in **Settings**) pauses all remapping and releases held keys.

## Reporting a vulnerability

Do not open a public issue for security vulnerabilities. Report them privately via [GitHub Security Advisories](https://github.com/grwna/EXternal-Input-Remapper/security/advisories/new).
