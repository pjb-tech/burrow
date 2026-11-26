//! Online backups through rclone. Burrow keeps its OWN rclone config file (separate from any rclone
//! setup the user has), never sees cloud passwords (sign-in happens in the browser or in rclone's own
//! prompts in a terminal), and only ever COPIES to the cloud - deleting locally never deletes there.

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
    Provider { id: "proton", name: "Proton Drive", kind: "protondrive", browser: false,
        hint: "rclone asks for your Proton username, password and 2FA code in the terminal (Proton support in rclone is still marked beta)." },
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
    let mut c = Command::new("rclone");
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
    getrandom::getrandom(&mut iv).expect("random IV");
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

fn stream(mut c: Command, log: &dyn Fn(String)) -> bool {
    use std::io::{BufRead, BufReader};
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let Ok(mut child) = c.spawn() else {
        log("! couldn't start rclone".into());
        return false;
    };
    // rclone prints progress on stderr
    if let Some(err) = child.stderr.take() {
        for line in BufReader::new(err).lines().map_while(Result::ok) {
            let l = line.trim();
            if !l.is_empty() {
                log(format!("    {l}"));
            }
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Copy the local Burrow folder up. Never deletes anything in the cloud.
pub fn upload(local_root: &Path, d: &Destination, log: &dyn Fn(String)) -> bool {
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
