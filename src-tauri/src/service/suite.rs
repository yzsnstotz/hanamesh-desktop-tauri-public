//! HanaMesh 三件套升级状态与恢复入口。

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Manager};

use crate::service::{plugin, profile, workflow};
use plugin::{BundledArtifactInfo, BundledPluginInfo, PreinstallPluginInfo};

const ROOT_PACKAGE: &str = "hanamesh-core";
const USAGE_PACKAGE: &str = "hanamesh-usage";
const APP_HOST_PACKAGE: &str = "@hanamesh/dsh-app-host";
const FIRST_PARTY_DIR: &str = "first-party-plugins";
const STABLE_PROFILE_DIR: &str = ".hanamesh-bundles";
const BACKUP_DIR: &str = ".hanamesh-suite-backups";
const LATEST_BACKUP_DIR: &str = "latest";
const ERROR_FILE: &str = "last-error.txt";
const BACKUP_MANIFEST_FILE: &str = "manifest.json";
const PROFILE_MANIFEST_FILES: [&str; 3] = ["package.json", "pnpm-lock.yaml", "pnpm-workspace.yaml"];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HanameshSuiteComponent {
    pub package: String,
    pub current_version: Option<String>,
    pub current_spec: Option<String>,
    pub target_version: String,
    pub target_artifact: String,
    pub target_sha256: String,
    pub installed: bool,
    pub up_to_date: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HanameshSuiteStatus {
    pub profile: String,
    pub source: String,
    pub components: Vec<HanameshSuiteComponent>,
    pub baseline_components: Vec<HanameshSuiteComponent>,
    pub baseline_available: bool,
    pub upgrade_available: bool,
    pub retry_available: bool,
    pub rollback_available: bool,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SuiteTargetComponent {
    package: String,
    version: String,
    artifact: String,
    sha256: String,
}

#[derive(Debug, Deserialize)]
struct PackageMeta {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SuiteBackupManifest {
    created: String,
    files: Vec<String>,
}

pub fn status(app_handle: &AppHandle) -> Result<HanameshSuiteStatus, String> {
    let preset = suite_preset(app_handle)?;
    let bundle = preset.bundled.as_ref().ok_or_else(|| {
        "HANAMESH_SUITE_BUNDLE_MISSING: hanamesh-core has no bundled closure".to_string()
    })?;
    let resources = suite_resource_root(app_handle, bundle)?;
    let targets = target_components_from_bundle(&resources, bundle)?;
    let baseline_targets = target_components_from_bundle(&resources, &baseline_bundle(bundle))?;
    let active = profile::active_profile(app_handle);
    let profile_dir = plugin::profile_dir(app_handle);
    let mut status = suite_status_for_profile(
        &active,
        &profile_dir,
        &targets,
        read_last_error(&profile_dir),
        rollback_available(&profile_dir),
    );
    status.baseline_components = baseline_targets
        .iter()
        .map(|target| HanameshSuiteComponent {
            package: target.package.clone(),
            current_version: None,
            current_spec: None,
            target_version: target.version.clone(),
            target_artifact: target.artifact.clone(),
            target_sha256: target.sha256.clone(),
            installed: false,
            up_to_date: false,
        })
        .collect();
    status.source = format!(
        "LOCAL_BUNDLED_RESOURCE:{}",
        resources.join(FIRST_PARTY_DIR).display()
    );
    Ok(status)
}

pub async fn upgrade(app_handle: &AppHandle) -> Result<HanameshSuiteStatus, String> {
    let current = status(app_handle)?;
    let preset = suite_preset(app_handle)?;
    let bundle = preset.bundled.as_ref().ok_or_else(|| {
        "HANAMESH_SUITE_BUNDLE_MISSING: hanamesh-core has no bundled closure".to_string()
    })?;
    let resources = suite_resource_root(app_handle, bundle)?;
    let targets = target_components_from_bundle(&resources, bundle)?;
    let profile_dir = plugin::profile_dir(app_handle);
    let retrying = authorize_upgrade_attempt(&current, &profile_dir, &targets)?;
    prepare_upgrade_backup(&profile_dir, retrying)?;

    if let Err(error) = validate_target_artifacts(&resources, &targets) {
        record_last_error(&profile_dir, &error);
        return Err(error);
    }

    if let Err(error) = plugin::install_suite_upgrade(app_handle).await {
        record_last_error(&profile_dir, &error);
        return Err(error);
    }

    clear_last_error(&profile_dir);
    plugin::watch::force_emit(app_handle);
    status(app_handle)
}

pub async fn install_baseline(app_handle: &AppHandle) -> Result<HanameshSuiteStatus, String> {
    let current = status(app_handle)?;
    ensure_ordinary_profile(&current.profile)?;
    if !current.baseline_available {
        return Err(
            "HANAMESH_SUITE_BASELINE_UNAVAILABLE: the active profile already has suite components"
                .to_string(),
        );
    }
    let preset = suite_preset(app_handle)?;
    let bundle = preset.bundled.as_ref().ok_or_else(|| {
        "HANAMESH_SUITE_BUNDLE_MISSING: hanamesh-core has no bundled closure".to_string()
    })?;
    let baseline = baseline_bundle(bundle);
    let resources = suite_resource_root(app_handle, bundle)?;
    let targets = target_components_from_bundle(&resources, &baseline)?;
    let profile_dir = plugin::profile_dir(app_handle);
    prepare_baseline_backup(
        &profile_dir,
        &targets,
        current.last_error.as_deref(),
        current.rollback_available,
    )?;
    if let Err(error) = validate_target_artifacts(&resources, &targets) {
        record_last_error(&profile_dir, &error);
        return Err(error);
    }
    if let Err(error) = plugin::install_suite_baseline(app_handle, baseline).await {
        record_last_error(&profile_dir, &error);
        return Err(error);
    }
    clear_last_error(&profile_dir);
    plugin::watch::force_emit(app_handle);
    status(app_handle)
}

fn ensure_ordinary_profile(profile: &str) -> Result<(), String> {
    if profile == profile::SAFE_PROFILE {
        Err("SAFE_PROFILE_PLUGIN_INSTALL_BLOCKED: use Settings > Profiles to activate an existing ordinary profile".to_string())
    } else {
        Ok(())
    }
}

fn baseline_bundle(current: &BundledPluginInfo) -> BundledPluginInfo {
    let mut baseline = current.clone();
    baseline.artifact = "hanamesh-core-0.2.0-rc.38.tgz".to_string();
    baseline.sha256 =
        "fba4b67bbb39f83eee3d78b0c8acfcc31761292341cceaefa28d7e10ffff6059".to_string();
    baseline.overrides.insert(
        USAGE_PACKAGE.to_string(),
        BundledArtifactInfo {
            artifact: "hanamesh-usage-0.2.0-rc.9.tgz".to_string(),
            sha256: "57733078cffecd546e6d970a23882fc8b21120f41c8022e0cdeb9eae3560881f".to_string(),
        },
    );
    baseline.overrides.insert(
        APP_HOST_PACKAGE.to_string(),
        BundledArtifactInfo {
            artifact: "hanamesh-dsh-app-host-0.1.0-rc.36.tgz".to_string(),
            sha256: "4e7f6b137a5ffa1b1a71420f384bb4112bcb94e6f1ea12d18fff1ac75f8e5009".to_string(),
        },
    );
    baseline
}

pub async fn rollback(app_handle: &AppHandle) -> Result<HanameshSuiteStatus, String> {
    let profile_dir = plugin::profile_dir(app_handle);
    restore_suite_backup(&profile_dir)?;
    clear_last_error(&profile_dir);
    if workflow::has_owned_process() {
        workflow::stop(app_handle.clone()).await?;
    }
    plugin::watch::force_emit(app_handle);
    status(app_handle)
}

fn suite_preset(app_handle: &AppHandle) -> Result<PreinstallPluginInfo, String> {
    plugin::load_presets(app_handle)
        .into_iter()
        .find(|preset| preset.id == ROOT_PACKAGE)
        .ok_or_else(|| "HANAMESH_SUITE_PRESET_MISSING: hanamesh-core".to_string())
}

fn resource_roots(app_handle: &AppHandle) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(root) = app_handle.path().resource_dir() {
        roots.push(root.join("resources"));
        roots.push(root);
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources"));
    roots
}

fn suite_resource_root(
    app_handle: &AppHandle,
    bundle: &BundledPluginInfo,
) -> Result<PathBuf, String> {
    if bundle.package != ROOT_PACKAGE {
        return Err(format!(
            "HANAMESH_SUITE_PACKAGE_MISMATCH: expected {ROOT_PACKAGE}, got {}",
            bundle.package,
        ));
    }
    let artifact = safe_artifact_name(&bundle.artifact)?;
    resource_roots(app_handle)
        .into_iter()
        .find(|root| root.join(FIRST_PARTY_DIR).join(artifact).is_file())
        .ok_or_else(|| {
            format!(
                "HANAMESH_SUITE_ARTIFACT_MISSING: {} not found in packaged resources",
                bundle.artifact,
            )
        })
}

fn target_components_from_bundle(
    resources: &Path,
    bundle: &BundledPluginInfo,
) -> Result<Vec<SuiteTargetComponent>, String> {
    if bundle.package != ROOT_PACKAGE {
        return Err(format!(
            "HANAMESH_SUITE_PACKAGE_MISMATCH: expected {ROOT_PACKAGE}, got {}",
            bundle.package,
        ));
    }
    let usage = bundle.overrides.get(USAGE_PACKAGE).ok_or_else(|| {
        format!("HANAMESH_SUITE_COMPONENT_MISSING: {USAGE_PACKAGE} bundled override missing")
    })?;
    let app_host = bundle.overrides.get(APP_HOST_PACKAGE).ok_or_else(|| {
        format!("HANAMESH_SUITE_COMPONENT_MISSING: {APP_HOST_PACKAGE} bundled override missing")
    })?;
    let mut targets = Vec::with_capacity(3);
    targets.push(target_from_artifact(
        resources,
        ROOT_PACKAGE,
        &bundle.artifact,
        &bundle.sha256,
    )?);
    targets.push(target_from_artifact(
        resources,
        USAGE_PACKAGE,
        &usage.artifact,
        &usage.sha256,
    )?);
    targets.push(target_from_artifact(
        resources,
        APP_HOST_PACKAGE,
        &app_host.artifact,
        &app_host.sha256,
    )?);
    Ok(targets)
}

fn target_from_artifact(
    resources: &Path,
    package: &str,
    artifact: &str,
    sha256: &str,
) -> Result<SuiteTargetComponent, String> {
    let artifact = safe_artifact_name(artifact)?;
    let meta = read_tgz_package_meta(&resources.join(FIRST_PARTY_DIR).join(artifact))?;
    if meta.name != package {
        return Err(format!(
            "HANAMESH_SUITE_ARTIFACT_PACKAGE_MISMATCH: {} declares {}, expected {package}",
            artifact, meta.name,
        ));
    }
    if meta.version.trim().is_empty() {
        return Err(format!(
            "HANAMESH_SUITE_ARTIFACT_VERSION_MISSING: {artifact}"
        ));
    }
    Ok(SuiteTargetComponent {
        package: package.to_string(),
        version: meta.version,
        artifact: artifact.to_string(),
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn validate_target_artifacts(
    resources: &Path,
    targets: &[SuiteTargetComponent],
) -> Result<(), String> {
    for target in targets {
        verify_artifact_digest(
            &resources.join(FIRST_PARTY_DIR).join(&target.artifact),
            &target.sha256,
        )?;
    }
    Ok(())
}

fn suite_status_for_profile(
    profile: &str,
    profile_dir: &Path,
    targets: &[SuiteTargetComponent],
    last_error: Option<String>,
    rollback_available: bool,
) -> HanameshSuiteStatus {
    let dependencies = read_profile_dependencies(profile_dir);
    let overrides = read_workspace_overrides(profile_dir);
    let active_bundles = read_profile_bundles(profile_dir);
    let core_active =
        dependencies.contains_key(ROOT_PACKAGE) && active_bundles.contains(ROOT_PACKAGE);
    let suite_declared = targets.iter().any(|target| {
        dependencies.contains_key(&target.package) || overrides.contains_key(&target.package)
    });
    let components: Vec<_> = targets
        .iter()
        .map(|target| {
            let declared = dependencies.contains_key(&target.package)
                || overrides.contains_key(&target.package);
            let current_version = (core_active && declared)
                .then(|| read_installed_version(profile_dir, &target.package))
                .flatten();
            let current_spec = dependencies
                .get(&target.package)
                .or_else(|| overrides.get(&target.package))
                .cloned();
            let expected_spec = stable_profile_spec(&target.artifact);
            let installed = current_version.is_some();
            let spec_matches = current_spec
                .as_deref()
                .map(|spec| spec == expected_spec)
                .unwrap_or(true);
            let up_to_date =
                current_version.as_deref() == Some(target.version.as_str()) && spec_matches;
            HanameshSuiteComponent {
                package: target.package.clone(),
                current_version,
                current_spec,
                target_version: target.version.clone(),
                target_artifact: target.artifact.clone(),
                target_sha256: target.sha256.clone(),
                installed,
                up_to_date,
            }
        })
        .collect();
    let upgrade_available = components.iter().any(|component| !component.up_to_date);
    let baseline_retry = baseline_retry_from_backup(
        profile_dir,
        targets,
        last_error.as_deref(),
        rollback_available,
    );
    let baseline_available = profile != profile::SAFE_PROFILE
        && if last_error.is_some() && rollback_available {
            baseline_retry && components.iter().any(|component| !component.up_to_date)
        } else {
            !suite_declared
        };
    HanameshSuiteStatus {
        profile: profile.to_string(),
        source: "LOCAL_BUNDLED_RESOURCE".to_string(),
        components,
        baseline_components: Vec::new(),
        baseline_available,
        upgrade_available,
        retry_available: last_error.is_some(),
        rollback_available,
        last_error,
    }
}

fn baseline_retry_from_backup(
    profile_dir: &Path,
    targets: &[SuiteTargetComponent],
    last_error: Option<&str>,
    rollback_available: bool,
) -> bool {
    if last_error.is_none() {
        return false;
    }
    let Some(backup) = validated_suite_backup_path(profile_dir, rollback_available) else {
        return false;
    };
    let dependencies = read_profile_dependencies(&backup);
    let overrides = read_workspace_overrides(&backup);
    !targets.iter().any(|target| {
        dependencies.contains_key(&target.package) || overrides.contains_key(&target.package)
    })
}

fn validated_suite_backup_path(profile_dir: &Path, rollback_available: bool) -> Option<PathBuf> {
    if !rollback_available {
        return None;
    }
    let backup = backup_path(profile_dir);
    let Ok(manifest_content) = std::fs::read_to_string(backup.join(BACKUP_MANIFEST_FILE)) else {
        return None;
    };
    let Ok(manifest) = serde_json::from_str::<SuiteBackupManifest>(&manifest_content) else {
        return None;
    };
    if !manifest.files.iter().any(|file| file == "package.json")
        || manifest.files.iter().any(|file| {
            !PROFILE_MANIFEST_FILES.contains(&file.as_str()) || !backup.join(file).is_file()
        })
    {
        return None;
    }
    let Ok(content) = std::fs::read_to_string(backup.join("package.json")) else {
        return None;
    };
    if serde_json::from_str::<serde_json::Value>(&content).is_err() {
        return None;
    }
    Some(backup)
}

fn prepare_baseline_backup(
    profile_dir: &Path,
    targets: &[SuiteTargetComponent],
    last_error: Option<&str>,
    rollback_available: bool,
) -> Result<(), String> {
    if baseline_retry_from_backup(profile_dir, targets, last_error, rollback_available) {
        Ok(())
    } else {
        create_suite_backup(profile_dir)
    }
}

fn authorize_upgrade_attempt(
    current: &HanameshSuiteStatus,
    profile_dir: &Path,
    targets: &[SuiteTargetComponent],
) -> Result<bool, String> {
    ensure_ordinary_profile(&current.profile)?;
    if upgrade_retry_from_backup(profile_dir, targets, current) {
        return Ok(true);
    }
    if current
        .components
        .iter()
        .all(|component| component.installed)
    {
        return Ok(false);
    }
    Err("HANAMESH_SUITE_NOT_INSTALLED: install the bundled baseline suite first".to_string())
}

fn upgrade_retry_from_backup(
    profile_dir: &Path,
    targets: &[SuiteTargetComponent],
    current: &HanameshSuiteStatus,
) -> bool {
    if current.last_error.is_none() {
        return false;
    }
    let Some(backup) = validated_suite_backup_path(profile_dir, current.rollback_available) else {
        return false;
    };
    let dependencies = read_profile_dependencies(&backup);
    let overrides = read_workspace_overrides(&backup);
    let bundles = read_profile_bundles(&backup);
    bundles.contains(ROOT_PACKAGE)
        && targets.iter().all(|target| {
            dependencies.contains_key(&target.package) || overrides.contains_key(&target.package)
        })
}

fn prepare_upgrade_backup(profile_dir: &Path, retrying: bool) -> Result<(), String> {
    if retrying {
        restore_suite_backup(profile_dir)
    } else {
        create_suite_backup(profile_dir)
    }
}

fn read_profile_bundles(profile_dir: &Path) -> HashSet<String> {
    let Ok(content) = std::fs::read_to_string(profile_dir.join("package.json")) else {
        return HashSet::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return HashSet::new();
    };
    value
        .pointer("/dsh/profile/bundles")
        .and_then(serde_json::Value::as_array)
        .map(|bundles| {
            bundles
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn stable_profile_spec(artifact: &str) -> String {
    format!("file:./{STABLE_PROFILE_DIR}/{artifact}")
}

fn safe_artifact_name(name: &str) -> Result<&str, String> {
    let path = Path::new(name);
    let mut components = path.components();
    let safe = matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && name.ends_with(".tgz");
    safe.then_some(name).ok_or_else(|| {
        format!("HANAMESH_SUITE_ARTIFACT_INVALID: expected a tgz file name, got {name:?}")
    })
}

fn read_tgz_package_meta(path: &Path) -> Result<PackageMeta, String> {
    let file = std::fs::File::open(path).map_err(|error| {
        format!(
            "HANAMESH_SUITE_ARTIFACT_MISSING: cannot open {}: {error}",
            path.display(),
        )
    })?;
    let decoder = GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive.entries().map_err(|error| {
        format!(
            "HANAMESH_SUITE_ARTIFACT_READ_FAILED: cannot read {}: {error}",
            path.display(),
        )
    })?;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            format!(
                "HANAMESH_SUITE_ARTIFACT_ENTRY_FAILED: cannot read {}: {error}",
                path.display(),
            )
        })?;
        let entry_path = entry.path().map_err(|error| {
            format!(
                "HANAMESH_SUITE_ARTIFACT_ENTRY_PATH_FAILED: {}: {error}",
                path.display(),
            )
        })?;
        if entry_path.as_ref() != Path::new("package/package.json") {
            continue;
        }
        let mut content = String::new();
        entry.read_to_string(&mut content).map_err(|error| {
            format!(
                "HANAMESH_SUITE_ARTIFACT_PACKAGE_READ_FAILED: {}: {error}",
                path.display(),
            )
        })?;
        return serde_json::from_str::<PackageMeta>(&content).map_err(|error| {
            format!(
                "HANAMESH_SUITE_ARTIFACT_PACKAGE_INVALID: {}: {error}",
                path.display(),
            )
        });
    }
    Err(format!(
        "HANAMESH_SUITE_ARTIFACT_PACKAGE_MISSING: {} has no package/package.json",
        path.display(),
    ))
}

fn verify_artifact_digest(path: &Path, expected: &str) -> Result<(), String> {
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "BUNDLED_PLUGIN_DIGEST_INVALID: {} has invalid expected sha256",
            path.display(),
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_READ_FAILED: cannot read {}: {error}",
            path.display(),
        )
    })?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "BUNDLED_PLUGIN_INTEGRITY_FAILED: {} expected {} but got {}",
            path.display(),
            expected.to_ascii_lowercase(),
            actual,
        ))
    }
}

