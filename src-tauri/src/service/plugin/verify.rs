//! 预装插件完整性自检与离线修复（verify）。
//!
//! 动机（issue #90）：首次引导「安装全部推荐插件」后，若安装只把插件写入了
//! profile 清单（`package.json` 的 `dependencies` + `dsh.profile.bundles`）而
//! `node_modules` 中的插件产物缺失/损坏（安装中断、磁盘异常、半失败状态等），
//! dsh 服务启动时 loader 会对每个缺失插件抛 `ERR_MODULE_NOT_FOUND`（日志特征
//! `Cannot find package 'X' imported from .../cordis-plugin-loader/lib/index.js`），
//! 整个插件树加载失败、服务无法启动；更糟的是 pnpm 在损坏的 node_modules 上
//! 同样无法卸载/升级，用户被卡死在「启动失败 + 卸载失败」的组合里。
//!
//! 本模块在服务启动前核对「清单引用的预装插件是否真实存在于 profile 的
//! `node_modules`」，缺失时以现有 manifest + lockfile 为准在 profile 目录执行
//! `pnpm install` 重建依赖图（不解析新版本、不写清单，纯修复节点_modules 与
//! 锁文件一致）；修复后仍缺失再给对应插件记录错误标记（前端插件面板显示异常，
//! 配合 [`super::install::remove`] 的离线卸载兜底即可移除问题插件）。
//!
//! 全程最佳努力：任何失败只记日志/错误标记，不阻断启动——最终启动失败场景仍
//! 由前端 recovery 对话框（`recovery.rs`）兜底定位与卸载。

use flate2::read::GzDecoder;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

use crate::config;
use crate::service::cli;

use super::errors;
use super::install::{build_plugin_envs, harness_prefer_bundled_pnpm};
use super::installed::{installed_name, profile_dir, ProfilePackageJson};
use super::preset::{load_presets, PreinstallPluginInfo};

const FIRST_PARTY_RECOVERY_ARTIFACT_DIR: &str = "first-party-plugins";

struct OfflineRecoveryArtifact {
    package: &'static str,
    version: &'static str,
    artifact: &'static str,
    sha256: &'static str,
}

const TRUSTED_OFFLINE_RECOVERY_ARTIFACTS: &[OfflineRecoveryArtifact] = &[OfflineRecoveryArtifact {
    package: "@hanamesh/app-vibe-trading",
    version: "0.1.0-rc.34",
    artifact: "hanamesh-app-vibe-trading-0.1.0-rc.34.tgz",
    sha256: "bc5d3a22f19e73298d28784f218350072aa212c79f3ddaa1c98e864ecca0df60",
}];

/// 判定清单引用的预装插件是否缺失产物（纯函数，便于单测）。
///
/// 命中条件：插件被 profile 清单引用（`dependencies` 键或 `dsh.profile.bundles`
/// 列表，按实际 npm 包名 `installed_name`），但其包目录在 `node_modules` 下
/// 缺少 `package.json`（目录不存在、被删、或只是残壳都不算就绪）。
fn missing_plugin_ids(
    presets: &[PreinstallPluginInfo],
    dependencies: &HashMap<String, String>,
    bundles: &[String],
    node_modules: &Path,
) -> Vec<String> {
    presets
        .iter()
        .filter(|preset| {
            let name = installed_name(preset);
            let referenced =
                dependencies.contains_key(name) || bundles.iter().any(|bundle| bundle == name);
            if !referenced {
                return false;
            }
            !node_modules.join(name).join("package.json").is_file()
        })
        .map(|preset| preset.id.clone())
        .collect()
}

