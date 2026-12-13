//! Online backups. Proton Drive goes through Proton's official Proton Drive CLI; every other service goes through
//! rclone, with Burrow's OWN rclone config file (separate from any rclone setup the user has). Burrow never sees cloud
//! passwords (sign-in happens in the browser or in the tool's own prompts in a terminal), and only ever COPIES to the
//! cloud - deleting locally never deletes there.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Serialize, Clone, Debug)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    /// rclone backend type
    pub kind: &'static str,
    /// true = signs in through the web browser (OAuth); false = rclone asks for details in the terminal
    pub browser: bool,
    pub hint: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider { id: "gdrive", name: "Google Drive", kind: "drive", browser: true,
        hint: "Signs in through your browser. Burrow can only see files it created there." },
    Provider { id: "proton", name: "Proton Drive", kind: "proton-cli", browser: true,
        hint: "Uses Proton's official Proton Drive CLI and signs in through your browser. Proton encrypts everything end to end." },
    Provider { id: "onedrive", name: "OneDrive", kind: "onedrive", browser: true,
        hint: "Signs in through your browser; then pick 'OneDrive Personal' when asked." },
    Provider { id: "dropbox", name: "Dropbox", kind: "dropbox", browser: true, hint: "Signs in through your browser." },
    Provider { id: "pcloud", name: "pCloud", kind: "pcloud", browser: true, hint: "Signs in through your browser." },
    Provider { id: "mega", name: "MEGA", kind: "mega", browser: false,
        hint: "rclone asks for your MEGA email and password in the terminal." },
    Provider { id: "webdav", name: "Nextcloud / WebDAV", kind: "webdav", browser: false,
        hint: "rclone asks for the server address (e.g. https://cloud.example.com/remote.php/dav/files/you), vendor and login." },
    Provider { id: "b2", name: "Backblaze B2", kind: "b2", browser: false,
        hint: "rclone asks for your B2 key ID and application key." },
    Provider { id: "s3", name: "S3 (AWS, Wasabi, Cloudflare R2...)", kind: "s3", browser: false,
        hint: "rclone asks which S3 provider, your access keys and the region/endpoint." },
];

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Destination {
    /// rclone remote Burrow writes to (the encrypted one when encrypted)
    pub remote: String,
    pub provider: String,
    pub encrypted: bool,
    /// upload each new backup automatically
    pub auto: bool,
}

pub fn conf() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("rclone.conf")
}

pub fn rclone() -> Option<String> {
    if crate::system::on_path("rclone") { Some("rclone".into()) } else { None }
}

fn rc() -> Command {
    let mut c = crate::system::cmd("rclone");
    c.arg("--config").arg(conf());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

pub fn remotes() -> Vec<String> {
    rc().arg("listremotes").output().map(|o| {
        String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().trim_end_matches(':').to_string())
            .filter(|l| !l.is_empty()).collect()
    }).unwrap_or_default()
}

fn shq(s: &str) -> String {
    if cfg!(windows) { format!("\"{}\"", s.replace('"', "")) } else { format!("'{}'", s.replace('\'', "'\\''")) }
}

/// The terminal command that signs in to a provider and saves it as remote "burrow-<id>".
pub fn signin_command(p: &Provider) -> String {
    let conf = shq(&conf().to_string_lossy());
    let extra = match p.id {
        "gdrive" => " scope=drive.file",
        _ => "",
    };
    let all = if p.browser { "" } else { " --all" };
    format!("rclone config create burrow-{} {}{extra}{all} --config {conf}", p.id, p.kind)
}

// rclone stores passwords "obscured" (AES-CTR with rclone's fixed key, base64url). This is the same
// encoding as `rclone obscure`, done here so the passphrase never appears on a command line.
const RCLONE_KEY: [u8; 32] = [
    0x9c, 0x93, 0x5b, 0x48, 0x73, 0x0a, 0x55, 0x4d, 0x6b, 0xfd, 0x7c, 0x63, 0xc8, 0x86, 0xa9, 0x2b,
    0xd3, 0x90, 0x19, 0x8e, 0xb8, 0x12, 0x8a, 0xfb, 0xf4, 0xde, 0x16, 0x2b, 0x8b, 0x95, 0xf6, 0x38,
];

