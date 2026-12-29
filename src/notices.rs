// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use std::fs;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config;
use crate::i18n::Catalog;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub message: String,
    pub at: i64,
    pub image: String,
    pub dismissed_at: Option<std::time::Instant>,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    title: String,
    message: String,
    at: i64,
    image: String,
}

pub fn path() -> PathBuf {
    config::state_dir().join("notices.json")
}

pub fn shots_dir() -> PathBuf {
    config::state_dir().join("shots")
}

pub fn clear() -> std::io::Result<()> {
    clear_files(&path(), &shots_dir(), &crate::notify::shot_dir())
}

fn clear_files(history: &Path, shots: &Path, cache: &Path) -> std::io::Result<()> {
    let mut error = None;
    for result in [
        fs::remove_file(history),
        fs::remove_file(history.with_extension("json.tmp")),
        fs::remove_dir_all(shots),
        fs::remove_dir_all(cache),
    ] {
        if let Err(e) = result {
            if e.kind() != std::io::ErrorKind::NotFound {
                error = Some(e);
            }
        }
    }
    error.map_or(Ok(()), Err)
}

pub fn private_dir(dir: &Path) -> std::io::Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(std::io::Error::other("Invalid notification directory"));
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

pub fn load() -> std::io::Result<Vec<Note>> {
    private_dir(&config::state_dir())?;
    private_dir(&shots_dir())?;
    private_dir(&crate::notify::shot_dir())?;
    for (dir, cache) in [(shots_dir(), false), (crate::notify::shot_dir(), true)] {
        for entry in fs::read_dir(dir)? {
            let item = entry?;
            if item.file_type()?.is_file()
                && item.file_name().to_string_lossy().starts_with("shot-")
            {
                if cache {
                    fs::remove_file(item.path())?;
                } else {
                    fs::set_permissions(item.path(), fs::Permissions::from_mode(0o600))?;
                }
            }
        }
    }
    load_from(&path())
}

fn load_from(path: &Path) -> std::io::Result<Vec<Note>> {
    let raw = match fs::read(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !path.is_symlink() => {
            return Ok(Vec::new())
        }
        Err(e) => return Err(e),
    };
    let rows = serde_json::from_slice::<Vec<Stored>>(&raw)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidData))?;
    if rows.iter().any(|row| row.at <= 0) {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidData));
    }
    Ok(rows.into_iter().map(from_stored).collect())
}

pub fn save(notes: &[Note]) -> std::io::Result<()> {
    private_dir(&config::state_dir())?;
    save_at(&path(), notes)
}