/// 给指定的缺失插件记录错误标记（前端插件面板显示异常并可卸载兜底）。
fn record_missing(app_handle: &AppHandle, ids: &[String], detail: &str) {
    for id in ids {
        if let Err(e) = errors::record(app_handle, id, "install", detail) {
            log::warn!("failed to record plugin integrity error for {id}: {e}");
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PresetRepairPlan {
    PnpmInstall,
    SkipOffline,
}

fn preset_repair_plan(o4_offline: bool) -> PresetRepairPlan {
    if o4_offline {
        PresetRepairPlan::SkipOffline
    } else {
        PresetRepairPlan::PnpmInstall
    }
}

fn current_preset_repair_plan() -> PresetRepairPlan {
    preset_repair_plan(std::env::var("O4_OFFLINE").as_deref() == Ok("1"))
}

/// 启动前调用：核对并修复预装插件完整性。最佳努力：失败只返回 Err（调用方告警）。
pub(crate) async fn ensure_preset_plugins(app_handle: &AppHandle) -> Result<(), String> {
    let profile = profile_dir(app_handle);
    let repair_plan = current_preset_repair_plan();
    if repair_plan == PresetRepairPlan::SkipOffline {
        let recovery_artifact_roots = offline_recovery_artifact_roots(app_handle);
        match reconcile_offline_profile_bundles(&profile, &recovery_artifact_roots) {
            Ok(repair) => {
                if !repair.materialized.is_empty() {
                    log::warn!(
                        "OFFLINE_PROFILE_BUNDLE_MATERIALIZED: restored local bundle artifacts before launch: {:?}",
                        repair.materialized
                    );
                }
                if !repair.removed.is_empty() {
                    log::warn!(
                        "OFFLINE_PROFILE_BUNDLE_SKIPPED: O4_OFFLINE=1; removed unresolved profile bundles from startup list without deleting dependencies or data: {:?}",
                        repair.removed
                    );
                }
            }
            Err(error) => log::warn!("OFFLINE_PROFILE_BUNDLE_REPAIR_FAILED: {error}"),
        }
    }

    let presets = load_presets(app_handle);
    if presets.is_empty() {
        return Ok(());
    }

    // 读取清单（dependencies + bundles）；档案未初始化（无 package.json /
    // 不可解析）视为尚未安装任何插件，无需修复。
    let (dependencies, bundles) = match std::fs::read_to_string(profile.join("package.json")) {
        Ok(raw) => match serde_json::from_str::<ProfilePackageJson>(&raw) {
            Ok(manifest) => (
                manifest.dependencies,
                manifest
                    .dsh
                    .and_then(|d| d.profile)
                    .map(|p| p.bundles)
                    .unwrap_or_default(),
            ),
            Err(_) => return Ok(()),
        },
        Err(_) => return Ok(()),
    };

    let node_modules = profile.join("node_modules");
    let missing = missing_plugin_ids(&presets, &dependencies, &bundles, &node_modules);
    if missing.is_empty() {
        return Ok(());
    }
    log::warn!(
        "PRESET_PLUGIN_INTEGRITY: {} preset plugin(s) referenced by profile but missing from node_modules: {missing:?}",
        missing.len()
    );

    if repair_plan == PresetRepairPlan::SkipOffline {
        let detail = format!(
            "PRESET_PLUGIN_REPAIR_SKIPPED_OFFLINE: O4_OFFLINE=1; missing preset plugin artifacts were recorded and startup will continue without pnpm repair: {missing:?}"
        );
        log::warn!("{detail}");
        record_missing(app_handle, &missing, &detail);
        return Ok(());
    }

    // 修复：在 profile 目录以现有 manifest + lockfile 为准执行 `pnpm install`，
    // 重建 node_modules 依赖图（不解析新版本）。修复失败不阻断启动，给缺失插件
    // 记录错误标记，让前端插件面板暴露问题、用户可走卸载兜底恢复。
    if let Err(e) = repair_with_pnpm_install(app_handle, &profile).await {
        log::warn!("PRESET_PLUGIN_REPAIR_FAILED: {e}");
        record_missing(app_handle, &missing, &e);
        return Ok(());
    }

    // 复检：dependencies/bundles 未变（pnpm install 不写清单），只需重新探测产物。
    let still_missing = missing_plugin_ids(&presets, &dependencies, &bundles, &node_modules);
    if still_missing.is_empty() {
        log::info!("preset plugin integrity repaired via pnpm install: {missing:?}");
        return Ok(());
    }
    let detail = format!(
        "PRESET_PLUGIN_STILL_MISSING: 修复后仍缺失以下插件产物: {still_missing:?}。可尝试卸载后重新安装。"
    );
    log::warn!("{detail}");
    record_missing(app_handle, &still_missing, &detail);
    Ok(())
}

#[derive(Default, Debug, Eq, PartialEq)]
struct OfflineProfileBundleRepair {
    materialized: Vec<String>,
    removed: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
struct LocalPackageJson {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default, deserialize_with = "deserialize_dependency_map")]
    dependencies: HashMap<String, String>,
}

fn deserialize_dependency_map<'de, D>(deserializer: D) -> Result<HashMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<HashMap<String, String>>::deserialize(deserializer)?.unwrap_or_default())
}

/// `O4_OFFLINE=1` 启动旧 profile 时，不能向 registry/pnpm 请求缺失包。
///
/// 对 `dsh.profile.bundles` 中的缺失包：
/// - 若 profile 自带本地 `file:*.tgz`，直接从本机冻结字节解包到 `node_modules`；
/// - 若只有 registry semver / 仅剩 pnpm index 元数据，则只从 loader 启动列表移除，
///   保留 `dependencies` 与所有数据目录，让 UI/恢复入口继续可见。
fn reconcile_offline_profile_bundles(
    profile: &Path,
    recovery_artifact_roots: &[PathBuf],
) -> Result<OfflineProfileBundleRepair, String> {
    let manifest_path = profile.join("package.json");
    let content = match std::fs::read_to_string(&manifest_path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(OfflineProfileBundleRepair::default())
        }
        Err(error) => {
            return Err(format!(
                "OFFLINE_PROFILE_BUNDLE_MANIFEST_READ_FAILED: {}: {error}",
                manifest_path.display()
            ))
        }
    };
    let mut manifest: serde_json::Value = serde_json::from_str(&content)
        .map_err(|error| format!("OFFLINE_PROFILE_BUNDLE_MANIFEST_PARSE_FAILED: {error}"))?;
    let dependencies = manifest_dependencies(&manifest);
    let bundle_names = manifest_bundle_names(&manifest);
    if bundle_names.is_empty() {
        return Ok(OfflineProfileBundleRepair::default());
    }

    let mut visited = HashSet::new();
    let mut keep = Vec::with_capacity(bundle_names.len());
    let mut repair = OfflineProfileBundleRepair::default();
    for (name, spec) in &dependencies {
        if !is_package_name(name) || core_profile_bundle(name) {
            continue;
        }
        if let Some(archive) =
            offline_artifact_source_for_dependency(profile, name, spec, recovery_artifact_roots)?
        {
            if let Err(error) = materialize_tgz_package_closure(
                profile,
                &archive,
                name,
                &mut repair.materialized,
                &mut visited,
                recovery_artifact_roots,
            ) {
                log::warn!("OFFLINE_PROFILE_BUNDLE_MATERIALIZE_FAILED: {name}: {error}");
            }
        }
    }

    for name in bundle_names {
        if core_profile_bundle(&name) {
            keep.push(name);
            continue;
        }
        if !is_package_name(&name) {
            repair.removed.push(name);
            continue;
        }
        if package_entry_ready(profile, &name) {
            keep.push(name);
            continue;
        }
        if let Some(archive) = dependencies.get(&name).and_then(|spec| {
            offline_artifact_source_for_dependency(profile, &name, spec, recovery_artifact_roots)
                .inspect_err(|error| {
                    log::warn!("OFFLINE_PROFILE_BUNDLE_RECOVERY_FAILED: {name}: {error}");
                })
                .ok()
                .flatten()
        }) {
            match materialize_tgz_package_closure(
                profile,
                &archive,
                &name,
                &mut repair.materialized,
                &mut visited,
                recovery_artifact_roots,
            ) {
                Ok(()) => {
                    keep.push(name);
                    continue;
                }
                Err(error) => {
                    log::warn!("OFFLINE_PROFILE_BUNDLE_MATERIALIZE_FAILED: {name}: {error}");
                }
            }
        }
        repair.removed.push(name);
    }

    if !repair.removed.is_empty() {
        let bundles = manifest
            .pointer_mut("/dsh/profile/bundles")
            .and_then(serde_json::Value::as_array_mut)
            .ok_or_else(|| {
                "OFFLINE_PROFILE_BUNDLE_MANIFEST_INVALID: dsh.profile.bundles is not an array"
                    .to_string()
            })?;
        *bundles = keep.into_iter().map(serde_json::Value::String).collect();
        write_profile_manifest_atomically(&manifest_path, &manifest)?;
    }

    repair.materialized.sort();
    repair.removed.sort();
    Ok(repair)
}