fn read_profile_dependencies(profile_dir: &Path) -> HashMap<String, String> {
    let Ok(content) = std::fs::read_to_string(profile_dir.join("package.json")) else {
        return HashMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return HashMap::new();
    };
    value
        .get("dependencies")
        .and_then(serde_json::Value::as_object)
        .map(|dependencies| {
            dependencies
                .iter()
                .filter_map(|(key, value)| {
                    value.as_str().map(|value| (key.clone(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn read_workspace_overrides(profile_dir: &Path) -> HashMap<String, String> {
    let Ok(content) = std::fs::read_to_string(profile_dir.join("pnpm-workspace.yaml")) else {
        return HashMap::new();
    };
    let Ok(value) = serde_yaml::from_str::<serde_yaml::Value>(&content) else {
        return HashMap::new();
    };
    value
        .get("overrides")
        .and_then(serde_yaml::Value::as_mapping)
        .map(|overrides| {
            overrides
                .iter()
                .filter_map(|(key, value)| {
                    Some((key.as_str()?.to_string(), value.as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn read_installed_version(profile_dir: &Path, package: &str) -> Option<String> {
    let path = profile_dir
        .join("node_modules")
        .join(package)
        .join("package.json");
    let content = std::fs::read_to_string(path).ok()?;
    let meta = serde_json::from_str::<PackageMeta>(&content).ok()?;
    (meta.name == package && !meta.version.trim().is_empty()).then_some(meta.version)
}

fn suite_state_dir(profile_dir: &Path) -> PathBuf {
    profile_dir.join(BACKUP_DIR)
}

fn backup_path(profile_dir: &Path) -> PathBuf {
    suite_state_dir(profile_dir).join(LATEST_BACKUP_DIR)
}

fn create_suite_backup(profile_dir: &Path) -> Result<(), String> {
    let state = suite_state_dir(profile_dir);
    std::fs::create_dir_all(&state)
        .map_err(|error| format!("HANAMESH_SUITE_BACKUP_CREATE_FAILED: {error}"))?;
    let temporary = state.join(format!(".latest.tmp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temporary);
    std::fs::create_dir_all(&temporary)
        .map_err(|error| format!("HANAMESH_SUITE_BACKUP_CREATE_FAILED: {error}"))?;
    let mut files = Vec::new();
    for file in PROFILE_MANIFEST_FILES {
        let source = profile_dir.join(file);
        if !source.is_file() {
            continue;
        }
        std::fs::copy(&source, temporary.join(file)).map_err(|error| {
            format!(
                "HANAMESH_SUITE_BACKUP_COPY_FAILED: {}: {error}",
                source.display(),
            )
        })?;
        files.push(file.to_string());
    }
    let manifest = SuiteBackupManifest {
        created: now_timestamp(),
        files,
    };
    std::fs::write(
        temporary.join(BACKUP_MANIFEST_FILE),
        serde_json::to_vec_pretty(&manifest)
            .map_err(|error| format!("HANAMESH_SUITE_BACKUP_RENDER_FAILED: {error}"))?,
    )
    .map_err(|error| format!("HANAMESH_SUITE_BACKUP_WRITE_FAILED: {error}"))?;
    let latest = backup_path(profile_dir);
    let _ = std::fs::remove_dir_all(&latest);
    std::fs::rename(&temporary, &latest).map_err(|error| {
        let _ = std::fs::remove_dir_all(&temporary);
        format!(
            "HANAMESH_SUITE_BACKUP_REPLACE_FAILED: {} -> {}: {error}",
            temporary.display(),
            latest.display(),
        )
    })
}

fn restore_suite_backup(profile_dir: &Path) -> Result<(), String> {
    let backup = backup_path(profile_dir);
    let manifest_path = backup.join(BACKUP_MANIFEST_FILE);
    let content = std::fs::read_to_string(&manifest_path).map_err(|error| {
        format!(
            "HANAMESH_SUITE_ROLLBACK_MISSING: {}: {error}",
            manifest_path.display(),
        )
    })?;
    let manifest: SuiteBackupManifest = serde_json::from_str(&content)
        .map_err(|error| format!("HANAMESH_SUITE_ROLLBACK_MANIFEST_INVALID: {error}"))?;
    let files: HashSet<_> = manifest.files.into_iter().collect();
    for file in PROFILE_MANIFEST_FILES {
        let target = profile_dir.join(file);
        if files.contains(file) {
            let source = backup.join(file);
            std::fs::copy(&source, &target).map_err(|error| {
                format!(
                    "HANAMESH_SUITE_ROLLBACK_COPY_FAILED: {} -> {}: {error}",
                    source.display(),
                    target.display(),
                )
            })?;
        } else if target.exists() {
            std::fs::remove_file(&target).map_err(|error| {
                format!(
                    "HANAMESH_SUITE_ROLLBACK_REMOVE_FAILED: {}: {error}",
                    target.display(),
                )
            })?;
        }
    }
    Ok(())
}

fn rollback_available(profile_dir: &Path) -> bool {
    backup_path(profile_dir)
        .join(BACKUP_MANIFEST_FILE)
        .is_file()
}

fn error_path(profile_dir: &Path) -> PathBuf {
    suite_state_dir(profile_dir).join(ERROR_FILE)
}

fn read_last_error(profile_dir: &Path) -> Option<String> {
    std::fs::read_to_string(error_path(profile_dir))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn record_last_error(profile_dir: &Path, error: &str) {
    let state = suite_state_dir(profile_dir);
    if std::fs::create_dir_all(&state).is_ok() {
        let _ = std::fs::write(state.join(ERROR_FILE), error);
    }
}

fn clear_last_error(profile_dir: &Path) {
    let _ = std::fs::remove_file(error_path(profile_dir));
}

fn now_timestamp() -> String {
    let now = time::OffsetDateTime::now_utc();
    let date = now.date();
    let time = now.time();
    format!(
        "{:04}-{:02}-{:02}T{:02}-{:02}-{:02}Z",
        date.year(),
        date.month() as u8,
        date.day(),
        time.hour(),
        time.minute(),
        time.second(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::plugin::{BundledArtifactInfo, BundledPluginInfo};
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use sha2::{Digest, Sha256};
    use std::collections::HashMap;
    use std::fs;
    use tar::{Builder, Header};

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hanamesh-suite-test-{}-{label}",
            std::process::id(),
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_package_tgz(dir: &Path, artifact: &str, package: &str, version: &str) -> String {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(artifact);
        let file = fs::File::create(&path).unwrap();
        let encoder = GzEncoder::new(file, Compression::default());
        let mut builder = Builder::new(encoder);
        let json = serde_json::json!({
            "name": package,
            "version": version
        })
        .to_string();
        let mut header = Header::new_gnu();
        header.set_size(json.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, "package/package.json", json.as_bytes())
            .unwrap();
        builder.finish().unwrap();
        drop(builder.into_inner().unwrap());

        let bytes = fs::read(&path).unwrap();
        format!("{:x}", Sha256::digest(&bytes))
    }

    fn combo_b_bundle(resources: &Path) -> BundledPluginInfo {
        let artifacts = resources.join("first-party-plugins");
        let core_sha = write_package_tgz(
            &artifacts,
            "hanamesh-core-0.2.0-rc.46.tgz",
            "hanamesh-core",
            "0.2.0-rc.46",
        );
        let usage_sha = write_package_tgz(
            &artifacts,
            "hanamesh-usage-0.2.0-rc.10.tgz",
            "hanamesh-usage",
            "0.2.0-rc.10",
        );
        let app_host_sha = write_package_tgz(
            &artifacts,
            "hanamesh-dsh-app-host-0.1.0-rc.41.tgz",
            "@hanamesh/dsh-app-host",
            "0.1.0-rc.41",
        );
        BundledPluginInfo {
            package: "hanamesh-core".to_string(),
            artifact: "hanamesh-core-0.2.0-rc.46.tgz".to_string(),
            sha256: core_sha,
            overrides: HashMap::from([
                (
                    "hanamesh-usage".to_string(),
                    BundledArtifactInfo {
                        artifact: "hanamesh-usage-0.2.0-rc.10.tgz".to_string(),
                        sha256: usage_sha,
                    },
                ),
                (
                    "@hanamesh/dsh-app-host".to_string(),
                    BundledArtifactInfo {
                        artifact: "hanamesh-dsh-app-host-0.1.0-rc.41.tgz".to_string(),
                        sha256: app_host_sha,
                    },
                ),
            ]),
            support_dependencies: HashMap::new(),
        }
    }

    #[test]
    fn target_components_from_bundle_reads_package_versions() {
        let dir = temp_dir("targets");
        let bundle = combo_b_bundle(&dir);

        let targets = target_components_from_bundle(&dir, &bundle).unwrap();

        assert_eq!(
            targets
                .iter()
                .map(|component| (component.package.as_str(), component.version.as_str()))
                .collect::<Vec<_>>(),
            vec![
                ("hanamesh-core", "0.2.0-rc.46"),
                ("hanamesh-usage", "0.2.0-rc.10"),
                ("@hanamesh/dsh-app-host", "0.1.0-rc.41"),
            ],
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn status_detects_combo_a_to_b_upgrade() {
        let dir = temp_dir("status");
        let bundle = combo_b_bundle(&dir);
        let targets = target_components_from_bundle(&dir, &bundle).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(profile.join("node_modules/hanamesh-core")).unwrap();
        fs::create_dir_all(profile.join("node_modules/hanamesh-usage")).unwrap();
        fs::create_dir_all(profile.join("node_modules/@hanamesh/dsh-app-host")).unwrap();
        fs::write(
            profile.join("package.json"),
            serde_json::json!({
                "dependencies": {
                    "hanamesh-core": "file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.38.tgz",
                    "hanamesh-usage": "file:./.hanamesh-bundles/hanamesh-usage-0.2.0-rc.9.tgz",
                    "@hanamesh/dsh-app-host": "file:./.hanamesh-bundles/hanamesh-dsh-app-host-0.1.0-rc.36.tgz"
                },
                "dsh": { "profile": { "bundles": ["hanamesh-core"] } }
            })
            .to_string(),
        )
        .unwrap();
        for (package, version) in [
            ("hanamesh-core", "0.2.0-rc.38"),
            ("hanamesh-usage", "0.2.0-rc.9"),
            ("@hanamesh/dsh-app-host", "0.1.0-rc.36"),
        ] {
            fs::write(
                profile
                    .join("node_modules")
                    .join(package)
                    .join("package.json"),
                serde_json::json!({ "name": package, "version": version }).to_string(),
            )
            .unwrap();
        }

        let status = suite_status_for_profile("web", &profile, &targets, None, false);

        assert!(status.upgrade_available);
        assert_eq!(status.components.len(), 3);
        assert!(status
            .components
            .iter()
            .all(|component| component.installed));
        assert!(status
            .components
            .iter()
            .all(|component| !component.up_to_date));
        assert_eq!(
            status
                .components
                .iter()
                .map(|component| component.current_version.as_deref().unwrap())
                .collect::<Vec<_>>(),
            vec!["0.2.0-rc.38", "0.2.0-rc.9", "0.1.0-rc.36"],
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn status_does_not_count_unreferenced_node_modules_as_installed() {
        let dir = temp_dir("unreferenced");
        let bundle = combo_b_bundle(&dir);
        let targets = target_components_from_bundle(&dir, &bundle).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(profile.join("node_modules/hanamesh-usage")).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{}}"#).unwrap();
        fs::write(
            profile.join("node_modules/hanamesh-usage/package.json"),
            r#"{"name":"hanamesh-usage","version":"0.2.0-rc.10"}"#,
        )
        .unwrap();

        let status = suite_status_for_profile("safe", &profile, &targets, None, false);
        let usage = status
            .components
            .iter()
            .find(|item| item.package == USAGE_PACKAGE)
            .unwrap();
        assert!(!usage.installed);
        assert!(!usage.up_to_date);
        assert_eq!(usage.current_version, None);
        assert!(!status.baseline_available);
        let ordinary = suite_status_for_profile("web", &profile, &targets, None, false);
        assert!(ordinary.baseline_available);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_baseline_failure_still_routes_retry_to_baseline() {
        let dir = temp_dir("partial-baseline-retry");
        let targets = target_components_from_bundle(&dir, &combo_b_bundle(&dir)).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{},"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-base","@deepseek-ai/dsh-web-app"]}}}"#).unwrap();
        create_suite_backup(&profile).unwrap();
        fs::write(
            profile.join("pnpm-workspace.yaml"),
            r#"overrides:
  hanamesh-usage: file:./.hanamesh-bundles/hanamesh-usage-0.2.0-rc.9.tgz
  '@hanamesh/dsh-app-host': file:./.hanamesh-bundles/hanamesh-dsh-app-host-0.1.0-rc.36.tgz
"#,
        )
        .unwrap();
        record_last_error(
            &profile,
            "PREINSTALL_FAILED: simulated dsh plugin add failure",
        );

        let status = suite_status_for_profile(
            "web",
            &profile,
            &targets,
            read_last_error(&profile),
            rollback_available(&profile),
        );
        assert!(status.retry_available);
        assert!(status.baseline_available);
        assert!(status
            .components
            .iter()
            .all(|component| !component.installed));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn baseline_retry_preserves_original_backup_and_rollback_restores_manifests() {
        let dir = temp_dir("baseline-rollback");
        let targets = target_components_from_bundle(&dir, &combo_b_bundle(&dir)).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(profile.join("node_modules/hanamesh-core")).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{},"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-base","@deepseek-ai/dsh-web-app"]}}}"#).unwrap();
        create_suite_backup(&profile).unwrap();
        let original = fs::read(backup_path(&profile).join("package.json")).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{"hanamesh-core":"file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.38.tgz"},"dsh":{"profile":{"bundles":["@deepseek-ai/dsh-base","@deepseek-ai/dsh-web-app","hanamesh-core"]}}}"#).unwrap();
        fs::write(
            profile.join("pnpm-workspace.yaml"),
            r#"overrides:
  hanamesh-usage: file:./.hanamesh-bundles/hanamesh-usage-0.2.0-rc.9.tgz
"#,
        )
        .unwrap();
        fs::write(
            profile.join("node_modules/hanamesh-core/package.json"),
            r#"{"name":"hanamesh-core","version":"0.2.0-rc.38"}"#,
        )
        .unwrap();
        record_last_error(&profile, "PREINSTALL_FAILED: partial baseline install");

        let status = suite_status_for_profile(
            "web",
            &profile,
            &targets,
            read_last_error(&profile),
            rollback_available(&profile),
        );
        assert!(status.baseline_available);
        assert!(status.components[0].installed);
        assert!(!status.components[1].installed);
        prepare_baseline_backup(
            &profile,
            &targets,
            status.last_error.as_deref(),
            status.rollback_available,
        )
        .unwrap();
        assert_eq!(
            fs::read(backup_path(&profile).join("package.json")).unwrap(),
            original
        );

        restore_suite_backup(&profile).unwrap();
        clear_last_error(&profile);
        assert_eq!(fs::read(profile.join("package.json")).unwrap(), original);
        assert!(!profile.join("pnpm-workspace.yaml").exists());
        let rolled_back = suite_status_for_profile(
            "web",
            &profile,
            &targets,
            None,
            rollback_available(&profile),
        );
        assert!(rolled_back.baseline_available);
        assert!(rolled_back
            .components
            .iter()
            .all(|component| !component.installed));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_upgrade_backup_does_not_route_retry_to_baseline() {
        let dir = temp_dir("upgrade-retry-route");
        let targets = target_components_from_bundle(&dir, &combo_b_bundle(&dir)).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{"hanamesh-core":"file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.38.tgz"},"dsh":{"profile":{"bundles":["hanamesh-core"]}}}"#).unwrap();
        create_suite_backup(&profile).unwrap();
        fs::write(
            profile.join("package.json"),
            r#"{"dependencies":{},"dsh":{"profile":{"bundles":[]}}}"#,
        )
        .unwrap();
        record_last_error(&profile, "PREINSTALL_FAILED: partial upgrade");

        let status = suite_status_for_profile(
            "web",
            &profile,
            &targets,
            read_last_error(&profile),
            rollback_available(&profile),
        );
        assert!(!status.baseline_available);
        assert!(authorize_upgrade_attempt(&status, &profile, &targets)
            .unwrap_err()
            .starts_with("HANAMESH_SUITE_NOT_INSTALLED:"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn partial_upgrade_retry_restores_complete_a_without_replacing_rollback_backup() {
        let dir = temp_dir("partial-upgrade-retry");
        let targets = target_components_from_bundle(&dir, &combo_b_bundle(&dir)).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(profile.join("node_modules/hanamesh-core")).unwrap();
        fs::create_dir_all(profile.join("node_modules/hanamesh-usage")).unwrap();
        fs::create_dir_all(profile.join("node_modules/@hanamesh/dsh-app-host")).unwrap();
        let original = r#"{"dependencies":{"hanamesh-core":"file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.38.tgz","hanamesh-usage":"file:./.hanamesh-bundles/hanamesh-usage-0.2.0-rc.9.tgz","@hanamesh/dsh-app-host":"file:./.hanamesh-bundles/hanamesh-dsh-app-host-0.1.0-rc.36.tgz"},"dsh":{"profile":{"bundles":["hanamesh-core"]}}}"#;
        let original_workspace = r#"overrides:
  hanamesh-usage: file:./.hanamesh-bundles/hanamesh-usage-0.2.0-rc.9.tgz
  '@hanamesh/dsh-app-host': file:./.hanamesh-bundles/hanamesh-dsh-app-host-0.1.0-rc.36.tgz
"#;
        fs::write(profile.join("package.json"), original).unwrap();
        fs::write(profile.join("pnpm-workspace.yaml"), original_workspace).unwrap();
        for (package, version) in [
            (ROOT_PACKAGE, "0.2.0-rc.38"),
            (USAGE_PACKAGE, "0.2.0-rc.9"),
            (APP_HOST_PACKAGE, "0.1.0-rc.36"),
        ] {
            fs::write(
                profile
                    .join("node_modules")
                    .join(package)
                    .join("package.json"),
                format!(r#"{{"name":"{package}","version":"{version}"}}"#),
            )
            .unwrap();
        }
        let before = suite_status_for_profile("web", &profile, &targets, None, false);
        assert!(before
            .components
            .iter()
            .all(|component| component.installed));
        create_suite_backup(&profile).unwrap();
        fs::write(
            profile.join("package.json"),
            r#"{"dependencies":{},"dsh":{"profile":{"bundles":[]}}}"#,
        )
        .unwrap();
        fs::write(profile.join("pnpm-workspace.yaml"), "overrides: {}\n").unwrap();
        record_last_error(&profile, "PREINSTALL_FAILED: partial B upgrade");

        let failed = suite_status_for_profile(
            "web",
            &profile,
            &targets,
            read_last_error(&profile),
            rollback_available(&profile),
        );
        assert!(!failed.baseline_available);
        assert!(failed.retry_available);
        assert!(failed
            .components
            .iter()
            .all(|component| !component.installed));
        let retrying = authorize_upgrade_attempt(&failed, &profile, &targets).unwrap();
        assert!(retrying);
        prepare_upgrade_backup(&profile, retrying).unwrap();
        assert_eq!(
            fs::read_to_string(profile.join("package.json")).unwrap(),
            original
        );
        assert_eq!(
            fs::read_to_string(profile.join("pnpm-workspace.yaml")).unwrap(),
            original_workspace
        );
        assert_eq!(
            fs::read_to_string(backup_path(&profile).join("package.json")).unwrap(),
            original
        );

        fs::write(
            profile.join("package.json"),
            r#"{"dependencies":{"hanamesh-core":"file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.46.tgz"},"dsh":{"profile":{"bundles":["hanamesh-core"]}}}"#,
        )
        .unwrap();
        restore_suite_backup(&profile).unwrap();
        assert_eq!(
            fs::read_to_string(profile.join("package.json")).unwrap(),
            original
        );
        assert_eq!(
            fs::read_to_string(profile.join("pnpm-workspace.yaml")).unwrap(),
            original_workspace
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn safe_and_empty_profiles_cannot_directly_upgrade() {
        let dir = temp_dir("upgrade-guard");
        let targets = target_components_from_bundle(&dir, &combo_b_bundle(&dir)).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(&profile).unwrap();
        fs::write(profile.join("package.json"), r#"{"dependencies":{}}"#).unwrap();
        let empty = suite_status_for_profile("web", &profile, &targets, None, false);
        assert!(authorize_upgrade_attempt(&empty, &profile, &targets)
            .unwrap_err()
            .starts_with("HANAMESH_SUITE_NOT_INSTALLED:"));
        let safe = suite_status_for_profile("safe", &profile, &targets, None, false);
        assert!(authorize_upgrade_attempt(&safe, &profile, &targets)
            .unwrap_err()
            .starts_with("SAFE_PROFILE_PLUGIN_INSTALL_BLOCKED:"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn safe_profile_cannot_install_or_upgrade_suite() {
        assert!(ensure_ordinary_profile("safe")
            .unwrap_err()
            .starts_with("SAFE_PROFILE_PLUGIN_INSTALL_BLOCKED:"));
        assert!(ensure_ordinary_profile("web").is_ok());
    }

    #[test]
    fn status_rejects_wrong_package_identity_in_node_modules() {
        let dir = temp_dir("wrong-package");
        let bundle = combo_b_bundle(&dir);
        let targets = target_components_from_bundle(&dir, &bundle).unwrap();
        let profile = dir.join("profile");
        fs::create_dir_all(profile.join("node_modules/hanamesh-core")).unwrap();
        fs::write(profile.join("package.json"),
            r#"{"dependencies":{"hanamesh-core":"file:./core.tgz"},"dsh":{"profile":{"bundles":["hanamesh-core"]}}}"#).unwrap();
        fs::write(
            profile.join("node_modules/hanamesh-core/package.json"),
            r#"{"name":"wrong-package","version":"0.2.0-rc.46"}"#,
        )
        .unwrap();

        let status = suite_status_for_profile("web", &profile, &targets, None, false);
        assert!(!status.components[0].installed);
        assert_eq!(status.components[0].current_version, None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn baseline_bundle_uses_frozen_packaged_a_artifacts() {
        let dir = temp_dir("baseline");
        let baseline = baseline_bundle(&combo_b_bundle(&dir));
        let artifacts = dir.join(FIRST_PARTY_DIR);
        fs::create_dir_all(&artifacts).unwrap();
        for (name, package, version) in [
            ("hanamesh-core-0.2.0-rc.38.tgz", ROOT_PACKAGE, "0.2.0-rc.38"),
            ("hanamesh-usage-0.2.0-rc.9.tgz", USAGE_PACKAGE, "0.2.0-rc.9"),
            (
                "hanamesh-dsh-app-host-0.1.0-rc.36.tgz",
                APP_HOST_PACKAGE,
                "0.1.0-rc.36",
            ),
        ] {
            write_package_tgz(&artifacts, name, package, version);
        }
        let targets = target_components_from_bundle(&dir, &baseline).unwrap();
        assert_eq!(
            targets
                .iter()
                .map(|target| target.version.as_str())
                .collect::<Vec<_>>(),
            vec!["0.2.0-rc.38", "0.2.0-rc.9", "0.1.0-rc.36"]
        );
        assert!(targets.iter().all(|target| target.sha256.len() == 64));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn packaged_baseline_matches_frozen_sha256() {
        let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources");
        let dir = temp_dir("baseline-sha-seed");
        let bundle = baseline_bundle(&combo_b_bundle(&dir));
        let targets = target_components_from_bundle(&resources, &bundle).unwrap();
        validate_target_artifacts(&resources, &targets).unwrap();
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn digest_failure_is_user_recoverable() {
        let dir = temp_dir("bad-sha");
        let mut bundle = combo_b_bundle(&dir);
        bundle.sha256 = "0".repeat(64);
        let targets = target_components_from_bundle(&dir, &bundle).unwrap();

        let error = validate_target_artifacts(&dir, &targets).unwrap_err();
        let status =
            suite_status_for_profile("web", &dir.join("profile"), &targets, Some(error), true);

        assert!(status
            .last_error
            .as_deref()
            .unwrap()
            .starts_with("BUNDLED_PLUGIN_INTEGRITY_FAILED"));
        assert!(status.retry_available);
        assert!(status.rollback_available);
        let _ = fs::remove_dir_all(dir);
    }
}
