> [!WARNING]
> **This app is fully AI-coded.** Every line of Burrow was written by an AI assistant (Claude), directed and
> tested by a human. Read the code before trusting it with important data, keep your own copies of anything
> you can't lose, and report problems in the Issues tab.

# Burrow

Burrow backs up your settings and reinstalls your apps, so a new PC, or a fresh Windows or Linux install,
feels like yours again in minutes.

- **Backups**: Burrow detects the apps on your PC and backs up their settings as dated snapshots. Restoring
  shows a preview first and keeps a safety copy of what it replaces.
- **Game saves**: finds the saves of thousands of games, including Steam/Proton games on Linux, using the
  [Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest) (MIT, built from
  [PCGamingWiki](https://www.pcgamingwiki.com) data), and backs them up like any other settings.
- **Online backups**: Proton Drive through Proton's official CLI (end-to-end encrypted by Proton), and Google Drive,
  OneDrive, Dropbox, pCloud, MEGA, Nextcloud/WebDAV, Backblaze B2 and S3 through rclone, encrypted with your own
  passphrase before upload (on by default). Uploads only ever copy.
- **OS images**: the newest Fedora KDE, Nobara KDE, CachyOS, Arch, Bazzite and Pop!_OS images, checked against each project's
  published SHA-256 (both checksums are shown).
- **Quick tweaks**: one-click Windows and KDE Plasma tweaks (no ads, raw mouse, instant animations...). Your old settings are
  saved first, so Undo puts back exactly what was there.
- **Dual-boot**: one monitor layout (including mirrored screens like capture cards) and one wallpaper for both OSes.
- **Apps**: scan the apps on this PC into a profile, then reinstall the same apps from that profile on
  another PC, even across operating systems. It uses winget on Windows, and pacman/AUR, dnf, apt, zypper or
  Flatpak on Linux.

| | |
|---|---|
| ![Home page](docs/screenshots/home.png) | ![Apps page](docs/screenshots/apps.png) |
| ![Quick tweaks page](docs/screenshots/tweaks.png) | ![OS images page](docs/screenshots/images.png) |

Status: **early development**, not ready for everyday use yet.

What changed in each version: [CHANGELOG.md](CHANGELOG.md). Current limitations: [KNOWN-ISSUES.md](KNOWN-ISSUES.md).
Reporting a security problem: [SECURITY.md](SECURITY.md). Building, checks and releases: [CONTRIBUTING.md](CONTRIBUTING.md).

## Supported systems

| OS | Installs apps with |
|---|---|
| Windows 10/11 | winget |
| Arch-based (Arch, CachyOS, EndeavourOS, Manjaro) | pacman, AUR (prebuilt packages), Flatpak |
| Fedora | dnf, Flatpak |
| Debian / Ubuntu / Mint / Pop!_OS | apt, Flatpak |
| openSUSE | zypper, Flatpak |

## Safety design

- Burrow never runs as root or administrator. Steps that need it ask through the system's own prompt
  (polkit on Linux, UAC on Windows), and Burrow never sees your password.
- What Burrow can install and run is defined inside the app. Nothing in a backup folder can make it run
  commands.
- Every backed-up file is recorded with its SHA-256, so a changed or damaged backup is detected before it's
  restored.

## What Burrow connects to

**Burrow doesn't collect, send or keep any information about you.** It has no accounts, ads, analytics, telemetry or
server of its own: your backups stay in the folder you choose, and in online services only if you add them yourself.
It only goes online for these things, and nothing about you or your files goes with them:

| When | Where |
|---|---|
| You click **Check for updates** or **Update now** | GitHub (`api.github.com`, Burrow's release downloads) |
| Game saves are scanned (the save database is refreshed at most once a week) | `raw.githubusercontent.com` (the Ludusavi manifest) |
| You open **OS images** or download one | The project's own site: Fedora, Nobara, CachyOS, Arch mirrors, Bazzite, Pop!_OS |
| You install apps | Your package manager's usual servers (winget, your distro's repositories, the AUR, Flathub) |
| You set up or use **online backups** | The cloud service you chose, through rclone or Proton's CLI (downloaded from `proton.me` when you add Proton Drive) |
| You use **Syncthing** | Syncthing itself, between your own devices |

## Building from source

Requirements: Rust 1.89+, Node.js 20.19+ (for the window) and the Tauri CLI (`cargo install tauri-cli` or your distro's `cargo-tauri`
package). On Linux you also need WebKitGTK 4.1 (`webkit2gtk-4.1` on Arch, `libwebkit2gtk-4.1-dev` on
Debian/Ubuntu, `webkit2gtk4.1-devel` on Fedora).

```bash
npm --prefix web ci  # once: the window's packages
cargo tauri dev      # run it
cargo tauri build    # build an installer / AppImage
```

The window is React + TypeScript in `web/` (built with Vite into `web/dist`, which `cargo tauri build` does for you).
`npm --prefix web run dev` opens it in a browser with made-up data, for design work.

## License

Burrow is free software, licensed under the [GNU General Public License v3.0 or later](LICENSE)
(GPL-3.0-or-later). You may use, change and share it; if you share a changed version, it must stay under
the same license, with its source code available.