fn manifest_dependencies(manifest: &serde_json::Value) -> HashMap<String, String> {
    manifest
        .get("dependencies")
        .and_then(serde_json::Value::as_object)
        .map(|dependencies| {
            dependencies
                .iter()
                .filter_map(|(name, spec)| spec.as_str().map(|spec| (name.clone(), spec.into())))
                .collect()
        })
        .unwrap_or_default()
}

fn manifest_bundle_names(manifest: &serde_json::Value) -> Vec<String> {
    manifest
        .pointer("/dsh/profile/bundles")
        .and_then(serde_json::Value::as_array)
        .map(|bundles| {
            bundles
                .iter()
                .filter_map(|bundle| bundle.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn core_profile_bundle(name: &str) -> bool {
    name.starts_with("@deepseek-ai/")
}

fn package_entry_ready(profile: &Path, package: &str) -> bool {
    profile
        .join("node_modules")
        .join(package)
        .join("package.json")
        .is_file()
}

fn is_package_name(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.contains(':') || s.chars().any(|c| c.is_whitespace()) {
        return false;
    }

    let (scope, name) = if let Some((scope, name)) = s.split_once('/') {
        if !s.starts_with('@') || name.is_empty() || name.contains('/') {
            return false;
        }
        (Some(scope), name)
    } else {
        if s.starts_with('@') {
            return false;
        }
        (None, s)
    };

    fn valid_component(component: &str, is_scope: bool) -> bool {
        let component = if is_scope {
            component.strip_prefix('@').unwrap_or(component)
        } else {
            component
        };
        !component.is_empty()
            && component != "."
            && component != ".."
            && !component.starts_with('.')
            && !component.ends_with('.')
            && !component.starts_with("..")
            && !component.ends_with("..")
            && component
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    }

    if scope.is_some_and(|scope| !valid_component(scope, true)) {
        return false;
    }
    valid_component(name, false)
}

fn local_tgz_source_for_spec(spec: &str, profile: &Path) -> Option<PathBuf> {
    let raw = spec.strip_prefix("file:")?;
    if !raw
        .trim_end_matches(['/', '\\'])
        .to_ascii_lowercase()
        .ends_with(".tgz")
    {
        return None;
    }
    if let Some(local) = profile_local_bundle(raw, profile).filter(|path| path.is_file()) {
        return Some(local);
    }
    let candidate = local_file_spec_path(raw, profile);
    candidate.is_file().then_some(candidate)
}

fn profile_local_bundle(raw: &str, profile: &Path) -> Option<PathBuf> {
    let normalized = raw.replace('\\', "/");
    if !normalized.contains(".hanamesh-bundles/") {
        return None;
    }
    let file_name = spec_file_name(raw)?;
    Some(profile.join(".hanamesh-bundles").join(file_name))
}

fn spec_file_name(raw: &str) -> Option<&str> {
    raw.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
}

fn local_file_spec_path(raw: &str, profile: &Path) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        profile.join(path)
    }
}

fn offline_recovery_artifact_roots(app_handle: &AppHandle) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(root) = app_handle.path().resource_dir() {
        push_unique_recovery_artifact_root(
            &mut roots,
            root.join("resources")
                .join(FIRST_PARTY_RECOVERY_ARTIFACT_DIR),
        );
        push_unique_recovery_artifact_root(
            &mut roots,
            root.join(FIRST_PARTY_RECOVERY_ARTIFACT_DIR),
        );
    }
    push_unique_recovery_artifact_root(
        &mut roots,
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join(FIRST_PARTY_RECOVERY_ARTIFACT_DIR),
    );
    roots
}

fn push_unique_recovery_artifact_root(roots: &mut Vec<PathBuf>, root: PathBuf) {
    if !roots.iter().any(|existing| existing == &root) {
        roots.push(root);
    }
}

fn offline_artifact_source_for_dependency(
    profile: &Path,
    package: &str,
    spec: &str,
    recovery_artifact_roots: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    if let Some(local) = local_tgz_source_for_spec(spec, profile) {
        return Ok(Some(local));
    }
    if let Some(recovery) =
        trusted_recovery_artifact_for_package(package, spec, recovery_artifact_roots)?
    {
        return Ok(Some(recovery));
    }
    Ok(find_profile_bundle_for_package(profile, package, spec))
}

fn trusted_recovery_artifact_for_package(
    package: &str,
    version: &str,
    recovery_artifact_roots: &[PathBuf],
) -> Result<Option<PathBuf>, String> {
    if !is_exact_registry_version(version) {
        return Ok(None);
    }
    let Some(expected) = TRUSTED_OFFLINE_RECOVERY_ARTIFACTS
        .iter()
        .find(|artifact| artifact.package == package && artifact.version == version)
    else {
        return Ok(None);
    };
    for root in recovery_artifact_roots {
        let candidate = root.join(expected.artifact);
        if !candidate.is_file() {
            continue;
        }
        verify_recovery_artifact_digest(&candidate, expected.sha256)?;
        let manifest = read_tgz_package_manifest(&candidate)?;
        if manifest.name != package || manifest.version != version {
            return Err(format!(
                "OFFLINE_PROFILE_BUNDLE_RECOVERY_PACKAGE_MISMATCH: {} expected {}@{} but got {}@{}",
                candidate.display(),
                package,
                version,
                manifest.name,
                manifest.version
            ));
        }
        return Ok(Some(candidate));
    }
    Ok(None)
}

fn verify_recovery_artifact_digest(path: &Path, expected: &str) -> Result<(), String> {
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "OFFLINE_PROFILE_BUNDLE_RECOVERY_DIGEST_INVALID: {} has invalid expected sha256",
            path.display()
        ));
    }
    let mut file = std::fs::File::open(path).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_RECOVERY_OPEN_FAILED: {}: {error}",
            path.display()
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_RECOVERY_READ_FAILED: {}: {error}",
                path.display()
            )
        })?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "OFFLINE_PROFILE_BUNDLE_RECOVERY_INTEGRITY_FAILED: {} expected {} but got {}",
            path.display(),
            expected.to_ascii_lowercase(),
            actual
        ))
    }
}

