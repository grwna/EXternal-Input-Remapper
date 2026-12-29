# Temporary Gaps

Track temporary placeholders and unfinished polish items here until they are resolved.

- **App icon:** Currently uses the default Windows `IDI_APPLICATION` icon in the window title bar and system tray. Replacing it with a custom `.ico` embedded in `assets/app.rc` also requires compiling `assets/app.rc` on MSVC in `build.rs` (currently only GNU runs `windres`) and updating the `LoadIconW` calls in `src/tray.rs` and `src/ui/mod.rs` to load the resource icon instead of `IDI_APPLICATION`.
