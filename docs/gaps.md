# Temporary Gaps

Track temporary placeholders and unfinished polish items here until they are resolved.

## 1. Placeholder project name (`input-remapper` / `input-interceptor-working-title`)

The app does not have its final name yet. When renaming, update every location below:

### Package, repo, and build files
- `Cargo.toml` — `name = "input-remapper"`
- `Cargo.lock` — regenerated automatically on next `cargo` command
- `README.md` — title, release filename example, and repo description
- `assets/app.manifest` — `assemblyIdentity name="input-remapper"` and `<description>input-remapper</description>`
- `tools/package_release.sh` — `exe_src` and `exe_name` (`input-remapper.exe` / `input-remapper-${version}-x86_64-windows.exe`)
- `.github/ISSUE_TEMPLATE/config.yml` — GitHub security advisory URL (`grwna/input-interceptor-working-title`)
- `docs/*.md` and `agent-guide/limitations.md` — references to `input-remapper` and `input-remapper.exe`

### Rust source (`src/`)
- `src/constants.rs` — `pub const APP_NAME: &str = "input-remapper";` (drives AppData folder name and probe file prefix) and `pub const GITHUB_REPO: &str = "grwna/input-interceptor-working-title";`
- `src/updater.rs` — expected release asset prefix (`input-remapper-` / `input-remapper.exe`)
- `src/main.rs` — crate imports (`use input_remapper::...`), `--help` usage strings, and single-instance mutex `Local\input-remapper-single-instance`
- `src/config.rs` — Windows Startup registry value `VALUE_NAME = w!("input-remapper")` and test temp dir prefix `input-remapper-test-...`
- `src/hook.rs` — raw input window class `InputRemapperRawInput` and window title `w!("input-remapper")`
- `src/tray.rs` — tray window class `InputRemapperTrayWindow`, window title `w!("input-remapper")`, and initial tooltip `"input-remapper"`
- `src/ui/mod.rs` — main window class `InputRemapperMain` and window title `w!("input-remapper")`
- `src/ui/canvas.rs` — canvas window class `InputRemapperCanvas`
- `src/ui/dialogs.rs` — modal dialog class `InputRemapperModalDialog`
- `src/ui/image.rs` — comment referencing `%APPDATA%\input-remapper\assets\...`

## 2. Other temporary gaps

- **App icon:** Currently uses the default Windows `IDI_APPLICATION` icon in the window title bar and system tray. Replace with a custom `.ico` embedded in `assets/app.rc` once the final name and branding are chosen.
