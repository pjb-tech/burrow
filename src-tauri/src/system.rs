//! What Burrow is running on: OS, distro, desktop and package managers.

use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, Default)]
pub struct SystemInfo {
    /// "linux" or "windows"
    pub os: String,
    /// Display name, e.g. "CachyOS", "Fedora Linux 45", "Windows 11"
    pub name: String,
    /// os-release ID ("cachyos", "fedora", ...) or "windows"
    pub id: String,
    pub id_like: Vec<String>,
    pub desktop: String,
    /// Package managers found: winget, pacman, apt, dnf, zypper, flatpak
    pub managers: Vec<String>,
    /// AUR helper found (paru, yay, shelly), Arch-based systems only
    pub aur_helper: Option<String>,
    pub hostname: String,
    /// Brand color of the distro / OS, for the badge
    pub color: String,
}

/// Windows only gives a running program the PATH from when it started, so programs winget installs while
/// Burrow is open (rclone, Syncthing...) wouldn't be found. Merge in the current PATH from the registry.
#[cfg(windows)]
pub fn refresh_path() {
    use winreg::{enums::*, RegKey};
    let read = |root: RegKey, key: &str| root.open_subkey(key).and_then(|k| k.get_value::<String, _>("Path")).unwrap_or_default();
    let fresh = format!("{};{}", read(RegKey::predef(HKEY_LOCAL_MACHINE), r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"),
        read(RegKey::predef(HKEY_CURRENT_USER), "Environment"));
    let expand = |s: &str| -> String {
        // expand %VAR% from this process's environment
        let mut out = String::new();
        let mut parts = s.split('%');
        if let Some(first) = parts.next() { out.push_str(first); }
        let rest: Vec<&str> = parts.collect();
        let mut i = 0;
        while i < rest.len() {
            if i + 1 < rest.len() {
                match std::env::var(rest[i]) { Ok(v) => out.push_str(&v), Err(_) => { out.push('%'); out.push_str(rest[i]); out.push('%'); } }
                out.push_str(rest[i + 1]);
                i += 2;
            } else { out.push('%'); out.push_str(rest[i]); i += 1; }
        }
        out
    };
    let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    for d in fresh.split(';').map(|d| expand(d.trim())).filter(|d| !d.is_empty()) {
        let d = std::path::PathBuf::from(d);
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    if let Ok(joined) = std::env::join_paths(dirs) {
        std::env::set_var("PATH", joined);
    }
}

pub fn on_path(prog: &str) -> bool {
    #[cfg(windows)]
    refresh_path();
    let Some(paths) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&paths).any(|dir| {
        let p = dir.join(prog);
        p.is_file() || (cfg!(windows) && dir.join(format!("{prog}.exe")).is_file())
    })
}

fn brand_color(id: &str, id_like: &[String]) -> String {
    let c = match id {
        "cachyos" => "#00b3a4",
        "arch" => "#1793d1",
        "endeavouros" => "#7f3fbf",
        "manjaro" => "#35bf5c",
        "garuda" => "#c13cfa",
        "fedora" => "#51a2da",
        "nobara" => "#9b59b6",
        "bazzite" => "#8b5cf6",
        "ubuntu" => "#e95420",
        "pop" => "#48b9c7",
        "linuxmint" => "#87cf3e",
        "debian" => "#d70a53",
        "opensuse-tumbleweed" | "opensuse-leap" | "opensuse" => "#73ba25",
        "windows" => "#0078d4",
        _ => {
            if id_like.iter().any(|l| l == "arch") {
                "#1793d1"
            } else if id_like.iter().any(|l| l == "fedora") {
                "#51a2da"
            } else if id_like.iter().any(|l| l == "ubuntu" || l == "debian") {
                "#e95420"
            } else {
                "#9370db"
            }
        }
    };
    c.to_string()
}

#[cfg(target_os = "linux")]
fn os_release() -> (String, String, Vec<String>) {
    let text = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let get = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{key}=")))
            .map(|v| v.trim_matches('"').to_string())
            .unwrap_or_default()
    };
    let name = Some(get("NAME")).filter(|s| !s.is_empty()).unwrap_or_else(|| "Linux".into());
    let id = get("ID");
    let like = get("ID_LIKE").split_whitespace().map(String::from).collect();
    (name, id, like)
}

/// A Command for a program Burrow starts. Inside the AppImage, every variable that points into an AppImage mount
/// ($APPDIR, or another /.mount_ after a self-update) loses those entries, so system programs (terminals, xdg-open,
/// package managers) don't load Burrow's bundled libraries and crash.
pub fn cmd(prog: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
    let mut c = std::process::Command::new(prog);
    #[cfg(target_os = "linux")]
    {
        let appdir = std::env::var("APPDIR").unwrap_or_default().trim_end_matches('/').to_string();
        for (k, v) in strip_appdir(&appdir, std::env::vars()) {
            match v {
                Some(v) => c.env(k, v),
                None => c.env_remove(k),
            };
        }
    }
    c
}

