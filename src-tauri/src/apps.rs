//! Apps: find which catalog apps are installed, save them as a profile, and reinstall a profile.

use crate::catalog::{self, App};
use crate::system::SystemInfo;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Serialize, Clone, Debug)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub installed: bool,
    /// How it would be installed here: "winget", "pacman", "aur", "apt", "dnf", "zypper", "flatpak" or None
    pub method: Option<String>,
    pub note: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Profile {
    pub burrow_profile: u32,
    pub made_on: String,
    pub host: String,
    pub created: String,
    pub apps: Vec<String>,
}

pub fn lines(cmd: &str, args: &[&str]) -> HashSet<String> {
    let mut c = crate::system::cmd(cmd);
    c.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    c.output().map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default()
}

/// Package names / IDs installed on this PC, per package manager.
struct Installed {
    native: HashSet<String>,
    /// every package the configured distro repos offer (see repo_packages)
    repo: HashSet<String>,
    flatpak: HashSet<String>,
    winget: HashSet<String>,
}

fn installed(sys: &SystemInfo) -> Installed {
    let has = |m: &str| sys.managers.iter().any(|x| x == m);
    let native = if has("pacman") {
        lines("pacman", &["-Qq"])
    } else if has("apt") {
        lines("dpkg-query", &["-W", "-f", "${Package}\n"])
    } else if has("dnf") || has("zypper") {
        lines("rpm", &["-qa", "--qf", "%{NAME}\n"])
    } else {
        HashSet::new()
    };
    let repo = repo_packages(sys);
    let flatpak = if has("flatpak") { lines("flatpak", &["list", "--app", "--columns=application"]) } else { HashSet::new() };
    let winget = if has("winget") { winget_installed() } else { HashSet::new() };
    Installed { native, repo, flatpak, winget }
}

/// Every package name the configured distro repos offer, so a catalog package this distro (or release) doesn't ship
/// falls back to the AUR or Flatpak instead of failing. Empty = unknown (then the catalog name is trusted).
/// Arch: CachyOS has some packages Arch doesn't. Ubuntu: Steam is in multiverse, which may be off; Debian: Firefox
/// is firefox-esr; Ubuntu 24.04: no fastfetch. zypper isn't checked (it also installs by "provides" names).
fn repo_packages(sys: &SystemInfo) -> HashSet<String> {
    let has = |m: &str| sys.managers.iter().any(|x| x == m);
    if has("pacman") {
        lines("pacman", &["-Slq"])
    } else if has("apt") {
        lines("apt-cache", &["pkgnames"])
    } else if has("dnf") {
        // -C: only the local metadata cache, so this never waits for a download
        lines("dnf", &["repoquery", "-C", "-q", "--available", "--queryformat", "%{name}\n"])
    } else {
        HashSet::new()
    }
}

fn winget_installed() -> HashSet<String> {
    let tmp = std::env::temp_dir().join(format!("burrow-winget-{}.json", std::process::id()));
    let _ = lines("winget", &["export", "-o", &tmp.to_string_lossy(), "--accept-source-agreements", "--disable-interactivity"]);
    let mut out = HashSet::new();
    if let Ok(text) = std::fs::read_to_string(&tmp) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            for src in v["Sources"].as_array().into_iter().flatten() {
                for p in src["Packages"].as_array().into_iter().flatten() {
                    if let Some(id) = p["PackageIdentifier"].as_str() {
                        out.insert(id.to_lowercase());
                    }
                }
            }
        }
    }
    let _ = std::fs::remove_file(tmp);
    out
}

/// How an app would be installed on this system (None = not available here). `repo` = what the
/// pacman repos offer, so a package only CachyOS (or another derivative) ships falls back to the AUR.
fn method_with(app: &App, sys: &SystemInfo, repo: Option<&HashSet<String>>) -> Option<String> {
    let has = |m: &str| sys.managers.iter().any(|x| x == m);
    if sys.os == "windows" {
        return app.winget.as_ref().filter(|_| has("winget")).map(|_| "winget".into());
    }
    for (m, pkg) in [("pacman", &app.pacman), ("apt", &app.apt), ("dnf", &app.dnf), ("zypper", &app.zypper)] {
        let Some(pkg) = pkg else { continue };
        // only if this system's repos really have it, otherwise fall through to the AUR / Flatpak
        if has(m) && !(m != "zypper" && repo.is_some_and(|r| !r.is_empty() && !r.contains(pkg))) {
            return Some(m.into());
        }
    }
    if has("pacman") && app.aur.is_some() && sys.aur_helper.is_some() {
        return Some("aur".into());
    }
    if has("flatpak") && app.flatpak.is_some() {
        return Some("flatpak".into());
    }
    None
}

