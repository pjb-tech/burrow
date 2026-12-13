//! Burrow - back up your settings and reinstall your apps on Windows and Linux.
//! This whole app is AI-coded; see README.md.

mod apps;
mod backup;
mod catalog;
mod cloud;
mod games;
mod images;
mod tweaks;
mod dualboot;
mod system;
mod update;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

static SYS: OnceLock<system::SystemInfo> = OnceLock::new();
/// Results of the latest game-save scan (backups of "game:..." ids use these paths).
static GAMES: std::sync::Mutex<Vec<games::GameFound>> = std::sync::Mutex::new(Vec::new());

/// The local time, formatted strftime-style (e.g. "%Y-%m-%d").
pub(crate) fn now(fmt: &str) -> String {
    jiff::ZonedDateTime::now().strftime(fmt).to_string()
}

fn sys() -> &'static system::SystemInfo {
    SYS.get_or_init(system::detect)
}

/// Settings that belong to this PC (kept in ~/.config/burrow or %APPDATA%\burrow).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Settings {
    backup_folder: Option<String>,
    #[serde(default)]
    destinations: Vec<cloud::Destination>,
}

fn settings_file() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("settings.json")
}

/// One backup, restore or transfer at a time, across every open Burrow window. The OS holds the lock on busy.lock
/// until the job ends or Burrow quits (even after a crash), so it never goes stale.
struct Busy(#[allow(dead_code)] std::fs::File);

impl Busy {
    fn take() -> Result<Busy, String> {
        Self::take_in(&settings_file().with_file_name(""))
    }
    fn take_in(dir: &std::path::Path) -> Result<Busy, String> {
        let _ = std::fs::create_dir_all(dir);
        let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("busy.lock"))
            .map_err(|e| format!("couldn't create Burrow's lock file: {e}"))?;
        match f.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => Err("Something is still running - wait for it to finish.".into()),
            _ => {
                CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
                Ok(Busy(f))
            } // a file system that can't lock at all mustn't stop every backup
        }
    }
}

fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn backup_folder() -> Result<PathBuf, String> {
    load_settings().backup_folder.map(PathBuf::from).filter(|p| p.is_dir())
        .ok_or_else(|| "Choose a backup folder first (Backups > Backup folder).".into())
}

/// Send a line to the log panel in the window, and to today's log file
/// (~/.local/share/burrow/logs or %LOCALAPPDATA%\burrow\logs).
fn logs_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("logs")
}

/// Log files older than 60 days are deleted, so the folder doesn't grow forever.
fn clean_logs(dir: &std::path::Path, days: u64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let max = std::time::Duration::from_secs(days * 86_400);
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > max);
        if old && n.starts_with("burrow-") && n.ends_with(".log") {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

fn logger(app: &AppHandle) -> impl Fn(String) + '_ {
    let dir = logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join(format!("burrow-{}.log", crate::now("%Y-%m-%d")));
    move |line: String| {
        use std::io::Write;
        let new_file = !file.exists();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            if new_file && cfg!(windows) {
                let _ = f.write_all(b"\xEF\xBB\xBF"); // UTF-8 marker so Windows tools show "•" etc. correctly
            }
            let _ = writeln!(f, "{} {line}", crate::now("%H:%M:%S"));
        }
        let _ = app.emit("log", line);
    }
}

#[tauri::command]
fn system_info() -> system::SystemInfo {
    sys().clone()
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        app.dialog().file().set_title("Choose where Burrow keeps its backups").blocking_pick_folder()
            .and_then(|f| f.into_path().ok()).map(|p| p.to_string_lossy().to_string())
    }).await.ok().flatten()
}

#[tauri::command]
fn get_settings() -> Settings {
    load_settings()
}

#[tauri::command]
fn set_backup_folder(path: String) -> Result<Settings, String> {
    let p = PathBuf::from(&path);
    if !p.is_dir() {
        return Err(format!("{path} isn't a folder"));
    }
    let mut s = load_settings();
    s.backup_folder = Some(path);
    save_settings(&s)?;
    Ok(s)
}

