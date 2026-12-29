# Releasing

Versions follow [Semantic Versioning](https://semver.org/) (`MAJOR.MINOR.PATCH`). Pre-releases use a hyphen suffix such as `v0.2.0-rc1`, but are not offered by the in-app auto-updater (`/releases/latest` excludes pre-releases and `parse_semver` rejects pre-release suffixes).

## Release checklist

1. Update `version` in `Cargo.toml`, update `assemblyIdentity version="X.Y.Z.0"` in `assets/app.manifest`, and refresh `Cargo.lock` (`cargo check`).
2. Move entries in `CHANGELOG.md` from `## [Unreleased]` under `## [X.Y.Z] - YYYY-MM-DD`, leaving an empty `## [Unreleased]` section at the top.
3. Run `tools/check.sh all` and complete the manual Windows checklist in [docs/testing.md](testing.md).
4. Commit the version bump and changelog, then tag and push:
   ```sh
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```

## What CI publishes

Pushing a `v*` tag triggers `.github/workflows/release.yml`:
1. Runs `.github/workflows/ci.yml` (both Linux GNU and Windows MSVC checks).
2. Runs `tools/package_release.sh --tag "$GITHUB_REF_NAME"`, which builds the stripped release `.exe`, copies it to `dist/exir-<tag>-x86_64-windows.exe`, generates and self-verifies `SHA256SUMS.txt` and `SHA512SUMS.txt`, and writes `verification.md` (consumed by step 3).
3. Assembles release notes from `CHANGELOG.md`, GitHub's generated PR list, and `verification.md` via `tools/release_notes.py`.
4. Creates the GitHub Release (marked pre-release automatically if the tag contains `-`).

## Local packaging dry run

The tag (without leading `v`) must match `version` in `Cargo.toml`:

```sh
tools/package_release.sh --tag v0.1.0
```
