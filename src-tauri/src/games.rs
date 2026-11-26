//! Game saves, located with the Ludusavi manifest (https://github.com/mtkennerly/ludusavi-manifest, MIT),
//! which is compiled from PCGamingWiki data. The manifest is downloaded at runtime and cached for a week.
//! Covers native Windows/Linux save paths, Proton prefixes (Steam on Linux) and saves inside install folders.

use serde::Serialize;
use yaml_rust2::Yaml;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MANIFEST_URL: &str = "https://raw.githubusercontent.com/mtkennerly/ludusavi-manifest/master/data/manifest.yaml";

#[derive(Default)]
struct When {
    os: Option<String>,
    store: Option<String>,
}

#[derive(Default)]
struct FileRule {
    tags: Vec<String>,
    when: Vec<When>,
}

#[derive(Default)]
struct Steam {
    id: Option<u64>,
}

#[derive(Default)]
struct Game {
    files: HashMap<String, FileRule>,
    install_dir: Vec<String>,
    steam: Steam,
}

/// Read the manifest (a YAML map of game name -> files / installDir / steam).
fn parse_manifest(text: &str) -> Result<HashMap<String, Game>, String> {
    let docs = yaml_rust2::YamlLoader::load_from_str(text).map_err(|e| format!("couldn't read the game save database: {e}"))?;
    let Some(Yaml::Hash(games)) = docs.into_iter().next() else { return Err("the game save database is empty".into()) };
    let st = |y: &Yaml| y.as_str().map(String::from);
    let mut out = HashMap::new();
    for (name, g) in games {
        let Some(name) = name.as_str() else { continue };
        let mut game = Game::default();
        if let Yaml::Hash(files) = &g["files"] {
            for (path, rule) in files {
                let Some(path) = path.as_str() else { continue };
                let tags = rule["tags"].as_vec().map(|v| v.iter().filter_map(st).collect()).unwrap_or_default();
                let when = rule["when"].as_vec().map(|v| v.iter().map(|w| When { os: st(&w["os"]), store: st(&w["store"]) }).collect())
                    .unwrap_or_default();
                game.files.insert(path.to_string(), FileRule { tags, when });
            }
        }
        if let Yaml::Hash(dirs) = &g["installDir"] {
            game.install_dir = dirs.keys().filter_map(st).collect();
        }
        game.steam.id = g["steam"]["id"].as_i64().and_then(|i| u64::try_from(i).ok());
        out.insert(name.to_string(), game);
    }
    Ok(out)
}

#[derive(Serialize, Clone, Debug)]
pub struct GameFound {
    pub id: String,
    pub name: String,
    pub paths: Vec<String>,
    pub bytes: u64,
    /// "Proton" when the save is inside a Steam Proton prefix
    pub via: Option<String>,
}

fn cache_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("burrow")
}

/// Download the manifest if the cached copy is missing or older than 7 days.
pub fn update_manifest(log: &dyn Fn(String)) -> Result<PathBuf, String> {
    let path = cache_dir().join("ludusavi-manifest.yaml");
    let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok()
        .and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() < 7 * 86400);
    if fresh {
        return Ok(path);
    }
    log("• Downloading the game save database (Ludusavi manifest, ~18 MB)...".into());
    let mut resp = ureq::get(MANIFEST_URL).header("User-Agent", "Burrow (game save finder)").call()
        .map_err(|e| format!("couldn't download the game save database: {e}"))?;
    let body = resp.body_mut().with_config().limit(200 * 1024 * 1024).read_to_vec()
        .map_err(|e| format!("couldn't download the game save database: {e}"))?;
    std::fs::create_dir_all(cache_dir()).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &body).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    log("    + game save database updated".into());
    Ok(path)
}