fn save_settings(s: &Settings) -> Result<(), String> {
    let f = settings_file();
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&f, serde_json::to_vec_pretty(s).unwrap()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn backup_candidates() -> Vec<backup::BackupCandidate> {
    tauri::async_runtime::spawn_blocking(|| backup::candidates(&sys().os)).await.unwrap_or_default()
}

#[tauri::command]
async fn backup_create(app: AppHandle, ids: Vec<String>) -> Result<backup::SnapshotInfo, String> {
    let busy = Busy::take()?;
    let dest = backup_folder()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let log = logger(&app);
        log(format!("=== Backing up {} app(s) ===", ids.len()));
        let found = GAMES.lock().map(|g| g.clone()).unwrap_or_default();
        let snap = backup::create(&dest, &ids, sys(), &found, &log)?;
        backup::prune(&dest, sys(), &log);
        let auto: Vec<cloud::Destination> = load_settings().destinations.into_iter().filter(|d| d.auto).collect();
        remember_uploads(cloud::upload_all(&dest, &auto, &log));
        Ok(snap)
    }).await.map_err(|e| e.to_string())?
}

/// Save which snapshots each online backup has now.
fn remember_uploads(got: Vec<(String, Vec<String>)>) {
    if got.is_empty() {
        return;
    }
    let mut s = load_settings();
    for (remote, snaps) in got {
        if let Some(d) = s.destinations.iter_mut().find(|d| d.remote == remote) {
            d.uploaded.extend(snaps);
            d.uploaded.sort();
            d.uploaded.dedup();
        }
    }
    let _ = save_settings(&s);
}

/// After Google Drive's sign-in changed, the new sign-in can't see the old uploads: send everything again.
fn forget_google_uploads() {
    let mut s = load_settings();
    s.destinations.iter_mut().filter(|d| d.remote.starts_with("burrow-gdrive")).for_each(|d| d.uploaded.clear());
    let _ = save_settings(&s);
}

#[tauri::command]
async fn backup_list() -> Result<Vec<backup::SnapshotInfo>, String> {
    let dest = backup_folder()?;
    Ok(tauri::async_runtime::spawn_blocking(move || backup::list(&dest, sys())).await.unwrap_or_default())
}

/// Snapshots must be inside the chosen backup folder.
fn snapshot_path(path: &str) -> Result<PathBuf, String> {
    let dest = backup_folder()?.canonicalize().map_err(|e| e.to_string())?;
    let p = PathBuf::from(path).canonicalize().map_err(|e| e.to_string())?;
    if !p.starts_with(&dest) {
        return Err("that snapshot isn't in your backup folder".into());
    }
    Ok(p)
}

/// Game saves may only be restored into save folders found on this PC - scan first if needed.
fn games_for(ids: &[String], log: &dyn Fn(String)) -> Vec<games::GameFound> {
    if !ids.iter().any(|i| i.starts_with("game:")) {
        return vec![];
    }
    let cached = GAMES.lock().map(|g| g.clone()).unwrap_or_default();
    if !cached.is_empty() {
        return cached;
    }
    match games::scan(&sys().os, log) {
        Ok(found) => {
            if let Ok(mut g) = GAMES.lock() {
                *g = found.clone();
            }
            found
        }
        Err(e) => {
            log(format!("! {e}"));
            vec![]
        }
    }
}

