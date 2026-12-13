//! Quick tweaks: one-click changes defined HERE in the app (never read from a file), each with exact Undo.
//! Before the first apply, the old values are saved to tweaks.json in Burrow's config folder.
//! Windows: registry values (HKCU directly; HKLM through one UAC prompt). KDE: kwriteconfig6.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Dword(u32),
    Str(&'static str),
}

#[derive(Clone, Debug)]
pub struct Reg {
    pub hklm: bool,
    pub path: &'static str,
    pub name: &'static str,
    pub value: Kind,
}

#[derive(Clone, Debug)]
pub struct Kconf {
    pub file: &'static str,
    pub groups: &'static [&'static str],
    pub key: &'static str,
    pub value: &'static str,
}

#[derive(Clone, Debug)]
pub struct Tweak {
    pub id: &'static str,
    pub os: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub when: Option<&'static str>,
    pub admin: bool,
    pub reg: Vec<Reg>,
    pub kconf: Vec<Kconf>,
    /// fixed commands run after applying / undoing (e.g. balooctl6 disable/enable)
    pub on: &'static [&'static [&'static str]],
    pub off: &'static [&'static [&'static str]],
    /// only on Windows 11 / only on KDE
    pub needs: Option<&'static str>,
}

const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";

fn hkcu(path: &'static str, name: &'static str, value: Kind) -> Reg {
    Reg { hklm: false, path, name, value }
}

pub fn all() -> Vec<Tweak> {
    let none: &'static [&'static [&'static str]] = &[];
    let mut no_ads: Vec<Reg> = ["SubscribedContent-338388Enabled", "SubscribedContent-338389Enabled", "SubscribedContent-353694Enabled",
        "SubscribedContent-353696Enabled", "SubscribedContent-310093Enabled", "SystemPaneSuggestionsEnabled",
        "SilentInstalledAppsEnabled", "SoftLandingEnabled", "RotatingLockScreenOverlayEnabled"]
        .iter().map(|n| hkcu(CDM, n, Kind::Dword(0))).collect();
    no_ads.push(hkcu(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", Kind::Dword(0)));
    no_ads.push(hkcu(ADV, "Start_IrisRecommendations", Kind::Dword(0)));
    no_ads.push(hkcu(ADV, "ShowSyncProviderNotifications", Kind::Dword(0)));
    let w = |id, name, desc, when, reg: Vec<Reg>| Tweak { id, os: "windows", name, desc, when, admin: false, reg, kconf: vec![],
        on: none, off: none, needs: None };
    let k = |id, name, desc, kconf: Vec<Kconf>| Tweak { id, os: "linux", name, desc, when: None, admin: false, reg: vec![], kconf,
        on: none, off: none, needs: Some("KDE") };
    vec![
        w("win-no-ads", "No ads or suggestions", "Turns off suggested apps in Start, tips, lock-screen 'fun facts', apps that install themselves, and the advertising ID.",
          Some("Sign out and back in for everything to take effect."), no_ads),
        w("win-no-bing", "No Bing / web results in Start search", "Start menu search only searches your PC.", Some("Takes effect after signing out."),
          vec![hkcu(r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", Kind::Dword(0)),
               hkcu(r"Software\Microsoft\Windows\CurrentVersion\Search", "CortanaConsent", Kind::Dword(0))]),
        w("win-privacy", "Less personal data to Microsoft", "Turns off tailored experiences, typing/inking data collection and feedback prompts.", None,
          vec![hkcu(r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", Kind::Dword(0)),
               hkcu(r"Software\Microsoft\Input\TIPC", "Enabled", Kind::Dword(0)),
               hkcu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", Kind::Dword(1)),
               hkcu(r"Software\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", Kind::Dword(1)),
               hkcu(r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", Kind::Dword(0))]),
        Tweak { admin: true, ..w("win-telemetry", "Diagnostic data: required only", "Sets Windows telemetry to the lowest level Home/Pro allow ('Required').", None,
          vec![Reg { hklm: true, path: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", name: "AllowTelemetry", value: Kind::Dword(1) }]) },
        w("win-no-gamedvr", "Turn off Game Bar background recording", "Stops Xbox Game Bar recording gameplay in the background - can give a few FPS back.", None,
          vec![hkcu(r"System\GameConfigStore", "GameDVR_Enabled", Kind::Dword(0)),
               hkcu(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", Kind::Dword(0))]),
        w("win-raw-mouse", "Raw mouse movement (no acceleration)", "Turns off 'Enhance pointer precision', so the cursor moves exactly with your mouse.",
          Some("Takes effect after signing out."),
          vec![hkcu(r"Control Panel\Mouse", "MouseSpeed", Kind::Str("0")), hkcu(r"Control Panel\Mouse", "MouseThreshold1", Kind::Str("0")),
               hkcu(r"Control Panel\Mouse", "MouseThreshold2", Kind::Str("0"))]),
        w("win-file-ext", "Show file extensions", "File Explorer shows .exe, .txt, .iso etc. - makes fake files easier to spot.", None,
          vec![hkcu(ADV, "HideFileExt", Kind::Dword(0))]),
        Tweak { needs: Some("Windows 11"), ..w("win-classic-menu", "Full right-click menu", "Brings back the full right-click menu (no more 'Show more options').",
          Some("Takes effect after signing out."),
          vec![hkcu(r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32", "", Kind::Str(""))]) },
        k("kde-fast-anim", "Instant animations", "Plasma's window and menu animations happen instantly - the desktop feels snappier.",
          vec![Kconf { file: "kdeglobals", groups: &["KDE"], key: "AnimationDurationFactor", value: "0" }]),
        k("kde-no-splash", "No splash screen at login", "Skips the Plasma loading screen after you log in.",
          vec![Kconf { file: "ksplashrc", groups: &["KSplash"], key: "Engine", value: "none" },
               Kconf { file: "ksplashrc", groups: &["KSplash"], key: "Theme", value: "None" }]),
        Tweak { on: &[&["balooctl6", "disable"]], off: &[&["balooctl6", "enable"]],
          ..k("kde-no-baloo", "Turn off file indexing (Baloo)", "Stops Plasma indexing your files in the background (less disk use while gaming). File search then only matches names.",
          vec![Kconf { file: "baloofilerc", groups: &["Basic Settings"], key: "Indexing-Enabled", value: "false" }]) },
        k("kde-no-feedback", "KDE feedback off", "Plasma never sends usage statistics or asks for feedback.",
          vec![Kconf { file: "PlasmaUserFeedback", groups: &["Global"], key: "FeedbackLevel", value: "0" }]),
        k("kde-no-recent", "Don't keep a recent-files list", "Plasma stops remembering which files you opened recently.",
          vec![Kconf { file: "kdeglobals", groups: &["RecentDocuments"], key: "UseRecent", value: "false" }]),
    ]
}

#[derive(Serialize, Clone, Debug)]
pub struct TweakInfo {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub when: Option<String>,
    pub admin: bool,
    /// "on" | "off" | "partly"
    pub state: String,
    pub can_undo: bool,
    pub changes: Vec<String>,
}

/// What was there before the first apply, so Undo can put it back.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Saved {
    /// (hklm, path, name, previous value as string, was dword, existed)
    #[serde(default)]
    reg: Vec<(bool, String, String, Option<String>, bool, bool)>,
    /// registry keys Burrow created (removed again on undo)
    #[serde(default)]
    keys: Vec<(bool, String)>,
    /// (file, groups, key, previous value in YOUR file or None)
    #[serde(default)]
    kconf: Vec<(String, Vec<String>, String, Option<String>)>,
}

fn store_path() -> std::path::PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("burrow").join("tweaks.json")
}

fn load() -> HashMap<String, Saved> {
    std::fs::read_to_string(store_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(map: &HashMap<String, Saved>) -> Result<(), String> {
    let p = store_path();
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(p, serde_json::to_vec_pretty(map).unwrap()).map_err(|e| e.to_string())
}

pub fn for_this_pc(sys: &crate::system::SystemInfo) -> Vec<Tweak> {
    all().into_iter().filter(|t| t.os == sys.os).filter(|t| match t.needs {
        Some("KDE") => sys.desktop.to_uppercase().contains("KDE"),
        Some(v) => sys.name.starts_with(v),
        None => true,
    }).collect()
}

// ---------- KDE config
fn kread(file: &str, groups: &[&str], key: &str) -> Option<String> {
    let mut c = crate::system::cmd("kreadconfig6");
    c.args(["--file", file]);
    for g in groups {
        c.args(["--group", g]);
    }
    let out = c.args(["--key", key]).output().ok()?;
    let v = String::from_utf8_lossy(&out.stdout).trim_end_matches('\n').to_string();
    (!v.is_empty()).then_some(v)
}

/// The value in YOUR config file only (not system defaults), so Undo can remove a line Burrow added.
fn kread_user(file: &str, groups: &[&str], key: &str) -> Option<String> {
    let path = dirs::config_dir()?.join(file);
    let want: String = groups.iter().map(|g| format!("[{g}]")).collect();
    let mut cur = String::new();
    for line in std::fs::read_to_string(path).ok()?.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            cur = l.to_string();
        } else if cur == want {
            if let Some((k, v)) = l.split_once('=') {
                if k.trim() == key {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

fn kwrite(file: &str, groups: &[&str], key: &str, value: Option<&str>) -> bool {
    let mut c = crate::system::cmd("kwriteconfig6");
    c.args(["--file", file]);
    for g in groups {
        c.args(["--group", g]);
    }
    c.args(["--key", key]);
    match value {
        Some(v) => c.arg(v),
        None => c.arg("--delete"),
    };
    c.status().map(|s| s.success()).unwrap_or(false)
}

fn run_fixed(cmds: &[&[&str]], log: &dyn Fn(String)) {
    for cmd in cmds {
        if crate::system::on_path(cmd[0]) {
            let ok = crate::system::cmd(cmd[0]).args(&cmd[1..]).status().map(|s| s.success()).unwrap_or(false);
            log(format!("    $ {}{}", cmd.join(" "), if ok { "" } else { "  (failed)" }));
        }
    }
}

// ---------- Windows registry
#[cfg(windows)]
mod reg {
    use super::Kind;
    use winreg::enums::*;
    use winreg::RegKey;

    fn root(hklm: bool) -> RegKey {
        RegKey::predef(if hklm { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
    }
    /// (exists, value as string, is dword)
    pub fn get(hklm: bool, path: &str, name: &str) -> (bool, Option<String>, bool) {
        let Ok(k) = root(hklm).open_subkey(path) else { return (false, None, false) };
        if let Ok(v) = k.get_value::<u32, _>(name) {
            return (true, Some(v.to_string()), true);
        }
        match k.get_value::<String, _>(name) {
            Ok(v) => (true, Some(v), false),
            Err(_) => (false, None, false),
        }
    }
    pub fn key_exists(hklm: bool, path: &str) -> bool {
        root(hklm).open_subkey(path).is_ok()
    }
    pub fn set(path: &str, name: &str, value: &Kind) -> std::io::Result<()> {
        let (k, _) = root(false).create_subkey(path)?;
        match value {
            Kind::Dword(d) => k.set_value(name, d),
            Kind::Str(s) => k.set_value(name, &s.to_string()),
        }
    }
    pub fn set_raw(path: &str, name: &str, value: &str, dword: bool) -> std::io::Result<()> {
        let (k, _) = root(false).create_subkey(path)?;
        if dword { k.set_value(name, &value.parse::<u32>().unwrap_or(0)) } else { k.set_value(name, &value.to_string()) }
    }
    pub fn delete_value(path: &str, name: &str) {
        if let Ok(k) = root(false).open_subkey_with_flags(path, KEY_SET_VALUE) {
            let _ = k.delete_value(name);
        }
    }
    pub fn delete_key(path: &str) {
        let _ = root(false).delete_subkey(path);
    }
}

#[cfg(not(windows))]
mod reg {
    use super::Kind;
    pub fn get(_: bool, _: &str, _: &str) -> (bool, Option<String>, bool) { (false, None, false) }
    pub fn key_exists(_: bool, _: &str) -> bool { false }
    pub fn set(_: &str, _: &str, _: &Kind) -> std::io::Result<()> { Ok(()) }
    pub fn set_raw(_: &str, _: &str, _: &str, _: bool) -> std::io::Result<()> { Ok(()) }
    pub fn delete_value(_: &str, _: &str) {}
    pub fn delete_key(_: &str) {}
}

fn kind_str(k: &Kind) -> String {
    match k {
        Kind::Dword(d) => d.to_string(),
        Kind::Str(s) => s.to_string(),
    }
}

/// HKLM changes: fixed PowerShell lines, sent base64-encoded to ONE elevated PowerShell (one UAC prompt).
fn elevate(lines: &[String], log: &dyn Fn(String)) -> bool {
    use base64::Engine;
    let script = format!("$ErrorActionPreference='Stop'; {}", lines.join("; "));
    let enc = base64::engine::general_purpose::STANDARD.encode(script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>());
    let outer = format!("$p = Start-Process powershell -Verb RunAs -WindowStyle Hidden -Wait -PassThru -ArgumentList \
        '-NoProfile','-EncodedCommand','{enc}'; exit $p.ExitCode");
    log("    (Windows asks for admin permission)".into());
    let ok = crate::system::cmd("powershell").args(["-NoProfile", "-Command", &outer]).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        log("    ! the admin step was cancelled or failed".into());
    }
    ok
}

/// PowerShell single-quoted string. PowerShell also ends a '...' string at curly quotes; doubling any of them escapes it.
fn psq(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out + "'"
}

fn ps_set(path: &str, name: &str, value: &str, dword: bool) -> String {
    let p = psq(&format!("HKLM:\\{path}"));
    let v = if dword { value.parse::<u32>().unwrap_or(0).to_string() } else { psq(value) };
    format!("New-Item -Path {p} -Force | Out-Null; New-ItemProperty -Path {p} -Name {} -PropertyType {} -Value {v} -Force | Out-Null",
        psq(name), if dword { "DWord" } else { "String" })
}

pub fn state(t: &Tweak) -> String {
    let mut hits = vec![];
    for r in &t.reg {
        let (exists, v, _) = reg::get(r.hklm, r.path, r.name);
        hits.push(exists && v.as_deref() == Some(kind_str(&r.value).as_str()));
    }
    for k in &t.kconf {
        hits.push(kread(k.file, k.groups, k.key).as_deref() == Some(k.value));
    }
    if !hits.is_empty() && hits.iter().all(|h| *h) { "on" } else if hits.iter().any(|h| *h) { "partly" } else { "off" }.into()
}

pub fn info(t: &Tweak) -> TweakInfo {
    let saved = load();
    let mut changes: Vec<String> = t.reg.iter().map(|r| format!("{}\\{}  {} = {}", if r.hklm { "HKLM" } else { "HKCU" }, r.path,
        if r.name.is_empty() { "(default)" } else { r.name }, kind_str(&r.value))).collect();
    changes.extend(t.kconf.iter().map(|k| format!("~/.config/{}  [{}]  {}={}", k.file, k.groups.join("]["), k.key, k.value)));
    changes.extend(t.on.iter().map(|c| format!("runs: {}", c.join(" "))));
    TweakInfo { id: t.id.into(), name: t.name.into(), desc: t.desc.into(), when: t.when.map(String::from), admin: t.admin,
        state: state(t), can_undo: saved.contains_key(t.id), changes }
}

pub fn apply(t: &Tweak, log: &dyn Fn(String)) -> Result<(), String> {
    let mut map = load();
    if !map.contains_key(t.id) {
        let mut s = Saved::default();
        for r in &t.reg {
            let (exists, v, dword) = reg::get(r.hklm, r.path, r.name);
            s.reg.push((r.hklm, r.path.into(), r.name.into(), v, dword || matches!(r.value, Kind::Dword(_)), exists));
            // remember keys that don't exist yet (deepest last), so undo can remove them
            let parts: Vec<&str> = r.path.split('\\').collect();
            for i in 1..=parts.len() {
                let p = parts[..i].join("\\");
                if !reg::key_exists(r.hklm, &p) && !s.keys.contains(&(r.hklm, p.clone())) {
                    s.keys.push((r.hklm, p));
                }
            }
        }
        for k in &t.kconf {
            s.kconf.push((k.file.into(), k.groups.iter().map(|g| g.to_string()).collect(), k.key.into(), kread_user(k.file, k.groups, k.key)));
        }
        map.insert(t.id.into(), s);
        save(&map)?;
    }
    log(format!("• {}", t.name));
    let mut ok = true;
    let mut admin_lines = vec![];
    for r in &t.reg {
        if r.hklm {
            admin_lines.push(ps_set(r.path, r.name, &kind_str(&r.value), matches!(r.value, Kind::Dword(_))));
        } else if let Err(e) = reg::set(r.path, r.name, &r.value) {
            ok = false;
            log(format!("    ! {}\\{}: {e}", r.path, r.name));
        }
    }
    if !admin_lines.is_empty() {
        ok &= elevate(&admin_lines, log);
    }
    for k in &t.kconf {
        ok &= kwrite(k.file, k.groups, k.key, Some(k.value));
    }
    run_fixed(t.on, log);
    log(if ok { format!("    + done{}", t.when.map(|w| format!(" - {w}")).unwrap_or_default()) } else { "    ! not everything could be changed".into() });
    if ok { Ok(()) } else { Err("not everything could be changed".into()) }
}

pub fn undo(t: &Tweak, log: &dyn Fn(String)) -> Result<(), String> {
    let mut map = load();
    let Some(s) = map.get(t.id).cloned() else { return Err("nothing saved to undo".into()) };
    log(format!("• Undo: {}", t.name));
    let mut ok = true;
    let mut admin_lines = vec![];
    for (hklm, path, name, value, dword, existed) in &s.reg {
        if *hklm {
            let p = psq(&format!("HKLM:\\{path}"));
            admin_lines.push(match (existed, value) {
                (true, Some(v)) => ps_set(path, name, v, *dword),
                _ => format!("Remove-ItemProperty -Path {p} -Name {} -ErrorAction SilentlyContinue", psq(name)),
            });
        } else {
            match (existed, value) {
                (true, Some(v)) => { if let Err(e) = reg::set_raw(path, name, v, *dword) { ok = false; log(format!("    ! {path}\\{name}: {e}")); } }
                _ => reg::delete_value(path, name),
            }
        }
    }
    let mut keys = s.keys.clone();
    keys.sort_by_key(|(_, k)| std::cmp::Reverse(k.len()));
    for (hklm, key) in keys {
        if hklm {
            admin_lines.push(format!("Remove-Item -Path {} -ErrorAction SilentlyContinue", psq(&format!("HKLM:\\{key}"))));
        } else {
            reg::delete_key(&key);
        }
    }
    if !admin_lines.is_empty() {
        ok &= elevate(&admin_lines, log);
    }
    for (file, groups, key, value) in &s.kconf {
        let g: Vec<&str> = groups.iter().map(String::as_str).collect();
        ok &= kwrite(file, &g, key, value.as_deref());
    }
    run_fixed(t.off, log);
    if ok {
        map.remove(t.id);
        save(&map)?;
        log("    + put back the way it was".into());
        Ok(())
    } else {
        log("    ! not everything could be put back".into());
        Err("not everything could be put back".into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn powershell_quotes_curly_apostrophes() {
        assert_eq!(super::psq("Mom\u{2019}s 'pics'"), "'Mom\u{2019}\u{2019}s ''pics'''");
    }

    #[test]
    fn ids_unique_and_described() {
        let all = super::all();
        let mut ids: Vec<&str> = all.iter().map(|t| t.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert!(all.iter().all(|t| !t.reg.is_empty() || !t.kconf.is_empty()));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod kde_roundtrip {
    /// Apply + undo two KDE tweaks against a COPY of the user's config in a temp folder.
    /// Run with: cargo test -- --ignored --nocapture kde_apply_undo
    #[test]
    #[ignore]
    fn kde_apply_undo() {
        let tmp = std::env::temp_dir().join(format!("burrow-kde-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let real = dirs::config_dir().unwrap();
        let _ = std::fs::copy(real.join("kdeglobals"), tmp.join("kdeglobals"));
        std::env::set_var("XDG_CONFIG_HOME", &tmp);
        let log = |l: String| println!("{l}");
        let all = super::all();
        for id in ["kde-fast-anim", "kde-no-splash"] {
            let t = all.iter().find(|t| t.id == id).unwrap();
            let before = super::state(t);
            super::apply(t, &log).unwrap();
            assert_eq!(super::state(t), "on", "{id} should be on after apply");
            super::undo(t, &log).unwrap();
            println!("{id}: before={before} after-undo={}", super::state(t));
            assert_eq!(super::state(t), before, "{id} should be back to how it was");
        }
        let kd = std::fs::read_to_string(tmp.join("kdeglobals")).unwrap_or_default();
        println!("AnimationDurationFactor line after undo: {:?}", kd.lines().find(|l| l.starts_with("AnimationDurationFactor")));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
