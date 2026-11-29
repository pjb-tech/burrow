# Known issues

Current limitations of Burrow (as of v0.4.1). Fixed items move to the [changelog](CHANGELOG.md).
Found something else? Open an issue.

## Updates
- **"Check for updates" can't see releases yet.** The repository is private until Burrow goes public, and GitHub hides a
  private repository's releases, so the button reports that. It works once the repository is public.
- **Updates are checked against a checksum from the same release.** That catches damaged or swapped downloads, but not a
  compromised GitHub account; the files aren't code-signed yet.
- **"Update now" needs write access to Burrow's own folder** (the AppImage's or portable EXE's folder). If it can't write
  there, download the new version from the release page.

## Installing and running
- **Windows warns about an unknown publisher.** The EXE and installer aren't code-signed, so SmartScreen shows a warning
  on first run (More info → Run anyway).
- **The AppImage needs FUSE.** It uses the system's `fusermount` helper, which desktop distros normally include. If it
  won't start, install your distro's FUSE package or run it with `--appimage-extract-and-run`.

## Apps
- **The catalog is small** (28 apps) and strongest on Arch-based systems. On other distros, apps without a distro package
  fall back to Flatpak or show "not available here" (checked against each distro's repositories). Tested on CachyOS
  and Windows 11; Fedora, Ubuntu and Debian package names were checked against their official package lists, but
  Burrow hasn't been run there yet. Per-distro app lists are planned.
- **AUR apps open a terminal**, because the AUR helper asks for your password there. Distro packages use your desktop's
  password prompt instead.

## Backups and restores
- **Restores are same-OS only.** The Restore list only shows snapshots made on the same OS, since settings live in
  different places on Windows and Linux. Game saves can't yet be moved between a Windows install and a Proton install.
- **Game saves need the game to have been run once** on the PC you restore to, because Burrow only restores into save
  folders it can find (a safety rule since v0.3.1).
- **Some game saves aren't found:** saves kept in the Windows registry, and saves of games outside Steam libraries
  (Heroic, Lutris, other launchers) unless they use a standard folder.
- **Snapshots from older versions may show entries as "blocked"** if a catalog app's settings paths change in a later
  version. Make a new backup after updating.
- **Browser data isn't backed up** (passwords, cookies, history). Use your browser's own sync.

## Online backups and Syncthing
- **Online backups haven't been tested end to end with a real account yet.** Sign-in, encryption setup and the upload
  commands are in place, and the Windows sign-in window was checked up to Google's sign-in page.
- **Proton Drive uses Proton's official CLI, which is still version 0.x**, so Proton may change how it works. Burrow
  downloads it from proton.me (checked against Proton's SHA-512) on x64 PCs. Removing Proton Drive in Burrow doesn't sign
  you out of the CLI, because other apps on the PC may use the same sign-in.
- **Syncthing pairing is manual.** Burrow installs and opens Syncthing; linking your PCs happens in Syncthing itself.

## Quick tweaks
- **Linux tweaks are for KDE Plasma only**; other desktops show none.
- **Some tweaks take effect after signing out** (the tweak says so).
- **Turning off file indexing (Baloo) also limits KDE's file search** to file names.

## Dual-boot
- **Monitor layouts need KDE Plasma on Linux** (`kscreen-doctor`).
- **Mirroring one screen on Windows (e.g. a capture card) hasn't been tested on real multi-monitor hardware yet.** If
  Windows refuses it, Burrow says so; set that screen to "Duplicate" in Settings → System → Display.
- **The shared wallpaper on Windows sets the desktop only**, not the lock screen.

## OS images
- **Windows 11 can't be downloaded directly.** Microsoft doesn't allow apps to download it, so Burrow opens Microsoft's
  official download page.
- **Bazzite always uses the same file name**, so a newer Bazzite image replaces an older one in your download folder.

## Security notes
- **Reviewed dependency advisories:** Tauri's Linux (GTK3) stack pulls in `glib` 0.18 (an unsoundness in a string
  iterator Burrow never uses) and `proc-macro-error` (unmaintained, compile-time only). These are documented exceptions
  in `src-tauri/.cargo/audit.toml` and re-checked every release; any new advisory fails the build.
- **Backups are checked for damage, but not signed.** Every file has a SHA-256, so damage or changes are detected, and
  restores only write to known locations, but snapshots aren't cryptographically signed. Signing per PC is a possible
  future addition.