pub fn scan(sys: &SystemInfo) -> Vec<CatalogEntry> {
    let inst = installed(sys);
    catalog::apps()
        .into_iter()
        .filter(|a| a.winget.is_some() || a.pacman.is_some() || a.aur.is_some() || a.apt.is_some()
            || a.dnf.is_some() || a.zypper.is_some() || a.flatpak.is_some())
        .map(|a| {
            let native = [&a.pacman, &a.aur, &a.apt, &a.dnf, &a.zypper].iter()
                .any(|p| p.as_ref().is_some_and(|p| inst.native.contains(p)));
            let is_installed = native
                || a.flatpak.as_ref().is_some_and(|f| inst.flatpak.contains(f))
                || a.winget.as_ref().is_some_and(|w| inst.winget.contains(&w.to_lowercase()));
            CatalogEntry { id: a.id.clone(), name: a.name.clone(), category: a.category.clone(),
                installed: is_installed, method: method_with(&a, sys, Some(&inst.repo)), note: a.note.clone() }
        })
        .collect()
}

pub fn save_profile(path: &Path, ids: &[String], sys: &SystemInfo) -> Result<(), String> {
    let p = Profile { burrow_profile: 1, made_on: sys.name.clone(), host: sys.hostname.clone(),
        created: crate::now("%Y-%m-%d %H:%M"), apps: ids.to_vec() };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, serde_json::to_vec_pretty(&p).unwrap()).map_err(|e| e.to_string())
}

pub fn load_profile(path: &Path) -> Result<Profile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let p: Profile = serde_json::from_str(&text).map_err(|e| format!("not a Burrow profile: {e}"))?;
    // Only IDs from the built-in catalog are ever used - a profile can't add packages or commands.
    Ok(Profile { apps: p.apps.into_iter().filter(|id| catalog::find(id).is_some()).collect(), ..p })
}

