# Development

## Toolchains

This repository builds on both Linux/WSL2 (`x86_64-pc-windows-gnu`) and native Windows (`x86_64-pc-windows-msvc`).

### Linux / WSL2 cross-compile setup

1. Install Rust (`rustup`) and add the Windows GNU target:
   ```sh
   rustup target add x86_64-pc-windows-gnu
   ```
2. Install MinGW-w64 (provides `x86_64-w64-mingw32-gcc` and `x86_64-w64-mingw32-windres`):
   ```sh
   sudo apt-get install -y gcc-mingw-w64-x86-64
   ```
3. `.cargo/config.toml` configures the MinGW linker for `x86_64-pc-windows-gnu` only, and `build.rs` compiles `assets/app.rc` with `windres`.

### Native Windows (MSVC) setup

1. Install Rust with the `x86_64-pc-windows-msvc` toolchain and Visual Studio C++ Build Tools.
2. `build.rs` embeds `assets/app.manifest` using MSVC's `/MANIFEST:EMBED` linker flag.
3. Build and test:
   ```powershell
   cargo test --locked
   cargo clippy --locked --all-targets -- -D warnings
   cargo build --locked --release
   ```

## Local checks & git hooks

Enable the repo's git hooks once per clone:

```sh
git config core.hooksPath .githooks
```

- `pre-commit` runs `tools/check.sh fmt`.
- `pre-push` runs `tools/check.sh all` (`fmt`, `clippy`, `test`, release `build`) and warns if code changes have no accompanying doc or changelog update.

Run the full check suite manually at any time:

```sh
tools/check.sh all
```

On WSL2, the built Windows binary lands at `target/x86_64-pc-windows-gnu/release/input-remapper.exe`.
