//! Where Ragamuffin keeps its state, and migration from the development layout.

use crate::settings::Settings;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const DEFAULT_VAULT_IGNORE: &str = "\
# RAGamuffin ignore rules (gitignore syntax).
# The index lives here; it must never be indexed.
.ragamuffin/

# Common editor and dependency folders.
.git/
.obsidian/
node_modules/
target/
dist/
build/
";

/// `%LOCALAPPDATA%\Ragamuffin`, or the XDG equivalent. `RAGAMUFFIN_DATA_DIR`
/// overrides it (useful for tests and portable runs).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("RAGAMUFFIN_DATA_DIR") {
        return PathBuf::from(dir);
    }
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/Ragamuffin");
    }
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("Ragamuffin");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/ragamuffin");
    }
    PathBuf::from(".ragamuffin")
}

fn vault_tag(vault: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(vault.as_bytes()));
    digest[..16].to_string()
}

/// The index stored beside the notes.
pub fn vault_local_db(vault: &str) -> PathBuf {
    Path::new(vault).join(".ragamuffin").join("index.db")
}

/// Removes the per-vault `.ragamuffin` folder (index and chat history).
pub fn delete_vault_store(vault: &str) -> std::io::Result<()> {
    let dir = Path::new(vault).join(".ragamuffin");
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

fn appdata_db_path_for(vault: &str) -> PathBuf {
    data_dir()
        .join("vaults")
        .join(vault_tag(vault))
        .join("ragamuffin.db")
}

/// Creates `<vault>/.ragamuffin` plus a `.gitignore` that ignores its own contents, so the
/// index never lands in git without the user doing anything. Also seeds
/// `<vault>/.ragamuffinignore` so the first sync already excludes the index folder.
fn prepare_vault_store(vault: &Path) -> bool {
    let dir = vault.join(".ragamuffin");
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        // A bare star also ignores this file, so the whole folder disappears from git
        // without the user adding anything to their repository's .gitignore.
        let _ = std::fs::write(&ignore, "*\n");
    }
    let vault_ignore = vault.join(".ragamuffinignore");
    if !vault_ignore.exists() {
        let _ = std::fs::write(&vault_ignore, DEFAULT_VAULT_IGNORE);
    }
    true
}

/// One database per vault, stored inside the vault when it is writable; otherwise the
/// AppData location is used as a fallback (read-only media, missing folder, ...).
pub fn db_path_for(vault: &str) -> PathBuf {
    let vault_path = Path::new(vault);
    if vault_path.is_dir() && prepare_vault_store(vault_path) {
        return vault_local_db(vault);
    }
    appdata_db_path_for(vault)
}

pub fn current_db(settings: &Settings) -> PathBuf {
    // Honour RAGAMUFFIN_VAULT the same way indexing does, so a temporary override
    // cannot write into a different vault's database.
    db_path_for(&crate::settings::vault_path(settings).to_string_lossy())
}

/// Moves any earlier AppData index into its vault on first run, then removes the empty
/// directories. The vault notes are never touched.
pub fn migrate_index_to_vault(settings: &Settings) {
    let mut vaults = settings.known_vaults.clone();
    if !vaults.contains(&settings.vault_path) {
        vaults.push(settings.vault_path.clone());
    }
    for vault in vaults {
        let path = Path::new(&vault);
        if !path.is_dir() {
            continue;
        }
        let local = vault_local_db(&vault);
        if local.exists() {
            continue;
        }
        let old = appdata_db_path_for(&vault);
        if old.exists() && prepare_vault_store(path) && std::fs::copy(&old, &local).is_ok() {
            let _ = std::fs::remove_file(&old);
        }
    }

    let legacy_root = data_dir().join("vaults");
    if let Ok(entries) = std::fs::read_dir(&legacy_root) {
        for entry in entries.flatten() {
            let dir = entry.path();
            let empty = std::fs::read_dir(&dir)
                .map(|mut iter| iter.next().is_none())
                .unwrap_or(false);
            if dir.is_dir() && empty {
                let _ = std::fs::remove_dir(&dir);
            }
        }
        let _ = std::fs::remove_dir(&legacy_root);
    }
}

