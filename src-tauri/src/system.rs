//! What Burrow is running on: OS, distro, desktop and package managers.

use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Serialize, Clone, Debug)]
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

pub fn on_path(prog: &str) -> bool {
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
        let ver = Command::new("cmd").args(["/c", "ver"]).output().map(|o| String::from_utf8_lossy(&o.stdout).to_string())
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
        let _ = (Path::new("/"), Command::new("true"));
        SystemInfo {
            os: std::env::consts::OS.into(), name: std::env::consts::OS.into(), id: String::new(), id_like: vec![],
            desktop: String::new(), managers: vec![], aur_helper: None, hostname, color: "#9370db".into(),
        }
    }
}