/// Test my backups: every snapshot listed for this OS, checked file by file.
#[tauri::command]
async fn backup_test(app: AppHandle) -> Result<Vec<String>, String> {
    let dest = backup_folder()?;
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        let snaps: Vec<PathBuf> = backup::list(&dest, sys()).into_iter().map(|s| PathBuf::from(s.path)).collect();
        log(format!("=== Testing {} snapshot(s) ===", snaps.len()));
        let bad = backup::verify(&snaps, &log);
        log(if bad.is_empty() { "All backups are complete and unchanged.".into() } else { format!("! {} problem(s) found - see above.", bad.len()) });
        bad
    }).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_preview(app: AppHandle, path: String, ids: Vec<String>) -> Result<Vec<backup::AppPreview>, String> {
    let snap = snapshot_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let found = games_for(&ids, &logger(&app));
        backup::preview(&snap, &ids, &sys().os, &found)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn restore(app: AppHandle, path: String, ids: Vec<String>) -> Result<usize, String> {
    let busy = Busy::take()?;
    let snap = snapshot_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let log = logger(&app);
        log(format!("=== Restoring {} app(s) ===", ids.len()));
        let found = games_for(&ids, &log);
        backup::restore(&snap, &ids, &sys().os, &found, &log)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn apps_scan() -> Vec<apps::CatalogEntry> {
    tauri::async_runtime::spawn_blocking(|| apps::scan(sys())).await.unwrap_or_default()
}

fn profile_path() -> Result<PathBuf, String> {
    // the computer name becomes a file name - keep only safe characters
    let name: String = sys().hostname.chars().map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' }).collect();
    let name = if name.trim_matches('.').is_empty() { "this-pc".to_string() } else { name };
    Ok(backup_folder()?.join("Burrow").join("profiles").join(format!("{name}.json")))
}

#[tauri::command]
fn profile_save(ids: Vec<String>) -> Result<String, String> {
    let p = profile_path()?;
    apps::save_profile(&p, &ids, sys())?;
    Ok(p.to_string_lossy().into())
}

#[derive(Serialize)]
struct ProfileInfo {
    path: String,
    profile: apps::Profile,
}

#[tauri::command]
fn profile_list() -> Result<Vec<ProfileInfo>, String> {
    let dir = backup_folder()?.join("Burrow").join("profiles");
    let mut out = vec![];
    for e in std::fs::read_dir(&dir).into_iter().flatten().filter_map(Result::ok) {
        if e.path().extension().is_some_and(|x| x == "json") {
            if let Ok(p) = apps::load_profile(&e.path()) {
                out.push(ProfileInfo { path: e.path().to_string_lossy().into(), profile: p });
            }
        }
    }
    out.sort_by(|a, b| b.profile.created.cmp(&a.profile.created));
    Ok(out)
}

#[tauri::command]
async fn apps_install(app: AppHandle, ids: Vec<String>) -> usize {
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        log(format!("=== Installing {} app(s) ===", ids.len()));
        let n = apps::install(&ids, sys(), &log);
        log(format!("=== Done: {n} installed ==="));
        n
    }).await.unwrap_or(0)
}

#[tauri::command]
async fn games_scan(app: AppHandle) -> Result<Vec<games::GameFound>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        let found = games::scan(&sys().os, &log)?;
        if let Ok(mut g) = GAMES.lock() {
            *g = found.clone();
        }
        Ok(found)
    }).await.map_err(|e| e.to_string())?
}

