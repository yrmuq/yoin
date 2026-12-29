// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MAX_BUTTONS: usize = 10;
pub const DEFAULT_SETTINGS_WIDTH: u32 = 600;
pub const DEFAULT_SETTINGS_HEIGHT: u32 = 650;
pub const DEFAULT_LOGO_SIZE: u32 = 100;
pub const DEFAULT_BUTTON_ICON_SCALE: u32 = 140;
pub const DEFAULT_TILE_CONTENT_OFFSET: i32 = -2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub url: String,
    pub token: String,
    pub device_name: String,
    pub device_id: String,
    pub webhook_id: String,
    pub buttons: Vec<String>,
    pub labels: Vec<String>,
    pub icons: Vec<String>,
    pub lock_window_size: bool,
    pub notifications: bool,
    pub autostart: bool,
    pub auto_check_updates: bool,
    pub language: String,
    pub theme: String,
    pub panel_scale: u32,
    pub panel_position: u8,
    pub tray_animations: bool,
    pub tile_columns: u32,
    #[serde(skip)]
    pub history: Vec<crate::notices::Note>,
    #[serde(skip)]
    pub history_blocked: bool,
    pub layout: String,
    #[serde(skip_serializing)]
    pub button_size: u32,
    pub button_icon_scale: u32,
    #[serde(
        rename = "tile_content_offset_px",
        alias = "tile_content_offset",
        skip_serializing_if = "is_default_tile_offset"
    )]
    pub tile_content_offset: i32,
    pub notices_hidden: bool,
    pub notice_limit: u32,
    #[serde(skip_serializing_if = "is_default_settings_width")]
    pub settings_width: u32,
    #[serde(skip_serializing_if = "is_default_settings_height")]
    pub settings_height: u32,
    #[serde(skip_serializing_if = "is_default_logo_size")]
    pub logo_size: u32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dev_tab: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            url: String::new(),
            token: String::new(),
            device_name: String::new(),
            device_id: String::new(),
            webhook_id: String::new(),
            buttons: vec![String::new()],
            labels: vec![String::new()],
            icons: vec![String::new()],
            lock_window_size: true,
            notifications: true,
            autostart: true,
            auto_check_updates: false,
            language: "system".into(),
            theme: "system".into(),
            panel_scale: 100,
            panel_position: 0,
            tray_animations: true,
            tile_columns: 3,
            history: vec![],
            history_blocked: false,
            layout: "list".into(),
            button_size: 40,
            button_icon_scale: DEFAULT_BUTTON_ICON_SCALE,
            tile_content_offset: DEFAULT_TILE_CONTENT_OFFSET,
            notices_hidden: false,
            notice_limit: 3,
            settings_width: DEFAULT_SETTINGS_WIDTH,
            settings_height: DEFAULT_SETTINGS_HEIGHT,
            logo_size: DEFAULT_LOGO_SIZE,
            dev_tab: false,
        }
    }
}

pub fn in_flatpak() -> bool {
    Path::new("/.flatpak-info").is_file()
}

pub fn config_dir() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    base.join(crate::channel::SLUG)
}

pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".local").join("state"));
    base.join(crate::channel::SLUG)
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

pub fn hostname() -> String {
    fs::read_to_string("/proc/sys/kernel/hostname")
        .ok()
        .and_then(|text| text.split('.').next().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::channel::NAME.into())
}

