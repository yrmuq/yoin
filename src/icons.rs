// Copyright (C) 2026 yrmuq.
// SPDX-License-Identifier: GPL-3.0-or-later
use std::cell::RefCell;
use std::path::{Path, PathBuf};

const SVG_CACHE_LIMIT: usize = 16;
const SVG_CACHE_BYTES: usize = 256 * 1024;

thread_local! {
    static SVG_IMAGES: RefCell<Vec<(Vec<u8>, iced::widget::svg::Handle)>> = const { RefCell::new(Vec::new()) };
}

pub fn svg_image(data: &[u8]) -> Option<iced::widget::svg::Handle> {
    cached_svg(data, || {
        Some(iced::widget::svg::Handle::from_memory(data.to_vec()))
    })
}

fn cached_svg(
    data: &[u8],
    decode: impl FnOnce() -> Option<iced::widget::svg::Handle>,
) -> Option<iced::widget::svg::Handle> {
    if let Some(image) = SVG_IMAGES.with(|images| {
        images
            .borrow()
            .iter()
            .find(|(source, _)| source.as_slice() == data)
            .map(|(_, image)| image.clone())
    }) {
        return Some(image);
    }
    let image = decode()?;
    if data.len() <= SVG_CACHE_BYTES {
        SVG_IMAGES.with(|images| {
            let mut images = images.borrow_mut();
            while images.len() >= SVG_CACHE_LIMIT
                || images.iter().map(|(source, _)| source.len()).sum::<usize>() + data.len()
                    > SVG_CACHE_BYTES
            {
                images.remove(0);
            }
            images.push((data.to_vec(), image.clone()));
        });
    }
    Some(image)
}

#[derive(Clone)]
pub enum Graphic {
    Vector(iced::widget::svg::Handle),
    Bitmap(iced::widget::image::Handle),
}

#[derive(Clone)]
pub struct ThemeIcon {
    pub image: Graphic,
    pub tint: bool,
}
pub fn theme_icon(name: &str) -> Option<ThemeIcon> {
    let path = locate_icon(name)?;
    let tint = should_tint(&path);
    let image = load_image(&path)?;
    Some(ThemeIcon { image, tint })
}

pub fn source_format(name: &str) -> Option<String> {
    locate_icon(name)?
        .extension()?
        .to_str()
        .map(str::to_uppercase)
}

fn locate_icon(name: &str) -> Option<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let flatpak = crate::config::in_flatpak();
    let roots = icon_roots(flatpak);
    let theme = icon_theme_name();
    find_icon_in_roots(&theme, name, &roots, flatpak, &mut seen)
        .or_else(|| find_icon_in_roots("breeze", name, &roots, flatpak, &mut seen))
        .or_else(|| find_icon_in_roots("hicolor", name, &roots, flatpak, &mut seen))
}

fn icon_theme_name() -> String {
    for path in kdeglobals_paths() {
        if let Some(name) = ini_value(&path, "Icons", "Theme") {
            if !name.is_empty() && name != "hicolor" {
                return name;
            }
        }
    }
    for path in gtk_settings_paths() {
        if let Some(name) = ini_value(&path, "Settings", "gtk-icon-theme-name") {
            if !name.is_empty() {
                return name;
            }
        }
    }
    "breeze".into()
}

fn kdeglobals_paths() -> [PathBuf; 2] {
    [
        crate::config::desktop_config_dir().join("kdeglobals"),
        crate::config::home().join(".config").join("kdeglobals"),
    ]
}

fn gtk_settings_paths() -> [PathBuf; 2] {
    [
        crate::config::desktop_config_dir()
            .join("gtk-3.0")
            .join("settings.ini"),
        crate::config::home()
            .join(".config")
            .join("gtk-3.0")
            .join("settings.ini"),
    ]
}

fn icon_roots(flatpak: bool) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = std::env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(home).join("icons"));
    }
    roots.push(
        crate::config::home()
            .join(".local")
            .join("share")
            .join("icons"),
    );
    roots.push(crate::config::home().join(".icons"));
    if flatpak {
        roots.push(PathBuf::from("/run/host/user-share/icons"));
        roots.push(PathBuf::from("/run/host/share/icons"));
    }
    if let Some(paths) = std::env::var_os("XDG_DATA_DIRS") {
        for dir in std::env::split_paths(&paths) {
            roots.push(dir.join("icons"));
        }
    }
    roots.push(PathBuf::from("/usr/share/icons"));
    roots.push(PathBuf::from("/usr/local/share/icons"));
    roots
}