// ---------- OS images
/// Stop button: image and update downloads, uploads, backups and restores check it.
pub(crate) static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn cancelled() -> bool {
    CANCEL.load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
fn images_list() -> Vec<images::Image> {
    images::IMAGES.to_vec()
}

#[tauri::command]
fn downloads_folder() -> String {
    dirs::download_dir().or_else(|| dirs::home_dir().map(|h| h.join("Downloads"))).unwrap_or_default().to_string_lossy().into()
}

#[tauri::command]
async fn image_lookup(id: String) -> Result<images::Resolved, String> {
    tauri::async_runtime::spawn_blocking(move || images::resolve(&id)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn image_download(app: AppHandle, id: String, folder: String) -> Result<images::DownloadResult, String> {
    let dir = PathBuf::from(&folder);
    if !dir.is_dir() {
        return Err(format!("{folder} isn't a folder"));
    }
    CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        log("=== Downloading an OS image ===".into());
        let prog = |done: u64, total: u64, label: String| { let _ = app.emit("progress", (done, total, label)); };
        let r = images::download(&id, &dir, &log, &prog, &CANCEL);
        let _ = app.emit("progress", (1u64, 1u64, "hide".to_string()));
        if let Err(e) = &r {
            log(format!("! {e}"));
        }
        r
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn image_cancel() {
    CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Opens only the official pages listed in the image list (never an arbitrary URL from the page).
#[tauri::command]
fn image_open_page(id: String) -> Result<(), String> {
    let url = images::IMAGES.iter().find(|i| i.id == id).and_then(|i| i.page).ok_or("no page for that image")?;
    open_url(url)
}

#[tauri::command]
fn open_folder(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if !p.is_absolute() || !p.exists() {
        return Err("that folder doesn't exist".into());
    }
    let dir = if p.is_dir() { p } else { p.parent().map(|x| x.to_path_buf()).ok_or("bad path")? };
    #[cfg(windows)]
    let r = crate::system::cmd("explorer").arg(&dir).spawn();
    #[cfg(not(windows))]
    let r = crate::system::cmd("xdg-open").arg(&dir).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

// ---------- updates
use update::RELEASES_PAGE;

#[derive(Serialize)]
struct UpdateInfo {
    current: String,
    latest: String,
    newer: bool,
    url: String,
    /// how Burrow can update itself here ("appimage", "installer", "portable"), or None = release page only
    install: Option<String>,
}

/// Asks GitHub for the newest Burrow release (pre-releases included). Only reports - see update_install.
#[tauri::command]
async fn check_update() -> Result<UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let current = env!("CARGO_PKG_VERSION").to_string();
        let r = update::latest()?;
        let newer = update::version_tuple(&r.tag) > update::version_tuple(&current);
        let k = update::kind();
        let install = update::asset_for(&r, &k).and(k.label()).map(String::from);
        Ok(UpdateInfo { current, latest: r.tag.trim_start_matches('v').to_string(), newer, url: r.page, install })
    }).await.map_err(|e| e.to_string())?
}

/// Downloads the new version, checks it against the release's SHA256SUMS.txt and puts it in place.
#[tauri::command]
async fn update_install(app: AppHandle) -> Result<update::Ready, String> {
    CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        log("=== Updating Burrow ===".into());
        let prog = |done: u64, total: u64, label: String| { let _ = app.emit("progress", (done, total, label)); };
        let r = update::install(&log, &prog, &CANCEL);
        let _ = app.emit("progress", (1u64, 1u64, "hide".to_string()));
        if let Err(e) = &r {
            log(format!("! {e}"));
        }
        r
    }).await.map_err(|e| e.to_string())?
}

/// Starts the new Burrow (or its installer) and closes this one.
#[tauri::command]
fn update_restart(app: AppHandle) -> Result<(), String> {
    update::launch_pending()?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_release_page(url: String) -> Result<(), String> {
    if !url.starts_with(RELEASES_PAGE) || url.contains(['"', ' ', '&', '|', '^', '<', '>']) {
        return Err("not a Burrow release page".into());
    }
    open_url(&url)
}

/// Opens the third-party license notices (embedded at build time) in the default browser.
#[tauri::command]
fn open_licenses() -> Result<(), String> {
    const HTML: &str = include_str!(concat!(env!("OUT_DIR"), "/licenses.html"));
    let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("burrow");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("third-party-licenses.html");
    std::fs::write(&file, HTML).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    let r = crate::system::cmd("explorer").arg(&file).spawn();
    #[cfg(not(windows))]
    let r = crate::system::cmd("xdg-open").arg(&file).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

// ---------- dual-boot sharing
#[derive(Serialize)]
struct DualbootStatus {
    layout: Option<String>,
    saved_from: Option<String>,
    wallpaper: Option<String>,
}

#[tauri::command]
fn dualboot_status() -> Result<DualbootStatus, String> {
    let dest = backup_folder()?;
    let l = dualboot::read_layout(&dest);
    Ok(DualbootStatus {
        layout: l.as_ref().map(dualboot::summary),
        saved_from: l.map(|l| l.saved_from),
        wallpaper: dualboot::wallpaper_file(&dest).and_then(|p| p.file_name().map(|f| f.to_string_lossy().to_string())),
    })
}

/// what: "save-layout" | "apply-layout" | "save-wallpaper" | "apply-wallpaper"
#[tauri::command]
async fn dualboot_do(app: AppHandle, what: String) -> Result<(), String> {
    let dest = backup_folder()?;
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        let r = match what.as_str() {
            "save-layout" => dualboot::save_layout(&dest, &sys().name, &log).map(|_| ()),
            "apply-layout" => {
                let l = dualboot::read_layout(&dest).ok_or("no shared layout saved yet")?;
                log(format!("=== Applying the shared monitor layout: {}", dualboot::summary(&l)));
                dualboot::apply(&l, &log)
            }
            "save-wallpaper" => dualboot::save_wallpaper(&dest, &log).map(|_| ()),
            "apply-wallpaper" => dualboot::apply_wallpaper(&dest, &log),
            _ => Err("unknown action".into()),
        };
        if let Err(e) = &r {
            log(format!("! {e}"));
        }
        r
    }).await.map_err(|e| e.to_string())?
}

// ---------- quick tweaks
#[tauri::command]
async fn tweaks_list() -> Vec<tweaks::TweakInfo> {
    tauri::async_runtime::spawn_blocking(|| tweaks::for_this_pc(sys()).iter().map(tweaks::info).collect()).await.unwrap_or_default()
}

#[tauri::command]
async fn tweak_set(app: AppHandle, id: String, undo: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let t = tweaks::for_this_pc(sys()).into_iter().find(|t| t.id == id).ok_or("unknown tweak")?;
        let log = logger(&app);
        if undo { tweaks::undo(&t, &log) } else { tweaks::apply(&t, &log) }
    }).await.map_err(|e| e.to_string())?
}

