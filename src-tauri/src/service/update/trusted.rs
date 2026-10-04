#[cfg(target_os = "macos")]
use std::io::Read;

use tauri::{AppHandle, Emitter};
use tauri_plugin_updater::UpdaterExt;

use crate::service::workflow;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopUpdateInfo {
    pub version: String,
    pub current_version: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopDownloadProgress {
    pub percentage: f64,
    pub downloaded: u64,
    pub total: u64,
}

/// A release build embeds its public verification key and its one product endpoint.
/// Neither value is loaded from mutable user data or from update metadata.
pub(super) struct TrustedUpdateConfig {
    pub endpoint: url::Url,
    pub pubkey: String,
}

pub(super) fn trusted_config(
    endpoint: Option<&str>,
    pubkey: Option<&str>,
) -> Result<TrustedUpdateConfig, String> {
    let endpoint = endpoint
        .filter(|value| !value.trim().is_empty())
        .ok_or("UPDATE_DISABLED: product endpoint is not configured")?;
    let pubkey = pubkey
        .filter(|value| !value.trim().is_empty())
        .ok_or("UPDATE_DISABLED: signing public key is not configured")?;
    let parsed = url::Url::parse(endpoint).map_err(|e| format!("UPDATE_ENDPOINT_INVALID: {e}"))?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("api.hanamesh.com")
        || parsed.port_or_known_default() != Some(443)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !parsed.path().starts_with("/v1/desktop/updates/")
    {
        return Err("UPDATE_ENDPOINT_INVALID: expected the fixed HTTPS HanaMesh product host and update path".to_string());
    }
    Ok(TrustedUpdateConfig {
        endpoint: parsed,
        pubkey: pubkey.to_string(),
    })
}

pub(super) fn build_trusted_config() -> Result<TrustedUpdateConfig, String> {
    trusted_config(
        option_env!("HANAMESH_DESKTOP_UPDATE_ENDPOINT"),
        option_env!("HANAMESH_DESKTOP_UPDATE_PUBKEY"),
    )
}

pub(super) fn validate_selected_version(
    remote: &str,
    current: &str,
    selected: &str,
) -> Result<(), String> {
    let parse = |value: &str| {
        semver::Version::parse(value.trim_start_matches('v'))
            .map_err(|e| format!("UPDATE_VERSION_INVALID: {e}"))
    };
    if remote != selected || parse(remote)? <= parse(current)? {
        return Err(
            "UPDATE_VERSION_REJECTED: the selected update must be strictly newer and unchanged"
                .to_string(),
        );
    }
    Ok(())
}

fn validate_download_url(url: &url::Url) -> Result<(), String> {
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err("UPDATE_DOWNLOAD_URL_INVALID: signed package must use HTTPS".to_string());
    }
    Ok(())
}

async fn checked_update(
    app_handle: &AppHandle,
) -> Result<Option<tauri_plugin_updater::Update>, String> {
    let config = build_trusted_config()?;
    let updater = app_handle
        .updater_builder()
        .endpoints(vec![config.endpoint])
        .map_err(|e| format!("UPDATE_ENDPOINT_INVALID: {e}"))?
        .pubkey(config.pubkey)
        .build()
        .map_err(|e| format!("UPDATE_CONFIG_INVALID: {e}"))?;
    updater
        .check()
        .await
        .map_err(|e| format!("UPDATE_CHECK_FAILED: {e}"))
}

pub async fn check(app_handle: &AppHandle) -> Result<Option<DesktopUpdateInfo>, String> {
    let Some(update) = checked_update(app_handle).await? else {
        return Ok(None);
    };
    validate_selected_version(&update.version, &update.current_version, &update.version)?;
    validate_download_url(&update.download_url)?;
    Ok(Some(DesktopUpdateInfo {
        version: update.version,
        current_version: update.current_version,
    }))
}

