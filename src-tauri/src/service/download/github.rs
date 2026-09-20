//! Pure release-record helpers retained by the shell UI.
//!
//! HanaMesh Desktop does not query an upstream release catalog at runtime. The
//! only `LatestDshPkg` value is constructed from `hanamesh-runtime.lock.json`.

/// Serialized DSH asset metadata consumed by the existing install/update UI.
#[derive(Debug, Clone, serde::Serialize)]
pub struct LatestDshPkg {
    pub tag: String,
    pub commit: String,
    pub asset_url: String,
    pub digest: Option<String>,
}

/// Parse historical upstream tag formats still found in existing local
/// installation records and version-slot directory names.
pub fn parse_version_from_tag(tag: &str) -> Option<String> {
    let has_dsh_prefix = tag.starts_with("dsh-");
    let tag = tag.strip_prefix("dsh-").unwrap_or(tag);
    if let Some(version) = tag.strip_prefix("src-") {
        let version = if has_dsh_prefix {
            version.rsplit_once('-').map(|(version, _)| version)?
        } else {
            version
        };
        return semver::Version::parse(version)
            .ok()
            .map(|_| version.to_string());
    }
    let version = has_dsh_prefix.then(|| tag.rsplit_once('-').map(|(version, _)| version))??;
    semver::Version::parse(version)
        .ok()
        .map(|_| version.to_string())
}

/// Identify legacy non-rc preview tags when displaying an existing disk slot.
pub fn is_preview_tag(tag: &str) -> bool {
    let Some(version) = parse_version_from_tag(tag) else {
        return false;
    };
    let Ok(parsed) = semver::Version::parse(&version) else {
        return false;
    };
    const PREVIEW_MARKERS: [&str; 5] = ["preview", "beta", "alpha", "canary", "next"];
    parsed
        .pre
        .as_str()
        .split('.')
        .any(|id| PREVIEW_MARKERS.iter().any(|marker| id.starts_with(marker)))
}

#[cfg(test)]
mod tests {
    use super::{is_preview_tag, parse_version_from_tag};

    #[test]
    fn parses_legacy_slot_tags() {
        assert_eq!(
            parse_version_from_tag("dsh-0.1.0-rc.7-32054485373").as_deref(),
            Some("0.1.0-rc.7")
        );
        assert_eq!(
            parse_version_from_tag("src-0.1.2-alpha.1").as_deref(),
            Some("0.1.2-alpha.1")
        );
        assert_eq!(parse_version_from_tag("0.1.0-rc.7-abc"), None);
    }

    #[test]
    fn marks_non_rc_preview_tags() {
        assert!(is_preview_tag("dsh-0.2.0-beta.1-32490000002"));
        assert!(!is_preview_tag("dsh-0.1.1-rc.2-32485170079"));
    }
}
