// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zbus::Variant as Value;

pub async fn announce(
    title: &str,
    message: &str,
    icon_path: &str,
    image_path: Option<&str>,
) -> bool {
    let icon = published_icon(icon_path);
    let image = image_path.unwrap_or("").to_string();
    let Ok(conn) = zbus::Connection::session().await else {
        return false;
    };
    let mut hints: HashMap<&str, Value> = HashMap::from([
        ("desktop-entry", Value::from(crate::channel::ID)),
        ("urgency", Value::U8(1)),
    ]);
    if !image.is_empty() {
        hints.insert("image-path", Value::from(image.as_str()));
        hints.insert("image_path", Value::from(image.as_str()));
    }
    let actions: Vec<&str> = Vec::new();
    conn.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            crate::channel::NAME,
            0u32,
            icon.as_str(),
            title,
            message,
            &actions,
            &hints,
            8000i32,
        ),
    )
    .await
    .is_ok()
}

const MAX_BYTES: usize = 8 * 1024 * 1024;
static DOWNLOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub struct TempImage(pub String);
impl Drop for TempImage {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub async fn fetch_image(base: &str, token: &str, raw: &str) -> Option<TempImage> {
    let _slot = DOWNLOADS.try_acquire().ok()?;
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let url = resolve_url(base, raw)?;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .use_rustls_tls()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut request = client.get(&url);
    if crate::ha::same_server(base, &url) && !token.is_empty() {
        request = request.bearer_auth(token);
    }
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    if response.content_length().unwrap_or(0) > MAX_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        append_chunk(&mut bytes, &chunk)?;
    }
    if bytes.len() < 32 {
        return None;
    }
    let ext = sniff(&bytes)?;
    store_shot(&shot_dir(), &bytes, ext)
}

fn append_chunk(bytes: &mut Vec<u8>, chunk: &[u8]) -> Option<()> {
    if chunk.len() > MAX_BYTES.saturating_sub(bytes.len()) {
        return None;
    }
    bytes.extend_from_slice(chunk);
    Some(())
}

fn resolve_url(base: &str, raw: &str) -> Option<String> {
    if raw.starts_with("https://") || raw.starts_with("http://") {
        return Some(raw.to_string());
    }
    if raw.starts_with('/') {
        let base = base.trim().trim_end_matches('/');
        if base.starts_with("http://") || base.starts_with("https://") {
            return Some(format!("{base}{raw}"));
        }
    }
    None
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("jpg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some("png");
    }
    if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("gif");
    }
    None
}

pub fn shot_dir() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::config::home().join(".cache"));
    cache.join(crate::channel::SLUG).join("shots")
}

fn store_shot(dir: &Path, bytes: &[u8], ext: &str) -> Option<TempImage> {
    crate::notices::private_dir(dir).ok()?;
    let id = uuid::Uuid::new_v4().simple();
    let dest = dir.join(format!("shot-{id}.{ext}"));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&dest)
        .ok()?;
    let photo = TempImage(dest.to_str()?.to_owned());
    file.write_all(bytes).ok()?;
    Some(photo)
}

fn published_icon(icon_path: &str) -> String {
    let source = Path::new(icon_path);
    if icon_path.is_empty() || !source.is_file() {
        return String::new();
    }
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::config::home().join(".cache"));
    let dest = cache.join(crate::channel::SLUG).join("notify.png");
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let copy = || -> std::io::Result<()> {
        let bytes = fs::read(source)?;
        let tmp = dest.with_extension(format!("{}.tmp", uuid::Uuid::new_v4().simple()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        let result = file.write_all(&bytes).and_then(|_| fs::rename(&tmp, &dest));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    };
    if dest.is_file() {
        let newer = fs::metadata(source)
            .ok()
            .zip(fs::metadata(&dest).ok())
            .map(|(a, b)| a.modified().ok() > b.modified().ok())
            .unwrap_or(true);
        if !newer {
            return dest.display().to_string();
        }
    }
    if copy().is_ok() {
        dest.display().to_string()
    } else {
        source.display().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_downloads_stop_before_crossing_the_memory_limit() {
        let mut bytes = vec![0; MAX_BYTES - 1];
        assert!(append_chunk(&mut bytes, &[0, 0]).is_none());
        assert_eq!(bytes.len(), MAX_BYTES - 1);
        assert!(append_chunk(&mut bytes, &[0]).is_some());
        assert!(append_chunk(&mut bytes, &[0]).is_none());
    }

    #[test]
    fn temporary_picture_is_private_and_removed_on_cancel() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let pic = store_shot(&dir, b"photo", "png").unwrap();
        let path = pic.0.clone();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(pic);
        assert!(!Path::new(&path).exists());
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn image_url_stays_on_the_home_assistant_host() {
        assert_eq!(
            resolve_url("http://ha.local:8123/", "/api/camera_proxy/camera.a").as_deref(),
            Some("http://ha.local:8123/api/camera_proxy/camera.a")
        );
        assert!(crate::ha::same_server(
            "http://ha.local:8123",
            "http://ha.local:8123/api/x"
        ));
        assert!(!crate::ha::same_server(
            "http://ha.local:8123",
            "https://cdn.example/a.jpg"
        ));
        assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0x00]), Some("jpg"));
        assert_eq!(sniff(b"not an image"), None);
    }
}
