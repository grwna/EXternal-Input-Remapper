# Security

## Scope & threat model

`input-remapper` is a local desktop utility with no network code, no telemetry, and no auto-updater. All configuration and device images stay on disk.

## Privilege & anti-cheat posture

- **Standard user (`asInvoker`):** The embedded manifest requests `asInvoker`. The app does not require Administrator privileges for daily use. Because of Windows UIPI, standard-user hooks and `SendInput` do not affect elevated (Run as Administrator) foreground windows unless you intentionally run `input-remapper` elevated.
- **No kernel filter drivers or DLL injection:** External keyboards use Microsoft's inbox, signed `WinUSB.sys` driver; mice use user-mode `WM_INPUT` + `WH_MOUSE_LL`. There is no `Interception` driver and no cross-process DLL injection.

## Local execution & safety controls

- **`ShellCommand` actions** execute arbitrary local commands configured in `config.toml`. Treat `config.toml` as trusted local configuration; do not load untrusted config files without inspecting `ShellCommand` entries first.
- **Lockout protection:** Binding `Left` or `Right` mouse click requires explicit confirmation and is automatically bypassed while the `input-remapper` UI or its dialogs are active. Pressing `Ctrl+Alt+Shift+F12` pauses all remapping and releases held keys.

## Reporting a vulnerability

Do not open a public issue for security vulnerabilities. Report them privately via [GitHub Security Advisories](https://github.com/grwna/input-interceptor-working-title/security/advisories/new).
