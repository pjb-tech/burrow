// Every call to Burrow's Rust side, typed. Outside the app (a plain browser, for screenshots) mock.ts answers instead.
import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { mockInvoke } from "./mock";

const inApp = "__TAURI_INTERNALS__" in window;

function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return inApp ? tauriInvoke<T>(cmd, args) : mockInvoke<T>(cmd, args);
}

export function listen<T>(event: string, fn: (payload: T) => void): () => void {
  if (!inApp) return () => {};
  const off = tauriListen<T>(event, (e) => fn(e.payload));
  return () => void off.then((f) => f());
}

export type SystemInfo = {
  os: "windows" | "linux"; name: string; id: string; id_like: string[]; desktop: string;
  managers: string[]; aur_helper: string | null; hostname: string; color: string;
};
export type CatalogEntry = { id: string; name: string; category: string; installed: boolean; method: string | null; note: string | null };
export type Profile = { burrow_profile: number; made_on: string; host: string; created: string; apps: string[] };
export type ProfileInfo = { path: string; profile: Profile };
export type Destination = { remote: string; provider: string; encrypted: boolean; auto: boolean; uploaded: string[] };
export type Settings = { backup_folder: string | null; destinations: Destination[] };
export type BackupCandidate = { id: string; name: string; category: string; found: boolean; paths: string[]; note: string | null };
export type SnapshotInfo = { path: string; created: string; host: string; os: string; system: string; apps: string[]; files: number; bytes: number };
export type AppPreview = { id: string; name: string; new: number; changed: number; same: number; damaged: number; blocked: number; targets: string[]; running: string[] };
export type GameFound = { id: string; name: string; paths: string[]; bytes: number; via: string | null };
export type OsImage = { id: string; name: string; desc: string; page: string | null };
export type Resolved = { url: string; file: string; sha256: string; label: string; source: string };
export type DownloadResult = { ok: boolean; path: string | null; expected: string; actual: string; source: string; label: string };
export type UpdateInfo = { current: string; latest: string; newer: boolean; url: string; install: string | null };
export type Ready = { version: string; next: "restart" | "installer" };
export type DualbootStatus = { layout: string | null; saved_from: string | null; wallpaper: string | null };
export type TweakInfo = { id: string; name: string; desc: string; when: string | null; admin: boolean; state: "on" | "off" | "partly"; can_undo: boolean; changes: string[] };
export type Provider = { id: string; name: string; kind: string; browser: boolean; hint: string };
export type CloudStatus = { rclone: boolean; providers: Provider[]; destinations: Destination[]; google: "none" | "shared" | "own"; google_builtin: boolean };
export type Account = { connected: boolean; account: string | null; detail: string };

export const api = {
  systemInfo: () => invoke<SystemInfo>("system_info"),
  pickFolder: () => invoke<string | null>("pick_folder"),
  getSettings: () => invoke<Settings>("get_settings"),
  setBackupFolder: (path: string) => invoke<Settings>("set_backup_folder", { path }),
  backupCandidates: () => invoke<BackupCandidate[]>("backup_candidates"),
  backupCreate: (ids: string[]) => invoke<SnapshotInfo>("backup_create", { ids }),
  backupList: () => invoke<SnapshotInfo[]>("backup_list"),
  backupTest: () => invoke<string[]>("backup_test"),
  restorePreview: (path: string, ids: string[]) => invoke<AppPreview[]>("restore_preview", { path, ids }),
  restore: (path: string, ids: string[]) => invoke<number>("restore", { path, ids }),
  appsScan: () => invoke<CatalogEntry[]>("apps_scan"),
  profileSave: (ids: string[]) => invoke<string>("profile_save", { ids }),
  profileList: () => invoke<ProfileInfo[]>("profile_list"),
  appsInstall: (ids: string[]) => invoke<number>("apps_install", { ids }),
  gamesScan: () => invoke<GameFound[]>("games_scan"),
  imagesList: () => invoke<OsImage[]>("images_list"),
  downloadsFolder: () => invoke<string>("downloads_folder"),
  imageLookup: (id: string) => invoke<Resolved>("image_lookup", { id }),
  imageDownload: (id: string, folder: string) => invoke<DownloadResult>("image_download", { id, folder }),
  cancel: () => invoke<void>("image_cancel"),
  imageOpenPage: (id: string) => invoke<void>("image_open_page", { id }),
  openFolder: (path: string) => invoke<void>("open_folder", { path }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  updateInstall: () => invoke<Ready>("update_install"),
  updateRestart: () => invoke<void>("update_restart"),
  openReleasePage: (url: string) => invoke<void>("open_release_page", { url }),
  openLicenses: () => invoke<void>("open_licenses"),
  tweaksList: () => invoke<TweakInfo[]>("tweaks_list"),
  tweakSet: (id: string, undo: boolean) => invoke<void>("tweak_set", { id, undo }),
  dualbootStatus: () => invoke<DualbootStatus>("dualboot_status"),
  dualbootDo: (what: string) => invoke<void>("dualboot_do", { what }),
  cloudStatus: () => invoke<CloudStatus>("cloud_status"),
  cloudAdd: (provider: string, passphrase: string | null, clientId: string | null, clientSecret: string | null) =>
    invoke<Destination>("cloud_add", { provider, passphrase, clientId, clientSecret }),
  cloudCheck: (remote: string) => invoke<Account>("cloud_check", { remote }),
  cloudRemove: (remote: string) => invoke<void>("cloud_remove", { remote }),
  cloudSetAuto: (remote: string, auto: boolean) => invoke<void>("cloud_set_auto", { remote, auto }),
  cloudTransfer: (remote: string, up: boolean) => invoke<boolean>("cloud_transfer", { remote, up }),
  cloudGoogleSwitch: (clientId: string | null, clientSecret: string | null) => invoke<void>("cloud_google_switch", { clientId, clientSecret }),
  syncthingOpen: () => invoke<void>("syncthing_open"),
};

export function human(n: number): string {
  return n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(1)} KB` : n < 1073741824 ? `${(n / 1048576).toFixed(1)} MB`
    : `${(n / 1073741824).toFixed(2)} GB`;
}

/** A snapshot stamp ("2026-12-13_09-41-05") shown in the user's own date and time format. */
export function when(stamp: string): string {
  const m = stamp.match(/^(\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})/);
  if (!m) return stamp;
  const d = new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]);
  return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}
