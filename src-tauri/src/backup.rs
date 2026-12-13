//! Backups: dated snapshots of app settings, each file recorded with its SHA-256.
//!
//! Layout inside the chosen backup folder:
//!   Burrow/<host> (<os>)/<YYYY-MM-DD_HH-MM-SS>/manifest.json
//!   Burrow/<host> (<os>)/<YYYY-MM-DD_HH-MM-SS>/<app id>/<entry #>/<files...>
//!   Burrow/<host> (<os>)/safety/<time>/...   what a restore replaced

use crate::catalog;
use crate::games::GameFound;

/// Something Burrow can back up: a catalog app or a game found by the game-save scan.
pub struct Item {
    pub id: String,
    pub name: String,
    templates: Vec<String>,
    excludes: Vec<String>,
}

impl Item {
    fn backup_templates(&self, _os: &str) -> Vec<String> {
        self.templates.clone()
    }
    fn excludes(&self) -> Vec<String> {
        self.excludes.clone()
    }
}

/// Look up an item to back up: "game:<name>" ids come from the latest game scan, the rest from the catalog.
fn resolve(id: &str, os: &str, games: &[GameFound]) -> Option<Item> {
    if id.starts_with("game:") {
        let g = games.iter().find(|g| g.id == id)?;
        return Some(Item { id: g.id.clone(), name: g.name.clone(),
            templates: g.paths.iter().map(|p| crate::games::to_template(p)).collect(), excludes: vec![] });
    }
    let a = catalog::find(id)?;
    Some(Item { id: a.id.clone(), name: a.name.clone(), templates: a.backup_templates(os), excludes: a.excludes() })
}

