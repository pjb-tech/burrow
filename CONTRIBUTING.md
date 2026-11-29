# Contributing

Bug reports and ideas are welcome in the Issues tab (security problems: see [SECURITY.md](SECURITY.md)).
Burrow is **fully AI-coded** (see the README); pull requests are read with the same care either way.

## Checks

Every push runs these in CI; please run them before opening a pull request:

```bash
cd src-tauri
cargo audit --deny warnings
cargo deny check
cargo clippy --all-targets -- -D warnings
cargo test
```

Plus a secret scan from the repository root: `gitleaks git --redact .`. Reviewed advisory exceptions are in
`src-tauri/.cargo/audit.toml`. Network tests (game save database, OS image lookups) are ignored by default:
`cargo test --release -- --ignored`.

## Building

See "Building from source" in the README. On Arch-based systems a local AppImage needs
`NO_STRIP=true cargo tauri build --bundles appimage` (linuxdeploy's `strip` fails on newer libraries).

## Releasing

1. Bump the version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `ui/index.html`.
2. Add a `## [X.Y.Z] - date` section to `CHANGELOG.md`. The release job copies it onto the release page and fails
   without it.
3. Move fixed items out of `KNOWN-ISSUES.md`.
4. Tag `vX.Y.Z` and push the tag. The release workflow runs the checks, builds the AppImage, the Windows installer and the
   portable EXE, and publishes them with `SHA256SUMS.txt`. Burrow's in-app updater relies on those file names and on
   `SHA256SUMS.txt`, so keep them.