pub async fn install(app_handle: &AppHandle, selected_version: String) -> Result<(), String> {
    let update = checked_update(app_handle)
        .await?
        .ok_or("UPDATE_NONE: no newer signed update was announced")?;
    validate_selected_version(&update.version, &update.current_version, &selected_version)?;
    validate_download_url(&update.download_url)?;

    let progress_handle = app_handle.clone();
    let mut downloaded = 0u64;
    let bytes = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let total = total.unwrap_or(0);
                let _ = progress_handle.emit(
                    "desktop-update-progress",
                    DesktopDownloadProgress {
                        percentage: if total == 0 {
                            0.0
                        } else {
                            downloaded as f64 / total as f64 * 100.0
                        },
                        downloaded,
                        total,
                    },
                );
            },
            || {},
        )
        .await
        .map_err(|e| format!("UPDATE_DOWNLOAD_OR_SIGNATURE_FAILED: {e}"))?;

    #[cfg(target_os = "macos")]
    verify_macos_bundle_identity(&bytes, &app_handle.config().identifier, &update.version)?;

    let was_running = workflow::has_owned_process();
    if was_running {
        workflow::stop(app_handle.clone())
            .await
            .map_err(|e| format!("UPDATE_STOP_FAILED: {e}"))?;
    }
    if let Err(error) = update.install(&bytes) {
        let restart_error = if was_running {
            workflow::start(app_handle.clone()).await.err()
        } else {
            None
        };
        return Err(match restart_error {
            Some(restart) => {
                format!("UPDATE_INSTALL_FAILED: {error}; HARNESS_RESTART_FAILED: {restart}")
            }
            None => format!("UPDATE_INSTALL_FAILED: {error}"),
        });
    }
    app_handle.restart();
}

