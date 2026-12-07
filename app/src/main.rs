#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use ragamuffin::{db, indexer, markdown, ollama, paths, settings};
use std::path::PathBuf;
use slint::{ComponentHandle, ModelRc, PhysicalPosition, PhysicalSize, VecModel};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

slint::include_modules!();

const DEMO_TEXT: &str = r#"# Rendering check

A **bold** phrase, an *italic* one, and `inline code` in a paragraph.

## Lists and code

- first item
- second item

```rust
fn main() {
    println!("code blocks render");
}
```

> A block quote, which StyledText would otherwise reject.

| field | value |
| --- | --- |
| status | ok |
| mode | demo |
"#;

#[derive(Clone)]
struct UiMsg {
    role: String,
    sources: String,
    text: String,
    coverage: String,
    thinking: String,
    thinking_open: bool,
    thinking_scroll: f32,
}

enum Ev {
    Chunk(String),
    Sources(String),
    Coverage(String),
    CitationCheck(String),
    Thinking(String),
    Status(String),
    ReloadSources,
    SyncFinished,
    Error(String),
    Done,
}

fn vault_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    trace("main enter");
    paths::migrate_legacy_location();
    trace("legacy location done");
    paths::migrate_index_to_vault(&settings::load());
    trace("index migration done");
    let _instance_guard = match acquire_instance_lock() {
        Some(handle) => {
            trace("lock acquired");
            handle
        }
        None => {
            trace("lock failed");
            focus_running_window();
            return Ok(());
        }
    };
    trace("gui start");
    gui()?;
    trace("gui returned");
    Ok(())
}

/// Writes startup checkpoints to `<data dir>/startup-trace.log` when `RAGAMUFFIN_TRACE` is set.
/// Useful when a launch silently exits before the window appears.
fn trace(message: &str) {
    let Some(configured) = std::env::var_os("RAGAMUFFIN_TRACE") else {
        return;
    };
    let path = PathBuf::from(configured);
    let path = if path.is_absolute() {
        path
    } else {
        paths::data_dir().join("startup-trace.log")
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|delta| delta.as_millis())
        .unwrap_or(0);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = writeln!(file, "{stamp} {message}");
    }
}

/// Holds an exclusive lock for the lifetime of the process. A second launch fails the lock,
/// brings the existing window forward and exits instead of spawning another window (and another
/// GPU-resident model).
fn acquire_instance_lock() -> Option<std::fs::File> {
    let dir = paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(dir.join("ragamuffin.lock"))
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(_) => None,
    }
}

/// Restores and focuses the window of an already running instance.
fn focus_running_window() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
        };
        let title: Vec<u16> = "RAGamuffin\0".encode_utf16().collect();
        for _ in 0..20 {
            let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if !hwnd.is_null() {
                unsafe {
                    ShowWindow(hwnd, SW_RESTORE);
                    SetForegroundWindow(hwnd);
                }
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
}

// ---------------------------------------------------------------- UI helpers

fn sync_settings_to_ui(ui: &AppWindow, s: &settings::Settings) {
    ui.set_model(s.model.clone().into());
    ui.set_theme_mode(s.theme.clone().into());
    ui.set_vault_path(s.vault_path.clone().into());
    ui.set_system_prompt(s.system_prompt.clone().into());
    ui.set_mode(s.mode.clone().into());
    ui.set_keep_alive(s.keep_alive.clone().into());
    ui.set_num_ctx(s.num_ctx.to_string().into());
    let defaults = s.defaults.clone().unwrap_or_else(|| s.prefs());
    ui.set_default_model(defaults.model.into());
    ui.set_default_num_ctx(defaults.num_ctx.to_string().into());
    ui.set_default_mode(defaults.mode.into());
    ui.set_default_system_prompt(defaults.system_prompt.into());
    ui.set_settings_scope(if s.vault_path.trim().is_empty() {
        "No vault selected — editing defaults".into()
    } else {
        format!("For {}", vault_name(&s.vault_path)).into()
    });
}

fn apply_theme(ui: &AppWindow, mode: &str) {
    ui.global::<Theme>()
        .set_light(theme_is_light(mode));
}

fn theme_is_light(mode: &str) -> bool {
    match mode.to_ascii_lowercase().as_str() {
        "light" => true,
        "dark" => false,
        _ => system_uses_light(),
    }
}

#[cfg(windows)]
fn system_uses_light() -> bool {
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };

    let subkey: Vec<u16> =
        "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
    let value: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
    let mut data: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            &mut data as *mut u32 as *mut std::ffi::c_void,
            &mut size,
        )
    };
    status == 0 && data != 0
}

#[cfg(not(windows))]
fn system_uses_light() -> bool {
    false
}

fn apply_native_titlebar(light: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
        use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;

        let title: Vec<u16> = "RAGamuffin\0".encode_utf16().collect();
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if hwnd.is_null() {
            return;
        }
        let dark: i32 = if light { 0 } else { 1 };
        let value = &dark as *const i32 as *const core::ffi::c_void;
        let size = std::mem::size_of::<i32>() as u32;
        // 20 is the current attribute; 19 is the pre-20H1 fallback.
        if DwmSetWindowAttribute(hwnd, 20, value, size) != 0 {
            let _ = DwmSetWindowAttribute(hwnd, 19, value, size);
        }
    }
    #[cfg(not(windows))]
    let _ = light;
}

fn set_anchor_model(ui: &AppWindow, anchors: &[(String, bool)]) {
    let items: Vec<AnchorFile> = anchors
        .iter()
        .map(|(name, selected)| AnchorFile {
            name: name.clone().into(),
            selected: *selected,
        })
        .collect();
    ui.set_anchors(ModelRc::from(Rc::new(VecModel::from(items))));
}

fn reload_anchors(ui: &AppWindow, anchors: &Rc<RefCell<Vec<(String, bool)>>>, db: &Path) {
    let selected: std::collections::HashMap<String, bool> =
        anchors.borrow().iter().cloned().collect();
    let mut list = Vec::new();
    if let Ok(store) = db::Store::open(db) {
        if let Ok(sources) = store.sources() {
            for source in sources {
                let is_selected = *selected.get(&source).unwrap_or(&false);
                list.push((source, is_selected));
            }
        }
    }
    *anchors.borrow_mut() = list;
    set_anchor_model(ui, &anchors.borrow());
}

fn refresh_vaults(ui: &AppWindow, s: &settings::Settings) {
    let entries: Vec<VaultEntry> = s
        .known_vaults
        .iter()
        .map(|path| VaultEntry {
            name: vault_name(path).into(),
            path: path.clone().into(),
            active: path == &s.vault_path,
        })
        .collect();
    ui.set_vaults(ModelRc::from(Rc::new(VecModel::from(entries))));
    ui.set_vault_name(if s.vault_path.trim().is_empty() {
        Default::default()
    } else {
        vault_name(&s.vault_path).into()
    });
}