/// Steam library folders on this PC (each has steamapps/common and steamapps/compatdata).
fn steam_libraries() -> Vec<PathBuf> {
    let home = dirs::home_dir().unwrap_or_default();
    let roots: Vec<PathBuf> = if cfg!(windows) {
        vec![PathBuf::from(r"C:\Program Files (x86)\Steam"), PathBuf::from(r"C:\Program Files\Steam")]
    } else {
        vec![home.join(".local/share/Steam"), home.join(".steam/steam"),
             home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam")]
    };
    let mut libs: Vec<PathBuf> = vec![];
    for r in roots.iter().filter(|r| r.join("steamapps").is_dir()) {
        libs.push(r.clone());
        if let Ok(vdf) = std::fs::read_to_string(r.join("steamapps/libraryfolders.vdf")) {
            for line in vdf.lines() {
                let l = line.trim();
                if let Some(rest) = l.strip_prefix("\"path\"") {
                    let p = rest.trim().trim_matches('"').replace("\\\\", "\\");
                    libs.push(PathBuf::from(p));
                }
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    libs.into_iter().filter(|l| l.join("steamapps").is_dir())
        .filter(|l| seen.insert(l.canonicalize().unwrap_or(l.clone()))).collect()
}

struct Ctx {
    os: &'static str,
    home: PathBuf,
    libs: Vec<PathBuf>,
}

/// Turn one manifest path into concrete glob patterns for this PC. `prefix` = a Proton prefix's
/// drive_c/users/steamuser folder when mapping a Windows path into Proton on Linux.
fn expand(raw: &str, game_dirs: &[PathBuf], steam_id: Option<u64>, prefix: Option<&Path>, cx: &Ctx) -> Vec<String> {
    let s = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let home = s(&cx.home);
    let mut base: Vec<String> = vec![raw.to_string()];
    let mut sub = |key: &str, vals: Vec<String>| {
        if !base.iter().any(|b| b.contains(key)) {
            return;
        }
        base = base.iter().flat_map(|b| {
            if b.contains(key) { vals.iter().map(|v| b.replace(key, v)).collect::<Vec<_>>() } else { vec![b.clone()] }
        }).collect();
    };
    if raw.contains("<base>") || raw.contains("<root>") || raw.contains("<game>") {
        let dirs: Vec<String> = game_dirs.iter().map(|d| s(d)).collect();
        sub("<base>", dirs.clone());
        if raw.contains("<root>") || raw.contains("<game>") {
            return vec![]; // only the <base> form is supported
        }
    }
    match prefix {
        Some(pfx) => {
            let p = s(pfx);
            sub("<winAppData>", vec![format!("{p}/AppData/Roaming")]);
            sub("<winLocalAppData>", vec![format!("{p}/AppData/Local")]);
            sub("<winLocalAppDataLow>", vec![format!("{p}/AppData/LocalLow")]);
            sub("<winDocuments>", vec![format!("{p}/Documents")]);
            sub("<home>", vec![p.clone()]);
            sub("<osUserName>", vec!["steamuser".into()]);
        }
        None if cx.os == "windows" => {
            let roaming = dirs::config_dir().map(|p| s(&p)).unwrap_or_default();
            let local = dirs::data_local_dir().map(|p| s(&p)).unwrap_or_default();
            let docs = dirs::document_dir().map(|p| s(&p)).unwrap_or_else(|| format!("{home}/Documents"));
            sub("<winAppData>", vec![roaming]);
            sub("<winLocalAppData>", vec![local.clone()]);
            sub("<winLocalAppDataLow>", vec![format!("{home}/AppData/LocalLow")]);
            sub("<winDocuments>", vec![docs]);
            sub("<home>", vec![home.clone()]);
            sub("<osUserName>", vec![std::env::var("USERNAME").unwrap_or_default()]);
        }
        None => {
            sub("<xdgData>", vec![dirs::data_dir().map(|p| s(&p)).unwrap_or_else(|| format!("{home}/.local/share"))]);
            sub("<xdgConfig>", vec![dirs::config_dir().map(|p| s(&p)).unwrap_or_else(|| format!("{home}/.config"))]);
            sub("<home>", vec![home.clone()]);
            sub("<osUserName>", vec![std::env::var("USER").unwrap_or_default()]);
        }
    }
    sub("<storeUserId>", vec!["*".into()]);
    if let Some(id) = steam_id {
        sub("<storeGameId>", vec![id.to_string()]);
    }
    base.into_iter().filter(|b| !b.contains('<')).collect()
}

/// Every existing file/folder matching the patterns (with ** support), capped to stay quick.
fn matches(patterns: &[String]) -> Vec<PathBuf> {
    let mut out = vec![];
    for p in patterns {
        // skip quickly when the fixed part of the path doesn't exist
        let fixed: String = p.split(['*', '?', '[']).next().unwrap_or("").to_string();
        let anchor = Path::new(&fixed);
        let check = if fixed.ends_with('/') { anchor.to_path_buf() } else { anchor.parent().map(Path::to_path_buf).unwrap_or_default() };
        if !check.exists() {
            continue;
        }
        let opts = glob::MatchOptions { case_sensitive: !cfg!(windows), require_literal_separator: true, require_literal_leading_dot: false };
        if let Ok(paths) = glob::glob_with(p, opts) {
            out.extend(paths.filter_map(Result::ok).take(2000));
        }
    }
    out.sort();
    out.dedup();
    // keep only top-most matches (drop paths inside another matched folder)
    let mut kept: Vec<PathBuf> = vec![];
    for p in out {
        if !kept.iter().any(|k| p.starts_with(k)) {
            kept.push(p);
        }
    }
    kept
}

/// Many save files in one game-specific folder -> back up the folder (also catches saves made later).
/// Never collapses into a broad folder (home, Documents, AppData...), so unrelated files stay out.
fn group_by_folder(paths: Vec<PathBuf>, cx: &Ctx, prefixes: &[PathBuf]) -> Vec<PathBuf> {
    let mut broad: Vec<PathBuf> = vec![cx.home.clone()];
    for base in std::iter::once(cx.home.clone()).chain(prefixes.iter().cloned()) {
        for sub in ["Documents", "AppData", "AppData/Roaming", "AppData/Local", "AppData/LocalLow", ".config",
                    ".local", ".local/share", "Saved Games", "My Documents"] {
            broad.push(base.join(sub));
        }
        broad.push(base);
    }
    broad.extend([dirs::config_dir(), dirs::data_local_dir(), dirs::data_dir(), dirs::document_dir()].into_iter().flatten());
    let mut by_parent: HashMap<PathBuf, usize> = HashMap::new();
    for p in paths.iter().filter(|p| p.is_file()) {
        if let Some(parent) = p.parent() {
            *by_parent.entry(parent.to_path_buf()).or_default() += 1;
        }
    }
    let folders: Vec<PathBuf> = by_parent.into_iter()
        .filter(|(dir, n)| *n >= 4 && !broad.iter().any(|b| b == dir) && !cx.libs.iter().any(|l| dir.starts_with(l.join("steamapps/common")) && dir.parent() == Some(&l.join("steamapps/common"))))
        .map(|(d, _)| d).collect();
    let mut out: Vec<PathBuf> = paths.into_iter().filter(|p| !folders.iter().any(|f| p.parent() == Some(f.as_path()))).collect();
    out.extend(folders);
    out.sort();
    out
}

/// Places that must never count as a game's save folder, whatever the downloaded manifest says
/// (keys, autostart, shell start-up files, program folders...).
fn sensitive(p: &Path, home: &Path) -> bool {
    let Ok(rel) = p.strip_prefix(home) else { return false };
    let rel = rel.to_string_lossy().replace('\\', "/").to_lowercase();
    if rel.is_empty() || rel == "documents" || rel == "appdata" || rel.starts_with("appdata/roaming/microsoft/windows/start menu") {
        return true;
    }
    const BAD: [&str; 16] = [".ssh", ".gnupg", ".config/autostart", ".config/systemd", ".config/environment.d", ".local/bin",
        ".local/share/applications", ".bashrc", ".bash_profile", ".profile", ".zshrc", ".zprofile", ".zshenv", ".config/fish",
        ".config/burrow", ".xinitrc"];
    BAD.iter().any(|b| rel == *b || rel.starts_with(&format!("{b}/")))
}

fn size_of(paths: &[PathBuf]) -> u64 {
    paths.iter().map(|p| {
        if p.is_file() {
            p.metadata().map(|m| m.len()).unwrap_or(0)
        } else {
            walkdir::WalkDir::new(p).into_iter().filter_map(Result::ok).filter_map(|e| e.metadata().ok())
                .filter(|m| m.is_file()).map(|m| m.len()).sum()
        }
    }).sum()
}

/// Find the save games on this PC.
pub fn scan(os: &str, log: &dyn Fn(String)) -> Result<Vec<GameFound>, String> {
    let path = update_manifest(log)?;
    log("• Looking for game saves...".into());
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let manifest = parse_manifest(&text)?;
    let cx = Ctx { os: if os == "windows" { "windows" } else { "linux" }, home: dirs::home_dir().unwrap_or_default(), libs: steam_libraries() };
    let common: Vec<PathBuf> = cx.libs.iter().map(|l| l.join("steamapps/common")).collect();
    let mut found = vec![];
    for (name, g) in &manifest {
        if g.files.is_empty() {
            continue;
        }
        let game_dirs: Vec<PathBuf> = g.install_dir.iter().flat_map(|d| common.iter().map(move |c| c.join(d)))
            .filter(|d| d.is_dir()).collect();
        // Proton prefixes for this game (Linux + Steam)
        let prefixes: Vec<PathBuf> = match (cx.os, g.steam.id) {
            ("linux", Some(id)) => cx.libs.iter()
                .map(|l| l.join(format!("steamapps/compatdata/{id}/pfx/drive_c/users/steamuser"))).filter(|p| p.is_dir()).collect(),
            _ => vec![],
        };
        let mut paths = vec![];
        let mut proton = false;
        for (raw, rule) in &g.files {
            if !rule.tags.is_empty() && !rule.tags.iter().any(|t| t == "save") {
                continue; // saves only (configs and logs are left out)
            }
            let oses: Vec<&str> = rule.when.iter().filter_map(|w| w.os.as_deref()).collect();
            let stores_ok = rule.when.iter().all(|w| w.store.as_deref().is_none_or(|s| s == "steam" || cx.os == "windows"));
            if !stores_ok && !rule.when.is_empty() {
                continue;
            }
            if oses.is_empty() || oses.contains(&cx.os) {
                paths.extend(matches(&expand(raw, &game_dirs, g.steam.id, None, &cx)));
            }
            if cx.os == "linux" && (oses.is_empty() || oses.contains(&"windows")) {
                for pfx in &prefixes {
                    let m = matches(&expand(raw, &game_dirs, g.steam.id, Some(pfx), &cx));
                    proton |= !m.is_empty();
                    paths.extend(m);
                }
            }
        }
        paths.sort();
        paths.dedup();
        paths.retain(|p| !sensitive(p, &cx.home));
        let paths = group_by_folder(paths, &cx, &prefixes);
        if paths.is_empty() {
            continue;
        }
        let bytes = size_of(&paths);
        found.push(GameFound {
            id: format!("game:{name}"), name: name.clone(), bytes, via: proton.then(|| "Proton".to_string()),
            paths: paths.iter().map(|p| p.to_string_lossy().to_string()).collect(),
        });
    }
    found.sort_by_key(|g| g.name.to_lowercase());
    log(format!("    + found saves for {} game(s)", found.len()));
    Ok(found)
}

/// Store a found path as a template ("{home}/..." when it's under the home folder), so a restore on a PC
/// with a different home folder still lands in the right place.
pub fn to_template(path: &str) -> String {
    let home = dirs::home_dir().map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    match path.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("{{home}}{rest}"),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// Live scan of this PC (downloads the manifest). Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_scan() {
        let os = if cfg!(windows) { "windows" } else { "linux" };
        let t = std::time::Instant::now();
        let found = super::scan(os, &|l| println!("{l}")).unwrap();
        println!("scan took {:.1}s", t.elapsed().as_secs_f32());
        for g in &found {
            println!("{:45} {:>10} {:8} {}", g.name, crate::backup::human(g.bytes), g.via.clone().unwrap_or_default(),
                g.paths.first().map(String::as_str).unwrap_or(""));
        }
    }
}

#[cfg(test)]
mod roundtrip {
    /// Back up the found saves into a temp folder and preview a restore (no files on the PC are changed).
    /// Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn backup_and_preview() {
        let sys = crate::system::detect();
        let found = super::scan(&sys.os, &|_| {}).unwrap();
        let dest = std::env::temp_dir().join(format!("burrow-test-{}", std::process::id()));
        std::fs::create_dir_all(&dest).unwrap();
        let ids: Vec<String> = found.iter().map(|g| g.id.clone()).collect();
        let snap = crate::backup::create(&dest, &ids, &sys, &found, &|l| println!("{l}")).unwrap();
        let pv = crate::backup::preview(std::path::Path::new(&snap.path), &ids, &sys.os, &found).unwrap();
        for p in &pv {
            println!("PREVIEW {:40} same={} changed={} new={} damaged={}", p.name, p.same, p.changed, p.new, p.damaged);
            assert_eq!(p.changed + p.new + p.damaged, 0, "a fresh backup should match the PC exactly");
        }
        std::fs::remove_dir_all(&dest).unwrap();
    }
}

#[cfg(test)]
mod guard_tests {
    use std::path::Path;
    #[test]
    fn sensitive_locations_are_never_saves() {
        let home = Path::new("/home/u");
        for bad in ["/home/u", "/home/u/.ssh", "/home/u/.ssh/id_ed25519", "/home/u/.config/autostart/x.desktop", "/home/u/.bashrc",
                    "/home/u/.local/bin", "/home/u/Documents", "/home/u/.config/systemd/user/x.service",
                    "/home/u/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/x.lnk"] {
            assert!(super::sensitive(Path::new(bad), home), "{bad} should be refused");
        }
        for ok in ["/home/u/Documents/The Witcher 3/gamesaves", "/home/u/.local/share/Steam/steamapps/compatdata/1/pfx",
                   "/home/u/.config/unity3d/Studio/Game", "/home/u/.bashrc_saves"] {
            assert!(!super::sensitive(Path::new(ok), home), "{ok} should be allowed");
        }
    }
}
