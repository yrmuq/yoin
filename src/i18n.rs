// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
struct Row {
    en: String,
    text: String,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    language: String,
    rows: BTreeMap<u32, Row>,
}

impl Catalog {
    pub fn load(folder: &Path, name: &str) -> Self {
        let base = safe_file(folder, "English").map_or_else(BTreeMap::new, |path| read_file(&path));
        let chosen = if name.trim().is_empty() || name == "system" {
            match_language(folder, &system_languages())
        } else {
            name.trim().to_owned()
        };
        let path = safe_file(folder, &chosen);
        let overlay = if let Some(path) = path {
            read_file(&path)
        } else {
            BTreeMap::new()
        };
        let mut rows = BTreeMap::new();
        for number in base.keys().chain(overlay.keys()).copied() {
            let original = base
                .get(&number)
                .map(|r| r.en.clone())
                .or_else(|| overlay.get(&number).map(|r| r.en.clone()))
                .unwrap_or_default();
            let shown = overlay
                .get(&number)
                .map(|row| row.text.as_str())
                .filter(|shown| !shown.is_empty() && placeholders(shown) == placeholders(&original))
                .unwrap_or(&original)
                .to_owned();
            rows.insert(
                number,
                Row {
                    en: original,
                    text: shown,
                },
            );
        }
        Self {
            language: chosen,
            rows,
        }
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn current(choice: &str) -> Self {
        Self::load(&language_dir(), choice)
    }
    pub fn text(&self, key: &str) -> String {
        self.rows
            .values()
            .find(|row| row.en == key)
            .map(|row| row.text.clone())
            .unwrap_or_else(|| key.to_string())
    }
    pub fn failure(&self, code: &str, message: &str, cause: impl std::fmt::Display) -> String {
        format!(
            "[{code}] {}",
            self.text(message).replacen("{}", &cause.to_string(), 1)
        )
    }
    pub fn tr(&self, number: u32) -> String {
        self.rows
            .get(&number)
            .map(|row| {
                if row.text.is_empty() {
                    row.en.clone()
                } else {
                    row.text.clone()
                }
            })
            .unwrap_or_else(|| number.to_string())
    }

    pub fn trf(&self, number: u32, args: &[&str]) -> String {
        let Some(row) = self.rows.get(&number) else {
            return number.to_string();
        };
        fill(&row.text, args)
            .unwrap_or_else(|| fill(&row.en, args).unwrap_or_else(|| row.en.clone()))
    }
    pub fn status(&self, number: u32, args: &[&str]) -> String {
        let text = if args.is_empty() {
            self.tr(number)
        } else {
            self.trf(number, args)
        };
        match number {
            19 | 20 | 23 | 24 | 27..=33 | 110..=125 | 188..=206 => {
                format!("[YOIN-E{number:03}] {text}")
            }
            _ => text,
        }
    }
}

// Catalogs support positional {} only. A changed name, index or spec is a mismatch.
fn placeholders(text: &str) -> Vec<&str> {
    let mut fields = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        if rest.starts_with('{') {
            rest = &rest[1..];
        } else if let Some(close) = rest.find('}') {
            fields.push(&rest[..close]);
            rest = &rest[close + 1..];
        } else {
            fields.push(rest);
            break;
        }
    }
    fields
}

pub fn languages(folder: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(rd) = std::fs::read_dir(folder) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("ini") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names.push(stem.to_string());
                }
            }
        }
    }
    names.sort();
    if let Some(pos) = names.iter().position(|n| n == "English") {
        names.remove(pos);
    }
    names.insert(0, "English".into());
    names
}

pub fn match_language(folder: &Path, ui_languages: &[String]) -> String {
    let mut codes = BTreeMap::new();
    for name in languages(folder) {
        let code = code_of(folder, &name);
        if !code.is_empty() && !codes.contains_key(&code) {
            codes.insert(code, name);
        }
    }
    for item in ui_languages {
        let token = item.replace('-', "_");
        let token = token.split('.').next().unwrap_or("");
        let lang = token.split('_').next().unwrap_or("").to_lowercase();
        if let Some(name) = codes.get(&lang) {
            return name.clone();
        }
    }
    "English".into()
}

