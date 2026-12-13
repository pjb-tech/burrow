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
    /// snapshots ("<pc folder>/<snapshot>") already uploaded here, so automatic uploads only send new ones
    #[serde(default)]
    pub uploaded: Vec<String>,
}

/// What to upload: each PC's snapshot folders that aren't in `skip` (snapshots never change once made) and the small
/// profiles/shared folders (always, since they change). Safety copies stay local.
pub(crate) fn plan(burrow: &Path, skip: &[String]) -> (Vec<(String, Vec<PathBuf>)>, Vec<PathBuf>) {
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
        let mut snaps: Vec<PathBuf> = std::fs::read_dir(&p).into_iter().flatten().flatten()
            .filter(|s| s.file_name() != "safety" && s.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|s| !skip.contains(&format!("{name}/{}", s.file_name().to_string_lossy())))
            .map(|s| s.path()).collect();
        snaps.sort();
        if !snaps.is_empty() {
            hosts.push((name, snaps));
        }
    }
    hosts.sort();
    small.sort();
    (hosts, small)
}

/// "<pc folder>/<snapshot>" for every snapshot in an upload plan.
fn keys(hosts: &[(String, Vec<PathBuf>)]) -> Vec<String> {
    hosts.iter().flat_map(|(h, snaps)| snaps.iter().map(move |s| format!("{h}/{}", s.file_name().unwrap_or_default().to_string_lossy()))).collect()
}

/// rclone filter text for one folder, with glob characters escaped.
fn glob_escape(s: &str) -> String {
    s.chars().flat_map(|c| if "\\*?[]{}".contains(c) { vec!['\\', c] } else { vec![c] }).collect()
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
    let all = if p.browser { "" } else { " --all" };
    format!("rclone config create burrow-{} {}{all} --config {conf}", p.id, p.kind)
}

// ---------- Google Drive sign-in
// rclone's shared Google app is throttled and being retired, so Google Drive signs in with Burrow's own Google app
// (put in by the release build from GitHub secrets; Google treats a desktop app's secret as not really secret, what
// protects your Drive is your own sign-in in the browser), or with the user's own Google client ID.

const GDRIVE: &str = "burrow-gdrive";

fn builtin_google() -> Option<(&'static str, &'static str)> {
    let (id, secret) = (option_env!("BURROW_GOOGLE_CLIENT_ID")?.trim(), option_env!("BURROW_GOOGLE_CLIENT_SECRET")?.trim());
    check_client(id, secret).ok().map(|_| (id, secret))
}

/// Whether this build can sign in to Google Drive with no client ID to paste.
pub fn google_builtin() -> bool {
    builtin_google().is_some()
}

pub fn check_client(id: &str, secret: &str) -> Result<(), String> {
    let ok = |s: &str| !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if !ok(id) || !id.ends_with(".apps.googleusercontent.com") {
        return Err("That doesn't look like a Google client ID (it ends in .apps.googleusercontent.com).".into());
    }
    if !ok(secret) {
        return Err("That doesn't look like a Google client secret.".into());
    }
    Ok(())
}

/// One section of an rclone config: key -> value. None when it isn't there.
fn conf_section(text: &str, name: &str) -> Option<std::collections::HashMap<String, String>> {
    let mut cur: Option<std::collections::HashMap<String, String>> = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            if cur.is_some() {
                break;
            }
            if &line[1..line.len() - 1] == name {
                cur = Some(Default::default());
            }
        } else if let (Some(m), Some((k, v))) = (cur.as_mut(), line.split_once('=')) {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    cur
}

/// The config without one section.
fn without_section(text: &str, name: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            skip = &t[1..t.len() - 1] == name;
        }
        if !skip {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// "none" (not set up), "shared" (rclone's shared Google app, being retired) or "own" (Burrow's or your own).
pub fn google_state() -> &'static str {
    match conf_section(&std::fs::read_to_string(conf()).unwrap_or_default(), GDRIVE) {
        None => "none",
        Some(m) if m.get("client_id").is_none_or(|c| c.is_empty()) => "shared",
        Some(_) => "own",
    }
}

