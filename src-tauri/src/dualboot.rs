//! Dual-boot sharing: one monitor layout and one wallpaper for both OSes, kept in
//! <backup folder>/Burrow/shared/. Monitors are matched by their own (EDID) name, so it doesn't matter
//! which ports they're plugged into. Linux: KDE Plasma (kscreen-doctor, plasmashell). Windows: display APIs.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Monitor {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh: f64,
    /// "none" | "left" | "right" | "inverted"  (KDE terms; "right" = rotated 90 degrees clockwise)
    pub rotation: String,
    pub x: i32,
    pub y: i32,
    pub primary: bool,
    /// Shows another monitor's picture (e.g. a capture card mirroring the main screen)
    #[serde(default)]
    pub mirror: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Layout {
    pub monitors: Vec<Monitor>,
    pub saved_from: String,
}

pub fn shared_dir(backup_folder: &Path) -> PathBuf {
    backup_folder.join("Burrow").join("shared")
}

pub fn summary(l: &Layout) -> String {
    let mut ms = l.monitors.clone();
    ms.sort_by_key(|m| (m.mirror.is_some(), m.x));
    ms.iter().map(|m| {
        let what = match &m.mirror {
            Some(src) => format!("mirrors {src}"),
            None if m.rotation == "left" || m.rotation == "right" => "portrait".into(),
            None => "landscape".into(),
        };
        format!("{} {}x{} @ {:.0} Hz, {what}{}", m.name, m.width, m.height, m.refresh, if m.primary { " (main)" } else { "" })
    }).collect::<Vec<_>>().join("  |  ")
}

/// The shared file can be written from either OS (or synced), so check every value before using it.
fn valid(l: &Layout) -> bool {
    !l.monitors.is_empty() && l.monitors.len() <= 16 && l.monitors.iter().all(|m| {
        ["none", "left", "right", "inverted"].contains(&m.rotation.as_str())
            && (1..=16384).contains(&m.width) && (1..=16384).contains(&m.height)
            && m.refresh.is_finite() && (1.0..=1000.0).contains(&m.refresh)
            && m.x.abs() <= 100_000 && m.y.abs() <= 100_000
            && !m.name.is_empty() && m.name.len() <= 64 && m.name.chars().all(|c| !c.is_control())
            && m.mirror.as_ref().is_none_or(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| !c.is_control()))
    })
}

pub fn read_layout(backup_folder: &Path) -> Option<Layout> {
    let l: Layout = serde_json::from_str(&std::fs::read_to_string(shared_dir(backup_folder).join("monitors.json")).ok()?).ok()?;
    valid(&l).then_some(l)
}

const IMAGE_EXT: [&str; 5] = ["jpg", "jpeg", "png", "webp", "bmp"];

