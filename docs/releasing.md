# Releasing

How versions are numbered and releases are made. The workflow is [release.yml](../.github/workflows/release.yml).

## Versioning policy

- Versions follow [Semantic Versioning](https://semver.org/) (`MAJOR.MINOR.PATCH`). Before `1.0.0`, anything may still change.
- A tag containing `-`, such as `v0.3.0-rc1`, is published as a pre-release. The in-app auto-updater ignores pre-releases (`/releases/latest` excludes them and `parse_semver` rejects pre-release suffixes).
- An existing release is never overwritten; publish a new tag instead.

## Release notes

[CHANGELOG.md](../CHANGELOG.md) is the record of what changed, written as the work is done. When publishing, `.github/workflows/release.yml` extracts the matching `## [<version>]` section from `CHANGELOG.md` via `tools/release_notes.py` and combines it with GitHub's generated PR list and a checksum verification note.

## Branching and release flow

EXIR follows a trunk-based workflow on `main`:

1. Do feature and bugfix work on short-lived branches off `main` and merge them into `main` via pull request once CI passes. Record user-visible changes under `## [Unreleased]` in [CHANGELOG.md](../CHANGELOG.md) as each PR lands.
2. When ready to release, prepare the release commit (directly on `main` or via a small release PR):
   - Move `CHANGELOG.md` entries from `## [Unreleased]` under `## [X.Y.Z] - YYYY-MM-DD`, leaving an empty `## [Unreleased]` section at the top.
   - Set `version` in `Cargo.toml`, update `assemblyIdentity version="X.Y.Z.0"` in `assets/app.manifest` (`build.rs` verifies that both agree at build time), and refresh `Cargo.lock` (`cargo check`).
   - Run `tools/check.sh all` and complete the manual Windows checklist in [docs/testing.md](testing.md).
3. Push the release commit to `main`, then tag and push the tag:
   ```sh
   git tag vX.Y.Z && git push origin vX.Y.Z
   ```

Pushing a `v*` tag triggers `.github/workflows/release.yml`, which runs `.github/workflows/ci.yml` (Linux GNU + Windows MSVC checks), packages `dist/exir-<tag>-x86_64-windows.exe` with `SHA256SUMS.txt` and `SHA512SUMS.txt` via `tools/package_release.sh`, assembles the release notes via `tools/release_notes.py`, and creates the GitHub Release.

The CI and release Rust toolchain is pinned by `RUST_VERSION` in `ci.yml` and `release.yml`; keep it in step with what you develop on.

## Local packaging dry run

The tag (without leading `v`) must match `version` in `Cargo.toml`:

```sh
tools/package_release.sh --tag v0.2.0
```

## Verifying a download

```powershell
(Get-FileHash .\exir-vX.Y.Z-x86_64-windows.exe -Algorithm SHA256).Hash.ToLower()
```

Compare the output against `SHA256SUMS.txt` from the release assets. The binary is unsigned, so Windows SmartScreen may warn.
