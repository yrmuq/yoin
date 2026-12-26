use serde::Deserialize;
use std::time::Duration;

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available(String),
    Failed(Failure),
}

impl Status {
    pub fn can_check(&self, automatic: bool, enabled: bool) -> bool {
        !matches!(self, Self::Checking) && (!automatic || enabled)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Request,
    Http(u16),
    Body,
    Decode,
    Channel,
    ReleaseVersion,
    InstalledVersion,
}

impl Failure {
    pub fn message(&self, catalog: &crate::i18n::Catalog) -> String {
        let (code, message) = match self {
            Self::Request => (
                "YOIN-UPDATE-REQUEST",
                "Could not reach GitHub to check for updates.",
            ),
            Self::Http(status) => {
                return catalog.failure(
                    "YOIN-UPDATE-HTTP",
                    "GitHub refused the update check with HTTP status {}.",
                    status,
                );
            }
            Self::Body => (
                "YOIN-UPDATE-BODY",
                "Could not read the GitHub update response.",
            ),
            Self::Decode => (
                "YOIN-UPDATE-DECODE",
                "Could not decode the GitHub release information.",
            ),
            Self::Channel => (
                "YOIN-UPDATE-CHANNEL",
                "GitHub returned a release outside the stable channel.",
            ),
            Self::ReleaseVersion => (
                "YOIN-UPDATE-RELEASE-VERSION",
                "GitHub returned an invalid release version.",
            ),
            Self::InstalledVersion => (
                "YOIN-UPDATE-INSTALLED-VERSION",
                "Could not determine the installed application version.",
            ),
        };
        format!("[{code}] {}", catalog.text(message))
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn version(value: &str) -> Option<[u64; 3]> {
    let parts = value.strip_prefix('v').unwrap_or(value).split('.');
    let parts: Vec<_> = parts
        .map(str::parse::<u64>)
        .collect::<Result<_, _>>()
        .ok()?;
    parts.try_into().ok()
}

fn installed_version(value: &str) -> Option<[u64; 3]> {
    let Some((base, build)) = value.split_once("-dev.") else {
        return version(value);
    };
    if build.is_empty() || build.starts_with('0') || !build.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    version(base)
}

fn available(release: Release, current: &str) -> Result<Option<String>, Failure> {
    if release.draft || release.prerelease {
        return Err(Failure::Channel);
    }
    let latest = version(&release.tag_name).ok_or(Failure::ReleaseVersion)?;
    let current = installed_version(current).ok_or(Failure::InstalledVersion)?;
    Ok((latest > current).then_some(release.tag_name))
}

pub async fn check() -> Result<Option<String>, Failure> {
    let response = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("yoin/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| Failure::Request)?
        .get("https://api.github.com/repos/yrmuq/yoin/releases/latest")
        .send()
        .await
        .map_err(|_| Failure::Request)?;
    if !response.status().is_success() {
        return Err(Failure::Http(response.status().as_u16()));
    }
    let body = response.bytes().await.map_err(|_| Failure::Body)?;
    available(
        serde_json::from_slice(&body).map_err(|_| Failure::Decode)?,
        env!("CARGO_PKG_VERSION"),
    )
}
fn allowed_link(url: &str) -> bool {
    [
        "https://github.com/yrmuq/yoin",
        "https://github.com/yrmuq/yoin/releases/latest",
        "https://github.com/yrmuq/yoin/blob/main/LICENSE",
    ]
    .contains(&url)
        || crate::about::parts().iter().any(|part| part.url == url)
}

pub async fn open_link(url: &str) -> Result<(), zbus::Error> {
    if !allowed_link(url) {
        return Ok(());
    }
    open_uri(url).await
}
pub async fn open_uri(url: &str) -> Result<(), zbus::Error> {
    // Keep the client connected while the portal handles its asynchronous request.
    static CONNECTION: std::sync::OnceLock<zbus::Connection> = std::sync::OnceLock::new();
    let connection = if let Some(connection) = CONNECTION.get() {
        connection.clone()
    } else {
        let connection = zbus::Connection::session().await?;
        CONNECTION.get_or_init(|| connection).clone()
    };
    let portal = zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.OpenURI",
    )
    .await?;
    let options = std::collections::HashMap::<&str, zbus::Variant<'_>>::new();
    let _: zbus::OwnedObjectPath = portal.call("OpenURI", &("", url, options)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_auto_checks_still_allow_manual_checks_and_never_duplicate_requests() {
        for status in [
            Status::Idle,
            Status::Current,
            Status::Failed(Failure::Request),
            Status::Available("v1.0.0".into()),
        ] {
            assert!(!status.can_check(true, false));
            assert!(status.can_check(true, true));
            assert!(status.can_check(false, false));
            assert!(status.can_check(false, true));
        }
        for automatic in [false, true] {
            for enabled in [false, true] {
                assert!(!Status::Checking.can_check(automatic, enabled));
            }
        }
    }

    #[test]
    fn links_are_limited_to_the_application_and_readme_upstreams() {
        for part in crate::about::parts() {
            assert!(allowed_link(&part.url));
        }
        assert!(allowed_link(
            "https://github.com/yrmuq/yoin/releases/latest"
        ));
        for url in [
            "file:///etc/passwd",
            "https://github.com/yrmuq/yoin.evil",
            "https://example.com",
            "javascript:alert(1)",
        ] {
            assert!(!allowed_link(url));
        }
    }

    #[test]
    fn only_newer_stable_versions_are_offered() {
        for (tag, prerelease, draft, expected) in [
            ("v0.10.0", false, false, Ok(Some("v0.10.0".into()))),
            ("v0.2.0", false, false, Ok(None)),
            ("v0.1.0", false, false, Ok(None)),
            ("v0.3.0", true, false, Err(Failure::Channel)),
            ("v0.3.0", false, true, Err(Failure::Channel)),
            ("v0.3.0-beta.1", false, false, Err(Failure::ReleaseVersion)),
            ("v0.3.0-dev.1", false, false, Err(Failure::ReleaseVersion)),
            ("invalid", false, false, Err(Failure::ReleaseVersion)),
        ] {
            for current in ["0.2.0", "0.2.0-dev.1", "0.2.0-dev.12"] {
                let release = Release {
                    tag_name: tag.into(),
                    prerelease,
                    draft,
                };
                assert_eq!(available(release, current), expected, "{current} -> {tag}");
            }
        }
    }

    #[test]
    fn rejects_invalid_development_numbers() {
        for build in ["", "0", "01", "+1", "-1", "1.2", "1-dev.2", "beta"] {
            assert_eq!(installed_version(&format!("0.2.0-dev.{build}")), None);
        }
    }
}