/// The state directory used before the move to AppData (inside the source tree).
pub fn legacy_source_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("data")
}

/// Copies `settings.json` and the per-vault databases out of the repository on first
/// run. The originals are left in place as a fallback; copies only fill gaps (or replace
/// a database that holds no notes), so this is safe to run on every start.
pub fn migrate_legacy_location() {
    if std::env::var_os("RAGAMUFFIN_DATA_DIR").is_some() {
        return;
    }
    let old = legacy_source_dir();
    let new = data_dir();
    if old == new || !old.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&new);

    let settings_from = old.join("settings.json");
    let settings_to = new.join("settings.json");
    if settings_from.exists() && !settings_to.exists() {
        let _ = std::fs::copy(&settings_from, &settings_to);
    }

    let old_vaults = old.join("vaults");
    if old_vaults.is_dir() {
        copy_tree(&old_vaults, &new.join("vaults"));
    }

    // Very first spike: a single database not yet split per vault.
    let old_spike = old.join("spike.db");
    if old_spike.exists() {
        let target = db_path_for(&crate::settings::load().vault_path);
        crate::paths::migrate_legacy_db(&target);
    }
}

fn copy_tree(src: &Path, dst: &Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    let _ = std::fs::create_dir_all(dst);
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_tree(&from, &to);
        } else {
            copy_file(&from, &to);
        }
    }
}

fn copy_file(from: &Path, to: &Path) {
    if to.exists() {
        // Replace a database that was created empty, for example by an earlier run.
        let replaceable = from.extension().and_then(|e| e.to_str()) == Some("db")
            && crate::db::Store::open(to)
                .ok()
                .and_then(|store| store.stats().ok())
                .map(|(notes, _)| notes == 0)
                .unwrap_or(false);
        if !replaceable {
            return;
        }
    }
    let _ = std::fs::copy(from, to);
}

/// Moves a pre-per-vault `spike.db` into the target database when the target is
/// missing or empty. Safe to call repeatedly.
pub fn migrate_legacy_db(target: &Path) {
    let candidates = [legacy_source_dir().join("spike.db"), data_dir().join("spike.db")];
    let Some(legacy) = candidates.iter().find(|path| path.exists()) else {
        return;
    };
    if target.exists() {
        let empty = crate::db::Store::open(target)
            .ok()
            .and_then(|store| store.stats().ok())
            .map(|(notes, _)| notes == 0)
            .unwrap_or(false);
        if !empty {
            return;
        }
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", target.display()));
        }
    }
    if let Some(dir) = target.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::rename(legacy, target);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vaults_get_separate_databases() {
        assert_ne!(db_path_for(r"D:\Vaults\Alpha"), db_path_for(r"D:\Vaults\Beta"));
        assert_eq!(db_path_for(r"D:\Vaults\Alpha"), db_path_for(r"D:\Vaults\Alpha"));
    }

    #[test]
    fn first_vault_prepare_seeds_ignore_file_without_overwriting() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!(
                "ragamuffin-ignore-test-{}-{stamp}",
                std::process::id()
            ));
        std::fs::create_dir_all(&root).unwrap();

        assert!(prepare_vault_store(&root));
        let ignore = root.join(".ragamuffinignore");
        let seeded = std::fs::read_to_string(&ignore).unwrap();
        assert!(seeded.contains(".ragamuffin/"));

        std::fs::write(&ignore, "custom-rule\n").unwrap();
        assert!(prepare_vault_store(&root));
        assert_eq!(std::fs::read_to_string(&ignore).unwrap(), "custom-rule\n");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_vault_store_removes_only_the_index_folder() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("ragamuffin-store-test-{stamp}"));
        std::fs::create_dir_all(root.join(".ragamuffin")).unwrap();
        std::fs::write(root.join("note.md"), "# Keep").unwrap();
        std::fs::write(root.join(".ragamuffin").join("index.db"), "x").unwrap();

        delete_vault_store(root.to_str().unwrap()).unwrap();

        assert!(!root.join(".ragamuffin").exists());
        assert!(root.join("note.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}

// TEMP DEBUG