// ---------- online backups (Proton Drive CLI, rclone)
#[derive(Serialize)]
struct CloudStatus {
    rclone: bool,
    providers: Vec<cloud::Provider>,
    destinations: Vec<cloud::Destination>,
    /// Google Drive sign-in: "none", "shared" (rclone's retired app: offer the switch) or "own"
    google: &'static str,
    /// this build has Burrow's own Google app built in (no client ID to paste)
    google_builtin: bool,
}

#[tauri::command]
fn cloud_status() -> CloudStatus {
    let have = cloud::rclone().is_some();
    let remotes = if have { cloud::remotes() } else { vec![] };
    // forget destinations whose rclone remote was removed outside Burrow (Proton Drive doesn't use rclone)
    let dests = load_settings().destinations.into_iter()
        .filter(|d| d.remote == cloud::proton::REMOTE || !have || remotes.contains(&d.remote)).collect();
    CloudStatus { rclone: have, providers: cloud::PROVIDERS.to_vec(), destinations: dests, google: cloud::google_state(),
        google_builtin: cloud::google_builtin() }
}

#[tauri::command]
async fn cloud_add(app: AppHandle, provider: String, passphrase: Option<String>, client_id: Option<String>,
                   client_secret: Option<String>) -> Result<cloud::Destination, String> {
    let p = cloud::PROVIDERS.iter().find(|p| p.id == provider).ok_or("unknown service")?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        if p.id == "proton" {
            return add_proton(&log);
        }
        if cloud::rclone().is_none() {
            return Err("install rclone first (button above)".into());
        }
        let base = format!("burrow-{}", p.id);
        if cloud::remotes().contains(&base) && !cloud::usable(&base) {
            log(format!("- the saved {} sign-in doesn't work (unfinished or expired) - signing in again", p.name));
            let _ = cloud::remove(&base);
        }
        if p.id == "gdrive" && (!cloud::remotes().contains(&base) || cloud::google_state() == "shared") {
            let own = client_id.as_deref().filter(|i| !i.trim().is_empty()).map(|i| (i, client_secret.as_deref().unwrap_or("")));
            if let Err(e) = cloud::google_signin(own, &log) {
                log(format!("! {e}"));
                return Err(e);
            }
            forget_google_uploads();
        }
        if !cloud::remotes().contains(&base) {
            log(format!("• Signing in to {} - a terminal window opens. {}", p.name, p.hint));
            let ok = apps::run_in_terminal(&cloud::signin_command(&p), &log) && cloud::remotes().contains(&base) && cloud::usable(&base);
            if !ok {
                let _ = cloud::remove(&base); // don't leave a half-made sign-in behind
                let msg = format!("{} wasn't set up (the sign-in didn't finish)", p.name);
                log(format!("! {msg}"));
                return Err(msg);
            }
        }
        let (remote, encrypted) = match passphrase.filter(|s| !s.is_empty()) {
            Some(pw) => (cloud::add_encryption(&base, &pw)?, true),
            None => (base, false),
        };
        let d = cloud::Destination { remote, provider: p.name.to_string(), encrypted, auto: true, uploaded: vec![] };
        let mut s = load_settings();
        s.destinations.retain(|x| x.remote != d.remote);
        s.destinations.push(d.clone());
        save_settings(&s)?;
        log(format!("+ {} added{} - new backups upload there automatically", p.name, if encrypted { " (encrypted)" } else { "" }));
        Ok(d)
    }).await.map_err(|e| e.to_string())?
}