fn materialize_tgz_package_closure(
    profile: &Path,
    archive: &Path,
    package: &str,
    materialized: &mut Vec<String>,
    visited: &mut HashSet<String>,
    recovery_artifact_roots: &[PathBuf],
) -> Result<(), String> {
    if !visited.insert(package.to_string()) {
        return Ok(());
    }
    let entry = profile.join("node_modules").join(package);
    let manifest = if package_entry_ready(profile, package) {
        read_package_manifest_from_dir(&entry)?
    } else {
        let manifest = materialize_tgz_package(archive, &entry, package)?;
        materialized.push(package.to_string());
        manifest
    };

    for (dependency, spec) in manifest.dependencies {
        if !is_package_name(&dependency)
            || core_profile_bundle(&dependency)
            || package_entry_ready(profile, &dependency)
        {
            continue;
        }
        let Some(dependency_archive) = offline_artifact_source_for_dependency(
            profile,
            &dependency,
            &spec,
            recovery_artifact_roots,
        )?
        else {
            continue;
        };
        materialize_tgz_package_closure(
            profile,
            &dependency_archive,
            &dependency,
            materialized,
            visited,
            recovery_artifact_roots,
        )?;
    }
    Ok(())
}

fn materialize_tgz_package(
    archive: &Path,
    entry: &Path,
    expected_name: &str,
) -> Result<LocalPackageJson, String> {
    let parent = entry.parent().ok_or_else(|| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ENTRY_INVALID: {} has no parent",
            entry.display()
        )
    })?;
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ENTRY_CREATE_FAILED: {}: {error}",
            parent.display()
        )
    })?;
    let file_name = entry
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("package");
    let staging = parent.join(format!(".{file_name}.offline-{}", std::process::id()));
    remove_path_no_follow(&staging).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_STAGING_CLEAN_FAILED: {}: {error}",
            staging.display()
        )
    })?;
    let manifest = extract_package_tgz(archive, &staging, expected_name).inspect_err(|_| {
        let _ = remove_path_no_follow(&staging);
    })?;
    remove_path_no_follow(entry).map_err(|error| {
        let _ = remove_path_no_follow(&staging);
        format!(
            "OFFLINE_PROFILE_BUNDLE_ENTRY_REMOVE_FAILED: {}: {error}",
            entry.display()
        )
    })?;
    std::fs::rename(&staging, entry).map_err(|error| {
        let _ = remove_path_no_follow(&staging);
        format!(
            "OFFLINE_PROFILE_BUNDLE_ENTRY_RENAME_FAILED: {} -> {}: {error}",
            staging.display(),
            entry.display()
        )
    })?;
    Ok(manifest)
}

fn extract_package_tgz(
    archive: &Path,
    staging: &Path,
    expected_name: &str,
) -> Result<LocalPackageJson, String> {
    let file = std::fs::File::open(archive).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ARCHIVE_OPEN_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    let decoder = GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar.entries().map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ARCHIVE_READ_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_ARCHIVE_ENTRY_FAILED: {}: {error}",
                archive.display()
            )
        })?;
        let path = entry
            .path()
            .map_err(|error| {
                format!(
                    "OFFLINE_PROFILE_BUNDLE_ARCHIVE_ENTRY_PATH_FAILED: {}: {error}",
                    archive.display()
                )
            })?
            .into_owned();
        let Ok(relative) = path.strip_prefix("package") else {
            continue;
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        validate_archive_relative_path(relative)?;
        let target = staging.join(relative);
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            std::fs::create_dir_all(&target).map_err(|error| {
                format!(
                    "OFFLINE_PROFILE_BUNDLE_ARCHIVE_DIR_FAILED: {}: {error}",
                    target.display()
                )
            })?;
            continue;
        }
        if !entry_type.is_file() {
            return Err(format!(
                "OFFLINE_PROFILE_BUNDLE_ARCHIVE_ENTRY_UNSUPPORTED: {}",
                path.display()
            ));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "OFFLINE_PROFILE_BUNDLE_ARCHIVE_DIR_FAILED: {}: {error}",
                    parent.display()
                )
            })?;
        }
        let mut out = std::fs::File::create(&target).map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_ARCHIVE_FILE_CREATE_FAILED: {}: {error}",
                target.display()
            )
        })?;
        std::io::copy(&mut entry, &mut out).map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_ARCHIVE_FILE_WRITE_FAILED: {}: {error}",
                target.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(mode) = entry.header().mode() {
                let _ = std::fs::set_permissions(
                    &target,
                    std::fs::Permissions::from_mode(mode & 0o777),
                );
            }
        }
    }
    let package_json = staging.join("package.json");
    let content = std::fs::read_to_string(&package_json).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_PACKAGE_MISSING: {}: {error}",
            package_json.display()
        )
    })?;
    let manifest: LocalPackageJson = serde_json::from_str(&content).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_PACKAGE_INVALID: {}: {error}",
            package_json.display()
        )
    })?;
    if manifest.name != expected_name {
        return Err(format!(
            "OFFLINE_PROFILE_BUNDLE_PACKAGE_MISMATCH: expected {expected_name}, got {:?}",
            manifest.name
        ));
    }
    Ok(manifest)
}

