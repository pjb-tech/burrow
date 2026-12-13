//! Updates straight from Burrow's GitHub Releases. Burrow downloads the file for how it was installed (AppImage,
//! Windows installer or portable EXE), checks it against the release's SHA256SUMS.txt and only then swaps it in or
//! runs it. Only URLs under Burrow's own release download path are ever fetched, and SHA256SUMS.txt must carry
//! Burrow's ed25519 signature (SHA256SUMS.txt.sig), so a hijacked GitHub account can't push a fake update.

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const RELEASES_API: &str = "https://api.github.com/repos/pjb-tech/burrow/releases?per_page=10";
pub const RELEASES_PAGE: &str = "https://github.com/pjb-tech/burrow/releases/";
const DOWNLOAD_PREFIX: &str = "https://github.com/pjb-tech/burrow/releases/download/";
const UA: &str = "Burrow (update check)";
const MAX_SIZE: u64 = 400 * 1024 * 1024;
/// Public half of Burrow's update signing key (ed25519). The private half never goes in the repo.
const UPDATE_KEY: &str = "417b743daaf014d0abcf4ba31302c78589b830c1118ae9217ad564066d12b171";

/// True when `sig` is Burrow's signature of `data`.
fn signed(data: &[u8], sig: &[u8]) -> bool {
    let key = hex::decode(UPDATE_KEY).unwrap_or_default();
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(data, sig).is_ok()
}

/// How this copy of Burrow was installed, which decides what an update downloads and how it is put in place.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // each OS only builds its own variants
pub enum Kind {
    /// Linux AppImage at this path: replaced in place.
    AppImage(PathBuf),
    /// Windows, installed with the setup.exe: the new installer is run.
    Installed,
    /// Windows portable EXE at this path: swapped (the running EXE is renamed to .old).
    Portable(PathBuf),
    /// Built from source, a distro package, another CPU...: only the release page is offered.
    Manual,
}

pub fn kind() -> Kind {
    if !cfg!(target_arch = "x86_64") {
        return Kind::Manual;
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(p) = std::env::var_os("APPIMAGE").map(PathBuf::from) {
            if p.is_absolute() && p.is_file() {
                return Kind::AppImage(p);
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(exe) = std::env::current_exe() {
            let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
            return if dir.join("uninstall.exe").is_file() { Kind::Installed } else { Kind::Portable(exe) };
        }
    }
    Kind::Manual
}

impl Kind {
    /// End of the release file name for this kind (names come from the release workflow).
    fn suffix(&self) -> Option<&'static str> {
        match self {
            Kind::AppImage(_) => Some("_amd64.AppImage"),
            Kind::Installed => Some("_x64-setup.exe"),
            Kind::Portable(_) => Some("-portable.exe"),
            Kind::Manual => None,
        }
    }
    pub fn label(&self) -> Option<&'static str> {
        match self {
            Kind::AppImage(_) => Some("appimage"),
            Kind::Installed => Some("installer"),
            Kind::Portable(_) => Some("portable"),
            Kind::Manual => None,
        }
    }
}

pub fn version_tuple(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

#[derive(Clone, Debug)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub page: String,
    pub assets: Vec<Asset>,
}

/// Newest non-draft release (pre-releases included).
pub fn latest() -> Result<Release, String> {
    let mut resp = ureq::get(RELEASES_API).header("User-Agent", UA)
        .header("Accept", "application/vnd.github+json").call().map_err(|e| match e {
            ureq::Error::StatusCode(404) => "couldn't find Burrow's releases on GitHub".to_string(),
            e => format!("couldn't check for updates: {e}"),
        })?;
    let text = resp.body_mut().with_config().limit(8 * 1024 * 1024).read_to_string().map_err(|e| e.to_string())?;
    parse_releases(&text)
}

fn parse_releases(text: &str) -> Result<Release, String> {
    let list: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    list.as_array().into_iter().flatten()
        .filter(|r| r["draft"] != true)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.to_string();
            let page = r["html_url"].as_str().filter(|u| u.starts_with(RELEASES_PAGE)).unwrap_or(RELEASES_PAGE).to_string();
            let assets = r["assets"].as_array().into_iter().flatten().filter_map(|a| Some(Asset {
                name: a["name"].as_str()?.to_string(),
                url: a["browser_download_url"].as_str()?.to_string(),
            })).collect();
            Some(Release { tag, page, assets })
        })
        .max_by_key(|r| version_tuple(&r.tag))
        .ok_or("no releases found".into())
}

fn safe_name(n: &str) -> bool {
    !n.is_empty() && n.len() < 128 && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) && !n.starts_with('.')
}

/// The asset with this exact name or suffix, only if it is served from this release's own download path.
fn find(r: &Release, matches: impl Fn(&str) -> bool) -> Option<&Asset> {
    let tag_ok = safe_name(&r.tag);
    r.assets.iter().find(|a| {
        tag_ok && safe_name(&a.name) && matches(&a.name) && a.url == format!("{DOWNLOAD_PREFIX}{}/{}", r.tag, a.name)
    })
}