/// Switch an existing Google Drive setup from rclone's retired shared app to Burrow's (or your own) Google app.
#[tauri::command]
async fn cloud_google_switch(app: AppHandle, client_id: Option<String>, client_secret: Option<String>) -> Result<(), String> {
    let busy = Busy::take()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let log = logger(&app);
        let own = client_id.as_deref().filter(|i| !i.trim().is_empty()).map(|i| (i, client_secret.as_deref().unwrap_or("")));
        cloud::google_signin(own, &log).inspect_err(|e| log(format!("! {e}")))?;
        forget_google_uploads();
        Ok(())
    }).await.map_err(|e| e.to_string())?
}

/// Proton Drive through Proton's official CLI: install it if needed, sign in through the browser if needed.
fn add_proton(log: &dyn Fn(String)) -> Result<cloud::Destination, String> {
    let fail = |msg: String| { log(format!("! {msg}")); Err(msg) };
    if cloud::proton::exe().is_none() {
        if let Err(e) = cloud::proton::install(log) {
            return fail(e);
        }
    }
    if cloud::proton::signed_in() {
        log("- already signed in to Proton Drive on this PC".into());
    } else {
        log("• Signing in to Proton Drive - a terminal window opens and your browser shows Proton's sign-in (2FA is handled by Proton). Burrow never sees your password.".into());
        let cmd = cloud::proton::signin_command().ok_or("the Proton Drive CLI isn't installed")?;
        if !apps::run_in_terminal(&cmd, log) || !cloud::proton::signed_in() {
            return fail("Proton Drive wasn't set up (the sign-in didn't finish)".into());
        }
    }
    // older Burrow versions used rclone for Proton Drive; that entry isn't needed any more
    if cloud::rclone().is_some() && cloud::remotes().iter().any(|r| r.starts_with("burrow-proton")) {
        let _ = cloud::remove("burrow-proton");
    }
    let d = cloud::Destination { remote: cloud::proton::REMOTE.into(), provider: "Proton Drive".into(), encrypted: true, auto: true, uploaded: vec![] };
    let mut s = load_settings();
    s.destinations.retain(|x| !x.remote.starts_with("burrow-proton"));
    s.destinations.push(d.clone());
    save_settings(&s)?;
    log("+ Proton Drive added (end-to-end encrypted by Proton) - new backups upload there automatically".into());
    Ok(d)
}

/// Only Burrow's own remotes ("burrow-<service>" / "burrow-<service>-encrypted") can be used from the page.
fn own_remote(remote: &str) -> Result<(), String> {
    let ok = remote.strip_prefix("burrow-").is_some_and(|r| {
        let r = r.strip_suffix("-encrypted").unwrap_or(r);
        !r.is_empty() && r.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    });
    if ok { Ok(()) } else { Err("unknown online backup".into()) }
}

#[tauri::command]
fn cloud_remove(remote: String) -> Result<(), String> {
    own_remote(&remote)?;
    // Proton Drive: only forget it here - signing out would also sign out other apps using Proton's CLI
    if remote != cloud::proton::REMOTE {
        cloud::remove(&remote)?;
    }
    let mut s = load_settings();
    s.destinations.retain(|d| d.remote != remote);
    save_settings(&s)
}

/// Live connection check for one online backup: connected or not, and to which account.
#[tauri::command]
async fn cloud_check(remote: String) -> Result<cloud::Account, String> {
    own_remote(&remote)?;
    tauri::async_runtime::spawn_blocking(move || cloud::check(&remote)).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn cloud_set_auto(remote: String, auto: bool) -> Result<(), String> {
    own_remote(&remote)?;
    let mut s = load_settings();
    s.destinations.iter_mut().filter(|d| d.remote == remote).for_each(|d| d.auto = auto);
    save_settings(&s)
}

#[tauri::command]
async fn cloud_transfer(app: AppHandle, remote: String, up: bool) -> Result<bool, String> {
    let busy = Busy::take()?;
    own_remote(&remote)?;
    let dest = backup_folder()?;
    let d = load_settings().destinations.into_iter().find(|d| d.remote == remote).ok_or("unknown destination")?;
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let log = logger(&app);
        // "Upload now" sends everything (files already there are skipped by the service)
        Ok(if up { cloud::upload(&dest, &d, &[], &log).map(|got| remember_uploads(vec![(d.remote.clone(), got)])).is_some() }
           else { cloud::download(&dest, &d, &log) })
    }).await.map_err(|e| e.to_string())?
}