fn read_package_manifest_from_dir(entry: &Path) -> Result<LocalPackageJson, String> {
    let path = entry.join("package.json");
    let content = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_PACKAGE_READ_FAILED: {}: {error}",
            path.display()
        )
    })?;
    serde_json::from_str(&content).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_PACKAGE_INVALID: {}: {error}",
            path.display()
        )
    })
}

fn find_profile_bundle_for_package(
    profile: &Path,
    package: &str,
    version: &str,
) -> Option<PathBuf> {
    if !is_exact_registry_version(version) {
        return None;
    }
    let mut candidates: Vec<_> = std::fs::read_dir(profile.join(".hanamesh-bundles"))
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("tgz"))
        })
        .collect();
    candidates.sort();
    candidates.into_iter().find(|candidate| {
        read_tgz_package_manifest(candidate)
            .is_ok_and(|manifest| manifest.name == package && manifest.version == version)
    })
}

fn is_exact_registry_version(version: &str) -> bool {
    let version = version.trim();
    !version.is_empty()
        && !version.contains(':')
        && !version.contains(char::is_whitespace)
        && !version
            .chars()
            .any(|ch| matches!(ch, '^' | '~' | '*' | '>' | '<' | '=' | '|' | ','))
}

fn read_tgz_package_manifest(archive: &Path) -> Result<LocalPackageJson, String> {
    let file = std::fs::File::open(archive).map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ARCHIVE_OPEN_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    let decoder = GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar.entries().map_err(|error| {
        format!(
            "OFFLINE_PROFILE_BUNDLE_ARCHIVE_READ_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_ARCHIVE_ENTRY_FAILED: {}: {error}",
                archive.display()
            )
        })?;
        let path = entry
            .path()
            .map_err(|error| {
                format!(
                    "OFFLINE_PROFILE_BUNDLE_ARCHIVE_ENTRY_PATH_FAILED: {}: {error}",
                    archive.display()
                )
            })?
            .into_owned();
        if path != Path::new("package/package.json") {
            continue;
        }
        let mut content = String::new();
        entry.read_to_string(&mut content).map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_PACKAGE_READ_FAILED: {}: {error}",
                archive.display()
            )
        })?;
        return serde_json::from_str(&content).map_err(|error| {
            format!(
                "OFFLINE_PROFILE_BUNDLE_PACKAGE_INVALID: {}: {error}",
                archive.display()
            )
        });
    }
    Err(format!(
        "OFFLINE_PROFILE_BUNDLE_PACKAGE_MISSING: {}",
        archive.display()
    ))
}

fn validate_archive_relative_path(path: &Path) -> Result<(), String> {
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "OFFLINE_PROFILE_BUNDLE_ARCHIVE_PATH_FORBIDDEN: {}",
            path.display()
        ));
    }
    Ok(())
}

fn remove_path_no_follow(path: &Path) -> std::io::Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return std::fs::remove_file(path);
    }
    if file_type.is_dir() {
        return std::fs::remove_dir_all(path);
    }
    std::fs::remove_file(path)
}

fn write_profile_manifest_atomically(
    path: &Path,
    manifest: &serde_json::Value,
) -> Result<(), String> {
    let rendered = serde_json::to_string_pretty(manifest)
        .map_err(|error| format!("OFFLINE_PROFILE_BUNDLE_MANIFEST_RENDER_FAILED: {error}"))?;
    let temp = path.with_extension(format!("json.offline.{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(format!("{rendered}\n").as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!(
            "OFFLINE_PROFILE_BUNDLE_MANIFEST_WRITE_FAILED: {}: {error}",
            path.display()
        ));
    }
    Ok(())
}

/// 在 profile 目录执行 `pnpm install` 修复 node_modules 依赖图。
///
/// 选定直接执行的 pnpm（见 [`pnpm_direct`]），环境沿用桌面端插件子进程策略
/// （`build_plugin_envs`：隔离 $DSH_HOME、PATH 前置 shim 与 node 目录、pnpm
/// 选版开关），与安装/升级/卸载同一套行为，避免意外的 store/版本不兼容。
async fn repair_with_pnpm_install(app_handle: &AppHandle, profile: &Path) -> Result<(), String> {
    let (program, mut args) = pnpm_direct(app_handle).ok_or_else(|| {
        "PNPM_NOT_FOUND: 无捆绑 pnpm 且无用户 pnpm，无法修复插件依赖（如需可手动执行 pnpm install）"
            .to_string()
    })?;
    args.push(OsString::from("install"));

    let envs = build_plugin_envs(app_handle, harness_prefer_bundled_pnpm(app_handle));
    log::info!(
        "repairing profile node_modules via pnpm install in {}",
        profile.display()
    );
    let (exit_code, output) = spawn_and_wait(&program, &args, profile, &envs).await?;
    if exit_code != 0 {
        // 日志只保留输出尾部，避免刷屏（pnpm 失败信息集中在末尾）。
        let tail: String = output
            .chars()
            .rev()
            .take(REPAIR_OUTPUT_LIMIT)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        return Err(format!(
            "PNPM_INSTALL_FAILED: exit code {exit_code}: {tail}"
        ));
    }
    Ok(())
}