fn is_image(p: &Path) -> bool {
    p.extension().is_some_and(|e| IMAGE_EXT.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

pub fn save_layout(backup_folder: &Path, os_label: &str, log: &dyn Fn(String)) -> Result<Layout, String> {
    let mut monitors = current()?;
    if monitors.is_empty() {
        return Err("couldn't read this PC's monitors".into());
    }
    // top-left of the (non-mirrored) desktop = 0,0
    let ext: Vec<&Monitor> = monitors.iter().filter(|m| m.mirror.is_none()).collect();
    let (mx, my) = (ext.iter().map(|m| m.x).min().unwrap_or(0), ext.iter().map(|m| m.y).min().unwrap_or(0));
    for m in &mut monitors {
        m.x -= mx;
        m.y -= my;
    }
    let l = Layout { monitors, saved_from: format!("{os_label}, {}", crate::now("%m/%d/%Y %H:%M")) };
    let dir = shared_dir(backup_folder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("monitors.json"), serde_json::to_vec_pretty(&l).unwrap()).map_err(|e| e.to_string())?;
    log(format!("+ Saved this layout for both OSes: {}", summary(&l)));
    Ok(l)
}

// ---------------------------------------------------------------- Linux (KDE)
#[cfg(not(windows))]
fn edid_name(raw: &[u8]) -> Option<String> {
    (54..126).step_by(18).find_map(|i| {
        let b = raw.get(i..i + 18)?;
        (b[..3] == [0, 0, 0] && b[3] == 0xFC).then(|| {
            String::from_utf8_lossy(&b[5..]).split('\n').next().unwrap_or("").trim().to_string()
        })
    })
}

/// Connector name (DP-1, HDMI-A-2...) -> the monitor's own name, from its EDID.
#[cfg(not(windows))]
fn connector_names() -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for e in std::fs::read_dir("/sys/class/drm").into_iter().flatten().filter_map(Result::ok) {
        let d = e.path();
        let connected = std::fs::read_to_string(d.join("status")).map(|s| s.trim() == "connected").unwrap_or(false);
        if !connected {
            continue;
        }
        if let (Ok(raw), Some(fname)) = (std::fs::read(d.join("edid")), d.file_name().map(|f| f.to_string_lossy().to_string())) {
            if let Some(n) = edid_name(&raw) {
                let connector = fname.split_once('-').map(|(_, c)| c.to_string()).unwrap_or(fname);
                out.insert(connector, n);
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn kscreen() -> Result<serde_json::Value, String> {
    if !crate::system::on_path("kscreen-doctor") {
        return Err("monitor layouts need KDE Plasma (kscreen-doctor) on Linux".into());
    }
    let out = Command::new("kscreen-doctor").arg("-j").output().map_err(|e| e.to_string())?;
    serde_json::from_slice(&out.stdout).map_err(|e| format!("couldn't read kscreen-doctor: {e}"))
}

#[cfg(not(windows))]
pub fn current() -> Result<Vec<Monitor>, String> {
    let names = connector_names();
    let ks = kscreen()?;
    let outputs = ks["outputs"].as_array().cloned().unwrap_or_default();
    let by_id: std::collections::HashMap<i64, String> = outputs.iter()
        .filter_map(|o| Some((o["id"].as_i64()?, o["name"].as_str()?.to_string()))).collect();
    let rot = |r: i64| match r { 2 => "left", 4 => "inverted", 8 => "right", _ => "none" }.to_string();
    let mut out = vec![];
    for o in outputs.iter().filter(|o| o["connected"].as_bool() == Some(true) && o["enabled"].as_bool() == Some(true)) {
        let conn = o["name"].as_str().unwrap_or_default();
        let mode = o["modes"].as_array().into_iter().flatten().find(|m| m["id"] == o["currentModeId"]);
        let Some(mode) = mode else { continue };
        let mirror = o["replicationSource"].as_i64().filter(|i| *i != 0).and_then(|i| by_id.get(&i))
            .map(|c| names.get(c).cloned().unwrap_or(c.clone()));
        out.push(Monitor {
            name: names.get(conn).cloned().unwrap_or(conn.to_string()),
            width: mode["size"]["width"].as_u64().unwrap_or(0) as u32,
            height: mode["size"]["height"].as_u64().unwrap_or(0) as u32,
            refresh: mode["refreshRate"].as_f64().unwrap_or(60.0).round(),
            rotation: rot(o["rotation"].as_i64().unwrap_or(1)),
            x: o["pos"]["x"].as_i64().unwrap_or(0) as i32,
            y: o["pos"]["y"].as_i64().unwrap_or(0) as i32,
            primary: o["priority"].as_i64() == Some(1),
            mirror,
        });
    }
    Ok(out)
}

/// The kscreen-doctor arguments that produce this layout (also used by the tests).
#[cfg(not(windows))]
fn kscreen_args(l: &Layout, ks: &serde_json::Value, names: &std::collections::HashMap<String, String>, log: &dyn Fn(String)) -> Vec<String> {
    let outputs = ks["outputs"].as_array().cloned().unwrap_or_default();
    let by_name: std::collections::HashMap<&String, &String> = names.iter().map(|(c, n)| (n, c)).collect();
    let mut args = vec![];
    let mut used = vec![];
    for m in &l.monitors {
        let Some(conn) = by_name.get(&m.name).map(|c| c.to_string()) else {
            log(format!("- {} isn't plugged in - skipped", m.name));
            continue;
        };
        used.push(conn.clone());
        args.push(format!("output.{conn}.enable"));
        args.push(format!("output.{conn}.rotation.{}", m.rotation));
        match &m.mirror {
            Some(src) => match by_name.get(src) {
                Some(sc) => args.push(format!("output.{conn}.mirror.{sc}")),
                None => log(format!("- {} should mirror {src}, which isn't plugged in", m.name)),
            },
            None => {
                args.push(format!("output.{conn}.mirror.none"));
                args.push(format!("output.{conn}.position.{},{}", m.x, m.y));
                args.push(format!("output.{conn}.priority.{}", if m.primary { 1 } else { 2 }));
            }
        }
        let o = outputs.iter().find(|o| o["name"].as_str() == Some(conn.as_str()));
        let modes: Vec<&serde_json::Value> = o.and_then(|o| o["modes"].as_array()).into_iter().flatten()
            .filter(|md| md["size"]["width"].as_u64() == Some(m.width as u64) && md["size"]["height"].as_u64() == Some(m.height as u64)).collect();
        match modes.into_iter().min_by(|a, b| {
            let d = |md: &serde_json::Value| (md["refreshRate"].as_f64().unwrap_or(0.0) - m.refresh).abs();
            d(a).total_cmp(&d(b))
        }) {
            Some(md) => args.push(format!("output.{conn}.mode.{}", md["id"].as_str().map(String::from).unwrap_or_else(|| md["id"].to_string()))),
            None => log(format!("- {}: no {}x{} mode", m.name, m.width, m.height)),
        }
    }
    for o in outputs.iter().filter(|o| o["connected"].as_bool() == Some(true) && o["enabled"].as_bool() == Some(true)) {
        let conn = o["name"].as_str().unwrap_or_default().to_string();
        if !used.contains(&conn) {
            log(format!("  turning off {} - not in the layout", names.get(&conn).unwrap_or(&conn)));
            args.push(format!("output.{conn}.disable"));
        }
    }
    args
}

#[cfg(not(windows))]
pub fn apply(l: &Layout, log: &dyn Fn(String)) -> Result<(), String> {
    let ks = kscreen()?;
    let names = connector_names();
    let args = kscreen_args(l, &ks, &names, log);
    if args.is_empty() {
        return Err("none of the saved monitors are plugged in".into());
    }
    let out = Command::new("kscreen-doctor").args(&args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        log("+ monitors set".into());
        Ok(())
    } else {
        Err(format!("kscreen-doctor: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

// ---------------------------------------------------------------- Windows
#[cfg(windows)]
mod win {
    use super::Monitor;
    use windows_sys::Win32::Devices::Display::*;
    use windows_sys::Win32::Graphics::Gdi::*;

    fn wstr(s: &[u16]) -> String {
        String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())])
    }
    fn wz(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub struct Paths {
        pub paths: Vec<DISPLAYCONFIG_PATH_INFO>,
        pub modes: Vec<DISPLAYCONFIG_MODE_INFO>,
        /// per path: (monitor name, GDI device name like \\.\DISPLAY1, active, target available)
        pub info: Vec<(String, String, bool, bool)>,
    }

    pub fn query() -> Option<Paths> {
        unsafe {
            let (mut np, mut nm) = (0u32, 0u32);
            if GetDisplayConfigBufferSizes(QDC_ALL_PATHS, &mut np, &mut nm) != 0 {
                return None;
            }
            let mut paths: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); np as usize];
            let mut modes: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); nm as usize];
            if QueryDisplayConfig(QDC_ALL_PATHS, &mut np, paths.as_mut_ptr(), &mut nm, modes.as_mut_ptr(), std::ptr::null_mut()) != 0 {
                return None;
            }
            paths.truncate(np as usize);
            modes.truncate(nm as usize);
            let info = paths.iter().map(|p| {
                let mut tn: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
                tn.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                tn.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
                tn.header.adapterId = p.targetInfo.adapterId;
                tn.header.id = p.targetInfo.id;
                DisplayConfigGetDeviceInfo(&mut tn.header);
                let mut sn: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
                sn.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
                sn.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
                sn.header.adapterId = p.sourceInfo.adapterId;
                sn.header.id = p.sourceInfo.id;
                DisplayConfigGetDeviceInfo(&mut sn.header);
                (wstr(&tn.monitorFriendlyDeviceName), wstr(&sn.viewGdiDeviceName),
                 p.flags & DISPLAYCONFIG_PATH_ACTIVE != 0, p.targetInfo.targetAvailable != 0)
            }).collect();
            Some(Paths { paths, modes, info })
        }
    }

    fn rot_name(o: u32) -> &'static str {
        match o { DMDO_90 => "left", DMDO_180 => "inverted", DMDO_270 => "right", _ => "none" }
    }
    fn rot_value(r: &str) -> u32 {
        match r { "left" => DMDO_90, "inverted" => DMDO_180, "right" => DMDO_270, _ => DMDO_DEFAULT }
    }

    /// GDI devices (\\.\DISPLAYn) attached to the desktop, with their current settings.
    fn devices() -> Vec<(String, DEVMODEW, bool)> {
        let mut out = vec![];
        unsafe {
            for i in 0.. {
                let mut dd: DISPLAY_DEVICEW = std::mem::zeroed();
                dd.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                if EnumDisplayDevicesW(std::ptr::null(), i, &mut dd, 0) == 0 {
                    break;
                }
                if dd.StateFlags & DISPLAY_DEVICE_MIRRORING_DRIVER != 0 || dd.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
                    continue;
                }
                let mut dm: DEVMODEW = std::mem::zeroed();
                dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                if EnumDisplaySettingsW(dd.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut dm) != 0 {
                    out.push((wstr(&dd.DeviceName), dm, dd.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE != 0));
                }
            }
        }
        out
    }

    pub fn current() -> Result<Vec<Monitor>, String> {
        let q = query().ok_or("couldn't read the display configuration")?;
        let mut out = vec![];
        let mut seen_sources: Vec<String> = vec![];
        for (name, gdi, active, _) in q.info.iter().filter(|i| i.2) {
            let _ = active;
            let Some((_, dm, primary)) = devices().into_iter().find(|(d, _, _)| d == gdi) else { continue };
            unsafe {
                let pos = dm.Anonymous1.Anonymous2.dmPosition;
                let orient = dm.Anonymous1.Anonymous2.dmDisplayOrientation;
                let portrait = orient == DMDO_90 || orient == DMDO_270;
                let (w, h) = if portrait { (dm.dmPelsHeight, dm.dmPelsWidth) } else { (dm.dmPelsWidth, dm.dmPelsHeight) };
                // a second monitor on the same source shows the same picture = a mirror
                let mirror = if seen_sources.contains(gdi) {
                    q.info.iter().find(|i| i.2 && &i.1 == gdi && &i.0 != name).map(|i| i.0.clone())
                } else {
                    seen_sources.push(gdi.clone());
                    None
                };
                out.push(Monitor { name: if name.is_empty() { gdi.clone() } else { name.clone() }, width: w, height: h,
                    refresh: dm.dmDisplayFrequency as f64, rotation: rot_name(orient).into(), x: pos.x, y: pos.y,
                    primary: primary && mirror.is_none(), mirror });
            }
        }
        Ok(out)
    }

    /// Show `source`'s picture on `target` too (Windows "duplicate" for just that one screen).
    fn clone_onto(target: &str, source: &str, log: &dyn Fn(String)) -> bool {
        let Some(mut q) = query() else { return false };
        let Some(si) = q.info.iter().position(|i| i.2 && i.0 == source) else {
            log(format!("- can't mirror {target}: {source} isn't on"));
            return false;
        };
        let Some(ti) = q.info.iter().position(|i| i.3 && i.0 == target) else {
            log(format!("- can't mirror {target}: it isn't plugged in"));
            return false;
        };
        let src = q.paths[si].sourceInfo;
        let tid = q.paths[ti].targetInfo.id;
        let mut keep: Vec<usize> = (0..q.paths.len())
            .filter(|&i| q.paths[i].flags & DISPLAYCONFIG_PATH_ACTIVE != 0 && !(q.paths[i].targetInfo.id == tid && i != ti)).collect();
        {
            let p = &mut q.paths[ti];
            p.sourceInfo.adapterId = src.adapterId;
            p.sourceInfo.id = src.id;
            p.sourceInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            p.targetInfo.Anonymous.modeInfoIdx = DISPLAYCONFIG_PATH_MODE_IDX_INVALID;
            p.flags |= DISPLAYCONFIG_PATH_ACTIVE;
        }
        if !keep.contains(&ti) {
            keep.push(ti);
        }
        let sel: Vec<DISPLAYCONFIG_PATH_INFO> = keep.iter().map(|&i| q.paths[i]).collect();
        let r = unsafe {
            SetDisplayConfig(sel.len() as u32, sel.as_ptr(), q.modes.len() as u32, q.modes.as_ptr(),
                SDC_APPLY | SDC_USE_SUPPLIED_DISPLAY_CONFIG | SDC_ALLOW_CHANGES | SDC_SAVE_TO_DATABASE)
        };
        log(if r == 0 { format!("  {target} mirrors {source}") } else {
            format!("- Windows didn't accept mirroring {target} (error {r}) - set it to 'Duplicate' in Settings > System > Display")
        });
        r == 0
    }

    pub fn apply(l: &super::Layout, log: &dyn Fn(String)) -> Result<(), String> {
        let q = query().ok_or("couldn't read the display configuration")?;
        let mirrors: Vec<&Monitor> = l.monitors.iter().filter(|m| m.mirror.is_some()).collect();
        let main: Vec<&Monitor> = l.monitors.iter().filter(|m| m.mirror.is_none()).collect();
        let prim = main.iter().find(|m| m.primary).or(main.first()).ok_or("the saved layout has no monitors")?;
        let (ox, oy) = (prim.x, prim.y); // Windows puts the main monitor at 0,0
        let mut done = 0;
        unsafe {
            for (gdi, mut dm, _) in devices() {
                let names: Vec<&String> = q.info.iter().filter(|i| i.2 && i.1 == gdi).map(|i| &i.0).collect();
                let Some(m) = main.iter().find(|m| names.contains(&&m.name)) else {
                    if !names.iter().any(|n| mirrors.iter().any(|mm| &&mm.name == n)) {
                        log(format!("  turning off {} - not in the layout", names.first().map(|s| s.as_str()).unwrap_or(&gdi)));
                        let mut off: DEVMODEW = std::mem::zeroed();
                        off.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                        off.dmFields = DM_POSITION | DM_PELSWIDTH | DM_PELSHEIGHT;
                        ChangeDisplaySettingsExW(wz(&gdi).as_ptr(), &off, std::ptr::null_mut(), CDS_UPDATEREGISTRY | CDS_NORESET, std::ptr::null());
                    }
                    continue;
                };
                let portrait = m.rotation == "left" || m.rotation == "right";
                (dm.dmPelsWidth, dm.dmPelsHeight) = if portrait { (m.height, m.width) } else { (m.width, m.height) };
                dm.dmDisplayFrequency = m.refresh.round() as u32;
                dm.Anonymous1.Anonymous2.dmDisplayOrientation = rot_value(&m.rotation);
                dm.Anonymous1.Anonymous2.dmPosition.x = m.x - ox;
                dm.Anonymous1.Anonymous2.dmPosition.y = m.y - oy;
                dm.dmFields = DM_POSITION | DM_DISPLAYORIENTATION | DM_PELSWIDTH | DM_PELSHEIGHT | DM_DISPLAYFREQUENCY;
                let flags = CDS_UPDATEREGISTRY | CDS_NORESET | if std::ptr::eq(*m, *prim) { CDS_SET_PRIMARY } else { 0 };
                let r = ChangeDisplaySettingsExW(wz(&gdi).as_ptr(), &dm, std::ptr::null_mut(), flags, std::ptr::null());
                log(format!("  {}: {}x{} @ {:.0} Hz, {}{}", m.name, m.width, m.height, m.refresh, m.rotation,
                    if r == DISP_CHANGE_SUCCESSFUL { String::new() } else { format!("  (error {r})") }));
                done += (r == DISP_CHANGE_SUCCESSFUL) as usize;
            }
            ChangeDisplaySettingsExW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), 0, std::ptr::null());
        }
        for m in main.iter().filter(|m| !q.info.iter().any(|i| i.0 == m.name)) {
            log(format!("- {} isn't plugged in - skipped", m.name));
        }
        for m in &mirrors {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            clone_onto(&m.name, m.mirror.as_deref().unwrap_or_default(), log);
        }
        if done == 0 {
            return Err("Windows didn't accept the layout - finish it in Settings > System > Display".into());
        }
        log("+ monitors set".into());
        Ok(())
    }
}

