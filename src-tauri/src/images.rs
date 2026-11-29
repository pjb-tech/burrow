//! OS images: the newest install image of several distros, straight from each project, checked against
//! the SHA-256 checksum the project publishes (fetched over HTTPS from the project itself).

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug)]
pub struct Image {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// Some(url) = only an official download page (Windows)
    pub page: Option<&'static str>,
}

pub const IMAGES: &[Image] = &[
    Image { id: "windows11", name: "Windows 11", page: Some("https://www.microsoft.com/software-download/windows11"),
        desc: "Opens Microsoft's official download page - Microsoft doesn't let apps download it directly." },
    Image { id: "fedora-kde", name: "Fedora KDE Plasma", page: None, desc: "Fedora's KDE edition, newest stable release." },
    Image { id: "nobara-kde", name: "Nobara KDE", page: None, desc: "Gaming-tuned Fedora with KDE." },
    Image { id: "cachyos", name: "CachyOS", page: None, desc: "Performance-tuned Arch with an easy installer." },
    Image { id: "arch", name: "Arch Linux", page: None, desc: "Plain Arch install ISO - you build it up yourself." },
    Image { id: "bazzite", name: "Bazzite", page: None, desc: "Gaming-focused Fedora Atomic, KDE edition for AMD/Intel." },
    Image { id: "popos", name: "Pop!_OS", page: None, desc: "System76's Ubuntu-based OS with the COSMIC desktop (AMD/Intel)." },
];

/// Where the newest image is, and where its official checksum came from.
#[derive(Serialize, Clone, Debug)]
pub struct Resolved {
    pub url: String,
    pub file: String,
    pub sha256: String,
    pub label: String,
    pub source: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct DownloadResult {
    pub ok: bool,
    pub path: Option<String>,
    pub expected: String,
    pub actual: String,
    pub source: String,
    pub label: String,
}

const UA: &str = "Burrow (OS image downloader)";

fn get_text(url: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("only https:// is used".into());
    }
    ureq::get(url).header("User-Agent", UA).call().map_err(|e| e.to_string())?
        .body_mut().with_config().limit(32 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())
}

pub(crate) fn sha_from(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let h = parts.next()?;
        let f = parts.last().unwrap_or("").trim_start_matches(['*', '.', '/']);
        (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()) && (f == name || name.is_empty()))
            .then(|| h.to_lowercase())
    })
}

fn max_by_key<T: Clone, K: Ord>(items: impl Iterator<Item = T>, key: impl Fn(&T) -> K) -> Option<T> {
    items.max_by_key(key)
}