pub fn obscure(secret: &str) -> String {
    use aes::cipher::{KeyIvInit, StreamCipher};
    use base64::Engine;
    type Ctr = ctr::Ctr128BE<aes::Aes256>;
    let mut iv = [0u8; 16];
    getrandom::fill(&mut iv).expect("random IV");
    let mut buf = secret.as_bytes().to_vec();
    Ctr::new(&RCLONE_KEY.into(), &iv.into()).apply_keystream(&mut buf);
    let mut out = iv.to_vec();
    out.extend(buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(out)
}

/// Add an encryption layer over "burrow-<id>": files are encrypted with the passphrase before upload.
pub fn add_encryption(base: &str, passphrase: &str) -> Result<String, String> {
    if passphrase.chars().count() < 8 {
        return Err("use a passphrase of at least 8 characters".into());
    }
    let name = format!("{base}-encrypted");
    let section = format!(
        "\n[{name}]\ntype = crypt\nremote = {base}:Burrow-encrypted\nfilename_encryption = standard\n\
         directory_name_encryption = true\npassword = {}\n",
        obscure(passphrase)
    );
    let path = conf();
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if text.contains(&format!("[{name}]")) {
        return Err(format!("{name} already exists - remove it first to change its passphrase"));
    }
    text.push_str(&section);
    write_private(&path, &text)?;
    Ok(name)
}

/// Does this remote actually work (signed in, reachable)? rclone writes a remote's entry BEFORE the sign-in
/// finishes, so a cancelled sign-in leaves an entry without a login - this catches that.
pub fn usable(remote: &str) -> bool {
    let Ok(mut child) = rc().args(["lsf", &format!("{remote}:"), "--max-depth", "1", "--dirs-only", "--contimeout", "15s"])
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(45);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(300)),
            _ => {
                let _ = child.kill();
                return false;
            }
        }
    }
}

/// Run a command with a time limit; its output if it succeeded.
fn output_within(mut c: Command, secs: u64) -> Option<String> {
    use std::io::Read;
    c.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = c.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || { let mut s = String::new(); let _ = out.read_to_string(&mut s); s });
    let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = reader.join().ok()?;
                return status.success().then_some(text);
            }
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// The result of a live connection check, shown next to each online backup.
#[derive(Serialize, Debug)]
pub struct Account {
    pub connected: bool,
    /// who is signed in (an email, login or server), when the service tells
    pub account: Option<String>,
    /// why it isn't connected
    pub detail: String,
}

impl Account {
    fn down(detail: &str) -> Self {
        Account { connected: false, account: None, detail: detail.into() }
    }
}

/// The signed-in account in a service's JSON: an email first (Proton's "ownedBy", rclone's "Email"), else a login.
pub(crate) fn account_from_json(v: &serde_json::Value) -> Option<String> {
    fn email(v: &serde_json::Value) -> Option<String> {
        match v {
            serde_json::Value::Object(m) => {
                if let Some(e) = m.get("ownedBy").and_then(|o| o.get("email")).and_then(|e| e.as_str()) {
                    return Some(e.to_string());
                }
                for (k, val) in m {
                    if k.eq_ignore_ascii_case("email") {
                        if let Some(e) = val.as_str().filter(|e| e.contains('@')) {
                            return Some(e.to_string());
                        }
                    }
                }
                m.values().find_map(email)
            }
            serde_json::Value::Array(a) => a.iter().find_map(email),
            _ => None,
        }
    }
    fn login(v: &serde_json::Value) -> Option<String> {
        let m = v.as_object()?;
        ["login", "username", "user", "displayname", "name"].iter().find_map(|want| {
            m.iter().find(|(k, _)| k.eq_ignore_ascii_case(want)).and_then(|(_, v)| v.as_str()).filter(|s| !s.is_empty()).map(String::from)
        })
    }
    email(v).or_else(|| login(v))
}

/// Parse a JSON object, a JSON array, or one JSON value per line (the Proton CLI prints lists that way).
fn parse_json_loose(text: &str) -> Vec<serde_json::Value> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        return vec![v];
    }
    text.lines().filter_map(|l| serde_json::from_str(l.trim().trim_end_matches(',')).ok()).collect()
}