#[cfg(windows)]
pub fn current() -> Result<Vec<Monitor>, String> {
    win::current()
}

#[cfg(windows)]
pub fn apply(l: &Layout, log: &dyn Fn(String)) -> Result<(), String> {
    win::apply(l, log)
}

// ---------------------------------------------------------------- wallpaper
pub fn wallpaper_file(backup_folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(shared_dir(backup_folder)).ok()?.filter_map(Result::ok).map(|e| e.path())
        .find(|p| p.file_stem().is_some_and(|s| s == "wallpaper") && is_image(p) && p.is_file())
}

fn current_wallpaper() -> Option<PathBuf> {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut buf = [0u16; 520];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, buf.as_mut_ptr().cast(), 0);
        let s = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
        Some(PathBuf::from(s)).filter(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        let text = std::fs::read_to_string(dirs::config_dir()?.join("plasma-org.kde.plasma.desktop-appletsrc")).ok()?;
        let imgs: Vec<PathBuf> = text.lines().filter_map(|l| l.strip_prefix("Image=")).map(|v| v.trim_start_matches("file://"))
            .map(PathBuf::from).filter(|p| p.is_file()).collect();
        imgs.iter().rev().find(|p| !p.starts_with("/usr/share")).or(imgs.last()).cloned()
    }
}