pub fn system_languages() -> Vec<String> {
    locale(
        ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok()),
    )
}

fn locale(mut vars: impl Iterator<Item = String>) -> Vec<String> {
    let raw = vars
        .find(|value| !value.trim().is_empty())
        .unwrap_or_default();
    raw.split(':')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

fn fill(pattern: &str, args: &[&str]) -> Option<String> {
    let mut out = String::new();
    let mut rest = pattern;
    let mut index = 0;
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        out.push_str(args.get(index)?);
        index += 1;
        rest = &rest[pos + 2..];
    }
    if index != args.len() {
        return None;
    }
    out.push_str(rest);
    Some(out)
}

fn safe_file(folder: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\\') {
        return None;
    }
    let root = folder.canonicalize().ok()?;
    let path = root.join(format!("{name}.ini")).canonicalize().ok()?;
    if path.parent()? != root || !path.is_file() {
        return None;
    }
    Some(path)
}

fn code_of(folder: &Path, name: &str) -> String {
    let Some(path) = safe_file(folder, name) else {
        return String::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return String::new();
    };
    for line in text.trim_start_matches('\u{feff}').lines() {
        let text = line.trim();
        if let Some(rest) = text.trim_start_matches(';').trim().strip_prefix("code") {
            if let Some(value) = rest.trim().strip_prefix('=') {
                return value.trim().to_lowercase();
            }
        }
    }
    String::new()
}

fn read_file(path: &Path) -> BTreeMap<u32, Row> {
    let mut table = BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return table;
    };
    let text = text.trim_start_matches('\u{feff}');
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';', '[']) || line.matches('=').count() < 2 {
            continue;
        }
        let Some((left, rest)) = line.split_once('=') else {
            continue;
        };
        let Some((original, shown)) = rest.rsplit_once('=') else {
            continue;
        };
        let Ok(number) = left.trim().parse::<u32>() else {
            continue;
        };
        let original = original.trim().to_string();
        let shown = shown.trim();
        table.insert(
            number,
            Row {
                en: original,
                text: shown.to_owned(),
            },
        );
    }
    table
}

pub fn language_dir() -> PathBuf {
    if let Ok(env) = std::env::var("YOIN_LANGUAGES") {
        if !env.is_empty() {
            return PathBuf::from(env);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let share = dir.join("../share/yoin/languages");
            if share.is_dir() {
                return share;
            }
            let next = dir.join("languages");
            if next.is_dir() {
                return next;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("languages")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("languages")
    }

    #[test]
    fn mismatched_placeholders_and_external_symlinks_fall_back() {
        let folder = std::env::temp_dir().join(format!("yoin-i18n-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("English.ini"),
            "1 = Value {} = Value {}\n2 = Available = Available\n",
        )
        .unwrap();
        std::fs::write(
            folder.join("Other.ini"),
            "1 = Value {} = {} {unwanted:spec}\n2 = Translated =\n",
        )
        .unwrap();
        let catalog = Catalog::load(&folder, "Other");
        assert_eq!(catalog.trf(1, &["ok"]), "Value ok");
        assert_eq!(catalog.tr(2), "Available");
        std::os::unix::fs::symlink(dir().join("Russian.ini"), folder.join("Outside.ini")).unwrap();
        assert!(safe_file(&folder, "Outside").is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn empty_locale_overrides_do_not_hide_system_language() {
        for skip in 0..4 {
            let input = (0..4).map(|i| {
                if i < skip {
                    String::new()
                } else {
                    "ru_RU.UTF-8".into()
                }
            });
            assert_eq!(match_language(&dir(), &locale(input)), "Russian");
        }
    }

    #[test]
    fn russian_matches_and_keeps_placeholders() {
        let folder = dir();
        assert_eq!(match_language(&folder, &["ru_RU.UTF-8".into()]), "Russian");
        assert_eq!(match_language(&folder, &["fr".into()]), "English");
        let cat = Catalog::load(&folder, "Russian");
        assert_eq!(cat.tr(2), "Выход");
        assert!(cat.trf(29, &["404"]).contains("404"));
        assert_eq!(cat.trf(29, &["404"]).matches("{}").count(), 0);
    }
}