fn remap_host_icon_path(target: &Path) -> Option<PathBuf> {
    if let Ok(rest) = target.strip_prefix("/usr/share/icons") {
        return Some(Path::new("/run/host/share/icons").join(rest));
    }
    if let Some(host_data) = std::env::var_os("HOST_XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        if let Ok(rest) = target.strip_prefix(host_data.join("icons")) {
            return Some(Path::new("/run/host/user-share/icons").join(rest));
        }
    }
    let user_icons = crate::config::home()
        .join(".local")
        .join("share")
        .join("icons");
    if let Ok(rest) = target.strip_prefix(&user_icons) {
        return Some(Path::new("/run/host/user-share/icons").join(rest));
    }
    None
}

fn resolve_host_path(path: &Path, flatpak: bool) -> Option<PathBuf> {
    if !flatpak {
        return Some(path.to_path_buf());
    }
    use std::path::Component;
    // Resolve component-by-component so absolute symlinks inside /run/host/* are remapped.
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for component in path.components() {
        match component {
            Component::RootDir => parts.push(std::ffi::OsString::from("/")),
            Component::CurDir => {}
            Component::ParentDir => parts.push(std::ffi::OsString::from("..")),
            Component::Normal(segment) => parts.push(segment.to_os_string()),
            Component::Prefix(_) => parts.push(component.as_os_str().to_os_string()),
        }
    }
    let mut current = PathBuf::new();
    let mut index = 0;
    let mut hops = 0;
    while index < parts.len() {
        let part = &parts[index];
        index += 1;
        if part == ".." {
            current.pop();
            continue;
        }
        current.push(part);
        let next_path = match std::fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let target = std::fs::read_link(&current).ok()?;
                if target.is_absolute() {
                    Some(remap_host_icon_path(&target).unwrap_or(target))
                } else {
                    Some(
                        current
                            .parent()
                            .unwrap_or_else(|| Path::new("/"))
                            .join(target),
                    )
                }
            }
            Ok(_) => None,
            Err(_) => remap_host_icon_path(&current).filter(|remapped| remapped != &current),
        };
        if let Some(next) = next_path {
            hops += 1;
            if hops > 32 {
                return None;
            }
            let mut rebuilt: Vec<std::ffi::OsString> = Vec::new();
            for component in next.components() {
                match component {
                    Component::RootDir => rebuilt.push(std::ffi::OsString::from("/")),
                    Component::CurDir => {}
                    Component::ParentDir => rebuilt.push(std::ffi::OsString::from("..")),
                    Component::Normal(segment) => rebuilt.push(segment.to_os_string()),
                    Component::Prefix(_) => rebuilt.push(component.as_os_str().to_os_string()),
                }
            }
            rebuilt.extend_from_slice(&parts[index..]);
            parts = rebuilt;
            current.clear();
            index = 0;
        }
    }
    Some(current)
}

