//! The built-in app catalog (catalog/apps.toml, compiled into the binary).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const CATALOG: &str = include_str!("../../catalog/apps.toml");

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
pub struct BackupSpec {
    #[serde(default)]
    pub linux: Vec<String>,
    #[serde(default)]
    pub windows: Vec<String>,
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct App {
    pub id: String,
    pub name: String,
    pub category: String,
    pub winget: Option<String>,
    pub pacman: Option<String>,
    pub aur: Option<String>,
    pub apt: Option<String>,
    pub dnf: Option<String>,
    pub zypper: Option<String>,
    pub flatpak: Option<String>,
    pub note: Option<String>,
    pub backup: Option<BackupSpec>,
    /// Program names (Linux process name, Windows .exe) that must be closed before restoring the settings,
    /// or the app writes its old settings back when it quits.
    #[serde(default)]
    pub close: Vec<String>,
}

#[derive(Deserialize)]
struct File {
    app: Vec<App>,
}

pub fn apps() -> Vec<App> {
    toml::from_str::<File>(CATALOG).expect("built-in catalog is valid TOML").app
}

pub fn find(id: &str) -> Option<App> {
    apps().into_iter().find(|a| a.id == id)
}

impl App {
    /// The settings paths for this OS, as written in the catalog (templates).
    pub fn backup_templates(&self, os: &str) -> Vec<String> {
        match &self.backup {
            Some(b) if os == "windows" => b.windows.clone(),
            Some(b) => b.linux.clone(),
            None => vec![],
        }
    }
    pub fn excludes(&self) -> Vec<String> {
        self.backup.as_ref().map(|b| b.exclude.clone()).unwrap_or_default()
    }
}

/// Fill in {home}, {config}, {data}, {appdata}, {local}, {docs}.
pub fn expand(template: &str) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let config = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    let data = dirs::data_local_dir().unwrap_or_else(|| home.join(".local/share"));
    let docs = dirs::document_dir().unwrap_or_else(|| home.join("Documents"));
    let s = template
        .replace("{home}", &home.to_string_lossy())
        .replace("{config}", &config.to_string_lossy())
        .replace("{appdata}", &config.to_string_lossy())
        .replace("{data}", &data.to_string_lossy())
        .replace("{local}", &data.to_string_lossy())
        .replace("{docs}", &docs.to_string_lossy());
    if s.contains('{') {
        return None;
    }
    Some(PathBuf::from(s))
}
