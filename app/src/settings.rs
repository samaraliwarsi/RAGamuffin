//! Small persisted settings file (`%LOCALAPPDATA%\Ragamuffin\settings.json`).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_MODEL: &str = "gemma4:26b";
pub const DEFAULT_NUM_CTX: u32 = 8192;
pub const DEFAULT_VAULT: &str = "";
pub const DEFAULT_SYSTEM_PROMPT: &str = "You are an expert lore keeper and creative writing partner for a novelist. \
Answer the user's question using ONLY the provided context from their notes. When brainstorming or \
ideating, separate canon facts from new ideas clearly.";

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
    #[serde(default)]
    pub known_vaults: Vec<String>,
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

impl Default for Settings {
    fn default() -> Self {
        Self {
            model: default_model(),
            num_ctx: default_num_ctx(),
            keep_alive: default_keep_alive(),
            mode: default_mode(),
            system_prompt: default_system_prompt(),
            vault_path: default_vault(),
            known_vaults: Vec::new(),
        }
    }
}

pub fn path() -> PathBuf {
    crate::paths::data_dir().join("settings.json")
}

pub fn load() -> Settings {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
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
    if !settings
        .known_vaults
        .iter()
        .any(|vault| vault == &settings.vault_path)
    {
        settings.known_vaults.push(settings.vault_path.clone());
    }
}