pub fn asset_for<'a>(r: &'a Release, k: &Kind) -> Option<&'a Asset> {
    let suffix = k.suffix()?;
    find(r, |n| n.starts_with("Burrow") && n.ends_with(suffix))
}

/// What's waiting after a successful download: restart into the new AppImage/EXE, or run the installer.
static PENDING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[derive(Serialize)]
pub struct Ready {
    pub version: String,
    /// "restart" or "installer"
    pub next: String,
}

fn get(url: &str) -> Result<ureq::http::Response<ureq::Body>, String> {
    if !url.starts_with(DOWNLOAD_PREFIX) {
        return Err("not a Burrow release download".into());
    }
    ureq::get(url).header("User-Agent", UA).call().map_err(|e| format!("download failed: {e}"))
}

/// Download, verify and put the update in place. Nothing replaces the running Burrow until the checksum matches.
pub fn install(log: &dyn Fn(String), progress: &dyn Fn(u64, u64, String), cancel: &AtomicBool) -> Result<Ready, String> {
    // two downloads at once would write the same .part file and spoil each other
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_one) = ONE.try_lock() else { return Err("an update is already downloading".into()) };
    let k = kind();
    let r = latest()?;
    let version = r.tag.trim_start_matches('v').to_string();
    if version_tuple(&r.tag) <= version_tuple(env!("CARGO_PKG_VERSION")) {
        return Err("you already have the newest version".into());
    }
    let asset = asset_for(&r, &k).ok_or("this release has no download for how Burrow is installed here - use the release page")?;
    let sums_asset = find(&r, |n| n == "SHA256SUMS.txt").ok_or("this release has no SHA256SUMS.txt - not updating")?;
    let sig_asset = find(&r, |n| n == "SHA256SUMS.txt.sig").ok_or("this release isn't signed - not updating")?;
    log(format!("• Updating to Burrow {version}: {}", asset.name));

    let sums = get(&sums_asset.url)?.body_mut().with_config().limit(64 * 1024).read_to_string().map_err(|e| e.to_string())?;
    let sig = get(&sig_asset.url)?.body_mut().with_config().limit(1024).read_to_vec().map_err(|e| e.to_string())?;
    if !signed(sums.as_bytes(), &sig) {
        return Err("SHA256SUMS.txt isn't signed by Burrow - not updating".into());
    }
    log("+ Release signature verified.".into());
    let expected = crate::images::sha_from(&sums, &asset.name).ok_or("SHA256SUMS.txt doesn't list this file - not updating")?;

    // where the download goes: next to the file it replaces (so the swap is a rename), or a temp folder for the installer
    let dir = match &k {
        Kind::AppImage(p) | Kind::Portable(p) => p.parent().map(Path::to_path_buf).ok_or("bad path")?,
        Kind::Installed => std::env::temp_dir().join("burrow-update"),
        Kind::Manual => unreachable!("no asset for Manual"),
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("{}.part", asset.name));
    let actual = download(&asset.url, &part, &version, progress, cancel)
        .inspect_err(|_| { let _ = std::fs::remove_file(&part); })?;
    log(format!("  SHA-256 from the release's SHA256SUMS.txt:\n      {expected}"));
    log(format!("  SHA-256 of the downloaded file:\n      {actual}"));
    if actual != expected {
        let _ = std::fs::remove_file(&part);
        return Err("checksums DON'T match - the download was deleted and nothing was changed".into());
    }
    log("+ Checksum verified - they match.".into());

    let (target, next) = match &k {
        Kind::AppImage(p) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
            }
            // the running AppImage keeps its old (already open) file; the new one takes its name
            std::fs::rename(&part, p).map_err(|e| e.to_string())?;
            (p.clone(), "restart")
        }
        Kind::Portable(p) => {
            let old = p.with_extension("old");
            let _ = std::fs::remove_file(&old);
            std::fs::rename(p, &old).map_err(|e| format!("couldn't move the running Burrow aside: {e}"))?;
            if let Err(e) = std::fs::rename(&part, p) {
                let _ = std::fs::rename(&old, p);
                return Err(format!("couldn't put the new Burrow in place: {e}"));
            }
            (p.clone(), "restart")
        }
        Kind::Installed => {
            let setup = dir.join(&asset.name);
            let _ = std::fs::remove_file(&setup);
            std::fs::rename(&part, &setup).map_err(|e| e.to_string())?;
            (setup, "installer")
        }
        Kind::Manual => unreachable!(),
    };
    log(format!("  ready: {}", target.display()));
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some(target);
    Ok(Ready { version, next: next.into() })
}

