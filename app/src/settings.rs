//! Small persisted settings file (`%LOCALAPPDATA%\Ragamuffin\settings.json`).
//!
//! Prompt, mode, keep-alive, context window and model are per vault. The flat fields hold the
//! active vault's values so every consumer keeps reading `settings.model` etc.; `defaults` is
//! the baseline for vaults that have no saved preferences yet.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

pub const DEFAULT_MODEL: &str = "gemma4:26b";
pub const DEFAULT_NUM_CTX: u32 = 8192;
pub const DEFAULT_VAULT: &str = "";
pub const DEFAULT_SYSTEM_PROMPT: &str = "You are an expert lore keeper and creative writing partner for a novelist. \
Answer the user's question using ONLY the provided context from their notes. When brainstorming or \
ideating, separate canon facts from new ideas clearly.";

/// The preferences that vary per vault.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Prefs {
    pub model: String,
    pub num_ctx: u32,
    pub mode: String,
    pub system_prompt: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Settings {
    #[serde(default = "default_model")]
    pub model: String,
    #[serde(default = "default_num_ctx")]
    pub num_ctx: u32,
    #[serde(default = "default_keep_alive")]
    pub keep_alive: String,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default = "default_system_prompt")]
    pub system_prompt: String,
    #[serde(default = "default_vault")]
    pub vault_path: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub known_vaults: Vec<String>,
    /// Baseline for vaults without saved preferences. Missing in files written before
    /// per-vault settings existed; `load()` fills it from the flat fields.
    #[serde(default)]
    pub defaults: Option<Prefs>,
    #[serde(default)]
    pub vaults: HashMap<String, Prefs>,
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_width: Option<u32>,
    #[serde(default)]
    pub window_height: Option<u32>,
}

fn default_model() -> String {
    DEFAULT_MODEL.to_string()
}

fn default_num_ctx() -> u32 {
    DEFAULT_NUM_CTX
}

fn default_keep_alive() -> String {
    "5m".to_string()
}

fn default_mode() -> String {
    "Strict".to_string()
}

fn default_system_prompt() -> String {
    DEFAULT_SYSTEM_PROMPT.to_string()
}

fn default_vault() -> String {
    DEFAULT_VAULT.to_string()
}

fn default_theme() -> String {
    "dark".to_string()
}

impl Default for Settings {
    fn default() -> Self {
        let mut settings = Self {
            model: default_model(),
            num_ctx: default_num_ctx(),
            keep_alive: default_keep_alive(),
            mode: default_mode(),
            system_prompt: default_system_prompt(),
            vault_path: default_vault(),
            theme: default_theme(),
            known_vaults: Vec::new(),
            defaults: None,
            vaults: HashMap::new(),
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
        };
        settings.defaults = Some(settings.prefs());
        settings
    }
}

impl Settings {
    /// The active vault's preferences.
    pub fn prefs(&self) -> Prefs {
        Prefs {
            model: self.model.clone(),
            num_ctx: self.num_ctx,
            mode: self.mode.clone(),
            system_prompt: self.system_prompt.clone(),
        }
    }

    pub fn apply_prefs(&mut self, prefs: Prefs) {
        self.model = prefs.model;
        self.num_ctx = prefs.num_ctx;
        self.mode = prefs.mode;
        self.system_prompt = prefs.system_prompt;
    }

    /// Preferences for `vault`, falling back to the defaults for unseen vaults.
    pub fn prefs_for(&self, vault: &str) -> Prefs {
        self.vaults
            .get(vault)
            .cloned()
            .or_else(|| self.defaults.clone())
            .unwrap_or_else(|| self.prefs())
    }

    /// Saves the active flat fields under the current vault (no-op without a vault).
    pub fn store_active_prefs(&mut self) {
        if !self.vault_path.is_empty() {
            let prefs = self.prefs();
            self.vaults.insert(self.vault_path.clone(), prefs);
        }
    }

    /// Persists the active prefs, switches the active vault and loads its prefs.
    pub fn switch_to(&mut self, path: &str) {
        self.store_active_prefs();
        self.vault_path = path.to_string();
        let prefs = self.prefs_for(path);
        self.apply_prefs(prefs);
        remember_vault(self);
    }

    /// Persists the active flat fields as the defaults (used when no vault is selected).
    pub fn store_defaults(&mut self) {
        self.defaults = Some(self.prefs());
    }
}

pub fn path() -> PathBuf {
    crate::paths::data_dir().join("settings.json")
}

pub fn load() -> Settings {
    let mut settings: Settings = std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // Files written before per-vault settings: the flat values become the defaults.
    if settings.defaults.is_none() {
        settings.defaults = Some(settings.prefs());
    }
    let prefs = settings.prefs_for(&settings.vault_path.clone());
    settings.apply_prefs(prefs);
    settings
}

pub fn save(settings: &Settings) {
    if let Some(dir) = path().parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(path(), text);
    }
}

/// Vault path honouring the `RAGAMUFFIN_VAULT` override.
pub fn vault_path(settings: &Settings) -> PathBuf {
    std::env::var_os("RAGAMUFFIN_VAULT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(&settings.vault_path))
}

pub fn temperature(mode: &str) -> f32 {
    if mode.eq_ignore_ascii_case("creative") {
        0.7
    } else {
        0.1
    }
}

/// Keeps the current vault in the switcher list.
pub fn remember_vault(settings: &mut Settings) {
    if settings.vault_path.is_empty() {
        return;
    }
    if !settings
        .known_vaults
        .iter()
        .any(|vault| vault == &settings.vault_path)
    {
        settings.known_vaults.push(settings.vault_path.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vaults_keep_separate_preferences() {
        let mut settings = Settings::default();
        settings.vault_path = "A".into();
        settings.mode = "Creative".into();
        settings.store_active_prefs();

        settings.switch_to("B");
        assert_eq!(settings.mode, "Strict");
        assert_eq!(settings.num_ctx, DEFAULT_NUM_CTX);
        settings.num_ctx = 4096;
        settings.store_active_prefs();

        settings.switch_to("A");
        assert_eq!(settings.mode, "Creative");
        assert_eq!(settings.num_ctx, DEFAULT_NUM_CTX);

        settings.switch_to("B");
        assert_eq!(settings.num_ctx, 4096);
    }

    #[test]
    fn unseen_vaults_inherit_defaults() {
        let mut settings = Settings::default();
        settings.defaults = Some(Prefs {
            model: "m".into(),
            num_ctx: 2048,
            mode: "Creative".into(),
            system_prompt: "default".into(),
        });
        let prefs = settings.prefs_for("new");
        assert_eq!(prefs.model, "m");
        assert_eq!(prefs.num_ctx, 2048);
        assert_eq!(prefs.mode, "Creative");
    }
}