fn load_messages(path: &Path) -> Vec<UiMsg> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<Vec<String>>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            if row.len() < 3 {
                return None;
            }
            Some(UiMsg {
                role: row[0].clone(),
                text: row[1].clone(),
                sources: row[2].clone(),
                coverage: row.get(3).cloned().unwrap_or_default(),
                thinking: row.get(4).cloned().unwrap_or_default(),
                thinking_open: false,
                thinking_scroll: 0.0,
            })
        })
        .collect()
}

fn save_messages(path: &Path, messages: &[UiMsg]) {
    let rows: Vec<(&str, &str, &str, &str, &str)> = messages
        .iter()
        .map(|m| {
            (
                m.role.as_str(),
                m.text.as_str(),
                m.sources.as_str(),
                m.coverage.as_str(),
                m.thinking.as_str(),
            )
        })
        .collect();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&rows) {
        let _ = std::fs::write(path, text);
    }
}

fn load_vault_state(
    ui: &AppWindow,
    messages: &Rc<RefCell<Vec<UiMsg>>>,
    anchors: &Rc<RefCell<Vec<(String, bool)>>>,
    s: &settings::Settings,
) {
    if s.vault_path.trim().is_empty() {
        messages.borrow_mut().clear();
        rebuild(ui, &messages.borrow());
        anchors.borrow_mut().clear();
        set_anchor_model(ui, &[]);
        ui.set_status("set a vault path in Settings".into());
        return;
    }

    let db_path = paths::current_db(s);
    paths::migrate_legacy_db(&db_path);
    let messages_path = paths::vault_messages_path(&settings::vault_path(s).to_string_lossy());
    *messages.borrow_mut() = load_messages(&messages_path);
    rebuild(ui, &messages.borrow());
    reload_anchors(ui, anchors, &db_path);
    match db::Store::open(&db_path).and_then(|store| store.stats()) {
        Ok((notes, chunks)) if notes > 0 => {
            ui.set_status(format!("{notes} notes · {chunks} chunks · {}", s.model).into())
        }
        _ => ui.set_status("no index yet — press Sync vault".into()),
    }
}

fn command(id: &str, label: &str, shortcut: &str) -> CommandItem {
    CommandItem {
        id: id.into(),
        label: label.into(),
        shortcut: shortcut.into(),
        enabled: true,
        danger: false,
    }
}

fn palette_commands(messages: &[UiMsg], s: &settings::Settings) -> Vec<CommandItem> {
    let mut commands = vec![
        command("vault-settings", "Vault settings…", "Ctrl+,"),
        command("global-settings", "Global settings…", ""),
        command("sync", "Sync vault", ""),
        command("clear", "Clear chat…", ""),
        command("sidebar", "Toggle sidebar", "Ctrl+B"),
        command("copy-last", "Copy last answer", "Ctrl+Shift+C"),
        command("focus", "Focus input", ""),
        command("open-folder", "Open vault folder", ""),
        command("quit", "Quit", ""),
    ];
    let has_assistant = messages
        .iter()
        .any(|message| message.role == "assistant" && !message.text.trim().is_empty());
    commands[2].enabled = !s.vault_path.trim().is_empty();
    commands[3].enabled = !messages.is_empty();
    commands[3].danger = true;
    commands[5].enabled = has_assistant;
    commands[7].enabled = !s.vault_path.trim().is_empty();
    for vault in &s.known_vaults {
        if vault != &s.vault_path {
            commands.push(CommandItem {
                id: format!("switch:{vault}").into(),
                label: format!("Switch vault → {}", vault_name(vault)).into(),
                shortcut: "".into(),
                enabled: true,
                danger: false,
            });
        }
    }
    commands
}

fn filtered_commands(all: &[CommandItem], query: &str) -> Vec<CommandItem> {
    let terms: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if terms.is_empty() {
        return all.to_vec();
    }
    all.iter()
        .filter(|command| {
            let label = command.label.to_lowercase();
            terms.iter().all(|term| label.contains(term))
        })
        .cloned()
        .collect()
}

fn set_palette_model(ui: &AppWindow, commands: Vec<CommandItem>) {
    ui.set_commands(ModelRc::from(Rc::new(VecModel::from(commands))));
}

fn copy_last_answer(ui: &AppWindow, messages: &[UiMsg]) {
    if let Some(text) = messages
        .iter()
        .rev()
        .find(|message| message.role == "assistant" && !message.text.is_empty())
        .map(|message| message.text.clone())
    {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if clipboard.set_text(text).is_ok() {
                ui.set_status("copied last answer".into());
            }
        }
    }
}

fn open_settings(ui: &AppWindow, s: &settings::Settings, tab: i32) {
    sync_settings_to_ui(ui, s);
    ui.set_settings_tab(tab);
    ui.set_settings_open(true);
}

fn clear_chat(ui: &AppWindow, messages: &Rc<RefCell<Vec<UiMsg>>>, s: &settings::Settings) {
    messages.borrow_mut().clear();
    rebuild(ui, &messages.borrow());
    save_messages(&paths::vault_messages_path(&settings::vault_path(s).to_string_lossy()), &[]);
}

fn switch_to_vault(
    ui: &AppWindow,
    settings: &Rc<RefCell<settings::Settings>>,
    messages: &Rc<RefCell<Vec<UiMsg>>>,
    anchors: &Rc<RefCell<Vec<(String, bool)>>>,
    path: &str,
) {
    let switched = {
        let mut s = settings.borrow_mut();
        if path == s.vault_path {
            None
        } else {
            s.switch_to(path);
            settings::save(&s);
            Some(s.clone())
        }
    };
    if let Some(s) = switched {
        sync_settings_to_ui(ui, &s);
        refresh_vaults(ui, &s);
        load_vault_state(ui, messages, anchors, &s);
    }
}

// ---------------------------------------------------------------- GUI