/// For preview/restore: the name to show (the paths come from the snapshot's own manifest).
fn label(id: &str) -> Option<Item> {
    match id.strip_prefix("game:") {
        Some(name) => Some(Item { id: id.to_string(), name: name.to_string(), templates: vec![], excludes: vec![] }),
        None => catalog::find(id).map(|a| Item { id: a.id, name: a.name, templates: vec![], excludes: vec![] }),
    }
}
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct EntryRecord {
    /// The catalog template this entry came from, e.g. "{config}/obs-studio"
    pub template: String,
    /// "file" or "dir"
    pub kind: String,
    /// relative path (as stored, "/"-separated, "." for a single file) -> sha256
    pub files: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Manifest {
    pub burrow_manifest: u32,
    pub host: String,
    pub os: String,
    pub system: String,
    pub created: String,
    pub apps: BTreeMap<String, Vec<EntryRecord>>,
    /// files that couldn't be copied (full drive, locked file...). History cleanup never counts such a snapshot
    /// as a good one.
    #[serde(default)]
    pub failed: usize,
    /// the home folder at backup time, so a restore under another user name can fix paths inside settings files
    #[serde(default)]
    pub home: String,
}

/// The old home folder and this PC's, when they differ.
fn home_swap(m: &Manifest) -> Option<(String, String)> {
    let now = dirs::home_dir()?.to_string_lossy().into_owned();
    // the backup folder isn't trusted: only a real home-like folder (absolute, at least two levels deep, like
    // /home/name or C:\Users\Name), or a backup saying "/" would rewrite every path in every file
    let p = Path::new(&m.home);
    let deep = p.is_absolute() && p.components().filter(|c| matches!(c, Component::Normal(_))).count() >= 2;
    let sane = deep && m.home.len() < 260 && !m.home.chars().any(char::is_control);
    (sane && m.home != now).then(|| (m.home.clone(), now))
}

/// A settings file's contents with the old home folder swapped for this PC's (also written with / or as escaped
/// \\ in JSON). None when nothing changes: binary, big, or the old home isn't in it.
fn swapped(stored: &Path, swap: Option<&(String, String)>) -> Option<Vec<u8>> {
    let (old, new) = swap?;
    if fs::metadata(stored).ok()?.len() > 4 << 20 {
        return None;
    }
    let text = String::from_utf8(fs::read(stored).ok()?).ok()?;
    if text.contains('\0') {
        return None;
    }
    let mut out = text.clone();
    let forms = |p: &str| [p.to_string(), p.replace('\\', "/"), p.replace('\\', "\\\\")];
    for (o, n) in forms(old).iter().zip(forms(new).iter()) {
        // only whole folder names: /home/al must not touch /home/alex
        let re = regex_lite::Regex::new(&format!("{}([/\\\\\"'\\s]|$)", regex_lite::escape(o))).ok()?;
        out = re.replace_all(&out, |c: &regex_lite::Captures| format!("{n}{}", &c[1])).into_owned();
    }
    (out != text).then(|| out.into_bytes())
}

/// SHA-256 of what a restore would write: the stored file, or its home-fixed version.
fn wanted_sha(want: &str, fixed: &Option<Vec<u8>>) -> String {
    match fixed {
        Some(b) => hex::encode(Sha256::digest(b)),
        None => want.to_string(),
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct SnapshotInfo {
    pub path: String,
    pub created: String,
    pub host: String,
    pub os: String,
    pub system: String,
    pub apps: Vec<String>,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct BackupCandidate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub found: bool,
    pub paths: Vec<String>,
    pub note: Option<String>,
}

// NTFS/exFAT can't hold some characters Linux allows; store them as %XX and turn them back on restore.
const BAD: &str = "<>:\"\\|?*%";

fn enc(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| if BAD.contains(c) || (c as u32) < 32 { format!("%{:02X}", c as u32) } else { c.to_string() })
        .collect();
    if out.ends_with('.') || out.ends_with(' ') {
        let last = out.pop().unwrap();
        out.push_str(&format!("%{:02X}", last as u32));
    }
    out
}

fn dec(name: &str) -> String {
    // Only undo what enc() does - never produce '/' or '\' (path tricks) from a stored name.
    let mut out = String::new();
    let mut rest = name;
    while let Some(c) = rest.chars().next() {
        if c == '%' && rest.len() >= 3 && rest.is_char_boundary(3) {
            if let Ok(v) = u8::from_str_radix(&rest[1..3], 16) {
                let d = v as char;
                if (BAD.contains(d) || v < 32 || d == '.' || d == ' ') && d != '/' && d != '\\' {
                    out.push(d);
                    rest = &rest[3..];
                    continue;
                }
            }
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if out == "." || out == ".." { name.to_string() } else { out }
}

/// A relative path from a manifest must stay inside its folder.
fn safe_rel(rel: &str) -> bool {
    if rel == "." {
        return true;
    }
    let p = Path::new(rel);
    !rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

fn sha256_file(p: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn excluded(rel: &Path, excludes: &[String]) -> bool {
    rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy();
        excludes.iter().any(|e| {
            if let Some(prefix) = e.strip_suffix('*') { s.starts_with(prefix) } else { s == e.as_str() }
        })
    }) || excludes.iter().any(|e| e.contains('/') && rel.to_string_lossy().replace('\\', "/").starts_with(e.as_str()))
}

fn host_dir(dest: &Path, sys: &crate::system::SystemInfo) -> PathBuf {
    dest.join("Burrow").join(enc(&format!("{} ({})", sys.hostname, sys.os)))
}

pub fn candidates(os: &str) -> Vec<BackupCandidate> {
    catalog::apps()
        .into_iter()
        .filter(|a| !a.backup_templates(os).is_empty())
        .map(|a| {
            let paths: Vec<String> = a.backup_templates(os).iter()
                .filter_map(|t| catalog::expand(t)).map(|p| p.to_string_lossy().to_string()).collect();
            let found = paths.iter().any(|p| Path::new(p).exists());
            BackupCandidate { id: a.id.clone(), name: a.name.clone(), category: a.category.clone(), found, paths, note: a.note.clone() }
        })
        .collect()
}

/// Make a snapshot of the given apps. `log` gets one line per step.
pub fn create(dest: &Path, ids: &[String], sys: &crate::system::SystemInfo, games: &[GameFound], log: &dyn Fn(String))
    -> Result<SnapshotInfo, String> {
    let created = crate::now("%Y-%m-%d_%H-%M-%S");
    let snap = host_dir(dest, sys).join(&created);
    fs::create_dir_all(&snap).map_err(|e| format!("can't create {}: {e}", snap.display()))?;
    let r = fill(&snap, created, ids, sys, games, log);
    if r.is_err() {
        let _ = fs::remove_dir_all(&snap); // no half-written snapshot left behind
    }
    r
}

fn fill(snap: &Path, created: String, ids: &[String], sys: &crate::system::SystemInfo, games: &[GameFound],
        log: &dyn Fn(String)) -> Result<SnapshotInfo, String> {
    let mut manifest = Manifest {
        burrow_manifest: 1, host: sys.hostname.clone(), os: sys.os.clone(), system: sys.name.clone(),
        created: created.clone(), apps: BTreeMap::new(), failed: 0,
        home: dirs::home_dir().map(|h| h.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    let (mut files, mut bytes) = (0usize, 0u64);
    for id in ids {
        let Some(app) = resolve(id, &sys.os, games) else { continue };
        log(format!("• {}", app.name));
        let mut records = vec![];
        for (i, tmpl) in app.backup_templates(&sys.os).iter().enumerate() {
            let Some(src) = catalog::expand(tmpl) else { continue };
            if !src.exists() {
                log(format!("    - {}: not on this PC", src.display()));
                continue;
            }
            let out = snap.join(enc(&app.id)).join(i.to_string());
            let mut rec = EntryRecord { template: tmpl.clone(), kind: if src.is_file() { "file" } else { "dir" }.into(), files: BTreeMap::new() };
            if src.is_file() {
                fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                let target = out.join(enc(&src.file_name().unwrap_or_default().to_string_lossy()));
                manifest.failed += copy_file(&src, &target, &mut rec, ".", &mut files, &mut bytes, log);
            } else {
                for entry in walkdir::WalkDir::new(&src).follow_links(false).into_iter().filter_map(Result::ok) {
                    if crate::cancelled() {
                        return Err("Stopped - this backup wasn't saved. Your older snapshots are kept.".into());
                    }
                    if !entry.file_type().is_file() {
                        continue;
                    }
                    let rel = entry.path().strip_prefix(&src).unwrap_or(entry.path());
                    if excluded(rel, &app.excludes()) {
                        continue;
                    }
                    let stored: Vec<String> = rel.components().map(|c| enc(&c.as_os_str().to_string_lossy())).collect();
                    let target = out.join(stored.join("/"));
                    if let Some(parent) = target.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    manifest.failed += copy_file(entry.path(), &target, &mut rec, &stored.join("/"), &mut files, &mut bytes, log);
                }
            }
            log(format!("    + {} ({} file(s))", src.display(), rec.files.len()));
            records.push(rec);
        }
        if !records.is_empty() {
            manifest.apps.insert(app.id.clone(), records);
        }
    }
    if manifest.apps.is_empty() {
        return Err("nothing to back up - none of the selected apps have settings on this PC".into());
    }
    fs::write(snap.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap())
        .map_err(|e| format!("can't write manifest: {e}"))?;
    log(format!("Saved snapshot {created}: {files} file(s), {}", human(bytes)));
    if manifest.failed > 0 {
        log(format!("! {} file(s) couldn't be copied, so this snapshot is incomplete. Your older snapshots are kept.", manifest.failed));
    }
    Ok(SnapshotInfo { path: snap.to_string_lossy().into(), created, host: manifest.host, os: manifest.os,
        system: manifest.system, apps: manifest.apps.keys().cloned().collect(), files, bytes })
}

fn copy_file(src: &Path, target: &Path, rec: &mut EntryRecord, rel: &str, files: &mut usize, bytes: &mut u64,
             log: &dyn Fn(String)) -> usize {
    match fs::copy(src, target).and_then(|n| Ok((n, sha256_file(target)?))) {
        Ok((n, h)) => {
            rec.files.insert(rel.to_string(), h);
            *files += 1;
            *bytes += n;
            0
        }
        Err(e) => {
            log(format!("    ! couldn't copy {}: {e}", src.display()));
            1
        }
    }
}

/// Which snapshots to keep (`created` stamps newest first): the newest `keep`, and besides those the newest of each
/// of the last 7 days, 4 weeks and 6 months that have one, so backing up often doesn't push out last week's.
fn to_keep(stamps: &[&str], keep: usize) -> std::collections::HashSet<String> {
    let mut out: std::collections::HashSet<String> = stamps.iter().take(keep).map(|s| s.to_string()).collect();
    let dated: Vec<(&str, jiff::civil::Date)> = stamps.iter()
        .filter_map(|s| Some((*s, jiff::civil::Date::strptime("%Y-%m-%d", s.get(..10)?).ok()?))).collect();
    type Key = fn(&jiff::civil::Date) -> (i16, i16);
    let keys: [(usize, Key); 3] = [
        (7, |d| (d.year(), d.day_of_year())),
        (4, |d| (d.iso_week_date().year(), d.iso_week_date().week() as i16)),
        (6, |d| (d.year(), d.month() as i16)),
    ];
    for (n, key) in keys {
        let mut seen = std::collections::HashSet::new();
        for (s, d) in &dated {
            if seen.len() < n && seen.insert(key(d)) {
                out.insert(s.to_string());
            }
        }
    }
    // a name that isn't a date isn't ours to delete
    out.extend(stamps.iter().filter(|s| !dated.iter().any(|(d, _)| d == *s)).map(|s| s.to_string()));
    out
}

/// Delete this PC's old snapshots. Worked out per app, so a snapshot goes only when none of its apps still needs it
/// (an app you back up rarely keeps its copies). Incomplete snapshots never count as a good copy, and one stays until
/// every app in it has a newer complete one.
pub fn prune(dest: &Path, sys: &crate::system::SystemInfo, log: &dyn Fn(String)) {
    let dir = host_dir(dest, sys);
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let mut snaps: Vec<(String, PathBuf, Manifest)> = rd.filter_map(Result::ok)
        .filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), e.path(), read_manifest(&e.path()).ok()?)))
        .collect();
    snaps.sort_by(|a, b| b.0.cmp(&a.0));
    let mut stay = std::collections::HashSet::new();
    let ids: std::collections::BTreeSet<&String> = snaps.iter().flat_map(|s| s.2.apps.keys()).collect();
    for id in ids {
        let with: Vec<&(String, PathBuf, Manifest)> = snaps.iter().filter(|s| s.2.apps.contains_key(id)).collect();
        let good: Vec<&str> = with.iter().filter(|s| s.2.failed == 0).map(|s| s.0.as_str()).collect();
        stay.extend(to_keep(&good, 5));
        // incomplete ones newer than this app's newest complete copy
        stay.extend(with.iter().filter(|s| s.2.failed > 0 && good.first().is_none_or(|g| s.0.as_str() > *g)).map(|s| s.0.clone()));
    }
    for (name, path, _) in snaps.iter().filter(|s| !stay.contains(&s.0)) {
        match fs::remove_dir_all(path) {
            Ok(()) => log(format!("- removed the old snapshot {name} (newer ones are kept)")),
            Err(e) => log(format!("! couldn't remove the old snapshot {name}: {e}")),
        }
    }
}

pub fn human(n: u64) -> String {
    let f = n as f64;
    if f < 1024.0 { format!("{n} B") } else if f < 1048576.0 { format!("{:.1} KB", f / 1024.0) }
    else if f < 1073741824.0 { format!("{:.1} MB", f / 1048576.0) } else { format!("{:.2} GB", f / 1073741824.0) }
}

pub fn list(dest: &Path, sys: &crate::system::SystemInfo) -> Vec<SnapshotInfo> {
    let mut out = vec![];
    let root = dest.join("Burrow");
    let Ok(hosts) = fs::read_dir(&root) else { return out };
    for h in hosts.filter_map(Result::ok) {
        let Ok(snaps) = fs::read_dir(h.path()) else { continue };
        for s in snaps.filter_map(Result::ok) {
            let Ok(text) = fs::read_to_string(s.path().join("manifest.json")) else { continue };
            let Ok(m) = serde_json::from_str::<Manifest>(&text) else { continue };
            if m.os != sys.os {
                continue; // settings paths differ between OSes; same-OS snapshots only for now
            }
            let files = m.apps.values().flatten().map(|r| r.files.len()).sum();
            let bytes = walkdir::WalkDir::new(s.path()).into_iter().filter_map(Result::ok)
                .filter_map(|e| e.metadata().ok()).filter(|m| m.is_file()).map(|m| m.len()).sum();
            out.push(SnapshotInfo { path: s.path().to_string_lossy().into(), created: m.created, host: m.host,
                os: m.os, system: m.system, apps: m.apps.keys().cloned().collect(), files, bytes });
        }
    }
    out.sort_by(|a, b| b.created.cmp(&a.created));
    out
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct AppPreview {
    pub id: String,
    pub name: String,
    pub new: usize,
    pub changed: usize,
    pub same: usize,
    pub damaged: usize,
    /// entries whose destination isn't a location Burrow knows for this item - never restored
    pub blocked: usize,
    pub targets: Vec<String>,
    /// programs of this app that are open now - it must be closed before its settings can be restored
    pub running: Vec<String>,
}

fn running(id: &str) -> Vec<String> {
    catalog::find(id).map(|a| crate::system::running_programs(&a.close)).unwrap_or_default()
}

fn read_manifest(snap: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(snap.join("manifest.json")).map_err(|e| format!("no manifest: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("bad manifest: {e}"))
}

/// Where a snapshot entry may be restored to. The destination in a snapshot's manifest is NOT trusted
/// (backup folders can be on shared drives, synced folders or cloud downloads): it must be one of the
/// locations Burrow itself knows for that item on this OS - the catalog's paths, or the save folders the
/// current game scan found.
pub fn allowed_templates(id: &str, os: &str, games: &[GameFound]) -> Vec<String> {
    resolve(id, os, games).map(|it| it.templates).unwrap_or_default()
}

/// The stored file for a manifest entry + where it goes on this PC. None = unsafe or not allowed.
fn locate(snap: &Path, app: &Item, idx: usize, rec: &EntryRecord, rel: &str, allowed: &[String]) -> Option<(PathBuf, PathBuf)> {
    if !safe_rel(rel) || !allowed.contains(&rec.template) {
        return None;
    }
    let dst_root = catalog::expand(&rec.template)?;
    let stored_root = snap.join(enc(&app.id)).join(idx.to_string());
    let (stored, dst) = if rec.kind == "file" {
        let name = dst_root.file_name()?.to_string_lossy().to_string();
        (stored_root.join(enc(&name)), dst_root)
    } else {
        let decoded: PathBuf = rel.split('/').map(dec).collect();
        (stored_root.join(rel), dst_root.join(decoded))
    };
    // never follow a symlink planted in the backup folder (it could pull in any file on this PC)
    if fs::symlink_metadata(&stored).map(|m| !m.file_type().is_file()).unwrap_or(false) {
        return None;
    }
    Some((stored, dst))
}

/// Check every file in every snapshot listed: still there, readable, and its SHA-256 unchanged since the backup.
/// Returns the problems found (empty = all good); `log` gets one line per snapshot.
pub fn verify(snaps: &[PathBuf], log: &dyn Fn(String)) -> Vec<String> {
    let mut bad = vec![];
    for snap in snaps {
        let name = snap.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let m = match read_manifest(snap) {
            Ok(m) => m,
            Err(e) => { bad.push(format!("{name}: {e}")); continue }
        };
        let (mut ok, before) = (0usize, bad.len());
        for (id, recs) in &m.apps {
            for (idx, rec) in recs.iter().enumerate() {
                let root = snap.join(enc(id)).join(idx.to_string());
                for (rel, want) in &rec.files {
                    let stored = if rec.kind == "file" {
                        let file = rec.template.rsplit(['/', '\\']).next().unwrap_or_default();
                        root.join(enc(file))
                    } else if safe_rel(rel) {
                        root.join(rel)
                    } else {
                        bad.push(format!("{name}: {id}: unsafe path {rel}"));
                        continue;
                    };
                    match sha256_file(&stored) {
                        Ok(h) if &h == want => ok += 1,
                        Ok(_) => bad.push(format!("{name}: {} was changed after the backup", stored.display())),
                        Err(e) => bad.push(format!("{name}: {} can't be read ({e})", stored.display())),
                    }
                }
            }
        }
        let n = bad.len() - before;
        log(if n == 0 { format!("+ {name}: all {ok} file(s) OK") } else { format!("! {name}: {n} problem(s), {ok} file(s) OK") });
    }
    bad
}

pub fn preview(snap: &Path, ids: &[String], os: &str, games: &[GameFound]) -> Result<Vec<AppPreview>, String> {
    let m = read_manifest(snap)?;
    let swap = home_swap(&m);
    let mut out = vec![];
    for (id, recs) in &m.apps {
        if !ids.contains(id) {
            continue;
        }
        let Some(app) = label(id) else { continue };
        let mut p = AppPreview { id: id.clone(), name: app.name.clone(), running: running(id), ..Default::default() };
        let allowed = allowed_templates(id, os, games);
        for (idx, rec) in recs.iter().enumerate() {
            if !allowed.contains(&rec.template) {
                p.blocked += rec.files.len();
                continue;
            }
            if let Some(t) = catalog::expand(&rec.template) {
                p.targets.push(t.to_string_lossy().into());
            }
            for (rel, want) in &rec.files {
                let Some((stored, dst)) = locate(snap, &app, idx, rec, rel, &allowed) else { p.damaged += 1; continue };
                match sha256_file(&stored) {
                    Ok(h) if &h == want => {}
                    _ => { p.damaged += 1; continue }
                }
                let goal = wanted_sha(want, &swapped(&stored, swap.as_ref()));
                match sha256_file(&dst) {
                    Ok(h) if h == goal => p.same += 1,
                    Ok(_) => p.changed += 1,
                    Err(_) => p.new += 1,
                }
            }
        }
        out.push(p);
    }
    Ok(out)
}

/// Restore apps from a snapshot. What's on the PC now is copied to safety/ first; damaged files are skipped.
pub fn restore(snap: &Path, ids: &[String], os: &str, games: &[GameFound], log: &dyn Fn(String)) -> Result<usize, String> {
    let m = read_manifest(snap)?;
    let swap = home_swap(&m);
    if let Some((old, new)) = &swap {
        log(format!("• This backup was made in {old}: paths to it inside settings files become {new}"));
    }
    let safety = snap.parent().ok_or("bad snapshot path")?.join("safety")
        .join(crate::now("%Y-%m-%d_%H-%M-%S"));
    let mut restored = 0;
    for (id, recs) in &m.apps {
        if !ids.contains(id) {
            continue;
        }
        let Some(app) = label(id) else { continue };
        log(format!("• {}", app.name));
        let open = running(id);
        if !open.is_empty() {
            log(format!("    ! skipped: {} is open ({}). Close it and restore again, or it would write its old settings back when it quits.",
                app.name, open.join(", ")));
            continue;
        }
        let allowed = allowed_templates(id, os, games);
        for (idx, rec) in recs.iter().enumerate() {
            if !allowed.contains(&rec.template) {
                log(format!("    ! blocked: this backup wants to write to {}, which isn't a location Burrow knows for {} - skipped{}",
                    rec.template, app.name, if id.starts_with("game:") { " (for games: launch the game once first, then restore)" } else { "" }));
                continue;
            }
            for (rel, want) in &rec.files {
                if crate::cancelled() {
                    log(format!("! Stopped after {restored} file(s). Replaced files were saved to {}", safety.display()));
                    return Ok(restored);
                }
                let Some((stored, dst)) = locate(snap, &app, idx, rec, rel, &allowed) else {
                    log(format!("    ! unsafe path in the backup, skipped: {rel}"));
                    continue;
                };
                if sha256_file(&stored).ok().as_deref() != Some(want.as_str()) {
                    log(format!("    ! {} is damaged or was changed after the backup - skipped", dst.display()));
                    continue;
                }
                let fixed = swapped(&stored, swap.as_ref());
                if sha256_file(&dst).ok() == Some(wanted_sha(want, &fixed)) {
                    continue; // already the same
                }
                if dst.exists() {
                    let keep = safety.join(enc(&app.id)).join(idx.to_string()).join(if rec.kind == "file" { "file".to_string() } else { rel.clone() });
                    if let Some(parent) = keep.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::copy(&dst, &keep);
                }
                if let Some(parent) = dst.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let put = match &fixed {
                    Some(b) => fs::write(&dst, b),
                    None => fs::copy(&stored, &dst).map(|_| ()),
                };
                match put {
                    Ok(()) => restored += 1,
                    Err(e) => log(format!("    ! {}: {e}", dst.display())),
                }
            }
        }
        log("    + done".to_string());
    }
    log(format!("Restored {restored} file(s). Replaced files were saved to {}", safety.display()));
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_home_folders_in_a_backup_are_ignored() {
        let m = |home: &str| Manifest { burrow_manifest: 1, host: "x".into(), os: "linux".into(), system: "x".into(),
            created: "x".into(), apps: BTreeMap::new(), failed: 0, home: home.into() };
        for bad in ["", "/", "/home", "relative/path", "/home/a\nb"] {
            assert!(home_swap(&m(bad)).is_none(), "{bad:?}");
        }
        #[cfg(unix)]
        assert!(home_swap(&m("/home/someone-else")).is_some());
    }

    #[test]
    fn restore_swaps_the_old_home_folder() {
        let f = std::env::temp_dir().join(format!("burrow-swap-{}.json", std::process::id()));
        let swap = |old: &str, new: &str| Some((old.to_string(), new.to_string()));
        fs::write(&f, r#"{"a": "/home/al/x", "b": "/home/alex/y", "c": "/home/al"}"#).unwrap();
        let out = String::from_utf8(swapped(&f, swap("/home/al", "/home/bo").as_ref()).unwrap()).unwrap();
        assert_eq!(out, r#"{"a": "/home/bo/x", "b": "/home/alex/y", "c": "/home/bo"}"#);
        fs::write(&f, r#"{"p": "C:\\Users\\Al\\x", "q": "C:/Users/Al/y"}"#).unwrap();
        let out = String::from_utf8(swapped(&f, swap(r"C:\Users\Al", r"C:\Users\Bo").as_ref()).unwrap()).unwrap();
        assert_eq!(out, r#"{"p": "C:\\Users\\Bo\\x", "q": "C:/Users/Bo/y"}"#);
        assert!(swapped(&f, None).is_none());
        fs::write(&f, b"/home/al/\0binary").unwrap();
        assert!(swapped(&f, swap("/home/al", "/home/bo").as_ref()).is_none());
        let _ = fs::remove_file(&f);
    }

    #[test]
    fn verify_finds_changed_and_missing_files() {
        let snap = std::env::temp_dir().join(format!("burrow-verify-{}", std::process::id()));
        let root = snap.join("app").join("0");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/a.txt"), "a").unwrap();
        fs::write(root.join("b.txt"), "b").unwrap();
        let sha = |t: &str| hex::encode(Sha256::digest(t.as_bytes()));
        let files = BTreeMap::from([("sub/a.txt".into(), sha("a")), ("b.txt".into(), sha("changed")), ("gone.txt".into(), sha("x"))]);
        let apps = BTreeMap::from([("app".to_string(), vec![EntryRecord { template: "{config}/app".into(), kind: "dir".into(), files }])]);
        let m = Manifest { burrow_manifest: 1, host: "x".into(), os: "linux".into(), system: "x".into(), created: "x".into(), apps, failed: 0, home: String::new() };
        fs::write(snap.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
        let bad = verify(std::slice::from_ref(&snap), &|_| {});
        assert_eq!(bad.len(), 2, "{bad:?}");
        assert!(bad.iter().any(|b| b.contains("b.txt was changed")) && bad.iter().any(|b| b.contains("gone.txt can't be read")));
        let _ = fs::remove_dir_all(&snap);
    }

    #[test]
    fn prune_keeps_a_rare_apps_only_copy() {
        let dest = std::env::temp_dir().join(format!("burrow-prune-{}", std::process::id()));
        let sys = crate::system::SystemInfo { hostname: "pc".into(), os: "linux".into(), ..Default::default() };
        let dir = host_dir(&dest, &sys);
        let snap = |name: &str, app: &str, failed: usize| {
            let p = dir.join(name);
            fs::create_dir_all(&p).unwrap();
            let apps = BTreeMap::from([(app.to_string(), vec![])]);
            let m = Manifest { burrow_manifest: 1, host: "pc".into(), os: "linux".into(), system: "x".into(), created: name.into(), apps, failed, home: String::new() };
            fs::write(p.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();
        };
        snap("2026-01-01_08-00-00", "rare", 0);
        snap("2026-01-02_08-00-00", "often", 1); // incomplete, older than a complete one: goes
        for i in 0..8 {
            snap(&format!("2026-01-03_08-00-0{i}"), "often", 0);
        }
        snap("2026-01-04_08-00-00", "often", 1); // incomplete but the newest: stays
        prune(&dest, &sys, &|_| {});
        let left: Vec<String> = fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(left.contains(&"2026-01-01_08-00-00".into()), "the rare app's only copy stays");
        assert!(!left.contains(&"2026-01-02_08-00-00".into()));
        assert!(left.contains(&"2026-01-04_08-00-00".into()));
        assert_eq!(left.len(), 1 + 5 + 1);
        let _ = fs::remove_dir_all(&dest);
    }

    #[test]
    fn history_keeps_newest_and_one_per_day_week_month() {
        // 20 snapshots on 01-31-2026, then one a day back through December and November
        let mut v: Vec<String> = (0..20).map(|i| format!("2026-01-31_10-00-{i:02}")).rev().collect();
        let mut d = jiff::civil::date(2026, 1, 30);
        while d >= jiff::civil::date(2025, 11, 1) {
            v.push(format!("{}_09-00-00", d.strftime("%Y-%m-%d")));
            d = d.yesterday().unwrap();
        }
        let refs: Vec<&str> = v.iter().map(String::as_str).collect();
        let k = to_keep(&refs, 5);
        for s in &v[..5] {
            assert!(k.contains(s), "newest 5 kept");
        }
        assert!(!k.contains(&v[5]), "a 6th from the same day goes");
        assert!(k.contains("2026-01-25_09-00-00"), "one a day for 7 days");
        assert!(k.contains("2025-11-30_09-00-00"), "newest of an older month");
        assert!(!k.contains("2025-11-15_09-00-00"));
        assert!(to_keep(&["not-a-date"], 0).contains("not-a-date"));
    }

    #[test]
    fn names_round_trip() {
        for n in ["normal.txt", "a:b", "100%", "trail.", "x?y*z", "café ☕:x"] {
            assert_eq!(dec(&enc(n)), n);
        }
        assert_eq!(dec("%2F"), "%2F"); // never turns into a path separator
        assert_eq!(dec("%2E%2E"), "%2E%2E"); // never ".."
    }

    /// A tampered snapshot that tries to write outside the item's known locations must be blocked.
    #[test]
    fn tampered_manifest_is_blocked() {
        let snap = std::env::temp_dir().join(format!("burrow-tamper-{}", std::process::id()));
        let target = format!("{{home}}/burrow-should-never-exist-{}.txt", std::process::id());
        let stored = snap.join("discord").join("0");
        fs::create_dir_all(&stored).unwrap();
        let fname = format!("burrow-should-never-exist-{}.txt", std::process::id());
        fs::write(stored.join(&fname), b"evil").unwrap();
        let h = sha256_file(&stored.join(&fname)).unwrap();
        let mut files = BTreeMap::new();
        files.insert(".".to_string(), h);
        let mut apps = BTreeMap::new();
        apps.insert("discord".to_string(), vec![EntryRecord { template: target.clone(), kind: "file".into(), files }]);
        let m = Manifest { burrow_manifest: 1, host: "x".into(), os: "linux".into(), system: "x".into(), created: "x".into(), apps, failed: 0, home: String::new() };
        fs::write(snap.join("manifest.json"), serde_json::to_vec(&m).unwrap()).unwrap();

        let ids = vec!["discord".to_string()];
        let pv = preview(&snap, &ids, "linux", &[]).unwrap();
        assert_eq!(pv[0].blocked, 1, "the bad entry must show as blocked");
        assert_eq!(pv[0].new + pv[0].changed + pv[0].same, 0);
        let n = restore(&snap, &ids, "linux", &[], &|_| {}).unwrap();
        assert_eq!(n, 0, "nothing may be restored");
        assert!(!crate::catalog::expand(&target).unwrap().exists(), "the file must not have been written");
        fs::remove_dir_all(&snap).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_in_backups_are_refused() {
        let snap = std::env::temp_dir().join(format!("burrow-link-{}", std::process::id()));
        let stored = snap.join("discord").join("0");
        fs::create_dir_all(&stored).unwrap();
        std::os::unix::fs::symlink("/etc/hostname", stored.join("settings.json")).unwrap();
        let rec = EntryRecord { template: "{config}/discord/settings.json".into(), kind: "file".into(), files: BTreeMap::new() };
        let item = Item { id: "discord".into(), name: "Discord".into(), templates: vec![], excludes: vec![] };
        let allowed = vec![rec.template.clone()];
        assert!(locate(&snap, &item, 0, &rec, ".", &allowed).is_none());
        fs::remove_dir_all(&snap).unwrap();
    }

    /// SHA-256 must match the standard test vector, so backups made by any Burrow version stay verifiable.
    #[test]
    fn sha256_matches_standard_vector() {
        let f = std::env::temp_dir().join(format!("burrow-sha-{}", std::process::id()));
        fs::write(&f, b"abc").unwrap();
        assert_eq!(sha256_file(&f).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        fs::remove_file(&f).unwrap();
    }

    #[test]
    fn rel_paths_stay_inside() {
        assert!(safe_rel("a/b.txt"));
        assert!(safe_rel("."));
        assert!(!safe_rel("../x"));
        assert!(!safe_rel("/etc/passwd"));
        assert!(!safe_rel(""));
    }
}