pub fn save_wallpaper(backup_folder: &Path, log: &dyn Fn(String)) -> Result<PathBuf, String> {
    let src = current_wallpaper().ok_or("couldn't find this PC's wallpaper")?;
    if !is_image(&src) {
        return Err("this PC's wallpaper isn't a picture Burrow can share (jpg, png, webp, bmp)".into());
    }
    let dir = shared_dir(backup_folder);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Some(old) = wallpaper_file(backup_folder) {
        let _ = std::fs::remove_file(old);
    }
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "jpg".into());
    let dst = dir.join(format!("wallpaper.{ext}"));
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    log(format!("+ Saved {} as the wallpaper for both OSes", src.file_name().unwrap_or_default().to_string_lossy()));
    Ok(dst)
}

pub fn apply_wallpaper(backup_folder: &Path, log: &dyn Fn(String)) -> Result<(), String> {
    let src = wallpaper_file(backup_folder).ok_or("no shared wallpaper saved yet - save one first")?;
    let dir = dirs::picture_dir().unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join("Pictures")).join("Wallpapers");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dst = dir.join(format!("burrow-wallpaper.{}", src.extension().unwrap_or_default().to_string_lossy()));
    std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut w: Vec<u16> = dst.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
        let ok = unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, w.as_mut_ptr().cast(), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } != 0;
        if !ok {
            return Err("Windows didn't accept the wallpaper".into());
        }
        log("+ desktop wallpaper set".into());
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let uri = format!("file://{}", dst.display());
        let q = ["qdbus6", "qdbus-qt6", "qdbus"].into_iter().find(|q| crate::system::on_path(q)).ok_or("the wallpaper needs KDE Plasma on Linux")?;
        let js = format!("var n = 0; for (var s = 0; s < screenCount; s++) {{ var d = desktopForScreen(s); if (!d) continue; \
            d.wallpaperPlugin = 'org.kde.image'; d.currentConfigGroup = Array('Wallpaper', 'org.kde.image', 'General'); \
            d.writeConfig('Image', {u}); d.writeConfig('PreviewImage', {u}); d.reloadConfig(); \
            if (d.readConfig('Image') == {u}) n++; }} print('wallpaper set on ' + n + ' of ' + screenCount + ' screens');",
            u = serde_json::to_string(&uri).unwrap());
        let out = Command::new(q).args(["org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", &js]).output()
            .map_err(|e| e.to_string())?;
        let res = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        for key in ["Image", "PreviewImage"] {
            let _ = Command::new("kwriteconfig6").args(["--file", "kscreenlockerrc", "--group", "Greeter", "--group", "Wallpaper",
                "--group", "org.kde.image", "--group", "General", "--key", key, &uri]).status();
        }
        let set_all = res.split("set on ").nth(1).and_then(|r| {
            let mut it = r.split_whitespace();
            let (a, _, b) = (it.next()?, it.next()?, it.next()?);
            Some(a == b && a != "0")
        }).unwrap_or(false);
        if !set_all {
            return Err(format!("desktop wallpaper: {}", res.trim()));
        }
        log("+ wallpaper set (desktop + lock screen)".into());
        Ok(())
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn kscreen_args_for_a_mirror_layout() {
        let ks = serde_json::json!({"outputs": [
            {"id": 1, "name": "DP-1", "connected": true, "enabled": true, "modes": [{"id": "a", "size": {"width": 2560, "height": 1440}, "refreshRate": 179.98}]},
            {"id": 2, "name": "HDMI-A-2", "connected": true, "enabled": true, "modes": [{"id": "b", "size": {"width": 1920, "height": 1080}, "refreshRate": 60.0}]},
            {"id": 3, "name": "DP-3", "connected": true, "enabled": true, "modes": []}]});
        let names: std::collections::HashMap<String, String> = [("DP-1", "Main"), ("HDMI-A-2", "Capture"), ("DP-3", "Spare")]
            .iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        let l = Layout { saved_from: "test".into(), monitors: vec![
            Monitor { name: "Main".into(), width: 2560, height: 1440, refresh: 180.0, rotation: "none".into(), x: 0, y: 0, primary: true, mirror: None },
            Monitor { name: "Capture".into(), width: 1920, height: 1080, refresh: 60.0, rotation: "none".into(), x: 0, y: 0, primary: false, mirror: Some("Main".into()) }]};
        let args = kscreen_args(&l, &ks, &names, &|_| {});
        assert!(args.contains(&"output.DP-1.mode.a".to_string()));
        assert!(args.contains(&"output.HDMI-A-2.mirror.DP-1".to_string()));
        assert!(args.contains(&"output.DP-3.disable".to_string()));
        assert!(!args.iter().any(|a| a.starts_with("output.HDMI-A-2.position")));
    }

    #[test]
    fn edid_monitor_name() {
        let mut raw = vec![0u8; 128];
        raw[72..77].copy_from_slice(&[0, 0, 0, 0xFC, 0]);
        raw[77..90].copy_from_slice(b"Odyssey G50\n ");
        assert_eq!(edid_name(&raw).as_deref(), Some("Odyssey G50"));
    }
}