pub fn resolve(id: &str) -> Result<Resolved, String> {
    let re = |pat: &str| regex_lite::Regex::new(pat).expect("valid regex");
    match id {
        "fedora-kde" => {
            let src = "https://fedoraproject.org/releases.json";
            let rel: serde_json::Value = serde_json::from_str(&get_text(src)?).map_err(|e| e.to_string())?;
            let r = max_by_key(rel.as_array().into_iter().flatten().filter(|r| {
                r["arch"] == "x86_64" && r["variant"] == "KDE" && r["link"].as_str().is_some_and(|l| l.ends_with(".iso") && !l.contains("/test/"))
                    && r["version"].as_str().is_some_and(|v| v.chars().all(|c| c.is_ascii_digit()))
            }), |r| r["version"].as_str().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0)).ok_or("no Fedora KDE release found")?;
            let url = r["link"].as_str().unwrap_or_default().to_string();
            Ok(Resolved { file: url.rsplit('/').next().unwrap_or_default().into(), sha256: r["sha256"].as_str().unwrap_or_default().to_lowercase(),
                label: format!("Fedora {}", r["version"].as_str().unwrap_or("?")), source: src.into(), url })
        }
        "nobara-kde" => {
            let page = get_text("https://nobaraproject.org/download-nobara/")?;
            let r = re(r"https://nobara-images\.nobaraproject\.org/(Nobara-(\d+)-KDE-(\d{4}-\d{2}-\d{2})\.iso)");
            let (file, ver, date) = max_by_key(r.captures_iter(&page).map(|c| (c[1].to_string(), c[2].parse::<u32>().unwrap_or(0), c[3].to_string())),
                |(_, v, d)| (*v, d.clone())).ok_or("no Nobara KDE image found")?;
            let url = format!("https://nobara-images.nobaraproject.org/{file}");
            let source = format!("{url}.sha256sum");
            let sha = sha_from(&get_text(&source)?, &file).ok_or("no checksum found")?;
            Ok(Resolved { url, file, sha256: sha, label: format!("Nobara {ver} ({date})"), source })
        }
        "cachyos" => {
            let page = get_text("https://cachyos.org/download/")?;
            let r = re(r"https://iso\.cachyos\.org/desktop/(\d+)/cachyos-desktop-linux-(\d+)\.iso");
            let v = max_by_key(r.captures_iter(&page).filter(|c| c[1] == c[2]).map(|c| c[1].to_string()),
                |v| v.parse::<u64>().unwrap_or(0)).ok_or("no CachyOS image found")?;
            let file = format!("cachyos-desktop-linux-{v}.iso");
            let url = format!("https://iso.cachyos.org/desktop/{v}/{file}");
            let source = format!("{url}.sha256");
            let sha = sha_from(&get_text(&source)?, &file).ok_or("no checksum found")?;
            Ok(Resolved { url, file, sha256: sha, label: format!("CachyOS {v}"), source })
        }
        "arch" => {
            let base = "https://geo.mirror.pkgbuild.com/iso/latest/";
            let source = format!("{base}sha256sums.txt");
            let sums = get_text(&source)?;
            let latest = sha_from(&sums, "archlinux-x86_64.iso").ok_or("no checksum found")?;
            let dated = re(r"(?m)^([0-9a-f]{64})\s+(archlinux-(\d{4}\.\d{2}\.\d{2})-x86_64\.iso)$");
            let (file, ver) = dated.captures_iter(&sums).find(|c| c[1] == latest)
                .map(|c| (c[2].to_string(), c[3].to_string())).unwrap_or(("archlinux-x86_64.iso".into(), "latest".into()));
            Ok(Resolved { url: format!("{base}{file}"), file, sha256: latest, label: format!("Arch Linux {ver}"), source })
        }
        "bazzite" => {
            let url = "https://download.bazzite.gg/bazzite-stable-amd64.iso".to_string();
            let source = format!("{url}-CHECKSUM");
            let sha = sha_from(&get_text(&source)?, "bazzite-stable-amd64.iso").ok_or("no checksum found")?;
            Ok(Resolved { url, file: "bazzite-stable-amd64.iso".into(), sha256: sha, label: "Bazzite (stable)".into(), source })
        }
        "popos" => {
            // newest Pop!_OS release: try Ubuntu-style versions from next year downwards
            let yy = jiff::ZonedDateTime::now().year() as i32 % 100 + 1;
            for y in (22..=yy).rev() {
                for m in ["10", "04"] {
                    let source = format!("https://api.pop-os.org/builds/{y}.{m}/intel?arch=amd64");
                    let Ok(text) = get_text(&source) else { continue };
                    let Ok(b) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
                    let Some(url) = b["url"].as_str().filter(|u| u.starts_with("https://iso.pop-os.org/")) else { continue };
                    return Ok(Resolved { file: url.rsplit('/').next().unwrap_or_default().into(), url: url.into(),
                        sha256: b["sha_sum"].as_str().unwrap_or_default().to_lowercase(),
                        label: format!("Pop!_OS {} (build {})", b["version"].as_str().unwrap_or("?"), b["build"].as_str().unwrap_or("?")), source });
                }
            }
            Err("no Pop!_OS build found".into())
        }
        _ => Err("unknown image".into()),
    }
}