fn gui() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let settings = Rc::new(RefCell::new(settings::load()));
    {
        let s = settings.borrow();
        if let (Some(x), Some(y)) = (s.window_x, s.window_y) {
            ui.window().set_position(PhysicalPosition::new(x, y));
        }
        if let (Some(width), Some(height)) = (s.window_width, s.window_height) {
            ui.window().set_size(PhysicalSize::new(width, height));
        }
    }
    {
        let mut s = settings.borrow_mut();
        let before = s.known_vaults.len();
        settings::remember_vault(&mut s);
        if s.known_vaults.len() != before {
            settings::save(&s);
        }
    }

    let messages: Rc<RefCell<Vec<UiMsg>>> = Rc::new(RefCell::new(Vec::new()));
    let anchors: Rc<RefCell<Vec<(String, bool)>>> = Rc::new(RefCell::new(Vec::new()));
    let all_commands: Rc<RefCell<Vec<CommandItem>>> = Rc::new(RefCell::new(Vec::new()));
    let (tx, rx) = channel::<Ev>();
    let rx = Rc::new(RefCell::new(rx));
    let cancel = Arc::new(AtomicBool::new(false));
    let stopped = Rc::new(Cell::new(false));

    sync_settings_to_ui(&ui, &settings.borrow());
    apply_theme(&ui, &settings.borrow().theme);
    let light = theme_is_light(&settings.borrow().theme);
    slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
        apply_native_titlebar(light);
    });
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
    refresh_vaults(&ui, &settings.borrow());
    load_vault_state(&ui, &messages, &anchors, &settings.borrow());

    if std::env::var_os("RAGAMUFFIN_DEMO").is_some() {
        {
            let mut msgs = messages.borrow_mut();
            msgs.push(UiMsg {
                role: "user".into(),
                sources: String::new(),
                text: "Render check: headings, code, quote, table.".into(),
                coverage: String::new(),
                thinking: String::new(),
                thinking_open: false,
                thinking_scroll: 0.0,
            });
            msgs.push(UiMsg {
                role: "assistant".into(),
                sources: "docs/example.md".into(),
                text: DEMO_TEXT.into(),
                coverage: "Demo: 1 source".into(),
                thinking: String::new(),
                thinking_open: false,
                thinking_scroll: 0.0,
            });
        }
        rebuild(&ui, &messages.borrow());
    }

    // Sync vault.
    let tx_sync = tx.clone();
    let settings_sync = settings.clone();
    let weak_sync = ui.as_weak();
    ui.on_sync_vault(move || {
        if let Some(ui) = weak_sync.upgrade() {
            ui.set_is_syncing(true);
            ui.set_status("Syncing vault…".into());
        }
        let tx = tx_sync.clone();
        let vault = settings::vault_path(&settings_sync.borrow());
        let db_path = paths::current_db(&settings_sync.borrow());
        thread::spawn(move || {
            let result = (|| -> anyhow::Result<(usize, usize, i64, i64)> {
                let mut store = db::Store::open(&db_path)?;
                let stats =
                    indexer::sync(&mut store, &vault, |path| println!("indexing {path}"))?;
                let (notes, chunks) = store.stats()?;
                Ok((stats.files, stats.removed, notes, chunks))
            })();
            match result {
                Ok((changed, removed, notes, chunks)) => {
                    let suffix = if removed > 0 {
                        format!(" · {removed} removed")
                    } else {
                        String::new()
                    };
                    tx.send(Ev::Status(format!(
                        "{notes} notes · {chunks} chunks · {changed} updated{suffix}"
                    )))
                    .ok();
                    tx.send(Ev::ReloadSources).ok();
                }
                Err(error) => {
                    tx.send(Ev::Error(format!("sync failed: {error}"))).ok();
                }
            }
            tx.send(Ev::Done).ok();
            tx.send(Ev::SyncFinished).ok();
        });
    });

    // Open settings, focused on the persisted values.
    let weak_settings = ui.as_weak();
    let settings_open = settings.clone();
    ui.on_open_settings(move |tab| {
        if let Some(ui) = weak_settings.upgrade() {
            open_settings(&ui, &settings_open.borrow(), tab);
        }
    });

    // Save vault settings. A changed vault switches the whole database.
    let settings_save = settings.clone();
    let weak_save = ui.as_weak();
    let messages_save = messages.clone();
    let anchors_save = anchors.clone();
    ui.on_save_vault_settings(move |path, prompt, mode, num_ctx| {
        let previous_vault = settings_save.borrow().vault_path.clone();
        let saved = {
            let mut s = settings_save.borrow_mut();
            let new_path = path.to_string();
            if !s.vault_path.is_empty() && s.vault_path != new_path {
                s.store_active_prefs();
            }
            s.vault_path = new_path.clone();
            s.system_prompt = prompt.to_string();
            s.mode = mode.to_string();
            s.num_ctx = num_ctx
                .trim()
                .parse()
                .unwrap_or(settings::DEFAULT_NUM_CTX)
                .clamp(512, 131_072);
            if new_path.is_empty() {
                s.store_defaults();
            } else {
                s.store_active_prefs();
                settings::remember_vault(&mut s);
            }
            settings::save(&s);
            s.clone()
        };

        if let Some(ui) = weak_save.upgrade() {
            ui.set_settings_open(false);
            refresh_vaults(&ui, &saved);
            if saved.vault_path != previous_vault {
                load_vault_state(&ui, &messages_save, &anchors_save, &saved);
            } else {
                ui.set_status(
                    format!("settings saved · {} · ctx {}", saved.model, saved.num_ctx).into(),
                );
            }
        }
    });

    // Global settings: keep-alive and the defaults for vaults that have no saved settings.
    let settings_global = settings.clone();
    let weak_global = ui.as_weak();
    ui.on_save_global_settings(move |keepalive, model, num_ctx, mode, prompt| {
        let saved = {
            let mut s = settings_global.borrow_mut();
            s.keep_alive = keepalive.to_string();
            s.defaults = Some(settings::Prefs {
                model: model.to_string(),
                num_ctx: num_ctx
                    .trim()
                    .parse()
                    .unwrap_or(settings::DEFAULT_NUM_CTX)
                    .clamp(512, 131_072),
                mode: mode.to_string(),
                system_prompt: prompt.to_string(),
            });
            settings::save(&s);
            s.clone()
        };
        if let Some(ui) = weak_global.upgrade() {
            ui.set_settings_open(false);
            ui.set_status(
                format!("global settings saved · keep-alive {}", saved.keep_alive).into(),
            );
        }
    });

    let weak_reset = ui.as_weak();
    let settings_reset = settings.clone();
    ui.on_reset_vault_settings(move || {
        if let Some(ui) = weak_reset.upgrade() {
            let defaults = {
                let s = settings_reset.borrow();
                s.defaults.clone().unwrap_or_else(|| s.prefs())
            };
            ui.set_model(defaults.model.into());
            ui.set_system_prompt(defaults.system_prompt.into());
            ui.set_mode(defaults.mode.into());
            ui.set_num_ctx(defaults.num_ctx.to_string().into());
            ui.set_status("defaults loaded — Save to apply".into());
        }
    });

    // Vault switcher in the sidebar.
    let settings_switch = settings.clone();
    let weak_switch = ui.as_weak();
    let messages_switch = messages.clone();
    let anchors_switch = anchors.clone();
    ui.on_switch_vault(move |path| {
        if let Some(ui) = weak_switch.upgrade() {
            if ui.get_is_loading() {
                ui.set_status("Wait for the answer, or press Stop, before switching vaults".into());
                return;
            }
            switch_to_vault(
                &ui,
                &settings_switch,
                &messages_switch,
                &anchors_switch,
                path.as_str(),
            );
        }
    });

    // Remove a vault from the switcher (never the active one), optionally with its index.
    let pending_remove: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let pending_remove_request = pending_remove.clone();
    let weak_remove_request = ui.as_weak();
    ui.on_request_remove_vault(move |path| {
        let target = path.to_string();
        *pending_remove_request.borrow_mut() = Some(target.clone());
        if let Some(ui) = weak_remove_request.upgrade() {
            ui.set_remove_vault_name(vault_name(&target).into());
            ui.set_remove_delete_index(false);
            ui.set_remove_delete_chat(false);
            ui.set_confirm_remove_open(true);
        }
    });

    let settings_remove = settings.clone();
    let pending_remove_confirm = pending_remove.clone();
    let messages_remove = messages.clone();
    let anchors_remove = anchors.clone();
    let weak_remove = ui.as_weak();
    ui.on_confirm_remove_vault(move |delete_index, delete_chat| {
        let Some(target) = pending_remove_confirm.borrow_mut().take() else {
            return;
        };
        let Some(ui) = weak_remove.upgrade() else {
            return;
        };
        let updated = {
            let mut s = settings_remove.borrow_mut();
            let was_active = s.vault_path == target;
            s.known_vaults.retain(|vault| vault != &target);
            if was_active {
                s.vault_path.clear();
            }
            settings::save(&s);
            if delete_index {
                if let Err(error) = paths::delete_vault_index(&target) {
                    ui.set_status(format!("index delete failed: {error}").into());
                }
            }
            if delete_chat {
                if let Err(error) = paths::delete_vault_chat(&target) {
                    ui.set_status(format!("chat delete failed: {error}").into());
                }
            }
            let snapshot = s.clone();
            if was_active {
                messages_remove.borrow_mut().clear();
                rebuild(&ui, &[]);
                anchors_remove.borrow_mut().clear();
                set_anchor_model(&ui, &[]);
                ui.set_vault_name("".into());
                ui.set_status("set a vault path in Settings".into());
            }
            Some(snapshot)
        };
        if let Some(s) = updated {
            refresh_vaults(&ui, &s);
        }
    });

    let weak_delete = ui.as_weak();
    let settings_delete = settings.clone();
    ui.on_request_delete_index(move || {
        if let Some(ui) = weak_delete.upgrade() {
            ui.set_delete_index_name(vault_name(&settings_delete.borrow().vault_path).into());
            ui.set_confirm_delete_index_open(true);
        }
    });

    let weak_delete_confirm = ui.as_weak();
    let settings_delete_confirm = settings.clone();
    let anchors_delete = anchors.clone();
    ui.on_confirm_delete_index(move || {
        let Some(ui) = weak_delete_confirm.upgrade() else {
            return;
        };
        if ui.get_is_loading() || ui.get_is_syncing() {
            ui.set_status("Wait for the current operation before deleting the index".into());
            return;
        }
        let snapshot = settings_delete_confirm.borrow().clone();
        if snapshot.vault_path.trim().is_empty() {
            ui.set_status("Set a vault path first".into());
            return;
        }
        match paths::delete_vault_index(&snapshot.vault_path) {
            Ok(()) => {
                ui.set_status("Index deleted. Press Sync to rebuild it.".into());
                anchors_delete.borrow_mut().clear();
                set_anchor_model(&ui, &[]);
            }
            Err(error) => ui.set_status(format!("index delete failed: {error}").into()),
        }
    });

    // Model selection persists to the settings file.
    let settings_model = settings.clone();
    ui.on_model_changed(move |model| {
        let mut s = settings_model.borrow_mut();
        s.model = model.to_string();
        if s.vault_path.is_empty() {
            s.store_defaults();
        } else {
            s.store_active_prefs();
        }
        settings::save(&s);
    });

    // Anchor toggles.
    let anchors_toggle = anchors.clone();
    let weak_anchor = ui.as_weak();
    ui.on_toggle_anchor(move |name| {
        let target = name.to_string();
        {
            let mut list = anchors_toggle.borrow_mut();
            for (candidate, selected) in list.iter_mut() {
                if *candidate == target {
                    *selected = !*selected;
                }
            }
        }
        if let Some(ui) = weak_anchor.upgrade() {
            set_anchor_model(&ui, &anchors_toggle.borrow());
        }
    });

    // Send message.
    let weak = ui.as_weak();
    let msgs_send = messages.clone();
    let anchors_send = anchors.clone();
    let settings_send = settings.clone();
    let tx_send = tx.clone();
    let cancel_send = cancel.clone();
    let stopped_send = stopped.clone();
    ui.on_send_message(move |text| {
        let Some(ui) = weak.upgrade() else { return };
        let text = text.trim().to_string();
        if text.is_empty() || ui.get_is_loading() {
            return;
        }
        let depth = ui.get_research_depth().to_string();
        let think = ui.get_think_mode();
        let (mut survey, mut question) = if text == "/survey" {
            (true, String::new())
        } else if let Some(rest) = text.strip_prefix("/survey ") {
            (true, rest.trim().to_string())
        } else {
            (false, text.clone())
        };
        let mut deep = depth.eq_ignore_ascii_case("Deep");
        if !survey && text == "/deep" {
            deep = true;
            question = text.clone();
        } else if let Some(rest) = text.strip_prefix("/deep ") {
            deep = true;
            question = rest.trim().to_string();
        } else if text == "/quick" || text.starts_with("/quick ") {
            deep = false;
            question = text
                .strip_prefix("/quick ")
                .map(str::trim)
                .unwrap_or("")
                .to_string();
        }
        if !survey && depth.eq_ignore_ascii_case("Survey") {
            survey = true;
            question = text.clone();
        }
        if survey && question.is_empty() {
            ui.set_status("use /survey <question>".into());
            return;
        }
        if survey {
            ui.set_research_depth("Quick".into());
        }

        let history: Vec<ollama::ChatMessage> = msgs_send
            .borrow()
            .iter()
            .map(|m| ollama::ChatMessage {
                role: m.role.clone(),
                content: m.text.clone(),
            })
            .collect();

        {
            let mut msgs = msgs_send.borrow_mut();
            msgs.push(UiMsg {
                role: "user".into(),
                sources: String::new(),
                text: text.clone(),
                coverage: String::new(),
                thinking: String::new(),
                thinking_open: false,
                thinking_scroll: 0.0,
            });
            msgs.push(UiMsg {
                role: "assistant".into(),
                sources: String::new(),
                text: String::new(),
                coverage: String::new(),
                thinking: String::new(),
                thinking_open: think,
                thinking_scroll: 0.0,
            });
        }

        ui.set_is_loading(true);
        stopped_send.set(false);
        ui.set_current_input("".into());
        rebuild(&ui, &msgs_send.borrow());

        let snapshot = settings_send.borrow().clone();
        let db_path = paths::current_db(&snapshot);
        let anchor_list: Vec<String> = anchors_send
            .borrow()
            .iter()
            .filter(|(_, selected)| *selected)
            .map(|(name, _)| name.clone())
            .collect();

        cancel_send.store(false, Ordering::Relaxed);
        let cancel_thread = cancel_send.clone();
        let tx = tx_send.clone();
        thread::spawn(move || {
            let result = if survey {
                run_survey(
                    &question,
                    &tx,
                    &snapshot,
                    &db_path,
                    &cancel_thread,
                    think,
                )
            } else {
                run_query(
                    &question,
                    &history,
                    &tx,
                    &snapshot,
                    &db_path,
                    &anchor_list,
                    &cancel_thread,
                    deep,
                    think,
                )
            };
            if let Err(error) = result {
                tx.send(Ev::Error(error.to_string())).ok();
            }
            tx.send(Ev::Done).ok();
        });
    });

    // Stop generation.
    let cancel_stop = cancel.clone();
    let stopped_stop = stopped.clone();
    let messages_stop = messages.clone();
    let weak_stop = ui.as_weak();
    ui.on_stop_generation(move || {
        cancel_stop.store(true, Ordering::Relaxed);
        stopped_stop.set(true);
        if let Some(ui) = weak_stop.upgrade() {
            ui.set_is_loading(false);
            ui.set_status("stopped".into());
            let mut msgs = messages_stop.borrow_mut();
            if let Some(last) = msgs.last_mut() {
                if last.role == "assistant" && last.text.trim().is_empty() {
                    last.text = "Stopped.".into();
                }
            }
            drop(msgs);
            rebuild(&ui, &messages_stop.borrow());
        }
    });

    // Copy button on every message.
    ui.on_copy_text(|text| {
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(text.to_string());
        }
    });

    let messages_toggle = messages.clone();
    let weak_toggle = ui.as_weak();
    ui.on_toggle_thinking(move |index| {
        let Some(ui) = weak_toggle.upgrade() else { return };
        let mut msgs = messages_toggle.borrow_mut();
        if let Some(message) = msgs.get_mut(index as usize) {
            message.thinking_open = !message.thinking_open;
        }
        drop(msgs);
        rebuild(&ui, &messages_toggle.borrow());
    });

    let messages_scroll = messages.clone();
    ui.on_thinking_scrolled(move |index, offset| {
        let mut msgs = messages_scroll.borrow_mut();
        if let Some(message) = msgs.get_mut(index as usize) {
            message.thinking_scroll = offset;
        }
    });

    // Command palette.
    let weak_palette = ui.as_weak();
    let commands_all = all_commands.clone();
    let messages_palette = messages.clone();
    let settings_palette = settings.clone();
    ui.on_palette_requested(move || {
        let Some(ui) = weak_palette.upgrade() else { return };
        if ui.get_palette_open() {
            ui.set_palette_open(false);
            return;
        }
        ui.set_palette_query("".into());
        ui.set_palette_selected(0);
        let commands = palette_commands(&messages_palette.borrow(), &settings_palette.borrow());
        *commands_all.borrow_mut() = commands.clone();
        set_palette_model(&ui, commands);
        ui.set_palette_open(true);
    });

    let weak_query = ui.as_weak();
    let commands_query = all_commands.clone();
    ui.on_palette_query_changed(move |query| {
        if let Some(ui) = weak_query.upgrade() {
            let filtered = filtered_commands(&commands_query.borrow(), query.as_str());
            ui.set_palette_selected(0);
            set_palette_model(&ui, filtered);
        }
    });

    let weak_run = ui.as_weak();
    let settings_run = settings.clone();
    let messages_run = messages.clone();
    let anchors_run = anchors.clone();
    ui.on_palette_run(move |id| {
        let Some(ui) = weak_run.upgrade() else { return };
        ui.set_palette_open(false);
        let id = id.to_string();
        match id.as_str() {
            "vault-settings" => open_settings(&ui, &settings_run.borrow(), 0),
            "global-settings" => open_settings(&ui, &settings_run.borrow(), 1),
            "sync" => ui.invoke_sync_vault(),
            "clear" => ui.set_confirm_clear_open(true),
            "sidebar" => {
                let open = ui.get_sidebar_open();
                ui.set_sidebar_open(!open);
            }
            "copy-last" => copy_last_answer(&ui, &messages_run.borrow()),
            "focus" => {}
            "open-folder" => {
                let vault = settings::vault_path(&settings_run.borrow());
                if vault.is_dir() {
                    let _ = std::process::Command::new("explorer").arg(&vault).spawn();
                }
            }
            "quit" => {
                let _ = slint::quit_event_loop();
            }
            other if other.starts_with("switch:") => {
                let path = &other["switch:".len()..];
                switch_to_vault(&ui, &settings_run, &messages_run, &anchors_run, path);
            }
            _ => {}
        }
    });

    let weak_palette_close = ui.as_weak();
    ui.on_palette_close(move || {
        if let Some(ui) = weak_palette_close.upgrade() {
            ui.set_palette_open(false);
        }
    });

    let weak_confirm = ui.as_weak();
    let messages_confirm = messages.clone();
    let settings_confirm = settings.clone();
    ui.on_confirm_clear(move || {
        if let Some(ui) = weak_confirm.upgrade() {
            clear_chat(&ui, &messages_confirm, &settings_confirm.borrow());
            ui.set_confirm_clear_open(false);
            ui.set_status("chat cleared".into());
        }
    });

    let weak_copy_last = ui.as_weak();
    let messages_copy = messages.clone();
    ui.on_copy_last(move || {
        if let Some(ui) = weak_copy_last.upgrade() {
            copy_last_answer(&ui, &messages_copy.borrow());
        }
    });

    let weak_theme = ui.as_weak();
    let settings_theme = settings.clone();
    ui.on_theme_selected(move |mode| {
        if let Some(ui) = weak_theme.upgrade() {
            let mode = mode.to_string();
            {
                let mut s = settings_theme.borrow_mut();
                s.theme = mode.clone();
                settings::save(&s);
            }
            apply_theme(&ui, &mode);
            apply_native_titlebar(theme_is_light(&mode));
            ui.set_theme_mode(mode.into());
        }
    });

    let weak_system = ui.as_weak();
    let settings_system = settings.clone();
    let last_light = Rc::new(std::cell::Cell::new(theme_is_light(
        &settings.borrow().theme,
    )));
    let system_timer = slint::Timer::default();
    system_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(2),
        move || {
            if !settings_system
                .borrow()
                .theme
                .eq_ignore_ascii_case("system")
            {
                return;
            }
            let light = system_uses_light();
            if last_light.get() == light {
                return;
            }
            last_light.set(light);
            if let Some(ui) = weak_system.upgrade() {
                ui.global::<Theme>().set_light(light);
                apply_native_titlebar(light);
            }
        },
    );

    if let Some(value) = std::env::var_os("RAGAMUFFIN_SETTINGS") {
        let tab = if value == "global" { 1 } else { 0 };
        open_settings(&ui, &settings.borrow(), tab);
    }

    // Event pump on the UI thread.
    let weak = ui.as_weak();
    let msgs_timer = messages.clone();
    let anchors_timer = anchors.clone();
    let settings_timer = settings.clone();
    let stopped_timer = stopped.clone();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            let Some(ui) = weak.upgrade() else { return };
            loop {
                let event = rx.borrow().try_recv().ok();
                let Some(event) = event else { break };
                match event {
                    Ev::Chunk(chunk) => {
                        if stopped_timer.get() {
                            continue;
                        }
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            if last.text.is_empty() && !last.thinking.is_empty() {
                                last.thinking_open = false;
                            }
                            last.text.push_str(&chunk);
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::Sources(sources) => {
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            last.sources = sources;
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::Coverage(coverage) => {
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            last.coverage = coverage;
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::CitationCheck(check) => {
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            if !last.coverage.is_empty() {
                                last.coverage.push_str(" · ");
                            }
                            last.coverage.push_str(&check);
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::Thinking(thinking) => {
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            last.thinking.push_str(&thinking);
                            last.thinking_scroll = 1_000_000.0;
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::Status(text) => ui.set_status(text.into()),
                    Ev::ReloadSources => {
                        let db_path = paths::current_db(&settings_timer.borrow());
                        reload_anchors(&ui, &anchors_timer, &db_path);
                    }
                    Ev::SyncFinished => ui.set_is_syncing(false),
                    Ev::Error(error) => {
                        ui.set_status(format!("error: {error}").into());
                        let mut msgs = msgs_timer.borrow_mut();
                        if let Some(last) = msgs.last_mut() {
                            if last.text.is_empty() {
                                last.text = format!("Error: {error}");
                            }
                        }
                        drop(msgs);
                        rebuild(&ui, &msgs_timer.borrow());
                    }
                    Ev::Done => {
                        ui.set_is_loading(false);
                        {
                            let mut msgs = msgs_timer.borrow_mut();
                            if let Some(last) = msgs.last_mut() {
                                if last.role == "assistant" && last.text.trim().is_empty() {
                                    last.text = "Stopped.".into();
                                }
                            }
                        }
                        rebuild(&ui, &msgs_timer.borrow());
                        let s = settings_timer.borrow();
                        let messages_path = paths::vault_messages_path(&s.vault_path);
                        save_messages(&messages_path, &msgs_timer.borrow());
                    }
                }
            }
        },
    );

    let run_result = ui.run();
    {
        let position = ui.window().position();
        let size = ui.window().size();
        let mut s = settings.borrow_mut();
        s.window_x = Some(position.x);
        s.window_y = Some(position.y);
        s.window_width = Some(size.width);
        s.window_height = Some(size.height);
        settings::save(&s);
    }
    run_result?;
    drop(timer);
    Ok(())
}

fn run_query(
    query: &str,
    history: &[ollama::ChatMessage],
    tx: &Sender<Ev>,
    settings: &settings::Settings,
    db_path: &Path,
    anchors: &[String],
    cancel: &AtomicBool,
    deep: bool,
    think: bool,
) -> anyhow::Result<()> {
    let store = db::Store::open(db_path)?;
    let (context, sources, hits, deep_meta) = if deep {
        tx.send(Ev::Status("deep: expanding query".into()))?;
        let queries = expand_queries(query, settings, tx, cancel)?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        tx.send(Ev::Status(format!(
            "deep: searching {} query variants",
            queries.len()
        )))?;
        let (mut context, mut sources, hits) =
            ragamuffin::retrieve::retrieve_multi(&store, &queries, 16, 4, anchors)?;
        let tool_steps = deep_tools(
            &store,
            query,
            &mut context,
            &mut sources,
            settings,
            anchors,
            tx,
            cancel,
        );
        (context, sources, hits, Some((queries.len(), tool_steps)))
    } else {
        let (context, sources, hits) = ragamuffin::retrieve::retrieve(&store, query, 6, anchors)?;
        (context, sources, hits, None)
    };
    let source_paths = sources.clone();
    tx.send(Ev::Sources(sources.join(", ")))?;
    let mode = deep_meta
        .map(|(queries, tools)| format!("Deep ({queries} query variants · {tools} tool steps)"))
        .unwrap_or_else(|| "Quick".into());
    tx.send(Ev::Coverage(format!(
        "{mode}: {hits} chunks from {} files",
        sources.len()
    )))?;

    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }

    let mut messages = history.to_vec();
    messages.push(ollama::ChatMessage {
        role: "user".into(),
        content: format!(
            "Context from the novel's notes:\n{context}\n\n\
             Cite factual claims with the source path in this exact form: [source: path]. \
             Only cite files present in the context.\n\nUser Question: {query}"
        ),
    });

    let mut answer = String::new();
    let mut finish = ollama::chat_stream(
        &settings.model,
        &settings.system_prompt,
        &messages,
        settings::temperature(&settings.mode),
        settings.num_ctx,
        if think { 8_192 } else { 4_096 },
        think,
        &settings.keep_alive,
        cancel,
        |thinking| {
            tx.send(Ev::Thinking(thinking.to_string())).ok();
        },
        |chunk| {
            answer.push_str(chunk);
            tx.send(Ev::Chunk(chunk.to_string())).ok();
        },
    )?;
    if think && answer.trim().is_empty() && !cancel.load(Ordering::Relaxed) {
        answer.clear();
        tx.send(Ev::Status(
            "think produced no answer; retrying without thinking".into(),
        ))?;
        finish = ollama::chat_stream(
            &settings.model,
            &settings.system_prompt,
            &messages,
            settings::temperature(&settings.mode),
            settings.num_ctx,
            4_096,
            false,
            &settings.keep_alive,
            cancel,
            |_| {},
            |chunk| {
                answer.push_str(chunk);
                tx.send(Ev::Chunk(chunk.to_string())).ok();
            },
        )?;
    }
    if finish == "length" {
        tx.send(Ev::Status("answer stopped at model length limit".into()))?;
    }
    if let Some(check) = citation_check(&answer, &source_paths) {
        tx.send(Ev::CitationCheck(check))?;
    }
    Ok(())
}

fn push_source(sources: &mut Vec<String>, source: &str) {
    if !sources.iter().any(|existing| existing == source) {
        sources.push(source.to_string());
    }
}

fn append_evidence(context: &mut String, block: &str, budget: usize) {
    let used = context.chars().count();
    if used >= budget {
        return;
    }
    let remaining = budget - used;
    context.push_str(&truncate_chars(block, remaining));
    context.push_str("\n\n");
}

fn deep_tools(
    store: &db::Store,
    question: &str,
    context: &mut String,
    sources: &mut Vec<String>,
    settings: &settings::Settings,
    anchors: &[String],
    tx: &Sender<Ev>,
    cancel: &AtomicBool,
) -> usize {
    let docs = store.documents().unwrap_or_default();
    if docs.is_empty() {
        return 0;
    }
    let budget = ((settings.num_ctx as usize) * 3).max(12_000);
    let file_list = truncate_chars(
        &docs
            .iter()
            .take(150)
            .map(|doc| doc.path.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        6_000,
    );
    let mut steps = 0;
    let mut used_actions: Vec<String> = Vec::new();
    for step in 0..3 {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let _ = tx.send(Ev::Status(format!("deep: planning tool step {}", step + 1)));
        let prompt = format!(
            "You are a retrieval planner for a local notes/code vault. Choose at most one \
             action that would improve the answer. Return ONLY JSON, no markdown fence.\n\n\
             Allowed actions:\n\
             {{\"action\":\"search\",\"query\":\"...\"}}\n\
             {{\"action\":\"read\",\"path\":\"...\"}}\n\
             {{\"action\":\"outline\",\"path\":\"...\"}}\n\
             {{\"action\":\"grep\",\"pattern\":\"...\"}}\n\
             {{\"action\":\"done\"}}\n\n\
             Question: {question}\n\n\
             Available files:\n{file_list}\n\n\
             Sources already used: {}\n\n\
             Evidence so far:\n{}",
            sources.join(", "),
            truncate_chars(context, 5_000)
        );
        let response = ollama::chat_complete(
            &settings.model,
            "Return only one JSON object describing the next retrieval action.",
            &[ollama::ChatMessage {
                role: "user".into(),
                content: prompt,
            }],
            0.1,
            4096,
            &settings.keep_alive,
        );
        let Ok(response) = response else {
            break;
        };
        let Some(start) = response.find('{') else { break };
        let Some(end) = response.rfind('}') else { break };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&response[start..=end]) else {
            break;
        };
        let action = value["action"].as_str().unwrap_or("done");
        if action == "done" {
            break;
        }
        let action_key = format!("{action}:{value}");
        if used_actions.iter().any(|used| used == &action_key) {
            break;
        }
        used_actions.push(action_key);
        match action {
            "search" => {
                let query = value["query"].as_str().unwrap_or("").trim();
                if query.is_empty() {
                    break;
                }
                match ragamuffin::retrieve::retrieve_multi(
                    store,
                    &[query.to_string()],
                    6,
                    2,
                    anchors,
                ) {
                    Ok((found, found_sources, _)) => {
                        append_evidence(context, &found, budget);
                        for source in found_sources {
                            push_source(sources, &source);
                        }
                    }
                    Err(_) => break,
                }
            }
            "read" => {
                let path = value["path"].as_str().unwrap_or("").trim();
                let Some(doc) = docs.iter().find(|doc| doc.path == path) else {
                    break;
                };
                append_evidence(
                    context,
                    &format!("--- Read: {} ---\n{}", doc.path, truncate_chars(&doc.text, 8_000)),
                    budget,
                );
                push_source(sources, &doc.path);
            }
            "outline" => {
                let path = value["path"].as_str().unwrap_or("").trim();
                let Some(doc) = docs.iter().find(|doc| doc.path == path) else {
                    break;
                };
                let outline: Vec<&str> = doc
                    .text
                    .lines()
                    .filter(|line| line.starts_with("## "))
                    .take(80)
                    .collect();
                append_evidence(
                    context,
                    &format!(
                        "--- Outline: {} ---\n{}",
                        doc.path,
                        if outline.is_empty() {
                            "(no headings or symbols)".to_string()
                        } else {
                            outline.join("\n")
                        }
                    ),
                    budget,
                );
                push_source(sources, &doc.path);
            }
            "grep" => {
                let pattern = value["pattern"].as_str().unwrap_or("").trim();
                if pattern.len() < 2 {
                    break;
                }
                let needle = pattern.to_lowercase();
                let mut matches = Vec::new();
                for doc in &docs {
                    for line in doc.text.lines() {
                        if line.to_lowercase().contains(&needle) {
                            matches.push(format!("{}: {}", doc.path, line.trim()));
                            if matches.len() >= 30 {
                                break;
                            }
                        }
                    }
                    if matches.len() >= 30 {
                        break;
                    }
                }
                if matches.is_empty() {
                    break;
                }
                append_evidence(
                    context,
                    &format!("--- Grep: {pattern} ---\n{}", matches.join("\n")),
                    budget,
                );
            }
            _ => break,
        }
        steps += 1;
    }
    steps
}

fn citation_check(answer: &str, sources: &[String]) -> Option<String> {
    let mut found = 0;
    let mut verified = 0;
    let mut rest = answer;
    while let Some(start) = rest.find("[source:") {
        let after = &rest[start + "[source:".len()..];
        let Some(end) = after.find(']') else { break };
        let cited = after[..end].trim();
        if !cited.is_empty() {
            found += 1;
            if sources.iter().any(|source| source == cited) {
                verified += 1;
            }
        }
        rest = &after[end + 1..];
    }
    if found == 0 {
        None
    } else {
        let unknown = found - verified;
        Some(if unknown > 0 {
            format!("{verified}/{found} citations match files · {unknown} unmatched")
        } else {
            format!("{verified}/{found} citations match files")
        })
    }
}

fn expand_queries(
    query: &str,
    settings: &settings::Settings,
    tx: &Sender<Ev>,
    cancel: &AtomicBool,
) -> anyhow::Result<Vec<String>> {
    if cancel.load(Ordering::Relaxed) {
        return Ok(vec![query.to_string()]);
    }
    let prompt = format!(
        "Rewrite this question as up to four short search queries for a local note/code index. \
         One query per line, no numbering, no bullet points, no explanation. Keep names and \
         technical terms exact.\n\nQuestion: {query}"
    );
    let response = ollama::chat_complete(
        &settings.model,
        "You produce concise search queries. Return only the queries.",
        &[ollama::ChatMessage {
            role: "user".into(),
            content: prompt,
        }],
        0.2,
        2048,
        &settings.keep_alive,
    );
    let _ = tx.send(Ev::Status("deep: retrieved query variants".into()));
    let mut queries = vec![query.to_string()];
    if let Ok(response) = response {
        for line in response.lines() {
            let line = line
                .trim()
                .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ')' || c == '-')
                .trim();
            if line.len() >= 2
                && !queries.iter().any(|existing| existing.eq_ignore_ascii_case(line))
            {
                queries.push(line.to_string());
            }
            if queries.len() >= 5 {
                break;
            }
        }
    }
    Ok(queries)
}

