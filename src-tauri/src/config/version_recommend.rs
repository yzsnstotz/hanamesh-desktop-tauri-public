//! DSH 核心推荐版本配置读取。
//!
//! 配置随应用资源分发，开发构建优先使用源码 resources 目录；读取失败时不限制
//! 版本，避免配置损坏阻断核心管理。

use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};

const FILE_NAME: &str = "hanamesh-runtime.lock.json";

#[derive(Debug, Default, Deserialize)]
struct RuntimeLock {
    dsh: Option<RuntimeDsh>,
    node: Option<RuntimeNode>,
    pnpm: Option<RuntimePnpm>,
}

#[derive(Debug, Default, Deserialize)]
struct RuntimeNode {
    artifacts: HashMap<String, RuntimeArtifact>,
    #[serde(rename = "baseUrl")]
    base_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RuntimeArtifact {
    file: Option<String>,
    sha256: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RuntimePnpm {
    file: Option<String>,
    sha256: Option<String>,
    #[serde(rename = "downloadUrl")]
    download_url: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct RuntimeDsh {
    version: Option<String>,
    tag: Option<String>,
    commit: Option<String>,
    artifact: Option<String>,
    sha256: Option<String>,
    #[serde(rename = "downloadUrl")]
    download_url: Option<String>,
}

/// DSH runtime metadata pinned into this HanaMesh Desktop release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedDshRuntime {
    pub version: String,
    pub tag: String,
    pub commit: String,
    pub artifact: String,
    pub sha256: String,
    pub download_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedRuntimeAsset {
    pub file: String,
    pub sha256: String,
    pub download_url: String,
}

fn valid_asset(file: String, sha256: String, download_url: String) -> Option<PinnedRuntimeAsset> {
    (!file.is_empty()
        && sha256.len() == 64
        && sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
        && download_url.starts_with("https://"))
    .then_some(PinnedRuntimeAsset {
        file,
        sha256,
        download_url,
    })
}

fn platform_key() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Some("darwin-arm64"),
        ("macos", "x86_64") => Some("darwin-x64"),
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("windows", "x86_64") => Some("windows-x64"),
        _ => None,
    }
}

fn read_lock(app_handle: &AppHandle) -> Option<RuntimeLock> {
    let path = manifest_path(app_handle)?;
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// 解析推荐版本清单内容。
#[cfg(test)]
fn parse_recommended_version(content: &str) -> Option<String> {
    let config: RuntimeLock = serde_json::from_str(content).ok()?;
    let version = config.dsh?.version?.trim().to_string();
    (!version.is_empty() && semver::Version::parse(&version).is_ok()).then_some(version)
}

fn parse_pinned_dsh(content: &str) -> Option<PinnedDshRuntime> {
    let config: RuntimeLock = serde_json::from_str(content).ok()?;
    let dsh = config.dsh?;
    let pinned = PinnedDshRuntime {
        version: dsh.version?.trim().to_string(),
        tag: dsh.tag?.trim().to_string(),
        commit: dsh.commit?.trim().to_string(),
        artifact: dsh.artifact?.trim().to_string(),
        sha256: dsh.sha256?.trim().to_string(),
        download_url: dsh.download_url?.trim().to_string(),
    };
    let valid = semver::Version::parse(&pinned.version).is_ok()
        && !pinned.tag.is_empty()
        && pinned.commit.len() == 40
        && pinned.commit.bytes().all(|b| b.is_ascii_hexdigit())
        && !pinned.artifact.is_empty()
        && pinned.sha256.len() == 64
        && pinned.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        && (pinned.download_url.starts_with("https://")
            || pinned.download_url.starts_with("file://"));
    valid.then_some(pinned)
}

fn is_version_above(version: &str, recommended: &str) -> bool {
    match (
        semver::Version::parse(version),
        semver::Version::parse(recommended),
    ) {
        (Ok(actual), Ok(recommended)) => actual > recommended,
        _ => false,
    }
}

fn manifest_candidates(source: PathBuf, resource_root: Option<PathBuf>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    // 开发版的 resource_dir 可能来自旧的构建产物；首次安装必须以当前 checkout
    // 中的清单为准，否则会用过期版本的摘要校验当前下载内容，稳定触发 mismatch。
    if cfg!(debug_assertions) {
        paths.push(source.clone());
    }
    if let Some(root) = resource_root {
        paths.extend([root.join(FILE_NAME), root.join("resources").join(FILE_NAME)]);
    }
    if !cfg!(debug_assertions) {
        paths.push(source);
    }
    paths
}

fn manifest_path(app_handle: &AppHandle) -> Option<PathBuf> {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join(FILE_NAME);
    manifest_candidates(source, app_handle.path().resource_dir().ok())
        .into_iter()
        .find(|path| path.is_file())
}

/// 返回配置中的推荐 DSH 版本。
pub fn recommended_dsh_version(app_handle: &AppHandle) -> Option<String> {
    pinned_dsh_runtime(app_handle).map(|runtime| runtime.version)
}

/// Return the complete immutable DSH runtime record for this app release.
pub fn pinned_dsh_runtime(app_handle: &AppHandle) -> Option<PinnedDshRuntime> {
    let path = manifest_path(app_handle)?;
    let content = std::fs::read_to_string(&path).ok()?;
    parse_pinned_dsh(&content)
}

pub fn pinned_node_asset(app_handle: &AppHandle) -> Option<PinnedRuntimeAsset> {
    let node = read_lock(app_handle)?.node?;
    let artifact = node.artifacts.get(platform_key()?)?;
    let file = artifact.file.clone()?;
    valid_asset(
        file.clone(),
        artifact.sha256.clone()?,
        format!("{}{}", node.base_url?, file),
    )
}

pub fn pinned_pnpm_asset(app_handle: &AppHandle) -> Option<PinnedRuntimeAsset> {
    let pnpm = read_lock(app_handle)?.pnpm?;
    valid_asset(pnpm.file?, pnpm.sha256?, pnpm.download_url?)
}

pub fn bundled_runtime_path(app_handle: &AppHandle, file: &str) -> Option<PathBuf> {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("bundled-runtime")
        .join(file);
    let mut candidates = Vec::new();
    if cfg!(debug_assertions) {
        candidates.push(source.clone());
    }
    if let Ok(root) = app_handle.path().resource_dir() {
        candidates.extend([
            root.join("bundled-runtime").join(file),
            root.join("resources").join("bundled-runtime").join(file),
        ]);
    }
    if !cfg!(debug_assertions) {
        candidates.push(source);
    }
    candidates.into_iter().find(|path| path.is_file())
}

/// 判断版本是否高于推荐版本；任一版本无法解析时返回 false。
pub fn is_above_recommended(app_handle: &AppHandle, version: &str) -> bool {
    let Some(recommended) = recommended_dsh_version(app_handle) else {
        return false;
    };
    is_version_above(version, &recommended)
}

#[cfg(test)]
mod tests {
    use super::{
        is_version_above, manifest_candidates, parse_pinned_dsh, parse_recommended_version,
    };
    use std::path::PathBuf;

    #[test]
    fn development_manifest_candidates_prioritize_source_resources() {
        let source = PathBuf::from(r"checkout\src-tauri\resources\hanamesh-runtime.lock.json");
        let bundled = PathBuf::from(r"target\debug\resources");
        let candidates = manifest_candidates(source.clone(), Some(bundled));

        if cfg!(debug_assertions) {
            assert_eq!(candidates.first(), Some(&source));
        } else {
            assert_ne!(candidates.first(), Some(&source));
        }
    }

    #[test]
    fn parses_valid_recommendation_and_trims_whitespace() {
        assert_eq!(
            parse_recommended_version(r#"{ "dsh": { "version": " 0.1.1-rc.2 " } }"#),
            Some("0.1.1-rc.2".to_string())
        );
    }

    #[test]
    fn rejects_missing_or_invalid_recommendation() {
        assert_eq!(
            parse_recommended_version(r#"{ "dsh": { "version": "latest" } }"#),
            None
        );
        assert_eq!(parse_recommended_version(r#"{}"#), None);
        assert_eq!(parse_recommended_version("not json"), None);
    }

    #[test]
    fn parses_complete_pinned_runtime_and_rejects_incomplete_records() {
        let content = r#"{
          "dsh": {
            "version": "0.1.5-alpha.1",
            "tag": "hanamesh-runtime-v0.1.0-rc.3",
            "commit": "5dda764ed3aa172535a7967b06ff95d9cbfe536a",
            "artifact": "runtime.tgz",
            "sha256": "454a7f99b2ec3f2bd423f9f74ee48247343c9620930a734af9befcc7e2b2ce97",
            "downloadUrl": "https://example.invalid/runtime.tgz"
          }
        }"#;
        let runtime = parse_pinned_dsh(content).expect("valid lock");
        assert_eq!(runtime.version, "0.1.5-alpha.1");
        assert_eq!(runtime.tag, "hanamesh-runtime-v0.1.0-rc.3");
        assert!(parse_pinned_dsh(r#"{"dsh":{"version":"0.1.5-alpha.1"}}"#).is_none());
    }

    #[test]
    fn compares_semver_without_treating_invalid_versions_as_risky() {
        assert!(is_version_above("0.1.1-rc.3", "0.1.1-rc.2"));
        assert!(!is_version_above("0.1.1-rc.2", "0.1.1-rc.2"));
        assert!(!is_version_above("0.1.1-rc.1", "0.1.1-rc.2"));
        assert!(!is_version_above("invalid", "0.1.1-rc.2"));
    }
}