/// 修复输出日志保留的最大字符数（pnpm 失败信息集中在输出末尾）。
const REPAIR_OUTPUT_LIMIT: usize = 4000;

/// 选定修复用的 pnpm 直接执行程序：(program, 前置参数)。
///
/// 与 [`super::install::ensure_pnpm`] 同一套 store 主版本感知策略（pnpm 10 与 11
/// 的 store 布局互不兼容，主版本不一致会 `ERR_PNPM_UNEXPECTED_STORE` 失败），
/// 但修复路径**不触发下载**（启动阶段零额外下载）：
/// - 档案 store 主版本已知 → 优先选主版本一致的 pnpm（捆绑版 → 用户版）；
/// - store 未知（全新档案/未装过依赖）→ 捆绑版优先，否则用户版；
/// - 全不匹配时仍退回捆绑版尽力一试（失败由调用方记录错误标记）。
///
/// Windows 上 `.cmd`/`.bat` 无法被 CreateProcess 直接执行（需 cmd.exe 解析），
/// 用户 pnpm 只接受 `.exe`。
pub(crate) fn pnpm_direct(app_handle: &AppHandle) -> Option<(PathBuf, Vec<OsString>)> {
    use super::install::{bundled_pnpm_major, pnpm_major_version_at, profile_store_major};

    let bundled = config::get_pnpm_binary_path(app_handle);
    let bundled_ready = bundled.exists();
    let store = profile_store_major(app_handle);
    let bundled_matches =
        bundled_ready && store.is_none_or(|s| bundled_pnpm_major(app_handle) == Some(s));

    if bundled_matches {
        let node = config::get_node_binary_path(app_handle);
        return Some((node, vec![bundled.into_os_string()]));
    }

    // 用户 pnpm 主版本与 store 一致（或 store 未知）都可直接用。Windows
    // CreateProcess 不能直接执行 `.cmd`/`.bat`，因此专门查找原生 pnpm.exe。
    #[cfg(windows)]
    let user_pnpm = cli::find_user_pnpm_executable(app_handle);
    #[cfg(not(windows))]
    let user_pnpm = cli::find_user_pnpm(app_handle);
    if let Some(user) = user_pnpm {
        if store.is_none_or(|s| pnpm_major_version_at(&user) == Some(s)) {
            return Some((user, Vec::new()));
        }
    }

    // 都不匹配：退回捆绑版尽力一试（pnpm 会因 store 不兼容失败，由调用方记录）
    if bundled_ready {
        let node = config::get_node_binary_path(app_handle);
        return Some((node, vec![bundled.into_os_string()]));
    }
    None
}

/// 启动子进程 `program args...`（cwd=`cwd`）并等待退出，返回 (退出码, 合并输出)。
///
/// Windows 复用隐藏控制台方案（`workflow::win_spawn`）：GUI 进程直接以
/// CREATE_NO_WINDOW 启动会让 node 的子进程各自新建可见控制台窗口（黑窗闪烁）。
/// 原始进程句柄（`*mut c_void`）非 Send，整个「spawn + 读管道 + 等待」都在单个
/// `spawn_blocking` 内完成（与 `plugin::process` 的等待语义一致），句柄不外传。
async fn spawn_and_wait(
    program: &Path,
    args: &[OsString],
    cwd: &Path,
    envs: &HashMap<String, String>,
) -> Result<(i32, String), String> {
    let captured = Arc::new(Mutex::new(String::new()));

    #[cfg(windows)]
    {
        use crate::service::workflow;
        use std::time::Duration;

        let program = program.to_path_buf();
        let args = args.to_vec();
        let cwd = cwd.to_path_buf();
        let envs = envs.clone();
        let captured = captured.clone();
        let (exit_code, output) = tauri::async_runtime::spawn_blocking(move || {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{
                GetExitCodeProcess, WaitForSingleObject, INFINITE,
            };

            let (stdout, stderr, handle) = workflow::win_spawn::spawn_with_hidden_console_tracked(
                &program,
                &args,
                Some(&cwd),
                &envs,
            )
            .map_err(|e| format!("PNPM_REPAIR_SPAWN: {e}"))?;
            drain_pipe(stdout, captured.clone());
            drain_pipe(stderr, captured.clone());

            // 等孤立读取线程把管道内容写完（短命令通常已结束，此等待为兜底）。
            std::thread::sleep(Duration::from_millis(200));
            let exit_code = unsafe {
                let wait = WaitForSingleObject(handle, INFINITE);
                let mut code: u32 = 0;
                if GetExitCodeProcess(handle, &mut code) == 0 {
                    code = wait;
                }
                CloseHandle(handle);
                code as i32
            };
            Ok::<_, String>((exit_code, drain_captured(captured)))
        })
        .await
        .map_err(|e| format!("PNPM_REPAIR_WAIT: {e}"))??;
        Ok((exit_code, output))
    }

    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        let mut child = Command::new(program)
            .args(args)
            .envs(envs)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0) // 独立进程组，便于将来取消
            .spawn()
            .map_err(|e| format!("PNPM_REPAIR_SPAWN: {e}"))?;
        if let Some(out) = child.stdout.take() {
            drain_pipe(out, captured.clone());
        }
        if let Some(err) = child.stderr.take() {
            drain_pipe(err, captured.clone());
        }
        let exit_code = tauri::async_runtime::spawn_blocking(move || {
            child.wait().map(|s| s.code().unwrap_or(1)).unwrap_or(1)
        })
        .await
        .map_err(|e| format!("PNPM_REPAIR_WAIT: {e}"))?;

        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        Ok((exit_code, drain_captured(captured)))
    }
}