/// Called only after Tauri's updater has verified the signed archive bytes.
/// Tauri's macOS installer replaces the current app path but does not compare
/// CFBundleIdentifier, so enforce that invariant before stopping Harness.
#[cfg(target_os = "macos")]
pub(super) fn verify_macos_bundle_identity(
    bytes: &[u8],
    expected_identifier: &str,
    expected_version: &str,
) -> Result<(), String> {
    let decoder = flate2::read::GzDecoder::new(bytes);
    let mut archive = tar::Archive::new(decoder);
    let mut found = false;
    for entry in archive
        .entries()
        .map_err(|e| format!("UPDATE_BUNDLE_INVALID: {e}"))?
    {
        let mut entry = entry.map_err(|e| format!("UPDATE_BUNDLE_INVALID: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("UPDATE_BUNDLE_INVALID: {e}"))?;
        let mut components = path.components();
        if components.next() != Some(std::path::Component::Normal("HanaMesh.app".as_ref()))
            || components.any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(
                "UPDATE_BUNDLE_INVALID: archive must contain only HanaMesh.app".to_string(),
            );
        }
        if path.as_ref() != std::path::Path::new("HanaMesh.app/Contents/Info.plist") {
            continue;
        }
        if found {
            return Err("UPDATE_BUNDLE_INVALID: duplicate Info.plist".to_string());
        }
        found = true;
        let mut plist_bytes = Vec::new();
        entry
            .read_to_end(&mut plist_bytes)
            .map_err(|e| format!("UPDATE_BUNDLE_INVALID: {e}"))?;
        let plist = plist::Value::from_reader(std::io::Cursor::new(plist_bytes))
            .map_err(|e| format!("UPDATE_BUNDLE_INVALID: {e}"))?;
        let identifier = plist
            .as_dictionary()
            .and_then(|dict| dict.get("CFBundleIdentifier"))
            .and_then(plist::Value::as_string);
        if identifier != Some(expected_identifier) {
            return Err(
                "UPDATE_BUNDLE_ID_MISMATCH: signed archive has a different application identifier"
                    .to_string(),
            );
        }
        let version = plist
            .as_dictionary()
            .and_then(|dict| dict.get("CFBundleShortVersionString"))
            .and_then(plist::Value::as_string);
        if version != Some(expected_version) {
            return Err("UPDATE_BUNDLE_VERSION_MISMATCH: signed archive version differs from the announcement".to_string());
        }
    }
    if !found {
        return Err("UPDATE_BUNDLE_INVALID: signed archive has no Info.plist".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::GzEncoder, Compression};
    use std::io::Cursor;

    const ENDPOINT: &str =
        "https://api.hanamesh.com/v1/desktop/updates/{{target}}/{{arch}}/{{current_version}}";

    fn fixture_bundle(identifier: &str, version: &str) -> Vec<u8> {
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{identifier}</string><key>CFBundleShortVersionString</key><string>{version}</string></dict></plist>"
        );
        let encoder = GzEncoder::new(Vec::new(), Compression::default());
        let mut archive = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(plist.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(
                &mut header,
                "HanaMesh.app/Contents/Info.plist",
                Cursor::new(plist.as_bytes()),
            )
            .unwrap();
        archive.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn trust_config_requires_embedded_key_and_fixed_https_product_host() {
        assert!(trusted_config(None, Some("test-public-key")).is_err());
        assert!(trusted_config(Some(ENDPOINT), None).is_err());
        assert!(trusted_config(
            Some("http://api.hanamesh.com/updates"),
            Some("test-public-key")
        )
        .is_err());
        assert!(
            trusted_config(Some("https://example.com/updates"), Some("test-public-key")).is_err()
        );
        assert!(trusted_config(
            Some("https://api.hanamesh.com.evil.test/updates"),
            Some("test-public-key")
        )
        .is_err());
        let config = trusted_config(Some(ENDPOINT), Some("test-public-key")).unwrap();
        assert_eq!(config.endpoint.host_str(), Some("api.hanamesh.com"));
        assert_eq!(config.pubkey, "test-public-key");
    }

    #[test]
    fn signed_macos_archive_must_keep_hanamesh_bundle_id() {
        assert!(verify_macos_bundle_identity(
            &fixture_bundle("com.hanamesh.desktop", "0.1.0-rc.20"),
            "com.hanamesh.desktop",
            "0.1.0-rc.20"
        )
        .is_ok());
        assert!(verify_macos_bundle_identity(
            &fixture_bundle("com.other.desktop", "0.1.0-rc.20"),
            "com.hanamesh.desktop",
            "0.1.0-rc.20"
        )
        .is_err());
        assert!(verify_macos_bundle_identity(
            &fixture_bundle("com.hanamesh.desktop", "0.1.0-rc.21"),
            "com.hanamesh.desktop",
            "0.1.0-rc.20"
        )
        .is_err());
        assert!(verify_macos_bundle_identity(
            b"not a tarball",
            "com.hanamesh.desktop",
            "0.1.0-rc.20"
        )
        .is_err());
    }

    #[test]
    fn selected_update_must_be_the_same_strictly_newer_version() {
        assert!(validate_selected_version("0.1.0-rc.20", "0.1.0-rc.19", "0.1.0-rc.20").is_ok());
        assert!(validate_selected_version("0.1.0-rc.20", "0.1.0-rc.19", "0.1.0-rc.21").is_err());
        assert!(validate_selected_version("0.1.0-rc.19", "0.1.0-rc.19", "0.1.0-rc.19").is_err());
        assert!(validate_selected_version("0.1.0-rc.18", "0.1.0-rc.19", "0.1.0-rc.18").is_err());
    }

    #[test]
    fn signed_package_url_must_use_https() {
        assert!(validate_download_url(
            &url::Url::parse("https://downloads.hanamesh.com/app.tar.gz").unwrap()
        )
        .is_ok());
        assert!(validate_download_url(
            &url::Url::parse("http://downloads.hanamesh.com/app.tar.gz").unwrap()
        )
        .is_err());
    }
}