fn truncate_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn survey_terms(question: &str) -> Vec<String> {
    let mut terms: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|term| term.len() >= 3)
        .collect();
    terms.sort();
    terms.dedup();
    terms
}

fn best_excerpt(text: &str, terms: &[String], max: usize) -> String {
    let mut best = "";
    let mut best_score = 0;
    for paragraph in text.split("\n\n") {
        let paragraph = paragraph.trim();
        if paragraph.is_empty() || paragraph.starts_with("## ") {
            continue;
        }
        let lower = paragraph.to_lowercase();
        let score = terms
            .iter()
            .filter(|term| lower.contains(term.as_str()))
            .count();
        if score > best_score {
            best = paragraph;
            best_score = score;
        } else if best.is_empty() {
            best = paragraph;
        }
    }
    truncate_chars(best, max)
}

/// Extractive map stage: every file contributes headings plus one query-relevant excerpt.
/// This avoids dozens of per-file model calls and keeps survey time near one generation.
fn build_survey_digest(docs: &[db::NoteDoc], question: &str, budget: usize) -> String {
    let terms = survey_terms(question);
    let per_file = (budget / docs.len().max(1)).clamp(120, 800);
    let mut digest = String::new();
    for doc in docs {
        let headings: Vec<&str> = doc
            .text
            .lines()
            .filter(|line| line.starts_with("## "))
            .take(10)
            .collect();
        let heading_text = headings.join("\n");
        let body: String = doc
            .text
            .lines()
            .filter(|line| !line.starts_with("## "))
            .collect::<Vec<_>>()
            .join("\n");
        let excerpt_budget = per_file.saturating_sub(doc.path.len() + heading_text.len() + 16);
        let excerpt = best_excerpt(&body, &terms, excerpt_budget.max(120));
        let mut block = format!("[source: {}]\n", doc.path);
        if !heading_text.is_empty() {
            block.push_str(&heading_text);
            block.push('\n');
        }
        block.push_str(&excerpt);
        digest.push_str(&truncate_chars(&block, per_file));
        digest.push_str("\n\n");
    }
    truncate_chars(&digest, budget)
}