fn file_sha(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 4 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Download the newest image to `dir`, verify it, report both checksums. `progress(done, total, label)`.
pub fn download(id: &str, dir: &Path, log: &dyn Fn(String), progress: &dyn Fn(u64, u64, String),
                cancel: &std::sync::atomic::AtomicBool) -> Result<DownloadResult, String> {
    let r = resolve(id)?;
    let ok_name = !r.file.is_empty() && r.file.ends_with(".iso") && r.file.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
    if r.sha256.len() != 64 || !ok_name {
        return Err("the project didn't publish a checksum Burrow could read - not downloading".into());
    }
    log(format!("• {}: {}", r.label, r.file));
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let finalp: PathBuf = dir.join(&r.file);
    let part = dir.join(format!("{}.part", r.file));
    let result = |actual: String, path: Option<&Path>| {
        let ok = actual == r.sha256;
        log(format!("  official SHA-256 (from {}):\n      {}", r.source, r.sha256));
        log(format!("  SHA-256 of the downloaded file:\n      {actual}"));
        log(if ok { "+ Checksum verified - they match.".into() } else { "! Checksums DON'T match - the file was deleted.".into() });
        DownloadResult { ok, path: path.map(|p| p.to_string_lossy().into()), expected: r.sha256.clone(), actual,
            source: r.source.clone(), label: r.label.clone() }
    };
    if finalp.exists() {
        progress(0, 1, format!("{}: checking the copy you already have", r.label));
        let actual = file_sha(&finalp).map_err(|e| e.to_string())?;
        if actual == r.sha256 {
            log("+ already downloaded".into());
            return Ok(result(actual, Some(&finalp)));
        }
    }
    let mut resp = ureq::get(&r.url).header("User-Agent", UA).call().map_err(|e| format!("download failed: {e}"))?;
    let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    let mut reader = resp.body_mut().with_config().limit(u64::MAX).reader();
    let mut out = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let (mut done, mut last) = (0u64, std::time::Instant::now());
    let start = std::time::Instant::now();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            drop(out);
            let _ = std::fs::remove_file(&part);
            return Err("download cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|e| { let _ = std::fs::remove_file(&part); format!("download failed: {e}") })?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        h.update(&buf[..n]);
        done += n as u64;
        if last.elapsed().as_millis() > 400 {
            last = std::time::Instant::now();
            let mbps = done as f64 / start.elapsed().as_secs_f64().max(0.1) / 1e6;
            progress(done, total.max(done), format!("{}: {:.2} of {:.2} GB · {mbps:.0} MB/s", r.label, done as f64 / 1e9, total as f64 / 1e9));
        }
    }
    drop(out);
    let actual = hex::encode(h.finalize());
    if actual != r.sha256 {
        let _ = std::fs::remove_file(&part);
        return Ok(result(actual, None));
    }
    std::fs::rename(&part, &finalp).map_err(|e| e.to_string())?;
    progress(1, 1, "done".into());
    log(format!("  saved to {}", finalp.display()));
    Ok(result(actual, Some(&finalp)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn checksum_lines() {
        let t = "aaaa  x\n01bcdcf01af2f7d58f2794899c834770d25c9bfc945bd092b32bb66672a4a216  ./Nobara.iso\n";
        assert_eq!(super::sha_from(t, "Nobara.iso").unwrap().len(), 64);
        assert!(super::sha_from(t, "other.iso").is_none());
    }

    /// Live lookup of every image (network). Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_resolve() {
        for img in super::IMAGES.iter().filter(|i| i.page.is_none()) {
            match super::resolve(img.id) {
                Ok(r) => println!("{:18} {:28} {} sha={}", img.name, r.label, r.file, &r.sha256[..12]),
                Err(e) => println!("{:18} ERROR {e}", img.name),
            }
        }
    }
}

#[cfg(test)]
mod live_download {
    /// Downloads the Arch ISO (~1.3 GB) to a temp folder and checks it. Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn arch_download() {
        let dir = std::env::temp_dir().join(format!("burrow-img-{}", std::process::id()));
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let r = super::download("arch", &dir, &|l| println!("{l}"), &|_, _, _| {}, &cancel).unwrap();
        println!("ok={} path={:?}", r.ok, r.path);
        assert!(r.ok);
        let again = super::download("arch", &dir, &|l| println!("AGAIN {l}"), &|_, _, _| {}, &cancel).unwrap();
        assert!(again.ok);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