fn resolve_icon_file(path: &Path, flatpak: bool) -> Option<PathBuf> {
    if !flatpak {
        return path.is_file().then(|| path.to_path_buf());
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_file() {
        return Some(path.to_path_buf());
    }
    if meta.file_type().is_symlink() {
        let resolved = resolve_host_path(path, true)?;
        return resolved.is_file().then_some(resolved);
    }
    None
}

fn find_icon_in_roots(
    theme: &str,
    name: &str,
    roots: &[PathBuf],
    flatpak: bool,
    seen: &mut std::collections::HashSet<String>,
) -> Option<PathBuf> {
    if theme.is_empty() || !seen.insert(theme.to_string()) {
        return None;
    }
    let mut theme_roots = Vec::new();
    for base in roots {
        let candidate = base.join(theme);
        if let Some(resolved) = resolve_host_path(&candidate, flatpak) {
            if resolved.is_dir() && !theme_roots.contains(&resolved) {
                theme_roots.push(resolved);
            }
        }
    }
    if theme_roots.is_empty() {
        return None;
    }
    let mut dirs = Vec::new();
    let mut seen_dirs = std::collections::HashSet::new();
    let mut inherits = Vec::new();
    let mut seen_inherits = std::collections::HashSet::new();
    for root in &theme_roots {
        if let Some(index_path) = resolve_icon_file(&root.join("index.theme"), flatpak) {
            let index = parse_index(&index_path);
            for dir in index.dirs {
                if seen_dirs.insert(dir.rel.clone()) {
                    dirs.push(dir);
                }
            }
            for parent in index.inherits {
                if seen_inherits.insert(parent.clone()) {
                    inherits.push(parent);
                }
            }
        }
    }
    dirs.sort_by_key(|dir| {
        if dir.size == 22 && !dir.scalable {
            0
        } else if dir.scalable {
            80
        } else {
            (dir.size - 22).abs().min(70)
        }
    });
    for root in &theme_roots {
        for dir in &dirs {
            let Some(subdir) = resolve_host_path(&root.join(&dir.rel), flatpak) else {
                continue;
            };
            if !subdir.is_dir() {
                continue;
            }
            for ext in ["svg", "png"] {
                let candidate = subdir.join(format!("{name}.{ext}"));
                if let Some(found) = resolve_icon_file(&candidate, flatpak) {
                    return Some(found);
                }
            }
        }
    }
    for parent in inherits {
        if let Some(found) = find_icon_in_roots(&parent, name, roots, flatpak, seen) {
            return Some(found);
        }
    }
    None
}

struct ThemeIndex {
    inherits: Vec<String>,
    dirs: Vec<IconDir>,
}

struct IconDir {
    rel: String,
    size: i32,
    scalable: bool,
}

fn parse_index(path: &Path) -> ThemeIndex {
    let Ok(text) = std::fs::read_to_string(path) else {
        return ThemeIndex {
            inherits: vec!["hicolor".into()],
            dirs: Vec::new(),
        };
    };
    let mut section = String::new();
    let mut inherits = Vec::new();
    let mut directories = Vec::new();
    let mut sizes = std::collections::HashMap::<String, (i32, bool)>::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if section == "Icon Theme" && key == "Inherits" {
            inherits = value
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect();
        } else if section == "Icon Theme" && key == "Directories" {
            directories = value
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect();
        } else if key == "Size" {
            if let Ok(size) = value.parse() {
                sizes.entry(section.clone()).or_insert((size, false)).0 = size;
            }
        } else if key == "Type" && value.eq_ignore_ascii_case("Scalable") {
            sizes.entry(section.clone()).or_insert((128, true)).1 = true;
        }
    }
    let dirs = directories
        .into_iter()
        .map(|rel| {
            let (size, scalable) = sizes.get(&rel).copied().unwrap_or((22, false));
            IconDir {
                rel,
                size,
                scalable,
            }
        })
        .collect();
    if inherits.is_empty() {
        inherits.push("hicolor".into());
    }
    ThemeIndex { inherits, dirs }
}