/// Sign in to Google Drive with Burrow's Google app (`own` = None) or your own client ID.
/// Switching from rclone's shared app: the old folders are renamed "(old sign-in <date>)" first, because the new
/// sign-in only sees files it made itself, so everything is uploaded again (same passphrase). Nothing is deleted,
/// and a sign-in that doesn't finish puts everything back.
pub fn google_signin(own: Option<(&str, &str)>, log: &dyn Fn(String)) -> Result<(), String> {
    let (id, secret) = match (own, builtin_google()) {
        (Some((i, s)), _) => (i.trim(), s.trim()),
        (None, Some(b)) => b,
        (None, None) => return Err("This Burrow build has no built-in Google sign-in - use your own Google client ID.".into()),
    };
    check_client(id, secret)?;
    let before = std::fs::read_to_string(conf()).unwrap_or_default();
    let mut renamed: Vec<(String, String)> = vec![];
    if google_state() == "shared" {
        log("- Renaming the folders made with the old Google sign-in, so the new one starts clean. Nothing is deleted.".into());
        let stamp = crate::now("%Y-%m-%d");
        for dir in ["Burrow-encrypted", "Burrow"] {
            let (from, to) = (format!("{GDRIVE}:{dir}"), format!("{GDRIVE}:{dir} (old sign-in {stamp})"));
            let mut c = rc();
            c.args(["lsf", "--max-depth", "1", &from]);
            if output_within(c, 60).is_none_or(|t| t.trim().is_empty()) {
                continue;
            }
            let ok = rc().args(["moveto", &from, &to]).output().is_ok_and(|o| o.status.success());
            log(if ok { format!("    + {dir} -> {dir} (old sign-in {stamp})") } else { format!("    ! couldn't rename {dir}, it stays as it is") });
            if ok {
                renamed.push((from, to));
            }
        }
    }
    write_private(&conf(), &format!("{}\n[{GDRIVE}]\ntype = drive\nclient_id = {id}\nclient_secret = {secret}\nscope = drive.file\n",
        without_section(&before, GDRIVE)))?;
    log("• Signing in to Google Drive - a terminal window opens and your browser shows Google's sign-in.".into());
    let cmd = format!("rclone config reconnect {GDRIVE}: --auto-confirm --config {}", shq(&conf().to_string_lossy()));
    let signed_in = crate::apps::run_in_terminal(&cmd, log)
        && conf_section(&std::fs::read_to_string(conf()).unwrap_or_default(), GDRIVE).is_some_and(|m| m.contains_key("token"))
        && usable(GDRIVE);
    if !signed_in {
        write_private(&conf(), &before)?; // back to how it was
        for (from, to) in &renamed {
            if !rc().args(["moveto", to, from]).output().is_ok_and(|o| o.status.success()) {
                log(format!("! couldn't rename {to} back to {from} - rename it in Google Drive"));
            }
        }
        return Err("the Google sign-in didn't finish - nothing was changed".into());
    }
    log(if renamed.is_empty() { "+ Signed in to Google Drive".into() }
        else { "+ Google Drive uses the new sign-in. The next upload sends everything again; delete the \"(old sign-in ...)\" folders once it's done.".into() });
    Ok(())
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
    loop {
        if crate::cancelled() {
            let _ = child.kill();
            log("    ! Stopped".into());
            break;
        }
        match rx.recv_timeout(std::time::Duration::from_millis(300)) {
            Ok(line) => {
                let l = line.trim();
                if !l.is_empty() {
                    log(format!("    {l}"));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    readers.into_iter().for_each(|r| { let _ = r.join(); });
    child.wait().map(|s| s.success()).unwrap_or(false) && !crate::cancelled()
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
    /// One line of the Proton CLI's output as Burrow shows it: Proton's "[api] ...: 409/422" warnings mean "already
    /// there" while merging (normal, the CLI carries on) and are hidden; "429" means too many requests, said once a
    /// minute so it doesn't look stuck. Real failures still show (ERROR lines and the end summary).
    pub(crate) fn quiet(line: &str) -> Option<String> {
        static LAST_429: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
        let clean = regex_lite::Regex::new(r"\x1b\[[0-9;]*m").ok()?.replace_all(line, "").to_string();
        let t = clean.trim();
        if t.contains("Deleting existing draft") {
            return None; // left by a stopped upload: tidied up, not a problem
        }
        if t.contains("[api]") && (t.contains(": 409 (") || t.contains(": 422 (")) {
            return None;
        }
        if t.contains("[api]") && t.contains(": 429 (") {
            let mut last = LAST_429.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|l| l.elapsed().as_secs() < 60) {
                return None;
            }
            *last = Some(std::time::Instant::now());
            return Some("    - Proton Drive says too many requests at once - waiting a moment, then it carries on".into());
        }
        Some(clean)
    }

    pub fn signin_command() -> Option<String> {
        exe().map(|e| format!("{} auth login", super::shq(&e.to_string_lossy())))
    }

    fn create_folder(e: &Path, parent: &str, name: &str) {
        // fails harmlessly when it already exists
        let _ = cmd(e).args(["filesystem", "create-folder", parent, name]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }

    /// Upload what isn't in `skip`; the snapshots now on Proton Drive, or None when it failed.
    pub fn upload(local_root: &Path, skip: &[String], log: &dyn Fn(String)) -> Option<Vec<String>> {
        log("• Uploading to Proton Drive (end-to-end encrypted by Proton)".into());
        let Some(e) = exe() else {
            log("! the Proton Drive CLI isn't installed - add Proton Drive again".into());
            return None;
        };
        if !signed_in() {
            log("! Proton Drive: not signed in (or offline) - add Proton Drive again to sign in".into());
            return None;
        }
        let (hosts, small) = super::plan(&local_root.join("Burrow"), skip);
        create_folder(&e, "/my-files", "Burrow");
        let mut ok = true;
        for (host, snaps) in &hosts {
            create_folder(&e, ROOT, host);
            let mut c = cmd(&e);
            c.args(["filesystem", "upload", "-f", "skip", "-d", "merge"]).args(snaps).arg(format!("{ROOT}/{host}"));
            ok &= stream(c, &|l| if let Some(l) = quiet(&l) { log(l) });
        }
        if !small.is_empty() {
            let mut c = cmd(&e);
            c.args(["filesystem", "upload", "-f", "replace", "-d", "merge"]).args(&small).arg(ROOT);
            ok &= stream(c, &|l| if let Some(l) = quiet(&l) { log(l) });
        }
        log(if ok { "    + uploaded".into() } else { "    ! upload failed - see above".into() });
        ok.then(|| super::keys(&hosts))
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
        let ok = stream(c, &|l| if let Some(l) = quiet(&l) { log(l) });
        log(if ok { "    + downloaded - the snapshots are in the Restore list now".into() } else { "    ! download failed - see above".into() });
        ok
    }
}

/// Copy the local Burrow folder up, leaving out snapshots in `skip` (already there). Never deletes anything in the
/// cloud. Returns the snapshots that are now online (to remember), or None when the upload failed.
pub fn upload(local_root: &Path, d: &Destination, skip: &[String], log: &dyn Fn(String)) -> Option<Vec<String>> {
    if d.remote == proton::REMOTE {
        return proton::upload(local_root, skip, log);
    }
    log(format!("• Uploading to {} ({})", d.provider, if d.encrypted { "encrypted" } else { "not encrypted" }));
    let (hosts, _) = plan(&local_root.join("Burrow"), skip);
    let mut c = rc();
    c.args(["copy", &local_root.join("Burrow").to_string_lossy(), &target(d), "--stats-one-line", "--stats", "5s", "-v"]);
    if skip.is_empty() {
        c.args(["--exclude", "safety/**"]);
    } else {
        // only the new snapshots, plus profiles and shared settings
        for k in keys(&hosts).iter().map(|k| glob_escape(k)).chain(["profiles".into(), "shared".into()]) {
            c.args(["--include", &format!("/{k}/**")]);
        }
    }
    let ok = stream(c, log);
    log(if ok { "    + uploaded".into() } else { "    ! upload failed - see above".into() });
    ok.then(|| keys(&hosts))
}

/// Upload to several online backups at the same time; log lines are marked with the service when there's more
/// than one. Returns, per destination remote, the snapshots that are now online there.
pub fn upload_all<L: Fn(String) + Sync>(local_root: &Path, ds: &[Destination], log: &L) -> Vec<(String, Vec<String>)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = ds.iter().map(|d| sc.spawn(move || {
            let tagged = |l: String| if ds.len() > 1 { log(format!("[{}] {l}", d.provider)) } else { log(l) };
            upload(local_root, d, &d.uploaded, &tagged).map(|got| (d.remote.clone(), got))
        })).collect();
        jobs.into_iter().filter_map(|j| j.join().ok().flatten()).collect()
    })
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
    #[test]
    fn google_client_and_config_sections() {
        assert!(super::check_client("123-abc.apps.googleusercontent.com", "GOCSPX-x_y").is_ok());
        assert!(super::check_client("123-abc.example.com", "GOCSPX-x").is_err());
        assert!(super::check_client("123-abc.apps.googleusercontent.com", "a\nb = c").is_err());
        let conf = "[burrow-gdrive]\ntype = drive\nclient_id = x\n\n[burrow-gdrive-encrypted]\ntype = crypt\n";
        assert_eq!(super::conf_section(conf, "burrow-gdrive").unwrap()["client_id"], "x");
        assert!(super::conf_section(conf, "burrow-gdrive").unwrap().get("type").is_some_and(|t| t == "drive"));
        assert_eq!(super::without_section(conf, "burrow-gdrive"), "[burrow-gdrive-encrypted]\ntype = crypt\n");
    }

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
        let (hosts, small) = plan(&t, &[]);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].0, "pc (linux)");
        assert_eq!(hosts[0].1, vec![t.join("pc (linux)/2026-11-29 0400")]);
        assert_eq!(small, vec![t.join("profiles"), t.join("shared")]);
        assert_eq!(keys(&hosts), vec!["pc (linux)/2026-11-29 0400".to_string()]);
        // already uploaded: nothing left to send but the small folders
        let (hosts, small) = plan(&t, &["pc (linux)/2026-11-29 0400".into()]);
        assert!(hosts.is_empty() && small.len() == 2);
        assert_eq!(glob_escape("pc [1] *"), "pc \\[1\\] \\*");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn proton_log_hides_already_there() {
        let w = |code: &str| format!("    2026-12-01T16:30:01.000Z WARNING [api] POST https://drive-api.proton.me/x: {code} (584ms)");
        assert_eq!(proton::quiet(&w("409")), None);
        assert_eq!(proton::quiet(&w("422")), None);
        assert!(proton::quiet(&w("429")).unwrap().contains("too many requests"));
        assert_eq!(proton::quiet(&w("429")), None, "once a minute");
        assert!(proton::quiet("    2026-12-01T16:30:01.000Z ERROR upload failed").is_some());
        assert_eq!(proton::quiet("\x1b[32mUploaded: 5 items\x1b[0m").as_deref(), Some("Uploaded: 5 items"));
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