pub fn normalize(mut cfg: Config) -> Config {
    cfg.url = cfg.url.trim().to_string();
    cfg.token = cfg.token.trim().to_string();
    cfg.device_name = cfg.device_name.trim().to_string();
    cfg.device_id = cfg.device_id.trim().to_string();
    cfg.webhook_id = cfg.webhook_id.trim().to_string();
    cfg.buttons.truncate(MAX_BUTTONS);
    if cfg.buttons.is_empty() {
        cfg.buttons.push(String::new());
    }
    if !matches!(cfg.theme.as_str(), "system" | "light" | "dark") {
        cfg.theme = "system".into();
    }
    if !matches!(cfg.layout.as_str(), "list" | "tiles") {
        cfg.layout = "list".into();
    }
    cfg.button_size = cfg.button_size.clamp(32, 80);
    cfg.set_panel_scale(cfg.panel_scale);
    cfg.set_tile_columns(cfg.tile_columns);
    cfg.panel_position = cfg.panel_position.min(8);
    cfg.button_icon_scale = cfg.button_icon_scale.clamp(50, 200);
    cfg.tile_content_offset = cfg.tile_content_offset.clamp(-14, 14);
    cfg.notice_limit = cfg.notice_limit.min(11);
    cfg.settings_width = cfg.settings_width.clamp(360, 2200);
    cfg.settings_height = cfg.settings_height.clamp(240, 1800);
    cfg.logo_size = cfg.logo_size.clamp(32, 256);
    align_buttons(&mut cfg);
    for icon in &mut cfg.icons {
        if !crate::icons::BUTTON_ICONS
            .iter()
            .any(|(kind, _)| *kind == icon.as_str())
        {
            icon.clear();
        }
    }
    for label in &mut cfg.labels {
        let trimmed = label.trim();
        *label = trimmed.chars().take(80).collect();
    }
    cfg.language = cfg.language.trim().to_string();
    if cfg.language.is_empty() {
        cfg.language = "system".into();
    }
    cfg
}

pub fn button_icon_edge(cfg: &Config) -> f32 {
    let button = 40_f32;
    let (base, limit) = if cfg.layout == "tiles" {
        ((button * 2.05 * 0.32).max(16.0), button * 2.05 * 0.5)
    } else {
        (20.0_f32.min(button * 0.46), button - 12.0)
    };
    (base * cfg.button_icon_scale as f32 / 100.0).clamp(8.0, limit.max(8.0))
}

fn is_default_tile_offset(value: &i32) -> bool {
    *value == DEFAULT_TILE_CONTENT_OFFSET
}

fn is_default_settings_width(value: &u32) -> bool {
    *value == DEFAULT_SETTINGS_WIDTH
}

fn is_default_settings_height(value: &u32) -> bool {
    *value == DEFAULT_SETTINGS_HEIGHT
}