/// 在独立线程中把管道读取到 EOF 并追加进共享缓冲区（无事件转发：修复过程
/// 只需落日志，进度反馈非必需）。
fn drain_pipe<R: Read + Send + 'static>(mut reader: R, captured: Arc<Mutex<String>>) {
    std::thread::spawn(move || {
        let mut buffer = Vec::new();
        if reader.read_to_end(&mut buffer).is_err() {
            return;
        }
        if let Ok(mut acc) = captured.lock() {
            acc.push_str(&String::from_utf8_lossy(&buffer));
        }
    });
}

/// 取出（并清空）共享缓冲区中的全部捕获输出。
fn drain_captured(captured: Arc<Mutex<String>>) -> String {
    captured
        .lock()
        .map(|mut buf| std::mem::take(&mut *buf))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use std::fs;
    use tar::{Builder, Header};

    fn preset(id: &str, package: Option<&str>) -> PreinstallPluginInfo {
        PreinstallPluginInfo {
            id: id.into(),
            spec: String::new(),
            package: package.map(String::from),
            bundled: None,
            name: String::new(),
            description: String::new(),
            repo_url: String::new(),
            recommended: false,
            fix: false,
            default_checked: false,
            win_only: false,
            internal: false,
        }
    }

    fn setup(dir_label: &str, present: &[&str]) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("dsh-verify-{}-{}", std::process::id(), dir_label));
        let _ = fs::remove_dir_all(&root);
        let node_modules = root.join("node_modules");
        for name in present {
            let dir = node_modules.join(name);
            fs::create_dir_all(&dir).expect("create node_modules pkg dir");
            fs::write(dir.join("package.json"), "{}").expect("write package.json");
        }
        root
    }

    #[test]
    fn missing_detects_absent_but_referenced() {
        let presets = vec![preset("dshmarket", None), preset("dsh-notification", None)];
        let deps = HashMap::from([
            ("dshmarket".to_string(), "1.0.0".to_string()),
            (
                "dsh-notification".to_string(),
                "github:omdsh-dev/dsh-notification".to_string(),
            ),
        ]);
        let bundles = vec!["dshmarket".to_string()];
        // dshmarket 在（引用且产物在）；dsh-notification 被引用但产物缺失
        let root = setup("absent", &["dshmarket"]);
        let missing = missing_plugin_ids(&presets, &deps, &bundles, &root.join("node_modules"));
        assert_eq!(missing, vec!["dsh-notification"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_ignores_unreferenced_and_present() {
        let presets = vec![
            preset("dshmarket", None),
            preset("dsh-better-sidebar", None),
        ];
        let deps = HashMap::from([("dshmarket".to_string(), "^1.0.0".to_string())]);
        let bundles: Vec<String> = Vec::new();
        // 全部就绪：dshmarket 已装；better-sidebar 未被引用
        let root = setup("ok", &["dshmarket"]);
        let missing = missing_plugin_ids(&presets, &deps, &bundles, &root.join("node_modules"));
        assert!(missing.is_empty());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn missing_resolves_scoped_package_name() {
        // scoped 包名（installed_name 走 package 字段）对应 node_modules/@scope/name
        let presets = vec![preset(
            "dsh-session-context-menu",
            Some("@baihejiangnan/dsh-session-context-menu"),
        )];
        let deps = HashMap::from([(
            "@baihejiangnan/dsh-session-context-menu".to_string(),
            "github:baihejiangnan/dsh-session-context-menu".to_string(),
        )]);
        let bundles = vec!["@baihejiangnan/dsh-session-context-menu".to_string()];
        // 按 scoped 目录探测：存在 → 不缺失
        let root = setup("scoped", &["@baihejiangnan/dsh-session-context-menu"]);
        let missing = missing_plugin_ids(&presets, &deps, &bundles, &root.join("node_modules"));
        assert!(missing.is_empty());
        // 目录缺失 → 缺失
        let missing = missing_plugin_ids(
            &presets,
            &deps,
            &bundles,
            &root.join("missing-node_modules"),
        );
        assert_eq!(missing, vec!["dsh-session-context-menu"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn offline_preset_repair_skips_pnpm_before_launch() {
        assert_eq!(preset_repair_plan(true), PresetRepairPlan::SkipOffline);
        assert_eq!(preset_repair_plan(false), PresetRepairPlan::PnpmInstall);
    }

    fn write_package_tgz(
        dir: &Path,
        artifact: &str,
        package: &str,
        version: &str,
        dependencies: serde_json::Value,
    ) {
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(artifact);
        let file = fs::File::create(path).unwrap();
        let encoder = GzEncoder::new(file, flate2::Compression::default());
        let mut builder = Builder::new(encoder);
        let json = serde_json::json!({
            "name": package,
            "version": version,
            "dependencies": dependencies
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
    }

    #[test]
    fn offline_profile_bundle_repair_materializes_local_tgz_before_launch() {
        let root = setup("offline-local-tgz", &[]);
        let bundles = root.join(".hanamesh-bundles");
        write_package_tgz(
            &bundles,
            "hanamesh-core-0.2.0-rc.43.tgz",
            "hanamesh-core",
            "0.2.0-rc.43",
            serde_json::json!({}),
        );
        fs::write(
            root.join("package.json"),
            r#"{
  "dependencies": {
    "hanamesh-core": "file:./.hanamesh-bundles/hanamesh-core-0.2.0-rc.43.tgz"
  },
  "dsh": { "profile": { "bundles": ["@deepseek-ai/dsh-base", "hanamesh-core"] } }
}"#,
        )
        .unwrap();

        let repair = reconcile_offline_profile_bundles(&root, &[]).unwrap();

        assert_eq!(repair.materialized, vec!["hanamesh-core"]);
        assert!(repair.removed.is_empty());
        assert!(root
            .join("node_modules/hanamesh-core/package.json")
            .is_file());
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join("package.json")).unwrap()).unwrap();
        assert_eq!(
            manifest["dsh"]["profile"]["bundles"],
            serde_json::json!(["@deepseek-ai/dsh-base", "hanamesh-core"])
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn offline_profile_bundle_repair_materializes_local_tgz_dependency_closure() {
        let root = setup("offline-local-tgz-closure", &[]);
        let bundles = root.join(".hanamesh-bundles");
        write_package_tgz(
            &bundles,
            "hanamesh-core-0.2.0-rc.43.tgz",
            "hanamesh-core",
            "0.2.0-rc.43",
            serde_json::json!({
                "hanamesh-usage": "0.2.0-rc.9",
                "@hanamesh/dsh-app-host": "0.1.0-rc.39"
            }),
        );
        write_package_tgz(
            &bundles,
            "hanamesh-usage-0.2.0-rc.9.tgz",
            "hanamesh-usage",
            "0.2.0-rc.9",
            serde_json::json!({}),
        );
        write_package_tgz(
            &bundles,
            "hanamesh-dsh-app-host-0.1.0-rc.39.tgz",
            "@hanamesh/dsh-app-host",
            "0.1.0-rc.39",
            serde_json::json!({}),
        );
        fs::write(
            root.join("package.json"),
            r#"{
  "dependencies": {
    "hanamesh-core": "file:/old/copied/profile/.hanamesh-bundles/hanamesh-core-0.2.0-rc.43.tgz"
  },
  "dsh": { "profile": { "bundles": ["hanamesh-core"] } }
}"#,
        )
        .unwrap();

        let repair = reconcile_offline_profile_bundles(&root, &[]).unwrap();

        assert_eq!(
            repair.materialized,
            vec![
                "@hanamesh/dsh-app-host".to_string(),
                "hanamesh-core".to_string(),
                "hanamesh-usage".to_string(),
            ]
        );
        assert!(root
            .join("node_modules/hanamesh-core/package.json")
            .is_file());
        assert!(root
            .join("node_modules/hanamesh-usage/package.json")
            .is_file());
        assert!(root
            .join("node_modules/@hanamesh/dsh-app-host/package.json")
            .is_file());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn offline_profile_bundle_repair_removes_unresolved_bundle_but_keeps_state() {
        let root = setup("offline-missing-bundles", &[]);
        let app_state = root.join("home/hanamesh-home/data/hanamesh-apps/vibe/session.json");
        fs::create_dir_all(app_state.parent().unwrap()).unwrap();
        fs::write(&app_state, br#"{"session":"old"}"#).unwrap();
        fs::write(
            root.join("package.json"),
            r#"{
  "dependencies": {
    "@hanamesh/app-vibe-trading": "0.1.0-rc.34",
    "dsh-coding-subscription-oauth": "0.8.5"
  },
  "dsh": {
    "profile": {
      "bundles": [
        "@deepseek-ai/dsh-base",
        "dsh-coding-subscription-oauth",
        "@hanamesh/app-vibe-trading"
      ]
    }
  }
}"#,
        )
        .unwrap();

        let repair = reconcile_offline_profile_bundles(&root, &[]).unwrap();

        assert_eq!(
            repair.removed,
            vec![
                "@hanamesh/app-vibe-trading".to_string(),
                "dsh-coding-subscription-oauth".to_string(),
            ]
        );
        assert!(repair.materialized.is_empty());
        assert_eq!(
            fs::read_to_string(&app_state).unwrap(),
            r#"{"session":"old"}"#
        );
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join("package.json")).unwrap()).unwrap();
        assert_eq!(
            manifest["dependencies"]["@hanamesh/app-vibe-trading"],
            "0.1.0-rc.34"
        );
        assert_eq!(
            manifest["dependencies"]["dsh-coding-subscription-oauth"],
            "0.8.5"
        );
        assert_eq!(
            manifest["dsh"]["profile"]["bundles"],
            serde_json::json!(["@deepseek-ai/dsh-base"])
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn offline_profile_bundle_repair_recovers_known_local_vibe_app_artifact() {
        let root = setup("offline-known-vibe-artifact", &[]);
        let app_state = root.join("home/hanamesh-home/data/hanamesh-apps/vibe/session.json");
        fs::create_dir_all(app_state.parent().unwrap()).unwrap();
        fs::write(&app_state, br#"{"session":"old"}"#).unwrap();
        fs::write(
            root.join("package.json"),
            r#"{
  "dependencies": {
    "@hanamesh/app-vibe-trading": "0.1.0-rc.34",
    "dsh-coding-subscription-oauth": "0.8.5"
  },
  "dsh": {
    "profile": {
      "bundles": [
        "@deepseek-ai/dsh-base",
        "dsh-coding-subscription-oauth",
        "@hanamesh/app-vibe-trading"
      ]
    }
  }
}"#,
        )
        .unwrap();
        let recovery_roots =
            vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/first-party-plugins")];

        let repair = reconcile_offline_profile_bundles(&root, &recovery_roots).unwrap();

        assert_eq!(
            repair.materialized,
            vec!["@hanamesh/app-vibe-trading".to_string()]
        );
        assert_eq!(repair.removed, vec!["dsh-coding-subscription-oauth"]);
        assert!(root
            .join("node_modules/@hanamesh/app-vibe-trading/package.json")
            .is_file());
        assert!(root
            .join("node_modules/@hanamesh/app-vibe-trading/app.json")
            .is_file());
        assert_eq!(
            fs::read_to_string(&app_state).unwrap(),
            r#"{"session":"old"}"#
        );
        let manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(root.join("package.json")).unwrap()).unwrap();
        assert_eq!(
            manifest["dependencies"]["@hanamesh/app-vibe-trading"],
            "0.1.0-rc.34"
        );
        assert_eq!(
            manifest["dsh"]["profile"]["bundles"],
            serde_json::json!(["@deepseek-ai/dsh-base", "@hanamesh/app-vibe-trading"])
        );
        fs::remove_dir_all(&root).ok();
    }
}
