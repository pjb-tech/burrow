// Made-up answers so the window can be opened in a plain browser (npm run dev) for design work and screenshots.
// Never used inside the app.
const snap = (created: string, apps: string[]) => ({
  path: `/backups/Burrow/pc (linux)/${created}`, created, host: "pc", os: "linux", system: "Fedora Linux 45", apps, files: 42, bytes: 1_840_000,
});

const DATA: Record<string, unknown> = {
  system_info: { os: "linux", name: "Fedora Linux 45", id: "fedora", id_like: [], desktop: "GNOME", managers: ["dnf", "flatpak"], aur_helper: null, hostname: "pc", color: "#3c6eb4" },
  get_settings: { backup_folder: "/run/media/me/Backup", destinations: [] },
  backup_candidates: [
    { id: "obs", name: "OBS Studio", category: "Media", found: true, paths: ["~/.config/obs-studio"], note: null },
    { id: "vscode", name: "Visual Studio Code", category: "Development", found: true, paths: ["~/.config/Code/User"], note: "Or use Settings Sync." },
    { id: "discord", name: "Discord", category: "Chat", found: false, paths: [], note: null },
  ],
  backup_list: [snap("2026-12-13_09-41-05", ["obs", "vscode"]), snap("2026-12-10_20-02-11", ["obs"])],
  backup_test: [],
  restore_preview: [{ id: "obs", name: "OBS Studio", new: 2, changed: 5, same: 30, damaged: 0, blocked: 0, targets: [], running: ["obs"] }],
  apps_scan: [
    { id: "firefox", name: "Firefox", category: "Browsers", installed: true, method: "dnf", note: "Use Firefox Sync for bookmarks and passwords." },
    { id: "obs", name: "OBS Studio", category: "Media", installed: false, method: "flatpak", note: null },
    { id: "vlc", name: "VLC", category: "Media", installed: false, method: "dnf", note: null },
    { id: "winterm", name: "Windows Terminal", category: "Tools", installed: false, method: null, note: null },
  ],
  profile_list: [],
  games_scan: [{ id: "game:Hades", name: "Hades", paths: ["~/.local/share/Steam/steamapps/compatdata/1145360"], bytes: 2_400_000, via: "proton" }],
  images_list: [
    { id: "fedora", name: "Fedora Workstation", desc: "GNOME desktop, from fedoraproject.org.", page: null },
    { id: "windows", name: "Windows 11", desc: "Microsoft's download page.", page: "https://www.microsoft.com/software-download/windows11" },
  ],
  downloads_folder: "/home/me/Downloads",
  image_lookup: { url: "", file: "", sha256: "", label: "Fedora 45", source: "" },
  check_update: { current: "0.5.0", latest: "0.5.0", newer: false, url: "", install: null },
  tweaks_list: [{ id: "x", name: "Show file extensions", desc: "Shows .txt, .exe and so on in File Explorer.", when: null, admin: false, state: "off", can_undo: false, changes: ["HKCU\\...\\HideFileExt = 0"] }],
  dualboot_status: { layout: null, saved_from: null, wallpaper: null },
  cloud_status: {
    rclone: true, google: "shared", google_builtin: true,
    providers: [{ id: "gdrive", name: "Google Drive", kind: "drive", browser: true, hint: "Signs in through your browser." },
      { id: "proton", name: "Proton Drive", kind: "proton-cli", browser: true, hint: "Proton encrypts everything end to end." }],
    destinations: [{ remote: "burrow-gdrive-encrypted", provider: "Google Drive", encrypted: true, auto: true, uploaded: [] }],
  },
  cloud_check: { connected: true, account: "me@example.com", detail: "" },
};

export async function mockInvoke<T>(cmd: string, _args?: Record<string, unknown>): Promise<T> {
  await new Promise((r) => setTimeout(r, 150));
  return (DATA[cmd] ?? null) as T;
}