fn save_at(path: &Path, notes: &[Note]) -> std::io::Result<()> {
    let rows: Vec<Stored> = notes.iter().map(to_stored).collect();
    let payload = serde_json::to_vec_pretty(&rows)?;
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)?;
    let result = (|| {
        file.write_all(&payload)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Keeps the newest `limit` notices. Zero drops every notice, including the
/// one just received. Returns image files that are no longer used.
pub fn push(notes: &mut Vec<Note>, note: Note, limit: usize) -> Vec<String> {
    if limit == 0 {
        let mut dropped = trim(notes, 0);
        if !note.image.is_empty() {
            dropped.push(note.image);
        }
        return dropped;
    }
    notes.push(note);
    trim(notes, limit)
}

pub fn trim(notes: &mut Vec<Note>, limit: usize) -> Vec<String> {
    if notes.len() <= limit {
        return Vec::new();
    }
    let extra = notes.len() - limit;
    let dropped: Vec<Note> = notes.drain(0..extra).collect();
    dropped
        .into_iter()
        .map(|note| note.image)
        .filter(|path| !path.is_empty())
        .collect()
}

pub fn forget(paths: &[String]) {
    let root = shots_dir();
    for path in paths {
        let path = Path::new(path);
        if path.starts_with(&root) {
            let _ = fs::remove_file(path);
        }
    }
}

pub fn dismiss(notes: &mut Vec<Note>, index: usize) -> Option<String> {
    if index >= notes.len() {
        return None;
    }
    Some(notes.remove(index).image)
}

pub fn attach(notes: &mut [Note], id: &str, image: String) -> bool {
    let Some(note) = notes.iter_mut().find(|note| note.id == id) else {
        return false;
    };
    note.image = image;
    true
}

pub fn keep_shot(source: &Path) -> Option<String> {
    if !source.is_file() {
        return None;
    }
    let ext = source
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("img");
    if ext.contains('/') || ext.contains('.') || ext.len() > 5 {
        return None;
    }
    let dir = shots_dir();
    private_dir(&dir).ok()?;
    let id = uuid::Uuid::new_v4().simple();
    let dest = dir.join(format!("shot-{id}.{ext}"));
    let mut source = fs::File::open(source).ok()?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&dest)
        .ok()?;
    if std::io::copy(&mut source, &mut file)
        .and_then(|_| file.sync_all())
        .is_err()
    {
        let _ = fs::remove_file(dest);
        return None;
    }
    Some(dest.display().to_string())
}

pub fn ago(at: i64, now: i64, language: &str, catalog: &Catalog) -> String {
    let secs = now.saturating_sub(at).max(0);
    if secs < 60 {
        return catalog.tr(40);
    }
    if secs < 3600 {
        return counted(secs / 60, language, catalog, 41);
    }
    if secs < 24 * 3600 {
        return counted(secs / 3600, language, catalog, 44);
    }
    let days = civil_day(now) - civil_day(at);
    if days <= 1 {
        return catalog.tr(47);
    }
    counted(days.max(2), language, catalog, 48)
}

fn counted(n: i64, language: &str, catalog: &Catalog, one: u32) -> String {
    let form = plural_form(language, n.max(0) as u64);
    let id = one + form as u32;
    catalog.trf(id, &[&n.to_string()])
}

fn plural_form(language: &str, n: u64) -> usize {
    if language.eq_ignore_ascii_case("russian") {
        let tail = n % 100;
        if (11..=14).contains(&tail) {
            return 2;
        }
        return match tail % 10 {
            1 => 0,
            2..=4 => 1,
            _ => 2,
        };
    }
    if n == 1 {
        0
    } else {
        2
    }
}

fn from_stored(row: Stored) -> Note {
    let image = shot_file(&row.image);
    Note {
        id: uuid::Uuid::new_v4().simple().to_string(),
        title: row.title,
        message: row.message,
        at: row.at,
        image: if image.is_file() {
            image.display().to_string()
        } else {
            String::new()
        },
        dismissed_at: None,
    }
}

fn to_stored(note: &Note) -> Stored {
    let name = Path::new(&note.image)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.contains("..") && Path::new(&note.image).starts_with(shots_dir()))
        .unwrap_or("")
        .to_string();
    Stored {
        title: note.title.clone(),
        message: note.message.clone(),
        at: note.at,
        image: name,
    }
}

fn shot_file(name: &str) -> PathBuf {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
        return PathBuf::new();
    }
    shots_dir().join(name)
}

fn civil_day(unix: i64) -> i64 {
    let t = unix as libc::time_t;
    let mut broken: libc::tm = unsafe { std::mem::zeroed() };
    let ptr = unsafe { libc::localtime_r(&t, &mut broken) };
    if ptr.is_null() {
        return unix.div_euclid(86400);
    }
    days_from_civil(broken.tm_year + 1900, broken.tm_mon + 1, broken.tm_mday)
}

fn days_from_civil(year: i32, month: i32, day: i32) -> i64 {
    let year = year as i64 - if month <= 2 { 1 } else { 0 };
    let era = year.div_euclid(400);
    let yoe = (year - era * 400) as u64;
    let month = month as i64;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy as u64;
    era * 146097 + doe as i64 - 719468
}