/// Explicit whole-vault pass: extracts headings and relevant excerpts from every indexed
/// file, then answers from that compact map. This is intentionally separate from top-k query.
fn run_survey(
    question: &str,
    tx: &Sender<Ev>,
    settings: &settings::Settings,
    db_path: &Path,
    cancel: &AtomicBool,
    think: bool,
) -> anyhow::Result<()> {
    let store = db::Store::open(db_path)?;
    let total_notes = store.sources()?.len();
    let docs: Vec<db::NoteDoc> = store
        .documents()?
        .into_iter()
        .filter(|doc| !doc.text.trim().is_empty())
        .collect();
    if docs.is_empty() {
        anyhow::bail!("No indexed notes to survey yet. Sync the vault first.");
    }

    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let budget = ((settings.num_ctx as usize) * 2).clamp(8_000, 40_000);
    tx.send(Ev::Status(format!(
        "survey: extracting {} files",
        docs.len()
    )))?;
    let digest = build_survey_digest(&docs, question, budget);

    tx.send(Ev::Status("survey: answering".into()))?;
    let source_paths: Vec<String> = docs.iter().map(|doc| doc.path.clone()).collect();
    tx.send(Ev::Sources(format!(
        "Survey of {} indexed files",
        docs.len()
    )))?;
    tx.send(Ev::Coverage(format!(
        "Survey: {} files extracted · {} omitted",
        docs.len(),
        total_notes.saturating_sub(docs.len())
    )))?;
    let prompt = format!(
        "Whole-vault survey:\n\n{digest}\n\nUser question: {question}\n\n\
         Each file block starts with [source: path]. Answer from the survey. State uncertainty \
         where the survey is incomplete. Cite factual claims with the file path from the \
         [source: path] line in this exact form: [source: path]. Do not invent source names."
    );
    if cancel.load(Ordering::Relaxed) {
        return Ok(());
    }
    let mut answer = String::new();
    let mut finish = ollama::chat_stream(
        &settings.model,
        &settings.system_prompt,
        &[ollama::ChatMessage {
            role: "user".into(),
            content: prompt.clone(),
        }],
        settings::temperature(&settings.mode),
        settings.num_ctx,
        if think { 8_192 } else { 4_096 },
        think,
        &settings.keep_alive,
        cancel,
        |thinking| {
            tx.send(Ev::Thinking(thinking.to_string())).ok();
        },
        |chunk| {
            answer.push_str(chunk);
            tx.send(Ev::Chunk(chunk.to_string())).ok();
        },
    )?;
    if think && answer.trim().is_empty() && !cancel.load(Ordering::Relaxed) {
        answer.clear();
        tx.send(Ev::Status(
            "think produced no answer; retrying without thinking".into(),
        ))?;
        finish = ollama::chat_stream(
            &settings.model,
            &settings.system_prompt,
            &[ollama::ChatMessage {
                role: "user".into(),
                content: prompt,
            }],
            settings::temperature(&settings.mode),
            settings.num_ctx,
            4_096,
            false,
            &settings.keep_alive,
            cancel,
            |_| {},
            |chunk| {
                answer.push_str(chunk);
                tx.send(Ev::Chunk(chunk.to_string())).ok();
            },
        )?;
    }
    if finish == "length" {
        tx.send(Ev::Status("survey answer stopped at model length limit".into()))?;
    }
    if let Some(check) = citation_check(&answer, &source_paths) {
        tx.send(Ev::CitationCheck(check))?;
    }
    Ok(())
}

