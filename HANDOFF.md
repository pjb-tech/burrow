# Burrow: handoff (updated 11/25/2026)

Project: `~/Projects/burrow`, private repo https://github.com/pjb-tech/burrow, GPL-3.0-or-later, fully AI-coded
(notice at the top of the README and as a banner in the app). Rust + Tauri v2, plain HTML/CSS/JS UI in `ui/`,
app catalog in `catalog/apps.toml` (compiled into the binary).

## Released
- **v0.2.0** (pre-release): game saves. AppImage, Windows installer, portable EXE, SHA256SUMS.txt. Built in ~14 min.
- v0.1.1: first full release (the installer was attached by hand; the workflow is fixed since).
- **v0.3.1**: security audit fixes (restore only to known locations; tampered manifests blocked; symlinks refused; sensitive
  folders never game saves; shared layout validated; Windows sign-in terminal quoting).
- **v0.3.0**: OS images, quick tweaks, dual-boot sharing (monitor layout + wallpaper). The Security workflow lints on Windows too.

## Features
- Home: system detection (OS, distro + brand color, desktop, package managers, AUR helper).
- Apps: scan installed catalog apps; save/load profiles (`<backup folder>/Burrow/profiles/<host>.json`); install via
  winget / pacman (only if the repos have it, else AUR) / apt / dnf / zypper / Flatpak (per user). Distro packages in one
  pkexec call; AUR in a visible terminal (real exit code).
- Backups: dated snapshots with SHA-256 manifest, restore preview, safety copies, damaged-file detection.
- Online backups: rclone with Burrow's own config (`~/.config/burrow/rclone.conf`), 9 services, encryption on by
  default (crypt section written by Burrow, passphrase obscured like `rclone obscure`), copy-only uploads, auto upload.
- Syncthing: install + open, with a short guide.
- Game saves (v0.2.0): Ludusavi manifest (MIT, PCGamingWiki data) downloaded weekly to ~/.local/share/burrow; native, Proton and
  install-folder saves across all Steam libraries; files grouped into their folder; live tests: `cargo test --release -- --ignored`.
- OS images: newest Fedora KDE, Nobara KDE, CachyOS, Arch, Bazzite, Pop!_OS, SHA-256 verified (both shown), progress + cancel;
  Windows 11 opens Microsoft's page. Live tests: `cargo test --release -- --ignored`.
- Quick tweaks: 8 Windows (registry, HKLM via one UAC prompt) + 5 KDE tweaks, exact Undo (tweaks.json). KDE round trip tested
  against a temp config; Windows tweaks not yet tried in the VM.
- Log file: `~/.local/share/burrow/logs/` (`%LOCALAPPDATA%\burrow\logs` on Windows).

## Tested
- CachyOS VM (`/mnt/games/VMs/cachyos.conf`, user vmtest): detection, app scan, profile save, AUR install (brave-bin via
  Shelly), backup + restore (checksums verified).
- Not yet tested: online backup sign-in/upload (needs the user's cloud account), Syncthing, the Windows build.

## Next
1. User tests online backups in the CachyOS VM (launch Burrow from Dolphin so pkexec/terminals work).
2. Test the Windows build in the Windows 11 VM (`/mnt/games/VMs/windows-11.conf`).
3. All four extras are built. Not yet tried on real hardware: Windows tweaks, Windows monitor-layout apply (needs a multi-monitor
   Windows PC; compiles and lints in CI), dual-boot wallpaper apply on Windows.
5. More distro-specific app lists.

## Build notes
- Security checks before every release (standing rule): `cd src-tauri && cargo audit --deny warnings && cargo deny check
  && cargo clippy --all-targets -- -D warnings && cargo test`, plus `gitleaks git --redact .`. Reviewed exceptions:
  `src-tauri/.cargo/audit.toml` (GTK3 stack + optional chrono) - re-check them each release.
- Local AppImage: `NO_STRIP=true cargo tauri build --bundles appimage` (linuxdeploy's strip fails on Arch).
- Release: bump version in `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` and `ui/index.html`, then tag `vX.Y.Z`.