/// Who's signed in, from the remote's config - only these harmless fields, never passwords, tokens or keys.
pub(crate) fn account_from_config(conf_text: &str) -> Option<String> {
    let mut f = std::collections::HashMap::new();
    for line in conf_text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            f.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    let get = |k: &str| f.get(k).filter(|v| !v.is_empty()).cloned();
    match (get("user"), get("url")) {
        (Some(u), Some(url)) => Some(format!("{u} at {url}")),
        (Some(u), None) => Some(u),
        (None, Some(url)) => Some(url),
        _ => match (get("provider"), get("endpoint").or_else(|| get("region"))) {
            (Some(p), Some(e)) => Some(format!("{p} ({e})")),
            (Some(p), None) => Some(p),
            _ => None,
        },
    }
}

/// Live check: is this online backup really connected, and to which account?
pub fn check(remote: &str) -> Account {
    if remote == proton::REMOTE {
        return proton::check();
    }
    if rclone().is_none() {
        return Account::down("rclone isn't installed");
    }
    let base = remote.trim_end_matches("-encrypted");
    // userinfo asks the service itself, so success also proves the sign-in works
    let mut c = rc();
    c.args(["config", "userinfo", &format!("{base}:"), "--json"]);
    if let Some(text) = output_within(c, 45) {
        let account = parse_json_loose(&text).iter().find_map(account_from_json);
        return Account { connected: true, account, detail: String::new() };
    }
    // some services (S3, B2, WebDAV...) have no user info: check the connection, then name the login from the config
    if !usable(remote) {
        return Account::down("couldn't reach it - the sign-in may have expired, or you're offline");
    }
    let mut c = rc();
    c.args(["config", "show", base]);
    let account = output_within(c, 15).and_then(|t| account_from_config(&t));
    Account { connected: true, account, detail: String::new() }
}

/// Remove a remote (and its encrypted layer) from Burrow's rclone config. Cloud files are NOT deleted.
pub fn remove(remote: &str) -> Result<(), String> {
    let base = remote.trim_end_matches("-encrypted");
    for r in [format!("{base}-encrypted"), base.to_string()] {
        let _ = rc().args(["config", "delete", &r]).output();
    }
    Ok(())
}

fn write_private(path: &Path, text: &str) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn target(d: &Destination) -> String {
    if d.encrypted { format!("{}:", d.remote) } else { format!("{}:Burrow", d.remote) }
}

/// Run a command and log its output (stdout and stderr) line by line; true if it succeeded.
fn stream(mut c: Command, log: &dyn Fn(String)) -> bool {
    use std::io::{BufRead, BufReader};
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let Ok(mut child) = c.spawn() else {
        log("! couldn't start the upload tool".into());
        return false;
    };
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).for_each(|l| { let _ = tx.send(l); })));
    }
    if let Some(err) = child.stderr.take() {
        let tx = tx.clone();
        readers.push(std::thread::spawn(move || BufReader::new(err).lines().map_while(Result::ok).for_each(|l| { let _ = tx.send(l); })));
    }
    drop(tx);
    for line in rx {
        let l = line.trim();
        if !l.is_empty() {
            log(format!("    {l}"));
        }
    }
    readers.into_iter().for_each(|r| { let _ = r.join(); });
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Proton Drive through Proton's official CLI (https://proton.me/support/drive-cli). Proton encrypts end to end, so
/// Burrow adds no encryption layer. The CLI keeps its sign-in in the system keyring (shared by every copy of the CLI
/// on this PC), so Burrow never signs out - that would sign out other apps using it too.
pub mod proton {
    use super::stream;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    /// The destination name Burrow stores for Proton Drive.
    pub const REMOTE: &str = "burrow-proton";
    const INDEX: &str = "https://proton.me/download/drive/cli/index.html";
    const ROOT: &str = "/my-files/Burrow";