fn rebuild(ui: &AppWindow, messages: &[UiMsg]) {
    let data: Vec<MessageData> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| to_message_data(index, message))
        .collect();
    ui.set_messages(ModelRc::from(Rc::new(VecModel::from(data))));
}

fn to_message_data(index: usize, message: &UiMsg) -> MessageData {
    let blocks: Vec<Block> = markdown::split(&message.text)
        .into_iter()
        .map(|block| {
            let styled = if block.kind == "para" {
                slint::StyledText::from_markdown(&block.text)
                    .unwrap_or_else(|_| slint::StyledText::from_plain_text(&block.text))
            } else {
                slint::StyledText::from_plain_text(&block.text)
            };
            Block {
                kind: block.kind.into(),
                level: block.level,
                lang: block.lang.into(),
                text: block.text.into(),
                styled,
                rows: ModelRc::from(Rc::new(VecModel::from(
                    block
                        .rows
                        .iter()
                        .map(|cells| TableRow {
                            cells: ModelRc::from(Rc::new(VecModel::from(
                                cells
                                    .iter()
                                    .map(|cell| slint::SharedString::from(cell.as_str()))
                                    .collect::<Vec<_>>(),
                            ))),
                        })
                        .collect::<Vec<_>>(),
                ))),
                items: ModelRc::from(Rc::new(VecModel::from(
                    block
                        .items
                        .iter()
                        .map(|item| ListItem {
                            text: item.text.clone().into(),
                            depth: item.depth,
                            number: item.number,
                            styled: slint::StyledText::from_markdown(&item.text)
                                .unwrap_or_else(|_| {
                                    slint::StyledText::from_plain_text(&item.text)
                                }),
                        })
                        .collect::<Vec<_>>(),
                ))),
            }
        })
        .collect();

    MessageData {
        role: message.role.clone().into(),
        sources: message.sources.clone().into(),
        coverage: message.coverage.clone().into(),
        thinking: message.thinking.clone().into(),
        thinking_open: message.thinking_open,
        thinking_scroll: message.thinking_scroll,
        index: index as i32,
        blocks: ModelRc::from(Rc::new(VecModel::from(blocks))),
        text: message.text.clone().into(),
    }
}