fn ini_value(path: &Path, section_name: &str, key_name: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].to_string();
            continue;
        }
        if section == section_name {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == key_name {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

fn should_tint(path: &Path) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    if bytes.starts_with(b"\x89PNG") {
        return false;
    }
    let text = String::from_utf8_lossy(&bytes).to_ascii_lowercase();
    if text.contains("currentcolor") || text.contains("colorscheme-") {
        return true;
    }
    let mut colors = std::collections::HashSet::new();
    for key in ["fill=\"", "fill:", "stroke=\"", "stroke:"] {
        let mut rest = text.as_str();
        while let Some(index) = rest.find(key) {
            rest = &rest[index + key.len()..];
            let color: String = rest
                .chars()
                .take_while(|c| !matches!(c, '"' | ';' | ' ' | '\n' | ','))
                .collect();
            if color.is_empty() || color == "none" || color == "transparent" {
                continue;
            }
            colors.insert(color);
        }
    }
    colors.len() <= 1
}

fn load_image(path: &Path) -> Option<Graphic> {
    if path.extension()?.to_str()?.eq_ignore_ascii_case("svg") {
        svg_image(&std::fs::read(path).ok()?).map(Graphic::Vector)
    } else {
        Some(Graphic::Bitmap(iced::widget::image::Handle::from_path(
            path,
        )))
    }
}

pub fn asset_path(name: &str) -> PathBuf {
    if let Ok(dir) = std::env::var("YOIN_ASSETS") {
        let path = PathBuf::from(&dir).join(name);
        if path.is_file() {
            return path;
        }
    }
    let local = PathBuf::from("assets").join(name);
    if local.is_file() {
        return local;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [
                dir.join("assets").join(name),
                dir.join("../share/yoin").join(name),
            ] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("assets").join(name)
}

pub fn load_tray_icon(path: &Path) -> Option<ksni::Icon> {
    let file = std::fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let bytes = &buf[..info.buffer_size()];
    let width = info.width as i32;
    let height = info.height as i32;
    if width <= 0 || height <= 0 {
        return None;
    }
    let data = match info.color_type {
        png::ColorType::Rgba => rgba_to_argb(bytes),
        png::ColorType::Rgb => rgb_to_argb(bytes),
        _ => return None,
    };
    Some(ksni::Icon {
        width,
        height,
        data,
    })
}

fn rgba_to_argb(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for px in bytes.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    out
}

fn rgb_to_argb(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() / 3 * 4);
    for px in bytes.as_chunks::<3>().0 {
        out.extend_from_slice(&[255, px[0], px[1], px[2]]);
    }
    out
}

pub const BUTTON_ICONS: &[(&str, u32)] = &[
    ("", 80),
    ("light", 81),
    ("switch", 82),
    ("lock", 83),
    ("alarm_control_panel", 84),
    ("climate", 85),
    ("cover", 86),
    ("fan", 87),
    ("media_player", 88),
    ("script", 89),
    ("automation", 90),
    ("siren", 91),
    ("remote", 92),
    ("valve", 93),
    ("group", 94),
    ("camera", 95),
    ("door", 96),
];

fn bundled(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "flashlight-off" => include_bytes!("../ui/icons/flashlight-off.svg"),
        "flashlight-on" => include_bytes!("../ui/icons/flashlight-on.svg"),
        "reverse" => include_bytes!("../ui/icons/reverse.svg"),
        "object-locked" => include_bytes!("../ui/icons/object-locked.svg"),
        "object-unlocked" => include_bytes!("../ui/icons/object-unlocked.svg"),
        "security-low" => include_bytes!("../ui/icons/security-low.svg"),
        "security-high" => include_bytes!("../ui/icons/security-high.svg"),
        "temperature-cold" => include_bytes!("../ui/icons/temperature-cold.svg"),
        "temperature-warm" => include_bytes!("../ui/icons/temperature-warm.svg"),
        "window-shade" => include_bytes!("../ui/icons/window-shade.svg"),
        "view-refresh" => include_bytes!("../ui/icons/view-refresh.svg"),
        "media-playback-start" => include_bytes!("../ui/icons/media-playback-start.svg"),
        "media-playback-stop" => include_bytes!("../ui/icons/media-playback-stop.svg"),
        "document-edit" => include_bytes!("../ui/icons/document-edit.svg"),
        "system-run" => include_bytes!("../ui/icons/system-run.svg"),
        "audio-volume-muted" => include_bytes!("../ui/icons/audio-volume-muted.svg"),
        "audio-volume-high" => include_bytes!("../ui/icons/audio-volume-high.svg"),
        "input-keyboard" => include_bytes!("../ui/icons/input-keyboard.svg"),
        "network-wired" => include_bytes!("../ui/icons/network-wired.svg"),
        "network-connect" => include_bytes!("../ui/icons/network-connect.svg"),
        "view-group" => include_bytes!("../ui/icons/view-group.svg"),
        "camera-photo" => include_bytes!("../ui/icons/camera-photo.svg"),
        "window" => include_bytes!("../ui/icons/window.svg"),
        "dialog-cancel" => include_bytes!("../ui/icons/dialog-cancel.svg"),
        "dialog-ok-apply" => include_bytes!("../ui/icons/dialog-ok-apply.svg"),
        _ => return None,
    })
}