#[cfg(any(target_os = "linux", test))]
fn strip_appdir(appdir: &str, vars: impl Iterator<Item = (String, String)>) -> Vec<(String, Option<String>)> {
    // an AppImage's runtime mounts it at $TMPDIR/.mount_<name><random>
    let mine = |p: &str| !appdir.is_empty() && (p == appdir || p.starts_with(&format!("{appdir}/")));
    let inside = |p: &str| mine(p) || p.split('/').any(|part| part.starts_with(".mount_"));
    vars.filter(|(k, v)| matches!(k.as_str(), "APPDIR" | "APPIMAGE" | "ARGV0" | "OWD")
            || (!appdir.is_empty() && v.contains(appdir)) || v.contains("/.mount_"))
        .map(|(k, v)| {
            if matches!(k.as_str(), "APPDIR" | "APPIMAGE" | "ARGV0" | "OWD") {
                return (k, None);
            }
            let kept: Vec<&str> = v.split(':').filter(|p| !p.is_empty() && !inside(p)).collect();
            (k, if kept.is_empty() { None } else { Some(kept.join(":")) })
        })
        .collect()
}

/// The names in `names` that are running now (tasklist on Windows, /proc/*/comm on Linux, case-insensitive).
pub fn running_programs(names: &[String]) -> Vec<String> {
    if names.is_empty() {
        return vec![];
    }
    let found: std::collections::HashSet<String> = if cfg!(windows) {
        crate::apps::lines("tasklist", &["/fo", "csv", "/nh"]).iter()
            .filter_map(|l| l.split("\",\"").next()).map(|n| n.trim_matches('"').to_lowercase()).collect()
    } else {
        std::fs::read_dir("/proc").into_iter().flatten().flatten()
            .filter(|d| d.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()))
            .filter_map(|d| std::fs::read_to_string(d.path().join("comm")).ok())
            .map(|c| c.trim().to_lowercase()).collect()
    };
    names.iter().filter(|n| found.contains(&comm_name(n))).cloned().collect()
}

/// How a program name shows up in the process list: Linux cuts process names to 15 characters.
fn comm_name(n: &str) -> String {
    let n = n.to_lowercase();
    if cfg!(windows) { n } else { n.chars().take(15).collect() }
}

pub fn detect() -> SystemInfo {
    let hostname = gethostname::gethostname().to_string_lossy().to_string();
    #[cfg(target_os = "linux")]
    {
        let (name, id, id_like) = os_release();
        let managers = ["pacman", "apt-get", "dnf", "zypper", "flatpak"]
            .iter()
            .filter(|m| on_path(m))
            .map(|m| if *m == "apt-get" { "apt".to_string() } else { m.to_string() })
            .collect::<Vec<_>>();
        let aur_helper = if managers.iter().any(|m| m == "pacman") {
            ["paru", "yay", "shelly"].iter().find(|h| on_path(h)).map(|h| h.to_string())
        } else {
            None
        };
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
        let color = brand_color(&id, &id_like);
        return SystemInfo { os: "linux".into(), name, id, id_like, desktop, managers, aur_helper, hostname, color };
    }
    #[cfg(windows)]
    {
        let ver = cmd("cmd").args(["/c", "ver"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string())
            .unwrap_or_default();
        // "Microsoft Windows [Version 10.0.22631.4460]" - build 22000+ is Windows 11
        let build = ver.split('.').nth(2).and_then(|b| b.trim_end_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok())
            .unwrap_or(0);
        let name = if build >= 22000 { "Windows 11" } else { "Windows 10" }.to_string();
        let managers = if on_path("winget") { vec!["winget".to_string()] } else { vec![] };
        return SystemInfo {
            os: "windows".into(), name, id: "windows".into(), id_like: vec![], desktop: "Windows".into(), managers,
            aur_helper: None, hostname, color: brand_color("windows", &[]),
        };
    }
    #[allow(unreachable_code)]
    {
        let _ = (Path::new("/"), cmd("true"));
        SystemInfo {
            os: std::env::consts::OS.into(), name: std::env::consts::OS.into(), id: String::new(), id_like: vec![],
            desktop: String::new(), managers: vec![], aur_helper: None, hostname, color: "#9370db".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appimage_paths_are_dropped() {
        let vars = [("PATH", "/tmp/.mount_BurrowX/usr/bin:/usr/bin"), ("LD_LIBRARY_PATH", "/tmp/.mount_BurrowX/usr/lib"),
            ("XDG_DATA_DIRS", "/a/usr/share:/usr/share"), ("APPDIR", "/a"), ("HOME", "/home/u")]
            .map(|(k, v)| (k.to_string(), v.to_string()));
        let mut got = strip_appdir("/a", vars.into_iter());
        got.sort();
        assert_eq!(got, vec![
            ("APPDIR".into(), None),
            ("LD_LIBRARY_PATH".into(), None),
            ("PATH".into(), Some("/usr/bin".into())),
            ("XDG_DATA_DIRS".into(), Some("/usr/share".into())),
        ]);
    }

    #[test]
    fn finds_a_running_program() {
        assert!(running_programs(&[]).is_empty());
        assert!(running_programs(&["no-such-program-burrow".into()]).is_empty());
        #[cfg(target_os = "linux")]
        {
            // this test's own process, by its name as the process list shows it
            let me = std::fs::read_to_string("/proc/self/comm").unwrap().trim().to_uppercase();
            assert_eq!(running_programs(std::slice::from_ref(&me)), vec![me]);
        }
    }
}