    fn exe_name() -> &'static str {
        if cfg!(windows) { "proton-drive.exe" } else { "proton-drive" }
    }

    fn tools_dir() -> PathBuf {
        dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("bin")
    }

    /// Burrow's own copy, else one already on PATH.
    pub fn exe() -> Option<PathBuf> {
        let mine = tools_dir().join(exe_name());
        if mine.is_file() {
            return Some(mine);
        }
        crate::system::on_path("proton-drive").then(|| PathBuf::from("proton-drive"))
    }

    #[cfg_attr(not(windows), allow(unused_mut))]
    fn cmd(exe: &Path) -> Command {
        let mut c = crate::system::cmd(exe);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c
    }

    /// The download for this PC and its SHA-512, read from Proton's download page.
    pub(crate) fn find_download(page: &str) -> Option<(String, String, String)> {
        let plat = if cfg!(windows) { "windows-x64" } else { "linux-x64" };
        let re = regex_lite::Regex::new(&format!(
            r"https://proton\.me/download/drive/cli/([0-9]+(?:\.[0-9]+)*)/{plat}/{}",
            regex_lite::escape(exe_name())
        )).ok()?;
        let m = re.captures(page)?;
        let whole = m.get(0)?;
        // the musl build's URL also contains "linux-x64"... only an exact path segment counts
        if page[whole.end()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-') {
            return None;
        }
        let sha = regex_lite::Regex::new(r"\b[0-9a-f]{128}\b").ok()?.find(&page[whole.end()..])?.as_str().to_string();
        Some((whole.as_str().to_string(), m[1].to_string(), sha))
    }

    /// Download Proton's CLI from proton.me and check it against the SHA-512 Proton lists for it.
    pub fn install(log: &dyn Fn(String)) -> Result<(), String> {
        use sha2::{Digest, Sha512};
        if !cfg!(target_arch = "x86_64") {
            return Err("Burrow installs the Proton Drive CLI on x64 PCs only - install it from proton.me yourself".into());
        }
        log("- Getting Proton's official Proton Drive CLI from proton.me".into());
        let get = |url: &str, limit: u64| -> Result<Vec<u8>, String> {
            let mut r = ureq::get(url).header("User-Agent", "Burrow").call().map_err(|e| format!("couldn't reach proton.me: {e}"))?;
            r.body_mut().with_config().limit(limit).read_to_vec().map_err(|e| e.to_string())
        };
        let page = String::from_utf8_lossy(&get(INDEX, 4 << 20)?).to_string();
        let (url, version, want) = find_download(&page).ok_or("couldn't find the Proton Drive CLI for this PC (and its SHA-512) on proton.me")?;
        let data = get(&url, 400 << 20)?;
        let got = hex::encode(Sha512::digest(&data));
        if got != want {
            return Err("the download doesn't match the SHA-512 on Proton's page - not installing".into());
        }
        let dir = tools_dir();
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let tmp = dir.join(format!("{}.new", exe_name()));
        std::fs::write(&tmp, &data).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        }
        std::fs::rename(&tmp, dir.join(exe_name())).map_err(|e| e.to_string())?;
        log(format!("+ Proton Drive CLI {version} installed (SHA-512 matches Proton's page)"));
        Ok(())
    }

    /// Signed in and reachable (listing the top folder works).
    pub fn signed_in() -> bool {
        exe().is_some_and(|e| cmd(&e).args(["filesystem", "list", "/my-files"])
            .stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
    }

    /// Live check: the account comes from the owner of the top folder ("ownedBy"), else of a file in it.
    pub fn check() -> super::Account {
        let Some(e) = exe() else { return super::Account::down("the Proton Drive CLI isn't installed") };
        let mut c = cmd(&e);
        c.args(["filesystem", "info", "/my-files", "--json"]);
        let Some(text) = super::output_within(c, 45) else {
            return super::Account::down("not signed in, or offline - add Proton Drive again to sign in");
        };
        let mut account = super::parse_json_loose(&text).iter().find_map(super::account_from_json);
        if account.is_none() {
            let mut c = cmd(&e);
            c.args(["filesystem", "list", "/my-files", "--json"]);
            account = super::output_within(c, 45).and_then(|t| super::parse_json_loose(&t).iter().find_map(super::account_from_json));
        }
        super::Account { connected: true, account, detail: String::new() }
    }

    /// The terminal command for Proton's browser sign-in.
    pub fn signin_command() -> Option<String> {
        exe().map(|e| format!("{} auth login", super::shq(&e.to_string_lossy())))
    }

    fn create_folder(e: &Path, parent: &str, name: &str) {
        // fails harmlessly when it already exists
        let _ = cmd(e).args(["filesystem", "create-folder", parent, name]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    /// What to upload: each PC's snapshot folders (never changed once made - existing ones are skipped, as Proton asks
    /// for heavy use) and the small profiles/shared folders (replaced, since they change). Safety copies stay local.
    pub(crate) fn plan(burrow: &Path) -> (Vec<(String, Vec<PathBuf>)>, Vec<PathBuf>) {
        let mut hosts = Vec::new();
        let mut small = Vec::new();
        for entry in std::fs::read_dir(burrow).into_iter().flatten().flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !p.is_dir() || entry.file_type().is_ok_and(|t| t.is_symlink()) {
                continue;
            }
            if name == "profiles" || name == "shared" {
                small.push(p);
                continue;
            }
            let snaps: Vec<PathBuf> = std::fs::read_dir(&p).into_iter().flatten().flatten()
                .filter(|s| s.file_name() != "safety" && s.file_type().is_ok_and(|t| t.is_dir()))
                .map(|s| s.path()).collect();
            if !snaps.is_empty() {
                hosts.push((name, snaps));
            }
        }
        hosts.sort();
        small.sort();
        (hosts, small)
    }

    pub fn upload(local_root: &Path, log: &dyn Fn(String)) -> bool {
        log("• Uploading to Proton Drive (end-to-end encrypted by Proton)".into());
        let Some(e) = exe() else {
            log("! the Proton Drive CLI isn't installed - add Proton Drive again".into());
            return false;
        };
        if !signed_in() {
            log("! Proton Drive: not signed in (or offline) - add Proton Drive again to sign in".into());
            return false;
        }
        let (hosts, small) = plan(&local_root.join("Burrow"));
        create_folder(&e, "/my-files", "Burrow");
        let mut ok = true;
        for (host, snaps) in &hosts {
            create_folder(&e, ROOT, host);
            let mut c = cmd(&e);
            c.args(["filesystem", "upload", "-f", "skip", "-d", "merge"]).args(snaps).arg(format!("{ROOT}/{host}"));
            ok &= stream(c, log);
        }
        if !small.is_empty() {
            let mut c = cmd(&e);
            c.args(["filesystem", "upload", "-f", "replace", "-d", "merge"]).args(&small).arg(ROOT);
            ok &= stream(c, log);
        }
        log(if ok { "    + uploaded".into() } else { "    ! upload failed - see above".into() });
        ok
    }

    /// Copy everything from Proton Drive into the local backup folder; files you already have are kept.
    pub fn download(local_root: &Path, log: &dyn Fn(String)) -> bool {
        log("• Downloading from Proton Drive".into());
        let Some(e) = exe() else {
            log("! the Proton Drive CLI isn't installed - add Proton Drive again".into());
            return false;
        };
        let mut c = cmd(&e);
        c.args(["filesystem", "download", "-f", "skip", "-d", "merge", ROOT]).arg(local_root);
        let ok = stream(c, log);
        log(if ok { "    + downloaded - the snapshots are in the Restore list now".into() } else { "    ! download failed - see above".into() });
        ok
    }
}

/// Copy the local Burrow folder up. Never deletes anything in the cloud.
pub fn upload(local_root: &Path, d: &Destination, log: &dyn Fn(String)) -> bool {
    if d.remote == proton::REMOTE {
        return proton::upload(local_root, log);
    }
    log(format!("• Uploading to {} ({})", d.provider, if d.encrypted { "encrypted" } else { "not encrypted" }));
    let mut c = rc();
    c.args(["copy", &local_root.join("Burrow").to_string_lossy(), &target(d), "--stats-one-line", "--stats", "5s",
        "--exclude", "safety/**", "-v"]);
    let ok = stream(c, log);
    log(if ok { "    + uploaded".into() } else { "    ! upload failed - see above".into() });
    ok
}

/// Copy snapshots and profiles from the cloud into the local backup folder (merging).
pub fn download(local_root: &Path, d: &Destination, log: &dyn Fn(String)) -> bool {
    if d.remote == proton::REMOTE {
        return proton::download(local_root, log);
    }
    log(format!("• Downloading from {}", d.provider));
    let mut c = rc();
    c.args(["copy", &target(d), &local_root.join("Burrow").to_string_lossy(), "--stats-one-line", "--stats", "5s", "-v"]);
    let ok = stream(c, log);
    log(if ok { "    + downloaded - the snapshots are in the Restore list now".into() } else { "    ! download failed - see above".into() });
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_names() {
        let proton = serde_json::json!({"name": {"ok": true, "value": "My files"}, "keyAuthor": {"ok": true, "value": "a@x.me"},
            "ownedBy": {"email": "me@proton.me"}});
        assert_eq!(account_from_json(&proton).as_deref(), Some("me@proton.me"));
        let lines = "[\n{\"type\":\"folder\",\"ownedBy\":{\"email\":\"me@proton.me\"}},\n{\"type\":\"file\"}\n]";
        assert_eq!(parse_json_loose(lines).iter().find_map(account_from_json).as_deref(), Some("me@proton.me"));
        let gdrive = serde_json::json!({"DisplayName": "Me", "Email": "me@gmail.com"});
        assert_eq!(account_from_json(&gdrive).as_deref(), Some("me@gmail.com"));
        assert_eq!(account_from_json(&serde_json::json!({"Login": "me"})).as_deref(), Some("me"));
        // config: only harmless fields, never the password
        let webdav = "[burrow-webdav]\ntype = webdav\nurl = https://cloud.example.com/dav\nuser = me\npass = OBSCURED\n";
        assert_eq!(account_from_config(webdav).as_deref(), Some("me at https://cloud.example.com/dav"));
        let s3 = "[burrow-s3]\ntype = s3\nprovider = Wasabi\naccess_key_id = AKIA\nsecret_access_key = SECRET\nendpoint = s3.wasabisys.com\n";
        assert_eq!(account_from_config(s3).as_deref(), Some("Wasabi (s3.wasabisys.com)"));
        assert_eq!(account_from_config("[burrow-b2]\ntype = b2\naccount = 123\nkey = SECRET\n"), None);
    }

    #[test]
    fn proton_download_and_checksum_from_the_page() {
        let plat = if cfg!(windows) { "windows-x64" } else { "linux-x64" };
        let name = if cfg!(windows) { "proton-drive.exe" } else { "proton-drive" };
        let sha = "ab".repeat(64);
        let page = format!("<td><a href=\"https://proton.me/download/drive/cli/0.9.0/{plat}-musl/{name}\">x</a></td><td>{}</td>\
            <td><a href=\"https://proton.me/download/drive/cli/0.9.0/{plat}/{name}\">x</a></td><td>{sha}</td>", "cd".repeat(64));
        let (url, ver, got) = proton::find_download(&page).unwrap();
        assert_eq!(url, format!("https://proton.me/download/drive/cli/0.9.0/{plat}/{name}"));
        assert_eq!((ver.as_str(), got.as_str()), ("0.9.0", sha.as_str()));
        // another host is never used
        assert!(proton::find_download(&page.replace("https://proton.me", "https://evil.example")).is_none());
    }

    /// Reads Proton's real download page (network). Run with: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_proton_download_page() {
        let mut r = ureq::get("https://proton.me/download/drive/cli/index.html").call().unwrap();
        let page = r.body_mut().read_to_string().unwrap();
        let (url, ver, sha) = proton::find_download(&page).expect("found on the page");
        println!("{ver} {url} {}", &sha[..16]);
    }

    #[test]
    fn proton_upload_plan_skips_safety_copies() {
        let t = std::env::temp_dir().join(format!("burrow-plan-{}", std::process::id()));
        for d in ["pc (linux)/2026-11-29 0400", "pc (linux)/safety/x", "profiles", "shared"] {
            std::fs::create_dir_all(t.join(d)).unwrap();
        }
        let (hosts, small) = proton::plan(&t);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].0, "pc (linux)");
        assert_eq!(hosts[0].1, vec![t.join("pc (linux)/2026-11-29 0400")]);
        assert_eq!(small, vec![t.join("profiles"), t.join("shared")]);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn obscure_decodes_back() {
        use aes::cipher::{KeyIvInit, StreamCipher};
        use base64::Engine;
        type Ctr = ctr::Ctr128BE<aes::Aes256>;
        let o = obscure("correct horse battery staple");
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(o).unwrap();
        let (iv, ct) = raw.split_at(16);
        let iv: [u8; 16] = iv.try_into().unwrap();
        let mut buf = ct.to_vec();
        Ctr::new(&RCLONE_KEY.into(), &iv.into()).apply_keystream(&mut buf);
        assert_eq!(buf, b"correct horse battery staple");
    }
}