fn icon_candidates(kind: &str, on: bool) -> &'static [&'static str] {
    match (kind, on) {
        ("light", false) => &["flashlight-off", "brightness-low"],
        ("light", true) => &["flashlight-on", "brightness-high"],
        ("switch" | "input_boolean", _) => &["reverse"],
        ("lock", false) => &["object-unlocked", "unlock"],
        ("lock", true) => &["object-locked", "system-lock-screen"],
        ("alarm_control_panel", false) => &["security-low"],
        ("alarm_control_panel", true) => &["security-high"],
        ("climate" | "water_heater" | "humidifier", false) => &["temperature-cold"],
        ("climate" | "water_heater" | "humidifier", true) => &["temperature-warm"],
        ("door", _) => &["window"],
        ("cover", _) => &["window-shade"],
        ("fan", _) => &["view-refresh"],
        ("media_player", false) => &["media-playback-stop"],
        ("media_player", true) => &["media-playback-start"],
        ("script", _) => &["document-edit"],
        ("automation", _) => &["system-run"],
        ("siren", false) => &["audio-volume-muted"],
        ("siren", true) => &["audio-volume-high"],
        ("remote", _) => &["input-keyboard"],
        ("camera", false) => &["camera-off", "camera-photo"],
        ("camera", true) => &["camera-on", "camera-photo"],
        ("valve", false) => &["network-wired"],
        ("valve", true) => &["network-connect"],
        ("group", _) => &["view-group"],
        (_, false) => &["dialog-cancel"],
        (_, true) => &["dialog-ok-apply"],
    }
}

fn should_tint_bytes(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\x89PNG") {
        return false;
    }
    let text = String::from_utf8_lossy(bytes).to_ascii_lowercase();
    // Breeze status badges carry meaning in their positive/negative/warning colors.
    if [
        "colorscheme-positivetext",
        "colorscheme-negativetext",
        "colorscheme-neutraltext",
    ]
    .iter()
    .any(|role| text.contains(role))
    {
        return false;
    }
    if text.contains("currentcolor") || text.contains("colorscheme-") {
        return true;
    }
    let mut colors = std::collections::HashSet::new();
    for key in ["fill=\"", "fill:", "stroke=\"", "stroke:"] {
        let mut rest = text.as_str();
        while let Some(index) = rest.find(key) {
            rest = &rest[index + key.len()..];
            let color: String = rest
                .chars()
                .take_while(|c| !matches!(c, '"' | ';' | ' ' | '\n' | ','))
                .collect();
            if color.is_empty() || color == "none" || color == "transparent" {
                continue;
            }
            colors.insert(color);
        }
    }
    colors.len() <= 1
}

