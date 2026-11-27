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

fn load_settings() -> Settings {
    std::fs::read_to_string(settings_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn backup_folder() -> Result<PathBuf, String> {
    load_settings().backup_folder.map(PathBuf::from).filter(|p| p.is_dir())
        .ok_or_else(|| "Choose a backup folder first (Backups > Backup folder).".into())
}

/// Send a line to the log panel in the window, and to today's log file
/// (~/.local/share/burrow/logs or %LOCALAPPDATA%\burrow\logs).
fn logger(app: &AppHandle) -> impl Fn(String) + '_ {
    let dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("logs");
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
    let dest = backup_folder()?;
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        log(format!("=== Backing up {} app(s) ===", ids.len()));
        let found = GAMES.lock().map(|g| g.clone()).unwrap_or_default();
        let snap = backup::create(&dest, &ids, sys(), &found, &log)?;
        for d in load_settings().destinations.iter().filter(|d| d.auto) {
            cloud::upload(&dest, d, &log);
        }
        Ok(snap)
    }).await.map_err(|e| e.to_string())?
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
    let snap = snapshot_path(&path)?;
    tauri::async_runtime::spawn_blocking(move || {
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
static IMG_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    IMG_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        log("=== Downloading an OS image ===".into());
        let prog = |done: u64, total: u64, label: String| { let _ = app.emit("progress", (done, total, label)); };
        let r = images::download(&id, &dir, &log, &prog, &IMG_CANCEL);
        let _ = app.emit("progress", (1u64, 1u64, "hide".to_string()));
        if let Err(e) = &r {
            log(format!("! {e}"));
        }
        r
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn image_cancel() {
    IMG_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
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
    let r = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(&dir).env_remove("LD_LIBRARY_PATH").spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

// ---------- update check
const RELEASES_API: &str = "https://api.github.com/repos/pjb-tech/burrow/releases?per_page=10";
const RELEASES_PAGE: &str = "https://github.com/pjb-tech/burrow/releases/";

#[derive(Serialize)]
struct UpdateInfo {
    current: String,
    latest: String,
    newer: bool,
    url: String,
}

fn version_tuple(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

/// Asks GitHub for the newest Burrow release (pre-releases included). Only reports - never downloads.
#[tauri::command]
async fn check_update() -> Result<UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let current = env!("CARGO_PKG_VERSION").to_string();
        let mut resp = ureq::get(RELEASES_API).header("User-Agent", "Burrow update check")
            .header("Accept", "application/vnd.github+json").call().map_err(|e| match e {
                ureq::Error::StatusCode(404) => "couldn't see Burrow's releases - the repository is private until Burrow goes public".to_string(),
                e => format!("couldn't check for updates: {e}"),
            })?;
        let list: serde_json::Value = serde_json::from_str(&resp.body_mut().read_to_string().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        let best = list.as_array().into_iter().flatten()
            .filter(|r| r["draft"] != true)
            .filter_map(|r| Some((r["tag_name"].as_str()?.to_string(), r["html_url"].as_str()?.to_string())))
            .max_by_key(|(tag, _)| version_tuple(tag))
            .ok_or("no releases found")?;
        // only ever open Burrow's own release pages
        let url = if best.1.starts_with(RELEASES_PAGE) { best.1 } else { RELEASES_PAGE.to_string() };
        let newer = version_tuple(&best.0) > version_tuple(&current);
        Ok(UpdateInfo { current, latest: best.0.trim_start_matches('v').to_string(), newer, url })
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_release_page(url: String) -> Result<(), String> {
    if !url.starts_with(RELEASES_PAGE) || url.contains(['"', ' ', '&', '|', '^', '<', '>']) {
        return Err("not a Burrow release page".into());
    }
    open_url(&url)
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

// ---------- online backups (rclone)
#[derive(Serialize)]
struct CloudStatus {
    rclone: bool,
    providers: Vec<cloud::Provider>,
    destinations: Vec<cloud::Destination>,
}

#[tauri::command]
fn cloud_status() -> CloudStatus {
    let have = cloud::rclone().is_some();
    let remotes = if have { cloud::remotes() } else { vec![] };
    // forget destinations whose rclone remote was removed outside Burrow
    let dests = load_settings().destinations.into_iter().filter(|d| !have || remotes.contains(&d.remote)).collect();
    CloudStatus { rclone: have, providers: cloud::PROVIDERS.to_vec(), destinations: dests }
}

#[tauri::command]
async fn cloud_add(app: AppHandle, provider: String, passphrase: Option<String>) -> Result<cloud::Destination, String> {
    let p = cloud::PROVIDERS.iter().find(|p| p.id == provider).ok_or("unknown service")?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        let base = format!("burrow-{}", p.id);
        if cloud::remotes().contains(&base) && !cloud::usable(&base) {
            log(format!("- the saved {} sign-in doesn't work (unfinished or expired) - signing in again", p.name));
            let _ = cloud::remove(&base);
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
        let d = cloud::Destination { remote, provider: p.name.to_string(), encrypted, auto: true };
        let mut s = load_settings();
        s.destinations.retain(|x| x.remote != d.remote);
        s.destinations.push(d.clone());
        save_settings(&s)?;
        log(format!("+ {} added{} - new backups upload there automatically", p.name, if encrypted { " (encrypted)" } else { "" }));
        Ok(d)
    }).await.map_err(|e| e.to_string())?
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
    cloud::remove(&remote)?;
    let mut s = load_settings();
    s.destinations.retain(|d| d.remote != remote);
    save_settings(&s)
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
    own_remote(&remote)?;
    let dest = backup_folder()?;
    let d = load_settings().destinations.into_iter().find(|d| d.remote == remote).ok_or("unknown destination")?;
    tauri::async_runtime::spawn_blocking(move || {
        let log = logger(&app);
        Ok(if up { cloud::upload(&dest, &d, &log) } else { cloud::download(&dest, &d, &log) })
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
        let mut c = std::process::Command::new("syncthing");
        c.args(["serve", "--no-browser"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        c.spawn().map_err(|e| format!("couldn't start Syncthing: {e}"))?;
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    open_url("http://127.0.0.1:8384")
}

fn open_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let r = std::process::Command::new("cmd").args(["/c", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let r = std::process::Command::new("xdg-open").arg(url).env_remove("LD_LIBRARY_PATH").spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            system_info, pick_folder, get_settings, set_backup_folder, backup_candidates, backup_create, backup_list,
            restore_preview, restore, apps_scan, profile_save, profile_list, apps_install,
            games_scan, images_list, downloads_folder, image_lookup, image_download, image_cancel, image_open_page,
            open_folder, check_update, open_release_page, tweaks_list, tweak_set, dualboot_status, dualboot_do, cloud_status, cloud_add, cloud_remove, cloud_set_auto, cloud_transfer, syncthing_open
        ])
        .run(tauri::generate_context!())
        .expect("error while running Burrow");
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions_compare() {
        assert!(super::version_tuple("v0.3.10") > super::version_tuple("0.3.2"));
        assert!(super::version_tuple("v1.0.0") > super::version_tuple("0.9.9"));
        assert_eq!(super::version_tuple("v0.3.2"), super::version_tuple("0.3.2"));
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