fn stream(mut cmd: Command, log: &dyn Fn(String)) -> bool {
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(mut child) = cmd.spawn() else {
        log(format!("! couldn't start {:?}", cmd.get_program()));
        return false;
    };
    if let Some(out) = child.stdout.take() {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let l = line.trim();
            if !l.is_empty() && !l.chars().all(|c| "-\\|/ █▒".contains(c)) {
                log(format!("    {l}"));
            }
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

fn shq(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Install apps. Linux: distro packages in ONE pkexec call (one password prompt), Flatpaks per user (no
/// password), AUR packages in a terminal window so the AUR helper can ask for the password there.
/// Windows: winget, one app at a time.
pub fn install(ids: &[String], sys: &SystemInfo, log: &dyn Fn(String)) -> usize {
    let repo = repo_packages(sys);
    let apps: Vec<(App, String)> = ids.iter().filter_map(|id| catalog::find(id))
        .filter_map(|a| method_with(&a, sys, Some(&repo)).map(|m| (a, m))).collect();
    let mut ok = 0;
    if sys.os == "windows" {
        for (a, _) in &apps {
            log(format!("• {}", a.name));
            let mut c = crate::system::cmd("winget");
            c.args(["install", "--id", a.winget.as_deref().unwrap(), "--exact", "--silent",
                "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]);
            if stream(c, log) { ok += 1; log("    + installed".into()) } else { log("    ! winget reported a problem".into()) }
        }
        return ok;
    }
    let pick = |m: &str| -> Vec<String> {
        apps.iter().filter(|(_, mm)| mm == m).filter_map(|(a, _)| match m {
            "pacman" => a.pacman.clone(), "apt" => a.apt.clone(), "dnf" => a.dnf.clone(),
            "zypper" => a.zypper.clone(), "aur" => a.aur.clone(), "flatpak" => a.flatpak.clone(), _ => None,
        }).collect()
    };
    for (m, cmd) in [("pacman", "pacman -S --needed --noconfirm"), ("apt", "apt-get install -y"),
                     ("dnf", "dnf install -y"), ("zypper", "zypper -n install")] {
        let pkgs = pick(m);
        if pkgs.is_empty() {
            continue;
        }
        log(format!("• {} package(s) with {m} (your system asks for your password once)", pkgs.len()));
        let script = format!("{cmd} {}", pkgs.iter().map(|p| shq(p)).collect::<Vec<_>>().join(" "));
        let mut c = crate::system::cmd("pkexec");
        c.args(["/bin/sh", "-c", &script]);
        if stream(c, log) { ok += pkgs.len(); log("    + installed".into()) } else { log(format!("    ! {m} reported a problem (or the password prompt was cancelled)")) }
    }
    let flats = pick("flatpak");
    if !flats.is_empty() {
        log(format!("• {} Flatpak(s) from Flathub (just for you, no password needed)", flats.len()));
        let mut add = crate::system::cmd("flatpak");
        add.args(["remote-add", "--user", "--if-not-exists", "flathub", "https://dl.flathub.org/repo/flathub.flatpakrepo"]);
        stream(add, log);
        let mut c = crate::system::cmd("flatpak");
        c.args(["install", "--user", "-y", "--noninteractive", "flathub"]).args(&flats);
        if stream(c, log) { ok += flats.len(); log("    + installed".into()) } else { log("    ! flatpak reported a problem".into()) }
    }
    let aur = pick("aur");
    if !aur.is_empty() {
        if let Some(helper) = &sys.aur_helper {
            log(format!("• {} AUR package(s) with {helper} - a terminal window opens; type your password there", aur.len()));
            let pkgs = aur.iter().map(|p| shq(p)).collect::<Vec<_>>().join(" ");
            let inner = match helper.as_str() {
                "shelly" => format!("shelly install aur --no-confirm --needed {pkgs}"),
                h => format!("{h} -S --needed --noconfirm {pkgs}"),
            };
            if run_in_terminal(&inner, log) {
                ok += aur.len();
                log("    + installed".into());
            } else {
                log(format!("    ! {helper} reported a problem - see the terminal window"));
            }
        }
    }
    ok
}

/// Run a command in a visible terminal and wait for it to finish (so sudo / rclone can ask questions).
/// Returns true if the command succeeded.
#[cfg(windows)]
pub fn run_in_terminal(script: &str, _log: &dyn Fn(String)) -> bool {
    let done = std::env::temp_dir().join(format!("burrow-term-{}.done", std::process::id()));
    let _ = std::fs::remove_file(&done);
    use std::os::windows::process::CommandExt;
    let full = format!("{script} & call echo %^errorlevel% > \"{}\" & echo. & pause", done.display());
    // start "<title>" /wait cmd /s /c "<command>" - the title must be quoted or start runs it as a program,
    // and /s keeps the quotes inside <command> intact
    let _ = crate::system::cmd("cmd").raw_arg(format!("/c start \"Burrow\" /wait cmd /s /c \"{full}\"")).status();
    let rc = std::fs::read_to_string(&done).unwrap_or_default();
    let _ = std::fs::remove_file(&done);
    rc.trim() == "0"
}

/// Run a command in a visible terminal and wait for it to finish (so sudo / rclone can ask questions).
/// Returns true if the command succeeded.
#[cfg(not(windows))]
pub fn run_in_terminal(script: &str, log: &dyn Fn(String)) -> bool {
    let done = std::env::temp_dir().join(format!("burrow-term-{}.done", std::process::id()));
    let _ = std::fs::remove_file(&done);
    // The script's exit code goes into the done-file, so a failed install isn't reported as a success.
    let full = format!("{script}; rc=$?; echo; if [ $rc -eq 0 ]; then echo 'Done - you can close this window.'; \
        else echo \"Something went wrong (exit $rc) - see above.\"; fi; echo $rc > {}", shq(&done.to_string_lossy()));
    let terms: [(&str, &[&str]); 5] = [("konsole", &["--nofork", "--hold", "-e"]), ("kitty", &["--hold"]),
        ("alacritty", &["--hold", "-e"]), ("gnome-terminal", &["--wait", "--"]), ("xterm", &["-hold", "-e"])];
    let Some((t, args)) = terms.iter().find(|(t, _)| crate::system::on_path(t)) else {
        log("! no terminal app found to run the AUR step in".into());
        return false;
    };
    let Ok(mut child) = crate::system::cmd(t).args(*args).args(["sh", "-c", &full]).spawn()
    else {
        log(format!("! couldn't open {t}"));
        return false;
    };
    // Finished when the script says so, or when the window is closed (these terminals all stay in the
    // foreground with the options above).
    loop {
        if let Ok(rc) = std::fs::read_to_string(&done) {
            if !rc.trim().is_empty() {
                let _ = std::fs::remove_file(&done);
                return rc.trim() == "0";
            }
        }
        if let Ok(Some(_)) = child.try_wait() {
            std::thread::sleep(std::time::Duration::from_millis(300));
            let rc = std::fs::read_to_string(&done).unwrap_or_default();
            let _ = std::fs::remove_file(&done);
            if rc.trim().is_empty() {
                log("- the terminal was closed before the AUR step finished".into());
            }
            return rc.trim() == "0";
        }
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(managers: &[&str]) -> SystemInfo {
        SystemInfo { os: "linux".into(), managers: managers.iter().map(|m| m.to_string()).collect(), ..Default::default() }
    }

    #[test]
    fn missing_distro_packages_fall_back_to_flatpak() {
        let firefox = catalog::find("firefox").unwrap();
        let repo: HashSet<String> = ["firefox-esr".to_string()].into();
        // Debian: no "firefox" package -> Flathub
        assert_eq!(method_with(&firefox, &sys(&["apt", "flatpak"]), Some(&repo)).as_deref(), Some("flatpak"));
        // repos unknown (empty) -> trust the catalog
        assert_eq!(method_with(&firefox, &sys(&["apt", "flatpak"]), Some(&HashSet::new())).as_deref(), Some("apt"));
        let repo: HashSet<String> = ["firefox".to_string()].into();
        assert_eq!(method_with(&firefox, &sys(&["dnf", "flatpak"]), Some(&repo)).as_deref(), Some("dnf"));
        // zypper isn't filtered (it installs by provides names)
        assert_eq!(method_with(&firefox, &sys(&["zypper"]), Some(&repo)).as_deref(), Some("zypper"));
    }
}