fn download(url: &str, part: &Path, version: &str, progress: &dyn Fn(u64, u64, String), cancel: &AtomicBool) -> Result<String, String> {
    let mut resp = get(url)?;
    let total = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    if total > MAX_SIZE {
        return Err("the download is far bigger than Burrow should be - not updating".into());
    }
    let mut reader = resp.body_mut().with_config().limit(MAX_SIZE).reader();
    let mut out = std::fs::File::create(part).map_err(|e| format!("couldn't write the update next to Burrow: {e}"))?;
    let mut h = Sha256::new();
    let (mut done, mut last) = (0u64, std::time::Instant::now());
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("update cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|e| format!("download failed: {e}"))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        h.update(&buf[..n]);
        done += n as u64;
        if last.elapsed().as_millis() > 300 {
            last = std::time::Instant::now();
            progress(done, total.max(done), format!("Burrow {version}: {:.1} of {:.1} MB", done as f64 / 1e6, total as f64 / 1e6));
        }
    }
    out.sync_all().map_err(|e| e.to_string())?;
    Ok(hex::encode(h.finalize()))
}

/// Start the new Burrow (or its installer). The caller then exits.
pub fn launch_pending() -> Result<(), String> {
    let p = PENDING.lock().unwrap_or_else(|e| e.into_inner()).clone().ok_or("no update is waiting")?;
    let mut c = std::process::Command::new(&p);
    // don't hand the old AppImage's library paths to the new one
    for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "LD_LIBRARY_PATH", "GDK_PIXBUF_MODULE_FILE", "GIO_MODULE_DIR",
              "GTK_PATH", "GSETTINGS_SCHEMA_DIR"] {
        c.env_remove(v);
    }
    c.spawn().map(|_| ()).map_err(|e| format!("couldn't start {}: {e}", p.display()))
}

/// After a portable update, remove the previous EXE (it couldn't be deleted while it was running).
pub fn clean_old() {
    if let Kind::Portable(p) = kind() {
        let old = p.with_extension("old");
        for _ in 0..10 {
            if !old.exists() || std::fs::remove_file(&old).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(version_tuple("v0.3.10") > version_tuple("0.3.2"));
        assert!(version_tuple("v1.0.0") > version_tuple("0.9.9"));
        assert_eq!(version_tuple("v0.3.2"), version_tuple("0.3.2"));
    }

    fn release(json: &str) -> Release {
        parse_releases(json).unwrap()
    }

    const SAMPLE: &str = r#"[
      {"tag_name":"v0.3.2","draft":false,"html_url":"https://github.com/pjb-tech/burrow/releases/tag/v0.3.2","assets":[]},
      {"tag_name":"v0.4.0","draft":false,"html_url":"https://github.com/pjb-tech/burrow/releases/tag/v0.4.0","assets":[
        {"name":"Burrow_0.4.0_amd64.AppImage","browser_download_url":"https://github.com/pjb-tech/burrow/releases/download/v0.4.0/Burrow_0.4.0_amd64.AppImage"},
        {"name":"Burrow_0.4.0_x64-setup.exe","browser_download_url":"https://evil.example/Burrow_0.4.0_x64-setup.exe"},
        {"name":"Burrow-0.4.0-portable.exe","browser_download_url":"https://github.com/pjb-tech/burrow/releases/download/v0.3.2/Burrow-0.4.0-portable.exe"},
        {"name":"SHA256SUMS.txt","browser_download_url":"https://github.com/pjb-tech/burrow/releases/download/v0.4.0/SHA256SUMS.txt"}]},
      {"tag_name":"v9.0.0","draft":true,"html_url":"https://github.com/pjb-tech/burrow/releases/tag/v9.0.0","assets":[]}
    ]"#;

    #[test]
    fn picks_newest_published_release() {
        let r = release(SAMPLE);
        assert_eq!(r.tag, "v0.4.0");
    }

    #[test]
    fn only_assets_from_the_releases_own_download_path() {
        let r = release(SAMPLE);
        assert!(asset_for(&r, &Kind::AppImage(PathBuf::from("/x/a.AppImage"))).is_some());
        // another host, or another release's path, is refused
        assert!(asset_for(&r, &Kind::Installed).is_none());
        assert!(asset_for(&r, &Kind::Portable(PathBuf::from("C:/b.exe"))).is_none());
        assert!(asset_for(&r, &Kind::Manual).is_none());
        assert!(find(&r, |n| n == "SHA256SUMS.txt").is_some());
    }

    #[test]
    fn odd_names_are_refused() {
        for bad in ["", "../x.AppImage", ".hidden", "a b.exe", "a/b.exe"] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name("Burrow_0.4.0_amd64.AppImage"));
    }

    #[test]
    fn signature_check_refuses_anything_else() {
        assert!(!signed(b"x", &[0u8; 64]));
        assert!(!signed(b"x", b""));
        // made with Burrow's real key: a genuine signature passes, one changed byte in the file doesn't
        let sig = hex::decode("e692985bf5ef8650bbe5b613007ce7133e087069cb8fe8800839b018ce37d766ee953875dc4714de8b2e61da72647ab11ef5f9e5b58a7d8834546e9100ffde0f").unwrap();
        assert!(signed(b"burrow signature test\n", &sig));
        assert!(!signed(b"burrow signature test!", &sig));
    }

    #[test]
    fn only_downloads_from_burrow_releases() {
        assert!(get("https://evil.example/x").is_err());
        assert!(get("http://github.com/pjb-tech/burrow/releases/download/v1/x").is_err());
    }
}