pub fn tray(dark: bool) -> Vec<ksni::Icon> {
    let file = if dark {
        "tray-light.png"
    } else {
        "tray-dark.png"
    };
    load_tray_icon(&asset_path(file))
        .or_else(|| load_tray_icon(&asset_path("icon.png")))
        .into_iter()
        .collect()
}
pub fn button(kind: &str, on: bool, ink: crate::theme::Rgb) -> Option<(&'static str, ThemeIcon)> {
    let (name, bytes) = icon_candidates(kind, on)
        .iter()
        .find_map(|name| bundled(name).map(|b| (*name, b)))?;
    let tint = should_tint_bytes(bytes);
    // Rotate within the viewBox. A widget transform can clip the switch in tiny-skia.
    let image = if name == "reverse" {
        let svg = std::str::from_utf8(bytes).ok()?.replacen(
            "<path",
            r#"<path transform="rotate(90 11 11)""#,
            1,
        );
        svg_image(svg.as_bytes())?
    } else if !tint {
        // Preserve Breeze status colors, replacing only the default foreground.
        let svg = std::str::from_utf8(bytes).ok()?.replace(
            "#232629",
            &format!("#{:02x}{:02x}{:02x}", ink.r, ink.g, ink.b),
        );
        svg_image(svg.as_bytes())?
    } else {
        svg_image(bytes)?
    };
    Some((
        name,
        ThemeIcon {
            image: Graphic::Vector(image),
            tint,
        },
    ))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_cache_reuses_images_and_bounds_retained_data() {
        SVG_IMAGES.with(|images| images.borrow_mut().clear());
        let loads = std::cell::Cell::new(0);
        let decode = || {
            loads.set(loads.get() + 1);
            Some(iced::widget::svg::Handle::from_memory(vec![]))
        };
        assert!(cached_svg(b"first", decode).is_some());
        assert!(cached_svg(b"first", decode).is_some());
        assert_eq!(loads.get(), 1);
        for index in 0..=SVG_CACHE_LIMIT {
            assert!(cached_svg(&[index as u8], decode).is_some());
        }
        SVG_IMAGES.with(|images| assert_eq!(images.borrow().len(), SVG_CACHE_LIMIT));
        let before = loads.get();
        assert!(cached_svg(b"first", decode).is_some());
        assert_eq!(loads.get(), before + 1);
        let oversized = vec![0; SVG_CACHE_BYTES + 1];
        let before = loads.get();
        assert!(cached_svg(&oversized, decode).is_some());
        assert!(cached_svg(&oversized, decode).is_some());
        assert_eq!(loads.get(), before + 2);
        let large = vec![1; SVG_CACHE_BYTES / 2 + 1];
        let other = vec![2; SVG_CACHE_BYTES / 2 + 1];
        assert!(cached_svg(&large, decode).is_some());
        assert!(cached_svg(&other, decode).is_some());
        SVG_IMAGES.with(|images| assert_eq!(images.borrow().len(), 1));
        assert!(cached_svg(b"invalid", || None).is_none());
        SVG_IMAGES.with(|images| {
            let images = images.borrow();
            assert!(images.len() <= SVG_CACHE_LIMIT);
            assert!(
                images.iter().map(|(source, _)| source.len()).sum::<usize>() <= SVG_CACHE_BYTES
            );
            assert!(!images.iter().any(|(source, _)| source == b"invalid"));
        });
        SVG_IMAGES.with(|images| images.borrow_mut().clear());
    }
    #[test]
    fn flatpak_searches_user_and_system_host_icons_before_runtime_icons() {
        let roots = icon_roots(true);
        let user = Path::new("/run/host/user-share/icons");
        let system = Path::new("/run/host/share/icons");
        let runtime = Path::new("/usr/share/icons");
        let position = |path: &Path| roots.iter().position(|root| root == path).unwrap();
        assert!(position(user) < position(system));
        assert!(position(system) < position(runtime));
        assert!(!icon_roots(false)
            .iter()
            .any(|root| root == user || root == system));
    }

    #[test]
    fn flatpak_remaps_host_symlinks_and_searches_all_matching_theme_roots() {
        assert_eq!(
            remap_host_icon_path(Path::new(
                "/usr/share/icons/breeze/devices/22/input-mouse.svg"
            )),
            Some(PathBuf::from(
                "/run/host/share/icons/breeze/devices/22/input-mouse.svg"
            ))
        );
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("yoin-icons-{}-{stamp}", std::process::id()));
        let first = base.join("user");
        let second = base.join("system");
        std::fs::create_dir_all(first.join("demo/cursors")).unwrap();
        std::fs::write(
            first.join("demo/index.theme"),
            "[Icon Theme]
Directories=cursors
",
        )
        .unwrap();
        std::fs::create_dir_all(second.join("demo/devices/22")).unwrap();
        std::fs::write(
            second.join("demo/index.theme"),
            "[Icon Theme]
Directories=devices/22
[devices/22]
Size=22
",
        )
        .unwrap();
        let icon = second.join("demo/devices/22/input-mouse.svg");
        std::fs::write(&icon, "<svg/>").unwrap();
        let mut seen = std::collections::HashSet::new();
        let found = find_icon_in_roots("demo", "input-mouse", &[first, second], false, &mut seen);
        assert_eq!(found, Some(icon));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn button_states() {
        let ink = crate::theme::Rgb {
            r: 200,
            g: 200,
            b: 200,
        };
        for (kind, _) in BUTTON_ICONS.iter().skip(1) {
            for active in [true, false] {
                assert!(button(kind, active, ink).is_some(), "{kind}");
            }
        }
        assert!(!button("alarm_control_panel", true, ink).unwrap().1.tint);
        assert_eq!(button("switch", true, ink).unwrap().0, "reverse");
        assert_ne!(tray(false)[0].data, tray(true)[0].data);
    }
}