#[cfg(all(test, not(windows)))]
mod live {
    /// Reads this PC's monitors and prints the kscreen-doctor command a re-apply would use (nothing is applied).
    /// Run with: cargo test -- --ignored --nocapture read_this_pc
    #[test]
    #[ignore]
    fn read_this_pc() {
        let ms = super::current().unwrap();
        let l = super::Layout { monitors: ms, saved_from: "live test".into() };
        println!("LAYOUT: {}", super::summary(&l));
        let args = super::kscreen_args(&l, &super::kscreen().unwrap(), &super::connector_names(), &|m| println!("{m}"));
        println!("WOULD RUN: kscreen-doctor {}", args.join(" "));
    }
}

#[cfg(test)]
mod validation_tests {
    use super::*;
    fn m(rotation: &str, w: u32, refresh: f64) -> Monitor {
        Monitor { name: "Screen".into(), width: w, height: 1080, refresh, rotation: rotation.into(), x: 0, y: 0, primary: true, mirror: None }
    }
    #[test]
    fn shared_layout_is_checked() {
        let ok = Layout { monitors: vec![m("right", 1920, 60.0)], saved_from: "x".into() };
        assert!(valid(&ok));
        for bad in [m("none output.DP-1.disable", 1920, 60.0), m("none", 0, 60.0), m("none", 1920, f64::NAN), m("none", 99999, 60.0)] {
            assert!(!valid(&Layout { monitors: vec![bad], saved_from: "x".into() }));
        }
        assert!(!valid(&Layout { monitors: vec![], saved_from: "x".into() }));
    }
}