impl Note {
    pub fn new(title: String, message: String, at: i64) -> Self {
        Self {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title,
            message,
            at,
            image: String::new(),
            dismissed_at: None,
        }
    }
    pub fn closing(&self) -> bool {
        self.dismissed_at.is_some()
    }
    pub fn progress(&self) -> f32 {
        self.dismissed_at
            .map_or(0., |t| (t.elapsed().as_secs_f32() / 0.16).min(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_history_and_failed_replacement_preserve_the_original() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        private_dir(&dir).unwrap();
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        let path = dir.join("notices.json");
        std::os::unix::fs::symlink("missing.json", &path).unwrap();
        assert!(load_from(&path).is_err());
        fs::remove_file(&path).unwrap();
        fs::write(&path, "{").unwrap();
        assert!(load_from(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        save_at(&path, &[Note::new("One".into(), String::new(), 1)]).unwrap();
        assert_eq!(load_from(&path).unwrap()[0].title, "One");
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        let blocked = dir.join("blocked");
        fs::create_dir(&blocked).unwrap();
        assert!(save_at(&blocked, &[]).is_err());
        assert!(blocked.is_dir());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn disabling_clears_text_and_both_picture_copies() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let history = base.join("notices.json");
        let shots = base.join("state/shots");
        let cache = base.join("cache/shots");
        for dir in [&shots, &cache] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("shot-test.jpg"), b"image").unwrap();
        }
        let tmp = history.with_extension("json.tmp");
        fs::write(&history, b"saved").unwrap();
        fs::write(&tmp, b"pending").unwrap();
        fs::write(base.join("config.json"), b"settings").unwrap();
        for _ in 0..2 {
            clear_files(&history, &shots, &cache).unwrap();
            assert!(!history.exists() && !tmp.exists() && !shots.exists() && !cache.exists());
            assert!(base.join("config.json").exists());
        }
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn pictures_follow_ids_even_when_notices_arrive_in_the_same_second() {
        let stored = || Stored {
            title: "Door".into(),
            message: String::new(),
            at: 123,
            image: String::new(),
        };
        let mut notes = vec![from_stored(stored()), from_stored(stored())];
        let first = notes[0].id.clone();
        let second = notes[1].id.clone();
        assert_ne!(first, second);
        assert!(attach(&mut notes, &second, "second.png".into()));
        assert!(attach(&mut notes, &first, "first.png".into()));
        assert_eq!(notes[0].image, "first.png");
        assert_eq!(notes[1].image, "second.png");
        dismiss(&mut notes, 0);
        assert!(!attach(&mut notes, &first, "late.png".into()));
        assert_eq!(notes[0].image, "second.png");
    }

    fn catalog() -> Catalog {
        Catalog::load(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("languages"),
            "Russian",
        )
    }

    #[test]
    fn russian_age_uses_three_forms() {
        let cat = catalog();
        let now = 1_700_000_000;
        assert_eq!(ago(now - 30, now, "Russian", &cat), "Только что");
        assert_eq!(ago(now - 5 * 60, now, "Russian", &cat), "5 минут назад");
        assert_eq!(ago(now - 2 * 60, now, "Russian", &cat), "2 минуты назад");
        assert_eq!(ago(now - 21 * 60, now, "Russian", &cat), "21 минуту назад");
        assert_eq!(ago(now - 3 * 3600, now, "Russian", &cat), "3 часа назад");
        let mut yesterday = now - 26 * 3600;
        for _ in 0..48 {
            if civil_day(now) - civil_day(yesterday) == 1 && now - yesterday >= 24 * 3600 {
                break;
            }
            yesterday += 1800;
        }
        assert_eq!(civil_day(now) - civil_day(yesterday), 1);
        assert_eq!(ago(yesterday, now, "Russian", &cat), "вчера");
        let older = now - 5 * 86400;
        let days = civil_day(now) - civil_day(older);
        assert_eq!(
            ago(older, now, "Russian", &cat),
            counted(days, "Russian", &cat, 48)
        );
    }

    #[test]
    fn fourth_notice_drops_the_oldest_picture() {
        let mut notes = Vec::new();
        let mut dropped = Vec::new();
        for n in 0..4 {
            dropped.extend(push(
                &mut notes,
                Note {
                    id: uuid::Uuid::new_v4().simple().to_string(),
                    title: n.to_string(),
                    message: String::new(),
                    at: n,
                    image: if n == 0 {
                        "old.jpg".into()
                    } else {
                        String::new()
                    },
                    dismissed_at: None,
                },
                3,
            ));
        }
        assert_eq!(notes.len(), 3);
        assert_eq!(notes[0].title, "1");
        assert_eq!(dropped, vec!["old.jpg".to_string()]);
    }

    #[test]
    fn zero_keeps_no_notices() {
        let mut notes = vec![Note {
            id: uuid::Uuid::new_v4().simple().to_string(),
            title: "a".into(),
            message: String::new(),
            at: 1,
            image: "a.jpg".into(),
            dismissed_at: None,
        }];
        let dropped = push(
            &mut notes,
            Note {
                id: uuid::Uuid::new_v4().simple().to_string(),
                title: "b".into(),
                message: String::new(),
                at: 2,
                image: String::new(),
                dismissed_at: None,
            },
            0,
        );
        assert!(notes.is_empty());
        assert_eq!(dropped, vec!["a.jpg".to_string()]);
    }

    #[test]
    fn dismiss_removes_that_notice_only() {
        let mut notes = vec![
            Note {
                id: uuid::Uuid::new_v4().simple().to_string(),
                title: "a".into(),
                message: String::new(),
                at: 1,
                image: "a.jpg".into(),
                dismissed_at: None,
            },
            Note {
                id: uuid::Uuid::new_v4().simple().to_string(),
                title: "b".into(),
                message: String::new(),
                at: 2,
                image: String::new(),
                dismissed_at: None,
            },
        ];
        assert_eq!(dismiss(&mut notes, 0).as_deref(), Some("a.jpg"));
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, "b");
        assert!(dismiss(&mut notes, 4).is_none());
    }
}