#[cfg(test)]
mod citation_tests {
    use super::{build_survey_digest, citation_check};
    use ragamuffin::db;

    #[test]
    fn counts_known_and_unknown_sources() {
        let sources = vec!["notes/a.md".to_string(), "notes/b.md".to_string()];
        let check = citation_check(
            "Fact one [source: notes/a.md]. Fact two [source: notes/missing.md].",
            &sources,
        )
        .unwrap();
        assert_eq!(check, "1/2 citations match files · 1 unmatched");
    }

    #[test]
    fn no_citations_is_silent() {
        assert!(citation_check("No citations here.", &[]).is_none());
    }

    #[test]
    fn survey_digest_keeps_every_file_and_source_path() {
        let docs = vec![
            db::NoteDoc {
                path: "a.md".into(),
                text: "## A\nAlpha detail".into(),
            },
            db::NoteDoc {
                path: "b.md".into(),
                text: "## B\nBeta detail".into(),
            },
        ];
        let digest = build_survey_digest(&docs, "alpha beta", 1_000);
        assert!(digest.contains("[source: a.md]"));
        assert!(digest.contains("[source: b.md]"));
        assert!(digest.contains("Alpha detail"));
        assert!(digest.contains("Beta detail"));
        assert!(digest.chars().count() <= 1_100);
    }
}