// ---------- Syncthing
#[tauri::command]
fn syncthing_open() -> Result<(), String> {
    if !system::on_path("syncthing") {
        return Err("Syncthing isn't installed yet".into());
    }
    let running = std::net::TcpStream::connect_timeout(&"127.0.0.1:8384".parse().unwrap(), std::time::Duration::from_millis(300)).is_ok();
    if !running {
        let mut c = crate::system::cmd("syncthing");
        c.args(["serve", "--no-browser"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        c.spawn().map_err(|e| format!("couldn't start Syncthing: {e}"))?;
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    open_url("http://127.0.0.1:8384")
}

fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let r = crate::system::cmd("cmd").args(["/c", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let r = crate::system::cmd("xdg-open").arg(url).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    std::thread::spawn(update::clean_old);
    std::thread::spawn(|| clean_logs(&logs_dir(), 60));
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // stay inside the screen's usable area (above the taskbar or panel), centered
            use tauri::Manager;
            if let Some(w) = app.get_webview_window("main") {
                if let Ok(Some(m)) = w.current_monitor() {
                    let s = m.scale_factor();
                    let wa = m.work_area();
                    let (aw, ah) = (wa.size.width as f64 / s, wa.size.height as f64 / s);
                    let (ww, wh) = (1100f64.min(aw - 40.0).max(880.0), 700f64.min(ah - 50.0).max(560.0));
                    let _ = w.set_size(tauri::LogicalSize::new(ww, wh));
                    let x = wa.position.x as f64 / s + (aw - ww) / 2.0;
                    let y = wa.position.y as f64 / s + ((ah - wh) / 2.0).max(0.0);
                    let _ = w.set_position(tauri::LogicalPosition::new(x, y));
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            system_info, pick_folder, get_settings, set_backup_folder, backup_candidates, backup_create, backup_list, backup_test,
            restore_preview, restore, apps_scan, profile_save, profile_list, apps_install,
            games_scan, images_list, downloads_folder, image_lookup, image_download, image_cancel, image_open_page,
            open_folder, check_update, update_install, update_restart, open_release_page, open_licenses, tweaks_list, tweak_set, dualboot_status, dualboot_do, cloud_status, cloud_add, cloud_check, cloud_remove, cloud_set_auto, cloud_transfer, cloud_google_switch, syncthing_open
        ])
        .run(tauri::generate_context!())
        .expect("error while running Burrow");
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_logs_are_cleaned() {
        let d = std::env::temp_dir().join(format!("burrow-logs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["burrow-old.log", "other.txt"] {
            let f = std::fs::File::create(d.join(n)).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 86_400)).unwrap();
        }
        std::fs::write(d.join("burrow-new.log"), "x").unwrap();
        super::clean_logs(&d, 60);
        assert!(!d.join("burrow-old.log").exists());
        assert!(d.join("burrow-new.log").exists() && d.join("other.txt").exists(), "new logs and other files stay");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_one_job_holds_the_lock() {
        let d = std::env::temp_dir().join(format!("burrow-lock-{}", std::process::id()));
        let a = super::Busy::take_in(&d).expect("first take works");
        assert!(super::Busy::take_in(&d).is_err(), "a second job must wait");
        drop(a);
        drop(super::Busy::take_in(&d).expect("free again after the job ends"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_burrow_remotes_from_the_page() {
        for ok in ["burrow-gdrive", "burrow-gdrive-encrypted", "burrow-b2"] {
            assert!(super::own_remote(ok).is_ok(), "{ok}");
        }
        for bad in ["--config=/x", "gdrive", "burrow-", "burrow-G Drive", "burrow-x;rm", "burrow--encrypted"] {
            assert!(super::own_remote(bad).is_err(), "{bad}");
        }
    }
}