fn is_default_logo_size(value: &u32) -> bool {
    *value == DEFAULT_LOGO_SIZE
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub fn align_buttons(cfg: &mut Config) {
    cfg.labels.resize(cfg.buttons.len(), String::new());
    cfg.labels.truncate(cfg.buttons.len());
    cfg.icons.resize(cfg.buttons.len(), String::new());
    cfg.icons.truncate(cfg.buttons.len());
}

pub fn move_button(cfg: &mut Config, from: usize, to: usize) -> bool {
    if from >= cfg.buttons.len() || to >= cfg.buttons.len() || from == to {
        return false;
    }
    align_buttons(cfg);
    let entity = cfg.buttons.remove(from);
    let label = cfg.labels.remove(from);
    let icon = cfg.icons.remove(from);
    cfg.buttons.insert(to, entity);
    cfg.labels.insert(to, label);
    cfg.icons.insert(to, icon);
    true
}

pub fn record_window_size(cfg: &mut Config, width: u32, height: u32) -> bool {
    if cfg.lock_window_size {
        return false;
    }
    let size = (width.clamp(360, 2200), height.clamp(240, 1800));
    if (cfg.settings_width, cfg.settings_height) == size {
        return false;
    }
    (cfg.settings_width, cfg.settings_height) = size;
    true
}

pub fn load_config(path: &Path) -> std::io::Result<Config> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(Config::default())
        }
        Err(e) => return Err(e),
    };
    let value: serde_json::Value = serde_json::from_str(&raw)?;
    if !value.is_object() {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    let legacy = value.get("panel_scale").is_none();
    // Old builds wrote -6 even when the user never adjusted the tiles.
    let old_default = value.get("tile_content_offset").and_then(|v| v.as_i64()) == Some(-6);
    // Reading the source directly also rejects repeated account fields.
    let mut cfg: Config = serde_json::from_str(&raw)?;
    if old_default {
        cfg.tile_content_offset = DEFAULT_TILE_CONTENT_OFFSET;
    }
    if legacy {
        cfg.panel_scale = cfg.button_size.clamp(32, 80) * 100 / 40;
    }
    Ok(normalize(cfg))
}
pub fn desktop_config_dir() -> PathBuf {
    let variable = if in_flatpak() {
        "HOST_XDG_CONFIG_HOME"
    } else {
        "XDG_CONFIG_HOME"
    };
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

impl Config {
    pub fn set_panel_scale(&mut self, percent: u32) {
        self.panel_scale = (percent.clamp(75, 150) + 2) / 5 * 5;
    }

    pub fn set_tile_columns(&mut self, columns: u32) {
        self.tile_columns = columns.clamp(3, 6);
    }

    pub fn tiles(&self) -> bool {
        self.layout == "tiles"
    }
    pub fn reset_dev(&mut self) {
        self.settings_width = DEFAULT_SETTINGS_WIDTH;
        self.settings_height = DEFAULT_SETTINGS_HEIGHT;
        self.logo_size = DEFAULT_LOGO_SIZE;
        self.lock_window_size = true;
        self.auto_check_updates = false;
        self.button_icon_scale = DEFAULT_BUTTON_ICON_SCALE;
        self.tile_content_offset = DEFAULT_TILE_CONTENT_OFFSET;
    }
    pub fn reset_appearance(&mut self) {
        self.layout = "list".into();
        self.theme = "system".into();
        self.language = "system".into();
        self.button_size = 40;
        self.panel_scale = 100;
        self.panel_position = 0;
        self.tile_columns = 3;
        self.tray_animations = true;
        self.button_icon_scale = DEFAULT_BUTTON_ICON_SCALE;
        self.tile_content_offset = DEFAULT_TILE_CONTENT_OFFSET;
        self.notices_hidden = false;
    }
    pub fn history_enabled(&self) -> bool {
        self.notifications && self.notice_limit > 0
    }

    pub fn change_history(
        &mut self,
        update: impl FnOnce(&mut Vec<crate::notices::Note>) -> Vec<String>,
    ) -> std::io::Result<()> {
        if self.history_blocked {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
        }
        let mut next = self.history.clone();
        let dropped = update(&mut next);
        crate::notices::save(&next)?;
        self.history = next;
        crate::notices::forget(&dropped);
        Ok(())
    }

    pub fn set_history_count(&mut self, count: u32) -> std::io::Result<()> {
        let count = count.min(11);
        if self.history.len() > count as usize {
            self.change_history(|notes| crate::notices::trim(notes, count as usize))?;
        }
        self.notice_limit = count;
        Ok(())
    }
    #[cfg(test)]
    pub fn record_notice(&mut self, message: String, at: i64) {
        self.history.push(crate::notices::Note::new(
            crate::channel::NAME.into(),
            message,
            at,
        ));
    }
}
pub fn save_config(cfg: &Config, path: &Path) -> std::io::Result<()> {
    let saved = write_config(cfg, path);
    if let Err(error) = &saved {
        eprintln!("[YOIN-E125] Could not save settings: {error}");
    }
    saved
}

fn write_config(cfg: &Config, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        if parent == config_dir() {
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        }
    }
    let payload = serde_json::to_string_pretty(&normalize(cfg.clone()))? + "\n";
    let tmp = path.with_extension(uuid::Uuid::new_v4().simple().to_string());
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(payload.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn autostart_path() -> PathBuf {
    package_entry(&desktop_config_dir().join("autostart"), in_flatpak())
}

fn package_entry(folder: &Path, flatpak: bool) -> PathBuf {
    let id = crate::channel::ID;
    let legacy = folder.join(format!("{id}.desktop"));
    if let Ok(entry) = fs::read_to_string(&legacy) {
        let owned = entry.lines().any(|line| line == format!("Icon={id}"));
        let same = entry
            .lines()
            .find_map(|line| line.strip_prefix("Exec="))
            .is_some_and(|command| command.starts_with("flatpak run ") == flatpak);
        if owned && same {
            return legacy;
        }
    }
    let package = if flatpak { "flatpak" } else { "appimage" };
    folder.join(format!("{id}-{package}.desktop"))
}

fn launch_command() -> std::io::Result<String> {
    if in_flatpak() || std::env::var_os("FLATPAK_ID").is_some() {
        return Ok(format!("flatpak run {}", crate::channel::ID));
    }
    let exe = match std::env::var_os("APPIMAGE").filter(|p| !p.is_empty()) {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()?,
    };
    let path = exe
        .to_str()
        .filter(|s| !s.contains(['\n', '\r']))
        .ok_or_else(|| std::io::Error::other("Invalid executable path"))?;
    let mut quoted = String::new();
    for ch in path.chars() {
        match ch {
            '\\' => quoted.push_str(r"\\\\"),
            '"' | '$' | '`' => {
                quoted.push_str(r"\\");
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    Ok(format!("\"{quoted}\""))
}

pub fn apply_autostart(enabled: bool, path: &Path) -> std::io::Result<()> {
    write_autostart(enabled, path, true, &launch_command()?).map(|_| ())
}

pub fn restore_autostart() -> std::io::Result<bool> {
    write_autostart(true, &autostart_path(), false, &launch_command()?)
}

fn write_autostart(
    enabled: bool,
    path: &Path,
    explicit: bool,
    command: &str,
) -> std::io::Result<bool> {
    if path.is_symlink() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let old = match fs::read_to_string(path) {
        Ok(v) => Some(v),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if !enabled {
        if old.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(false);
    }
    let id = crate::channel::ID;
    let name = crate::channel::NAME;
    let entry = if let Some(old) = &old {
        let disabled = |line: &str| {
            line.trim().eq_ignore_ascii_case("Hidden=true")
                || line
                    .trim()
                    .eq_ignore_ascii_case("X-KDE-autostart-disabled=true")
                || line
                    .trim()
                    .eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
        };
        if !explicit && old.lines().any(disabled) {
            return Ok(false);
        }
        let mut lines = Vec::new();
        let mut exec = false;
        for line in old.lines() {
            if explicit && disabled(line) {
                continue;
            }
            if !exec && line.starts_with("Exec=") {
                lines.push(format!("Exec={command}"));
                exec = true;
            } else {
                lines.push(line.to_owned());
            }
        }
        if !exec {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
        }
        format!("{}\n", lines.join("\n"))
    } else {
        format!("[Desktop Entry]\nType=Application\nName={name}\nExec={command}\nIcon={id}\nTerminal=false\nStartupNotify=false\nX-KDE-StartupNotify=false\nX-KDE-autostart-after=panel\n")
    };
    if old.as_deref() != Some(&entry) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, entry)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_profile_survives_resize_and_two_restarts() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../packaging/tests/profile.json")).unwrap();
        let mut raw = fixture["config"].clone();
        raw["settings_width"] = 640.into();
        raw["language"] = "Russian".into();
        let dir = std::env::temp_dir().join(format!("yoin-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, raw.to_string()).unwrap();
        let mut cfg = load_config(&path).unwrap();
        assert_eq!(cfg.settings_width, 640);
        cfg.settings_width = 713;
        for _ in 0..2 {
            save_config(&cfg, &path).unwrap();
            cfg = load_config(&path).unwrap();
            assert_eq!(cfg.settings_width, 713);
            assert_eq!(cfg.language, "Russian");
            assert!(!cfg.autostart && !cfg.lock_window_size && !cfg.tray_animations);
            for (key, value) in fixture["config"].as_object().unwrap() {
                assert_eq!(&serde_json::to_value(&cfg).unwrap()[key], value, "{key}");
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn package_autostart_keeps_the_other_format_untouched() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().simple().to_string());
        fs::create_dir(&dir).unwrap();
        let id = crate::channel::ID;
        let old = dir.join(format!("{id}.desktop"));
        let entry = format!("[Desktop Entry]\nExec=flatpak run {id}\nIcon={id}\nHidden=true\n");
        fs::write(&old, &entry).unwrap();
        let appimage = package_entry(&dir, false);
        assert_ne!(appimage, old);
        assert_eq!(package_entry(&dir, true), old);
        write_autostart(true, &appimage, false, "appimage").unwrap();
        write_autostart(false, &appimage, true, "appimage").unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), entry);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn startup_defaults_on_and_respects_saved_choices() {
        let mut cfg: Config = serde_json::from_str("{}").unwrap();
        assert!(cfg.autostart && cfg.history_enabled());
        cfg.autostart = false;
        cfg.notifications = false;
        let restored: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(!restored.autostart && !restored.history_enabled());
        let dir = std::env::temp_dir().join(format!("yoin-startup-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("yoin.desktop");
        apply_autostart(true, &path).unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("\nExec="));
        let hidden = "[Desktop Entry]\nExec=old\nHidden=true\nComment=keep\n";
        fs::write(&path, hidden).unwrap();
        assert!(!write_autostart(true, &path, false, "new").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), hidden);
        write_autostart(true, &path, true, "new").unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "[Desktop Entry]\nExec=new\nComment=keep\n"
        );
        write_autostart(true, &path, false, "moved").unwrap();
        assert!(fs::read_to_string(&path).unwrap().contains("Exec=moved"));
        apply_autostart(false, &path).unwrap();
        assert!(!path.exists());
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn old_configs_gain_language_and_one_button() {
        let cfg: Config = serde_json::from_str(
            r#"{"url":" http://ha ","token":"t","buttons":[],"theme":"nope"}"#,
        )
        .unwrap();
        let cfg = normalize(cfg);
        assert_eq!(cfg.url, "http://ha");
        assert_eq!(cfg.buttons, vec![String::new()]);
        assert_eq!(cfg.theme, "system");
        assert!(cfg.autostart && cfg.notifications);
        assert_eq!(cfg.layout, "list");
        assert_eq!(cfg.button_size, 40);
        assert_eq!(cfg.button_icon_scale, 140);
        assert_eq!(cfg.tile_content_offset, -2);
        assert!(!cfg.notices_hidden);
        assert_eq!(cfg.notice_limit, 3);
        assert_eq!(cfg.labels, vec![String::new()]);
        assert_eq!(
            (cfg.settings_width, cfg.settings_height, cfg.logo_size),
            (600, 650, 100)
        );
        assert!(cfg.lock_window_size);
        assert!(!cfg.auto_check_updates && cfg.tray_animations);
        assert_eq!(cfg.icons, vec![String::new()]);
    }

    #[test]
    fn labels_follow_buttons_and_size_is_clamped() {
        let cfg: Config = serde_json::from_str(
            r#"{"buttons":["light.a","switch.b"],"labels":[" Lamp "],"layout":"grid","button_size":999}"#,
        )
        .unwrap();
        let cfg = normalize(cfg);
        assert_eq!(cfg.labels, vec!["Lamp".to_string(), String::new()]);
        assert_eq!(cfg.layout, "list");
        assert_eq!(cfg.button_size, 80);
    }

    #[test]
    fn drag_moves_the_entity_label_and_icon_together() {
        let mut cfg = normalize(serde_json::from_str(r#"{"buttons":["light.a","switch.b","script.c"],"labels":["Lamp","Plug","Away"],"icons":["light","valve","automation"]}"#).unwrap());
        assert!(move_button(&mut cfg, 0, 2));
        assert_eq!(cfg.buttons, ["switch.b", "script.c", "light.a"]);
        assert_eq!(cfg.labels, ["Plug", "Away", "Lamp"]);
        assert_eq!(cfg.icons, ["valve", "automation", "light"]);
        assert!(move_button(&mut cfg, 2, 0));
        assert_eq!(cfg.labels, ["Lamp", "Plug", "Away"]);
        assert!(!move_button(&mut cfg, usize::MAX, 0));
        assert!(!move_button(&mut cfg, 0, 3));
        let restored =
            normalize(serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap());
        assert_eq!(restored, cfg);
    }

    #[test]
    fn icon_choices_and_window_lock_survive_config_updates() {
        let mut cfg = normalize(
            serde_json::from_str(
                r#"{"buttons":["light.a","switch.b"],"icons":["../../other.svg","fan","unused"]}"#,
            )
            .unwrap(),
        );
        assert_eq!(cfg.icons, ["", "fan"]);
        assert!(!record_window_size(&mut cfg, 800, 700));
        cfg.lock_window_size = false;
        cfg.auto_check_updates = true;
        cfg.tray_animations = false;
        assert!(record_window_size(&mut cfg, 800, 700));
        assert!(!record_window_size(&mut cfg, 800, 700));
        let restored =
            normalize(serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap());
        assert_eq!(
            (restored.settings_width, restored.settings_height),
            (800, 700)
        );
        assert!(!restored.lock_window_size);
        assert!(restored.auto_check_updates && !restored.tray_animations);
    }

    #[test]
    fn icon_scale_persists_and_fits_both_button_layouts() {
        let mut cfg = normalize(serde_json::from_str(r#"{"button_icon_scale":150}"#).unwrap());
        assert!((button_icon_edge(&cfg) - 27.6).abs() < 0.01);
        cfg.layout = "tiles".into();
        assert!((button_icon_edge(&cfg) - 39.36).abs() < 0.01);
        let restored: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(restored.button_icon_scale, 150);
        cfg.button_icon_scale = 999;
        cfg.button_size = 32;
        cfg = normalize(cfg);
        assert_eq!(cfg.button_icon_scale, 200);
        assert!(button_icon_edge(&cfg) <= 41.0);
        cfg.layout = "list".into();
        assert!(button_icon_edge(&cfg) <= 28.0);
    }

    #[test]
    fn old_tile_default_changes_once_and_manual_offsets_survive_restart() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().simple().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let before = dir.metadata().unwrap().permissions().mode();
        for (old, expected) in [(-6, -2), (-4, -4), (0, 0), (6, 6)] {
            fs::write(&path, format!(r#"{{"tile_content_offset":{old}}}"#)).unwrap();
            let mut cfg = load_config(&path).unwrap();
            assert_eq!(cfg.tile_content_offset, expected);
            save_config(&cfg, &path).unwrap();
            assert_eq!(load_config(&path).unwrap().tile_content_offset, expected);
            cfg.tile_content_offset = -6;
            save_config(&cfg, &path).unwrap();
            assert_eq!(load_config(&path).unwrap().tile_content_offset, -6);
        }
        assert_eq!(dir.metadata().unwrap().permissions().mode(), before);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reset_keeps_history_and_never_reenables_storage() {
        let mut cfg = Config {
            notice_limit: 11,
            ..Default::default()
        };
        for i in 1..=11 {
            cfg.record_notice(i.to_string(), i);
        }
        cfg.reset_appearance();
        assert_eq!((cfg.notice_limit, cfg.history.len()), (11, 11));
        cfg.history.clear();
        cfg.notice_limit = 0;
        cfg.reset_appearance();
        assert_eq!(cfg.notice_limit, 0);
        cfg.history_blocked = true;
        assert!(cfg
            .change_history(|_| panic!("damaged history must stay read-only"))
            .is_err());
    }

    #[test]
    fn tile_content_offset_keeps_its_direction_when_saved() {
        for offset in [-18, -14, 0, 14, 18] {
            let cfg = normalize(Config {
                tile_content_offset: offset,
                ..Default::default()
            });
            let restored: Config =
                serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(restored.tile_content_offset, offset.clamp(-14, 14));
        }
        assert_eq!(
            normalize(Config {
                tile_content_offset: -999,
                ..Default::default()
            })
            .tile_content_offset,
            -14
        );
        assert_eq!(
            normalize(Config {
                tile_content_offset: 999,
                ..Default::default()
            })
            .tile_content_offset,
            14
        );
    }

    #[test]
    fn notice_limit_defaults_to_three_and_stops_at_eleven() {
        let cfg: Config = serde_json::from_str(r#"{"notice_limit":40}"#).unwrap();
        let cfg = normalize(cfg);
        assert_eq!(cfg.notice_limit, 11);
        let cfg: Config = serde_json::from_str(r#"{"notice_limit":0}"#).unwrap();
        assert_eq!(normalize(cfg).notice_limit, 0);
    }

    #[test]
    fn dev_fields_stay_out_of_the_file_until_they_change() {
        let json = serde_json::to_string(&normalize(Config::default())).unwrap();
        assert!(!json.contains("settings_width"));
        assert!(!json.contains("settings_height"));
        assert!(!json.contains("logo_size"));
        assert!(!json.contains("dev_tab"));
        let cfg = Config {
            settings_width: 700,
            dev_tab: true,
            ..Default::default()
        };
        let json = serde_json::to_string(&normalize(cfg)).unwrap();
        assert!(json.contains("\"settings_width\":700"));
        assert!(json.contains("\"dev_tab\":true"));
        let cfg: Config =
            serde_json::from_str(r#"{"settings_width":10,"settings_height":5000,"logo_size":1}"#)
                .unwrap();
        let cfg = normalize(cfg);
        assert_eq!(cfg.settings_width, 360);
        assert_eq!(cfg.settings_height, 1800);
        assert_eq!(cfg.logo_size, 32);
    }
    #[test]
    fn legacy_identity_and_choices_survive_restart_and_failed_reads() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().simple().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path,r#"{"url":"http://ha.local:8123","device_id":"test","device_name":"Home","webhook_id":"registration","token":"fixture","buttons":["light.test"],"labels":["Lamp"],"icons":["light"],"layout":"tiles","button_size":50,"settings_height":704}"#).unwrap();
        let before = load_config(&path).unwrap();
        assert_eq!(before.panel_scale, 125);
        assert!(before.tiles());
        save_config(&before, &path).unwrap();
        let after = load_config(&path).unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(after.token, "fixture");
        assert_eq!(after.device_id, "test");
        assert_eq!(after.webhook_id, "registration");
        assert_eq!(after.labels, ["Lamp"]);
        assert_eq!(after.icons, ["light"]);
        assert_eq!(after.buttons, ["light.test"]);
        assert_eq!(after.settings_height, 704);
        assert_eq!(after.panel_scale, 125);
        for broken in ["{", "[]", "null", r#"{"url":"a","url":"b"}"#] {
            fs::write(&path, broken).unwrap();
            assert!(load_config(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), broken);
        }
        let missing = dir.join("dangling.json");
        std::os::unix::fs::symlink("missing.json", &missing).unwrap();
        assert!(load_config(&missing).is_err());
        assert!(missing.is_symlink());
        let target = dir.join("blocked");
        fs::create_dir(&target).unwrap();
        assert!(write_config(&after, &target).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        fs::remove_dir_all(dir).unwrap();
    }
}
