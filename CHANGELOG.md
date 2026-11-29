# Changelog

All notable changes to Burrow. Burrow is **fully AI-coded** (see the README).
Dates are the release dates. Version numbers follow [Semantic Versioning](https://semver.org/); while Burrow is below
1.0, any release may change how things work. See [KNOWN-ISSUES.md](KNOWN-ISSUES.md) for current limitations.

## [0.4.2] - 2026-11-29

### Added
- **Connection check for online backups**: each one is checked live when you open Backups and shows "Connected as" the
  signed-in account (an email or login where the service tells, otherwise the server), or why it isn't connected.
  Passwords, tokens and keys are never shown.

### Fixed
- The "upload new backups automatically" checkbox sits on the same line as its label.

## [0.4.1] - 2026-11-29

### Changed
- **Proton Drive now uses Proton's official Proton Drive CLI** instead of rclone. Burrow downloads it from proton.me
  (checked against the SHA-512 on Proton's page) and you sign in through your browser. Proton encrypts end to end, so no
  extra passphrase is needed. Snapshots that are already in Proton Drive are skipped, as Proton asks for regular
  uploads. If you're already signed in to the CLI on this PC, Burrow uses that sign-in, and removing Proton Drive in Burrow
  never signs you out. Proton Drive no longer needs rclone.

## [0.4.0] - 2026-11-29

### Added
- **Update now**: when a newer version is out, Burrow downloads it straight from its GitHub release, checks it against
  the release's `SHA256SUMS.txt`, and only then puts it in place: the AppImage and the portable EXE are replaced (then
  "Restart Burrow"), and an installed copy runs the new installer. Only Burrow's own release downloads are accepted.
  Copies built from source or installed another way still get the release page.
- **Licenses** link in the sidebar: the license notices of every open-source library inside Burrow, generated with
  `cargo-about` for each release (the release fails if a library's license isn't on the accepted list). Each release
  also includes `THIRD-PARTY-LICENSES.html`.
- `SECURITY.md` (private vulnerability reports), `CONTRIBUTING.md` (checks and release steps) and issue templates.
- README: screenshots and a "What Burrow connects to" section.

### Changed
- Apps: on Debian/Ubuntu (apt) and Fedora (dnf), Burrow checks that the distro really offers a package before using it,
  as it already did on Arch; otherwise it falls back to Flatpak. A check of the catalog against Fedora 44/45, Ubuntu
  24.04/26.04, Debian 13 and openSUSE Tumbleweed found Firefox missing on Debian (it ships `firefox-esr`), Steam on
  Ubuntu (it's in the optional multiverse repository), Lutris on Ubuntu, and fastfetch on Ubuntu 24.04. These now come from
  Flathub.
- Dual-boot: on a Linux desktop other than KDE Plasma, the page says up front that layouts and wallpapers need Plasma.

### Fixed
- The sidebar no longer leaves faint marks next to pages you visited before (WebKitGTK didn't repaint them).

## [0.3.2] - 2026-11-25

### Added
- **Check for updates** button in the sidebar. It asks GitHub for the newest release and opens its page; it never
  downloads anything by itself. While the repository is private it reports that it can't see the releases.

### Fixed
- Windows: programs installed while Burrow is open (rclone, Syncthing...) are found straight away instead of only after
  restarting Burrow. Burrow now re-reads `PATH` from the registry.
- A cancelled cloud sign-in no longer leaves a half-made entry behind (which made the next "Add online backup" skip the
  sign-in). Burrow now checks that a cloud destination really works and removes it if not.
- Cloud sign-in errors are written to the log file too, not only shown in the window.
- Windows: log files start with a UTF-8 marker, so Windows tools show characters like "•" correctly.

## [0.3.1] - 2026-11-25

Security audit release.

### Security
- **Restores only write to locations Burrow knows for each item**: the catalog's paths for apps, and the save folders
  the current game scan found for games. Previously the destination came from the snapshot's `manifest.json`, so a
  tampered backup (on a shared drive, a synced folder or a cloud account) could write files anywhere in your home folder.
  Such entries are now blocked, and the restore preview shows them as "blocked".
- Symlinks inside a backup are refused on restore, so a backup can't pull in other files from your PC.
- Sensitive folders (SSH and GPG keys, autostart, startup folders, shell profiles, `~/.local/bin`, systemd) can never
  count as a game's save folder, even if the downloaded save database said so.
- The shared monitor layout (`Burrow/shared/monitors.json`) is validated before use: rotation, sizes, refresh rate,
  positions and names.
- The shared wallpaper must be an image file (jpg, jpeg, png, webp, bmp).
- "Open folder" only accepts absolute paths that exist; only Burrow's own cloud destination names are accepted from the
  window; the profile file name is cleaned from the computer name.

### Fixed
- Windows: the terminal Burrow opens for cloud sign-in was built incorrectly (Windows tried to run a program called
  "Burrow"), so cloud sign-in on Windows would have failed.

## [0.3.0] - 2026-11-25

### Added
- **OS images** page: downloads the newest Fedora KDE, Nobara KDE, CachyOS, Arch Linux, Bazzite and Pop!_OS images
  straight from each project, with a progress bar and cancel. Each download is checked against the project's published
  SHA-256, and both checksums are shown side by side. Windows 11 opens Microsoft's official download page.
- **Quick tweaks** page: 8 Windows tweaks (no ads, no Bing in Start, less data to Microsoft, minimum telemetry, no Game Bar
  recording, raw mouse, file extensions, full right-click menu) and 5 KDE Plasma tweaks (instant animations, no login
  splash, no file indexing, no feedback, no recent-files list). Each shows ON/OFF/PARTLY and "what it changes". Old values
  are saved before the first apply, so Undo restores exactly what was there. System-wide Windows changes use one UAC prompt.
- **Dual-boot** page: one monitor layout and one wallpaper for both OSes, kept in `<backup folder>/Burrow/shared`.
  Monitors are matched by their own (EDID) name; layouts can include mirrored screens such as capture cards. Linux uses
  KDE's `kscreen-doctor`; Windows uses the display APIs, including mirroring a single screen.

### Changed
- The Security workflow also lints on Windows, so Windows-only code is checked on every push.

## [0.2.0] - 2026-11-25

### Added
- **Game saves**: finds the saves of thousands of games using the
  [Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest) (MIT, built from PCGamingWiki data), downloaded
  and refreshed weekly. Covers native Windows and Linux save folders, Proton prefixes (Steam on Linux) and saves inside
  install folders across all Steam libraries. Many save files in one folder are backed up as the folder, so new saves are
  included later too. Game saves back up and restore through the same snapshot engine.

### Changed
- The window is 700 px tall and centered, so it fits smaller screens (it went under the taskbar on 800 px screens).

### Fixed
- Releases include the Windows installer (it was left out of v0.1.1's release by a workflow bug and added by hand).

## [0.1.1] - 2026-11-25

First full release.

### Added
- **Online backups** through rclone: Google Drive, Proton Drive, OneDrive, Dropbox, pCloud, MEGA, Nextcloud/WebDAV,
  Backblaze B2 and S3. Sign-in happens in the browser or in rclone's own prompts; Burrow never sees cloud passwords.
  Backups are **encrypted with your own passphrase by default** (rclone crypt). Uploads only ever copy; deleting
  something locally never deletes it from the cloud. Optional automatic upload after each backup.
- **Syncthing** section for keeping the backup folder in sync between your own PCs.
- **Brave Origin** in the app catalog.
- A log file (`~/.local/share/burrow/logs` or `%LOCALAPPDATA%\burrow\logs`).
- Security checks before every release: `cargo audit`, `cargo deny` (advisories, licenses, sources), `cargo clippy`
  with warnings as errors, tests and a `gitleaks` secret scan. Dependabot opens update pull requests.
- License: GPL-3.0-or-later.

### Changed
- On Arch-based systems, pacman is only used when the repositories actually have the package; otherwise the AUR is used.
- The AUR install step reports the real result instead of always reporting success.
- Dependencies updated (aes 0.9 and ctr 0.10 together, base64, dirs, toml, gethostname); `chrono` replaced by `jiff`.
- Faster release builds (build caching, prebuilt Tauri CLI checked against its SHA-256).

## [0.1.0] - 2026-11-25

Initial pre-release.

### Added
- Tauri app (Rust + HTML/CSS/JS) for Windows and Linux, with a notice that it is fully AI-coded.
- Home page with system detection: OS, distro (with its brand color), desktop, package managers and AUR helper.
- **Apps**: scans which catalog apps are installed, saves them as a profile, and installs apps from a profile or the list,
  with winget, pacman, the AUR (prebuilt packages), apt, dnf, zypper or Flatpak. Distro packages need one password
  prompt; Flatpaks install per user without one.
- **Backups**: dated snapshots of app settings with a SHA-256 for every file, a restore preview, and safety copies of
  everything a restore replaces.
- Releases: Linux AppImage, Windows installer and portable Windows EXE, with `SHA256SUMS.txt`.

[0.4.2]: https://github.com/pjb-tech/burrow/releases/tag/v0.4.2
[0.4.1]: https://github.com/pjb-tech/burrow/releases/tag/v0.4.1
[0.4.0]: https://github.com/pjb-tech/burrow/releases/tag/v0.4.0
[0.3.2]: https://github.com/pjb-tech/burrow/releases/tag/v0.3.2
[0.3.1]: https://github.com/pjb-tech/burrow/releases/tag/v0.3.1
[0.3.0]: https://github.com/pjb-tech/burrow/releases/tag/v0.3.0
[0.2.0]: https://github.com/pjb-tech/burrow/releases/tag/v0.2.0
[0.1.1]: https://github.com/pjb-tech/burrow/releases/tag/v0.1.1
[0.1.0]: https://github.com/pjb-tech/burrow/releases/tag/v0.1.0
