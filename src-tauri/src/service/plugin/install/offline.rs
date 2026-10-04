//! HanaMesh 默认插件闭包的离线安装支持。
//!
//! 随包 tgz 先做 SHA-256 校验，再复制到当前隔离 profile 的稳定目录；安装 spec
//! 与 pnpm overrides 都只指向该稳定副本，避免应用升级或移动后留下悬空资源路径。

use serde_yaml::{Mapping, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use tauri::{AppHandle, Manager};

use super::profile_dir;
use crate::service::plugin::preset::{BundledPluginInfo, PreinstallPluginInfo};

const BUNDLED_RESOURCE_DIR: &str = "first-party-plugins";
const STABLE_PROFILE_DIR: &str = ".hanamesh-bundles";

// The suite upgrade re-resolves every direct dependency in the existing DSH profile.
// These frozen packages keep the previously installed Vibe and OAuth plugin usable
// while the suite itself moves to its new local tgz closure.
struct PreservedSuiteArtifact {
    package: &'static str,
    version: &'static str,
    artifact: &'static str,
    sha256: &'static str,
}

const VIBE_ARTIFACT: PreservedSuiteArtifact = PreservedSuiteArtifact {
    package: "@hanamesh/app-vibe-trading",
    version: "0.1.0-rc.34",
    artifact: "hanamesh-app-vibe-trading-0.1.0-rc.34.tgz",
    sha256: "bc5d3a22f19e73298d28784f218350072aa212c79f3ddaa1c98e864ecca0df60",
};
const OAUTH_ARTIFACTS: &[PreservedSuiteArtifact] = &[
    PreservedSuiteArtifact {
        package: "dsh-coding-subscription-oauth",
        version: "0.8.5",
        artifact: "dsh-coding-subscription-oauth-0.8.5.tgz",
        sha256: "9a54446fe09b3b09ccb03a27183e44747d03f94cb74414ff3d45d63bb9fd35f1",
    },
    PreservedSuiteArtifact {
        package: "dsh-coding-oauth-core",
        version: "0.1.2",
        artifact: "dsh-coding-oauth-core-0.1.2.tgz",
        sha256: "4a5ab50424e4e70ea20bdf863e0b76e580fa5067c5a01d34f789dc6f8a7c81f8",
    },
    PreservedSuiteArtifact {
        package: "undici",
        version: "7.29.0",
        artifact: "undici-7.29.0.tgz",
        sha256: "ec2005d822734765fc08c3ee5d50b1f720bf1c3fc6235ab028e5cc61c85a3a70",
    },
];

pub(super) struct PreparedOfflineInstall {
    pub(super) spec: String,
    pub(super) overrides: HashMap<String, String>,
    pub(super) support_dependencies: HashMap<String, String>,
}

/// 生成相对 profile 根目录的 pnpm `file:` spec。
///
/// 稳定副本与 package.json 一起位于 profile 内；使用相对 spec 后，克隆或移动
/// profile 时不会继续指向源 profile 的绝对路径。
pub(crate) fn bundled_profile_spec(artifact: &str) -> Result<String, String> {
    let artifact = safe_artifact_name(artifact)?;
    Ok(format!("file:./{STABLE_PROFILE_DIR}/{artifact}"))
}

/// 校验随包插件闭包的可信摘要；摘要不匹配时禁止回落到 registry。
pub(super) fn verify_bundled_artifact(path: &Path, expected: &str) -> Result<(), String> {
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "BUNDLED_PLUGIN_DIGEST_INVALID: {} has invalid expected sha256",
            path.display(),
        ));
    }
    let mut file = std::fs::File::open(path).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_MISSING: cannot open {}: {error}",
            path.display(),
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            format!(
                "BUNDLED_PLUGIN_READ_FAILED: cannot read {}: {error}",
                path.display(),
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
            "BUNDLED_PLUGIN_INTEGRITY_FAILED: {} expected {} but got {}",
            path.display(),
            expected.to_ascii_lowercase(),
            actual,
        ))
    }
}

/// 把通过摘要校验的随包产物原子复制到 profile 的稳定目录。
///
/// 已存在且摘要一致时不改盘；旧文件损坏或版本变化时用同目录临时文件替换，避免
/// 中断留下半包。源和临时副本都会校验，任一不可信都不会进入安装流程。
pub(super) fn materialize_verified_artifact(
    source: &Path,
    target: &Path,
    expected: &str,
) -> Result<(), String> {
    verify_bundled_artifact(source, expected)?;
    if target.is_file() && verify_bundled_artifact(target, expected).is_ok() {
        return Ok(());
    }
    let parent = target.parent().ok_or_else(|| {
        format!(
            "BUNDLED_PLUGIN_TARGET_INVALID: {} has no parent",
            target.display(),
        )
    })?;
    let buffer = std::fs::read(source).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_READ_FAILED: cannot read {}: {error}",
            source.display(),
        )
    })?;
    crate::service::download::ensure_install_space_for_archive(
        source
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("bundle.tgz"),
        &buffer,
        target,
    )?;
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_TARGET_CREATE_FAILED: {}: {error}",
            parent.display(),
        )
    })?;
    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            format!(
                "BUNDLED_PLUGIN_TARGET_INVALID: {} has no UTF-8 file name",
                target.display(),
            )
        })?;
    let temporary = parent.join(format!(".{file_name}.tmp-{}", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    std::fs::copy(source, &temporary).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_COPY_FAILED: {} -> {}: {error}",
            source.display(),
            temporary.display(),
        )
    })?;
    if let Err(error) = verify_bundled_artifact(&temporary, expected) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    if target.exists() {
        std::fs::remove_file(target).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            format!(
                "BUNDLED_PLUGIN_REPLACE_FAILED: cannot remove {}: {error}",
                target.display(),
            )
        })?;
    }
    std::fs::rename(&temporary, target).map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!(
            "BUNDLED_PLUGIN_REPLACE_FAILED: {} -> {}: {error}",
            temporary.display(),
            target.display(),
        )
    })
}

fn safe_artifact_name(name: &str) -> Result<&str, String> {
    let path = Path::new(name);
    let mut components = path.components();
    let safe = matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && name.ends_with(".tgz");
    safe.then_some(name).ok_or_else(|| {
        format!("BUNDLED_PLUGIN_ARTIFACT_INVALID: expected a tgz file name, got {name:?}")
    })
}

pub(super) fn prepare_bundled_install_at(
    resources: &Path,
    profile: &Path,
    bundle: &BundledPluginInfo,
) -> Result<PreparedOfflineInstall, String> {
    let stable = profile.join(STABLE_PROFILE_DIR);
    let prepare = |artifact: &str, sha256: &str| -> Result<String, String> {
        let artifact = safe_artifact_name(artifact)?;
        let source = resources.join(BUNDLED_RESOURCE_DIR).join(artifact);
        let target = stable.join(artifact);
        materialize_verified_artifact(&source, &target, sha256)?;
        bundled_profile_spec(artifact)
    };

    let spec = prepare(&bundle.artifact, &bundle.sha256)?;
    let mut overrides = HashMap::with_capacity(bundle.overrides.len());
    for (package, artifact) in &bundle.overrides {
        if package.trim().is_empty() {
            return Err("BUNDLED_PLUGIN_OVERRIDE_INVALID: package name is empty".to_string());
        }
        overrides.insert(
            package.clone(),
            prepare(&artifact.artifact, &artifact.sha256)?,
        );
    }
    let mut support_dependencies = HashMap::with_capacity(bundle.support_dependencies.len());
    for (package, artifact) in &bundle.support_dependencies {
        if package.trim().is_empty() {
            return Err("BUNDLED_PLUGIN_SUPPORT_INVALID: package name is empty".to_string());
        }
        let spec = prepare(&artifact.artifact, &artifact.sha256)?;
        support_dependencies.insert(package.clone(), spec.clone());
        // 根依赖也必须覆盖同名传递解析，确保 pnpm 不会为精确 semver 查询 registry。
        overrides.insert(package.clone(), spec);
    }
    Ok(PreparedOfflineInstall {
        spec,
        overrides,
        support_dependencies,
    })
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

pub(crate) fn prepare_suite_existing_dependencies(
    app_handle: &AppHandle,
    suite_overrides: &HashMap<String, String>,
) -> Result<HashMap<String, String>, String> {
    prepare_suite_existing_dependencies_at(
        &profile_dir(app_handle),
        &resource_roots(app_handle),
        suite_overrides,
    )
}

fn prepare_suite_existing_dependencies_at(
    profile: &Path,
    roots: &[PathBuf],
    suite_overrides: &HashMap<String, String>,
) -> Result<HashMap<String, String>, String> {
    let path = profile.join("package.json");
    let content = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "SUITE_PROFILE_MANIFEST_READ_FAILED: {}: {error}",
            path.display()
        )
    })?;
    let mut manifest: serde_json::Value = serde_json::from_str(&content)
        .map_err(|error| format!("SUITE_PROFILE_MANIFEST_INVALID: {error}"))?;
    let dependencies = manifest
        .get_mut("dependencies")
        .and_then(serde_json::Value::as_object_mut)
        .ok_or("SUITE_PROFILE_DEPENDENCIES_INVALID: dependencies must be an object")?;

    let mut preserve = Vec::new();
    for (package, value) in dependencies.iter() {
        let spec = value.as_str().ok_or_else(|| {
            format!("SUITE_PROFILE_DEPENDENCY_INVALID: {package} has a non-string spec")
        })?;
        if package == "hanamesh-core" || is_local_suite_dependency(spec) {
            continue;
        }
        if let Some(local) = suite_overrides.get(package) {
            preserve.push((package.clone(), local.clone()));
            continue;
        }
        let artifact = if package == VIBE_ARTIFACT.package && spec == VIBE_ARTIFACT.version {
            Some(&VIBE_ARTIFACT)
        } else {
            OAUTH_ARTIFACTS
                .first()
                .filter(|artifact| package == artifact.package && spec == artifact.version)
        };
        let Some(artifact) = artifact else {
            return Err(format!(
                "SUITE_LOCAL_CLOSURE_UNAVAILABLE: {package}@{spec} has no frozen local artifact"
            ));
        };
        preserve.push((package.clone(), bundled_profile_spec(artifact.artifact)?));
    }

    let mut artifacts = Vec::new();
    if preserve
        .iter()
        .any(|(package, _)| package == VIBE_ARTIFACT.package)
    {
        artifacts.push(&VIBE_ARTIFACT);
    }
    if preserve
        .iter()
        .any(|(package, _)| package == OAUTH_ARTIFACTS[0].package)
    {
        artifacts.extend(OAUTH_ARTIFACTS);
    }
    let mut sources = Vec::new();
    for artifact in &artifacts {
        let source = roots
            .iter()
            .map(|root| root.join(BUNDLED_RESOURCE_DIR).join(artifact.artifact))
            .find(|path| path.is_file())
            .ok_or_else(|| {
                format!(
                    "SUITE_LOCAL_CLOSURE_MISSING: {} is absent from packaged resources",
                    artifact.artifact
                )
            })?;
        verify_bundled_artifact(&source, artifact.sha256)?;
        verify_preserved_package_identity(&source, artifact)?;
        sources.push((artifact, source));
    }
    for (artifact, source) in &sources {
        materialize_verified_artifact(
            source,
            &profile.join(STABLE_PROFILE_DIR).join(artifact.artifact),
            artifact.sha256,
        )?;
    }

    let mut overrides = HashMap::new();
    for (package, spec) in preserve {
        dependencies.insert(package.clone(), serde_json::Value::String(spec.clone()));
        overrides.insert(package, spec);
    }
    for artifact in artifacts {
        overrides.insert(
            artifact.package.to_string(),
            bundled_profile_spec(artifact.artifact)?,
        );
    }
    if !overrides.is_empty() {
        let rendered = serde_json::to_string_pretty(&manifest)
            .map_err(|error| format!("SUITE_PROFILE_MANIFEST_RENDER_FAILED: {error}"))?;
        write_manifest_atomically(&path, &format!("{rendered}\n"))?;
    }
    Ok(overrides)
}

fn is_local_suite_dependency(spec: &str) -> bool {
    spec.starts_with("file:") || spec.starts_with("link:") || spec.starts_with("workspace:")
}

fn verify_preserved_package_identity(
    archive: &Path,
    expected: &PreservedSuiteArtifact,
) -> Result<(), String> {
    let file = std::fs::File::open(archive).map_err(|error| {
        format!(
            "SUITE_LOCAL_CLOSURE_READ_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in tar
        .entries()
        .map_err(|error| format!("SUITE_LOCAL_CLOSURE_TAR_INVALID: {error}"))?
    {
        let mut entry =
            entry.map_err(|error| format!("SUITE_LOCAL_CLOSURE_TAR_INVALID: {error}"))?;
        if entry.path().ok().as_deref() != Some(Path::new("package/package.json")) {
            continue;
        }
        if entry.size() > 1024 * 1024 {
            return Err("SUITE_LOCAL_CLOSURE_MANIFEST_TOO_LARGE".to_string());
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| format!("SUITE_LOCAL_CLOSURE_TAR_INVALID: {error}"))?;
        let manifest: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("SUITE_LOCAL_CLOSURE_MANIFEST_INVALID: {error}"))?;
        if manifest["name"] == expected.package && manifest["version"] == expected.version {
            return Ok(());
        }
        return Err(format!(
            "SUITE_LOCAL_CLOSURE_PACKAGE_MISMATCH: {} expected {}@{}",
            archive.display(),
            expected.package,
            expected.version
        ));
    }
    Err(format!(
        "SUITE_LOCAL_CLOSURE_MANIFEST_MISSING: {}",
        archive.display()
    ))
}

/// 若预设声明了随包闭包，定位发布资源、校验并复制进当前 profile；普通预设返回 None。
pub(super) fn prepare_bundled_install(
    app_handle: &AppHandle,
    preset: &PreinstallPluginInfo,
) -> Result<Option<PreparedOfflineInstall>, String> {
    let Some(bundle) = preset.bundled.as_ref() else {
        return Ok(None);
    };
    if bundle.package != preset.id {
        return Err(format!(
            "BUNDLED_PLUGIN_PACKAGE_MISMATCH: preset {} declares package {}",
            preset.id, bundle.package,
        ));
    }
    let main = safe_artifact_name(&bundle.artifact)?;
    let roots = resource_roots(app_handle);
    let root = roots
        .iter()
        .find(|root| root.join(BUNDLED_RESOURCE_DIR).join(main).is_file())
        .ok_or_else(|| {
            format!(
                "BUNDLED_PLUGIN_MISSING: {} not found in packaged resources",
                bundle.artifact,
            )
        })?;
    prepare_bundled_install_at(root, &profile_dir(app_handle), bundle).map(Some)
}

fn expected_bundled_mappings(
    bundle: &BundledPluginInfo,
) -> Result<(HashMap<String, String>, HashMap<String, String>), String> {
    let mut overrides =
        HashMap::with_capacity(bundle.overrides.len() + bundle.support_dependencies.len());
    for (package, artifact) in &bundle.overrides {
        if package.trim().is_empty() {
            return Err("BUNDLED_PLUGIN_OVERRIDE_INVALID: package name is empty".to_string());
        }
        overrides.insert(package.clone(), bundled_profile_spec(&artifact.artifact)?);
    }
    let mut support = HashMap::with_capacity(bundle.support_dependencies.len());
    for (package, artifact) in &bundle.support_dependencies {
        if package.trim().is_empty() {
            return Err("BUNDLED_PLUGIN_SUPPORT_INVALID: package name is empty".to_string());
        }
        let spec = bundled_profile_spec(&artifact.artifact)?;
        support.insert(package.clone(), spec.clone());
        overrides.insert(package.clone(), spec);
    }
    Ok((overrides, support))
}

/// 把离线依赖映射合并进 profile 的 `pnpm-workspace.yaml`。
///
/// 仅维护顶层 `overrides`，保留 `packages`、`nodeLinker`、`allowBuilds` 等已有设置；
/// 同一映射重复写入时原样返回，避免无意义改盘。
pub(super) fn merge_offline_overrides(
    content: &str,
    overrides: &HashMap<String, String>,
) -> Result<String, String> {
    if overrides.is_empty() {
        return Ok(content.to_string());
    }
    let mut doc: Value = if content.trim().is_empty() {
        Value::Mapping(Mapping::new())
    } else {
        serde_yaml::from_str(content)
            .map_err(|error| format!("BUNDLED_PLUGIN_WORKSPACE_INVALID_YAML: {error}"))?
    };
    let map = doc.as_mapping_mut().ok_or_else(|| {
        "BUNDLED_PLUGIN_WORKSPACE_NOT_MAP: pnpm-workspace.yaml must be a mapping".to_string()
    })?;
    let key = Value::String("overrides".to_string());
    if !map.contains_key(&key) {
        map.insert(key.clone(), Value::Mapping(Mapping::new()));
    }
    let target = map
        .get_mut(&key)
        .and_then(Value::as_mapping_mut)
        .ok_or_else(|| {
            "BUNDLED_PLUGIN_OVERRIDES_NOT_MAP: overrides must be a mapping".to_string()
        })?;

    let mut entries: Vec<_> = overrides.iter().collect();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));
    let mut dirty = false;
    for (package, spec) in entries {
        let package = Value::String(package.clone());
        let spec = Value::String(spec.clone());
        if target.get(&package) == Some(&spec) {
            continue;
        }
        target.insert(package, spec);
        dirty = true;
    }
    if !dirty {
        return Ok(content.to_string());
    }
    serde_yaml::to_string(&doc)
        .map_err(|error| format!("BUNDLED_PLUGIN_WORKSPACE_RENDER_FAILED: {error}"))
}

/// 删除仍与本闭包写入值完全一致的 overrides；用户改写过的值不动。
pub(super) fn remove_offline_overrides(
    content: &str,
    expected: &HashMap<String, String>,
) -> Result<String, String> {
    if expected.is_empty() {
        return Ok(content.to_string());
    }
    let mut doc: Value = serde_yaml::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_WORKSPACE_INVALID_YAML: {error}"))?;
    let Some(root) = doc.as_mapping_mut() else {
        return Err(
            "BUNDLED_PLUGIN_WORKSPACE_NOT_MAP: pnpm-workspace.yaml must be a mapping".to_string(),
        );
    };
    let overrides_key = Value::String("overrides".to_string());
    let Some(overrides) = root.get_mut(&overrides_key).and_then(Value::as_mapping_mut) else {
        return Ok(content.to_string());
    };
    let mut dirty = false;
    for (package, spec) in expected {
        let package_key = Value::String(package.clone());
        let expected_value = Value::String(spec.clone());
        if overrides.get(&package_key) == Some(&expected_value) {
            overrides.remove(&package_key);
            dirty = true;
        }
    }
    if !dirty {
        return Ok(content.to_string());
    }
    if overrides.is_empty() {
        root.remove(&overrides_key);
    }
    serde_yaml::to_string(&doc)
        .map_err(|error| format!("BUNDLED_PLUGIN_WORKSPACE_RENDER_FAILED: {error}"))
}

/// 将已物化的离线依赖写入当前 profile 的 pnpm overrides。
pub(super) fn write_offline_overrides(
    app_handle: &AppHandle,
    overrides: &HashMap<String, String>,
) -> Result<(), String> {
    if overrides.is_empty() {
        return Ok(());
    }
    let path = profile_dir(app_handle).join("pnpm-workspace.yaml");
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            "packages:\n  - .\n\nnodeLinker: hoisted\nautoInstallPeers: false\n".to_string()
        }
        Err(error) => {
            return Err(format!(
                "BUNDLED_PLUGIN_WORKSPACE_READ_FAILED: {}: {error}",
                path.display(),
            ))
        }
    };
    let rendered = merge_offline_overrides(&content, overrides)?;
    if rendered == content {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "BUNDLED_PLUGIN_WORKSPACE_CREATE_FAILED: {}: {error}",
                parent.display(),
            )
        })?;
    }
    std::fs::write(&path, rendered).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_WORKSPACE_WRITE_FAILED: {}: {error}",
            path.display(),
        )
    })
}

/// 把离线支持包写入 profile 根 dependencies，但不加入 `dsh.profile.bundles`。
///
/// 这类包只用于满足套件插件的 peer/runtime 依赖；若把它们作为 `dsh plugin add`
/// 参数传入，会把 HanaMesh 子模块重复注册为独立插件。
pub(super) fn merge_support_dependencies(
    content: &str,
    support: &HashMap<String, String>,
) -> Result<String, String> {
    if support.is_empty() {
        return Ok(content.to_string());
    }
    let mut manifest: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_INVALID_JSON: {error}"))?;
    let root = manifest.as_object_mut().ok_or_else(|| {
        "BUNDLED_PLUGIN_MANIFEST_NOT_OBJECT: package.json must be an object".to_string()
    })?;
    let dependencies = root
        .entry("dependencies".to_string())
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or_else(|| {
            "BUNDLED_PLUGIN_DEPENDENCIES_NOT_OBJECT: dependencies must be an object".to_string()
        })?;
    let mut entries: Vec<_> = support.iter().collect();
    entries.sort_by(|(left, _), (right, _)| left.cmp(right));
    let mut dirty = false;
    for (package, spec) in entries {
        if dependencies
            .get(package)
            .and_then(serde_json::Value::as_str)
            == Some(spec)
        {
            continue;
        }
        dependencies.insert(package.clone(), serde_json::Value::String(spec.clone()));
        dirty = true;
    }
    if !dirty {
        return Ok(content.to_string());
    }
    serde_json::to_string_pretty(&manifest)
        .map(|rendered| format!("{rendered}\n"))
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_RENDER_FAILED: {error}"))
}

/// DSH 的 `plugin add` 会把旧 profile 的根依赖中带 `dsh.bundle` 的包重新追加
/// 到 bundles。HanaMesh Core 已在自己的 bundle patch 里加载 override 插件；
/// 同时作为根 bundle 加载会产生重复 loader id。只清除当前已启用套件所拥有的
/// override/support bundle，保留根依赖及其它用户 bundle。
pub(super) fn remove_bundled_override_root_entries(
    content: &str,
    suites: &[BundledPluginInfo],
) -> Result<String, String> {
    if suites.is_empty() {
        return Ok(content.to_string());
    }
    let mut manifest: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_INVALID_JSON: {error}"))?;
    let active_suites: Vec<_> = suites
        .iter()
        .filter(|suite| {
            manifest
                .get("dependencies")
                .and_then(serde_json::Value::as_object)
                .is_some_and(|dependencies| dependencies.contains_key(&suite.package))
                && manifest
                    .pointer("/dsh/profile/bundles")
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|bundles| {
                        bundles
                            .iter()
                            .any(|name| name.as_str() == Some(suite.package.as_str()))
                    })
        })
        .collect();
    let owned: HashSet<&str> = active_suites
        .iter()
        .flat_map(|suite| {
            suite
                .overrides
                .keys()
                .chain(suite.support_dependencies.keys())
                .map(String::as_str)
        })
        .collect();
    if owned.is_empty() {
        return Ok(content.to_string());
    }
    let Some(bundles) = manifest
        .pointer_mut("/dsh/profile/bundles")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return Ok(content.to_string());
    };
    let before = bundles.len();
    bundles.retain(|name| name.as_str().is_none_or(|name| !owned.contains(name)));
    if bundles.len() == before {
        return Ok(content.to_string());
    }
    serde_json::to_string_pretty(&manifest)
        .map(|rendered| format!("{rendered}\n"))
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_RENDER_FAILED: {error}"))
}

pub(crate) fn reconcile_bundled_profile(app_handle: &AppHandle) -> Result<(), String> {
    let suites: Vec<_> = crate::service::plugin::preset::load_presets(app_handle)
        .into_iter()
        .filter_map(|preset| preset.bundled)
        .collect();
    if suites.is_empty() {
        return Ok(());
    }
    let path = profile_dir(app_handle).join("package.json");
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "BUNDLED_PLUGIN_MANIFEST_READ_FAILED: {}: {error}",
                path.display(),
            ))
        }
    };
    let rendered = remove_bundled_override_root_entries(&content, &suites)?;
    if rendered != content {
        write_manifest_atomically(&path, &rendered)?;
        log::info!("Removed duplicate bundled suite entries from active profile");
    }
    Ok(())
}

/// 删除仍与本闭包写入值完全一致的根支持依赖；用户改写过的值不动。
pub(super) fn remove_support_dependencies(
    content: &str,
    expected: &HashMap<String, String>,
) -> Result<String, String> {
    if expected.is_empty() {
        return Ok(content.to_string());
    }
    let mut manifest: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_INVALID_JSON: {error}"))?;
    let Some(dependencies) = manifest
        .as_object_mut()
        .and_then(|root| root.get_mut("dependencies"))
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(content.to_string());
    };
    let mut dirty = false;
    for (package, spec) in expected {
        if dependencies
            .get(package)
            .and_then(serde_json::Value::as_str)
            == Some(spec)
        {
            dependencies.remove(package);
            dirty = true;
        }
    }
    if !dirty {
        return Ok(content.to_string());
    }
    serde_json::to_string_pretty(&manifest)
        .map(|rendered| format!("{rendered}\n"))
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_RENDER_FAILED: {error}"))
}

fn references_same_bundled_artifact(actual: &str, expected: &str) -> bool {
    let normalized = |value: &str| value.replace('\\', "/");
    let actual = normalized(actual);
    let expected = normalized(expected);
    let Some(suffix) = expected
        .split_once(".hanamesh-bundles/")
        .map(|(_, suffix)| suffix)
    else {
        return false;
    };
    (actual.starts_with("file:") || actual.starts_with("link:"))
        && actual.ends_with(&format!(".hanamesh-bundles/{suffix}"))
}

fn normalize_direct_bundled_dependencies(
    content: &str,
    expected: &HashMap<String, String>,
) -> Result<String, String> {
    if expected.is_empty() {
        return Ok(content.to_string());
    }
    let mut manifest: serde_json::Value = serde_json::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_INVALID_JSON: {error}"))?;
    let Some(dependencies) = manifest
        .as_object_mut()
        .and_then(|root| root.get_mut("dependencies"))
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(content.to_string());
    };
    let mut dirty = false;
    for (package, spec) in expected {
        let Some(actual) = dependencies
            .get(package)
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        if actual != spec && references_same_bundled_artifact(actual, spec) {
            dependencies.insert(package.clone(), serde_json::Value::String(spec.clone()));
            dirty = true;
        }
    }
    if !dirty {
        return Ok(content.to_string());
    }
    serde_json::to_string_pretty(&manifest)
        .map(|rendered| format!("{rendered}\n"))
        .map_err(|error| format!("BUNDLED_PLUGIN_MANIFEST_RENDER_FAILED: {error}"))
}

fn normalize_bundled_lockfile(
    content: &str,
    expected: &HashMap<String, String>,
) -> Result<String, String> {
    if expected.is_empty() {
        return Ok(content.to_string());
    }
    let mut lock: Value = serde_yaml::from_str(content)
        .map_err(|error| format!("BUNDLED_PLUGIN_LOCK_INVALID_YAML: {error}"))?;
    let Some(dependencies) = lock
        .get_mut("importers")
        .and_then(|value| value.get_mut("."))
        .and_then(|value| value.get_mut("dependencies"))
        .and_then(Value::as_mapping_mut)
    else {
        return Ok(content.to_string());
    };
    let mut dirty = false;
    for (package, spec) in expected {
        let key = Value::String(package.clone());
        let Some(entry) = dependencies.get_mut(&key).and_then(Value::as_mapping_mut) else {
            continue;
        };
        let specifier_key = Value::String("specifier".to_string());
        let Some(actual) = entry.get(&specifier_key).and_then(Value::as_str) else {
            continue;
        };
        if actual != spec && references_same_bundled_artifact(actual, spec) {
            entry.insert(specifier_key, Value::String(spec.clone()));
            dirty = true;
        }
    }
    if !dirty {
        return Ok(content.to_string());
    }
    serde_yaml::to_string(&lock)
        .map_err(|error| format!("BUNDLED_PLUGIN_LOCK_RENDER_FAILED: {error}"))
}

#[cfg(not(windows))]
fn replace_manifest_file(temp: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(temp, path)
}

#[cfg(windows)]
fn replace_manifest_file(temp: &Path, path: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };

    let temp_wide: Vec<u16> = temp.as_os_str().encode_wide().chain(Some(0)).collect();
    let path_wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let moved = unsafe {
        MoveFileExW(
            temp_wide.as_ptr(),
            path_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if moved == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn write_manifest_atomically(path: &Path, rendered: &str) -> Result<(), String> {
    use std::io::Write;

    let temp = path.with_extension(format!("json.bundled.{}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(rendered.as_bytes())?;
        file.sync_all()?;
        drop(file);
        replace_manifest_file(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!(
            "BUNDLED_PLUGIN_MANIFEST_WRITE_FAILED: {}: {error}",
            path.display(),
        ));
    }
    Ok(())
}

pub(super) fn write_support_dependencies(
    app_handle: &AppHandle,
    support: &HashMap<String, String>,
) -> Result<(), String> {
    if support.is_empty() {
        return Ok(());
    }
    let path = profile_dir(app_handle).join("package.json");
    let content = std::fs::read_to_string(&path).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_MANIFEST_READ_FAILED: {}: {error}",
            path.display(),
        )
    })?;
    let rendered = merge_support_dependencies(&content, support)?;
    if rendered == content {
        return Ok(());
    }
    write_manifest_atomically(&path, &rendered)
}

/// 卸载随包主插件后，清除它仍拥有的支持依赖与全局 overrides。
///
/// 只移除值仍等于 HanaMesh 相对 spec 的条目；用户手工改写过的依赖或 override
/// 保留。稳定 tgz 缓存留在 profile 内，供重装或同闭包复用，不参与插件发现。
pub(super) fn cleanup_bundled_install(app_handle: &AppHandle, id: &str) -> Result<(), String> {
    let presets = crate::service::plugin::preset::load_presets(app_handle);
    let Some(preset) = presets
        .iter()
        .find(|preset| preset.id == id || preset.package.as_deref() == Some(id))
    else {
        return Ok(());
    };
    let Some(bundle) = preset.bundled.as_ref() else {
        return Ok(());
    };
    if bundle.package != preset.id {
        return Err(format!(
            "BUNDLED_PLUGIN_PACKAGE_MISMATCH: preset {} declares package {}",
            preset.id, bundle.package,
        ));
    }
    let (overrides, support) = expected_bundled_mappings(bundle)?;
    let profile = profile_dir(app_handle);

    let manifest_path = profile.join("package.json");
    let manifest = std::fs::read_to_string(&manifest_path).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_MANIFEST_READ_FAILED: {}: {error}",
            manifest_path.display(),
        )
    })?;
    let cleaned_manifest = remove_support_dependencies(&manifest, &support)?;
    if cleaned_manifest != manifest {
        write_manifest_atomically(&manifest_path, &cleaned_manifest)?;
    }

    let workspace_path = profile.join("pnpm-workspace.yaml");
    let workspace = match std::fs::read_to_string(&workspace_path) {
        Ok(workspace) => workspace,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "BUNDLED_PLUGIN_WORKSPACE_READ_FAILED: {}: {error}",
                workspace_path.display(),
            ))
        }
    };
    let cleaned_workspace = remove_offline_overrides(&workspace, &overrides)?;
    if cleaned_workspace != workspace {
        std::fs::write(&workspace_path, cleaned_workspace).map_err(|error| {
            format!(
                "BUNDLED_PLUGIN_WORKSPACE_WRITE_FAILED: {}: {error}",
                workspace_path.display(),
            )
        })?;
    }
    Ok(())
}

/// 把 DSH 写入的绝对主 tgz spec 规范回 profile 相对值，保证克隆/移动自包含。
pub(super) fn finalize_bundled_specs(
    app_handle: &AppHandle,
    expected: &HashMap<String, String>,
) -> Result<(), String> {
    if expected.is_empty() {
        return Ok(());
    }
    let profile = profile_dir(app_handle);
    let manifest_path = profile.join("package.json");
    let manifest = std::fs::read_to_string(&manifest_path).map_err(|error| {
        format!(
            "BUNDLED_PLUGIN_MANIFEST_READ_FAILED: {}: {error}",
            manifest_path.display(),
        )
    })?;
    let normalized_manifest = normalize_direct_bundled_dependencies(&manifest, expected)?;
    if normalized_manifest != manifest {
        write_manifest_atomically(&manifest_path, &normalized_manifest)?;
    }

    let lock_path = profile.join("pnpm-lock.yaml");
    let lock = match std::fs::read_to_string(&lock_path) {
        Ok(lock) => lock,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "BUNDLED_PLUGIN_LOCK_READ_FAILED: {}: {error}",
                lock_path.display(),
            ))
        }
    };
    let normalized_lock = normalize_bundled_lockfile(&lock, expected)?;
    if normalized_lock != lock {
        std::fs::write(&lock_path, normalized_lock).map_err(|error| {
            format!(
                "BUNDLED_PLUGIN_LOCK_WRITE_FAILED: {}: {error}",
                lock_path.display(),
            )
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::plugin::preset::{BundledArtifactInfo, BundledPluginInfo};
    use std::collections::HashMap;

    fn write_test_tgz(path: &Path, contents: &[u8]) -> String {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut archive = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(contents.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        archive
            .append_data(&mut header, "package/fixture.txt", contents)
            .unwrap();
        archive.into_inner().unwrap().finish().unwrap();
        let bytes = std::fs::read(path).unwrap();
        format!("{:x}", Sha256::digest(bytes))
    }

    #[test]
    fn bundled_tarball_spec_is_profile_relative() {
        assert_eq!(
            bundled_profile_spec("core.tgz").unwrap(),
            "file:./.hanamesh-bundles/core.tgz",
        );
        assert!(bundled_profile_spec("../core.tgz").is_err());
    }

    #[test]
    fn suite_upgrade_pins_existing_vibe_and_oauth_without_dropping_bundles() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let profile =
            std::env::temp_dir().join(format!("hanamesh-suite-preserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).unwrap();
        let manifest = serde_json::json!({
            "dependencies": {
                "hanamesh-core": "file:./.hanamesh-bundles/old-core.tgz",
                "@hanamesh/app-vibe-trading": "0.1.0-rc.34",
                "dsh-coding-subscription-oauth": "0.8.5"
            },
            "dsh": {"profile": {"bundles": [
                "hanamesh-core", "@hanamesh/app-vibe-trading", "dsh-coding-subscription-oauth"
            ]}}
        });
        std::fs::write(profile.join("package.json"), manifest.to_string()).unwrap();

        let overrides = prepare_suite_existing_dependencies_at(
            &profile,
            &[root.join("resources")],
            &HashMap::new(),
        )
        .unwrap();
        let after: serde_json::Value =
            serde_json::from_slice(&std::fs::read(profile.join("package.json")).unwrap()).unwrap();
        assert_eq!(
            after["dsh"]["profile"]["bundles"],
            manifest["dsh"]["profile"]["bundles"]
        );
        assert_eq!(
            after["dependencies"]["@hanamesh/app-vibe-trading"],
            "file:./.hanamesh-bundles/hanamesh-app-vibe-trading-0.1.0-rc.34.tgz"
        );
        assert_eq!(
            after["dependencies"]["dsh-coding-subscription-oauth"],
            "file:./.hanamesh-bundles/dsh-coding-subscription-oauth-0.8.5.tgz"
        );
        assert_eq!(
            overrides["dsh-coding-oauth-core"],
            "file:./.hanamesh-bundles/dsh-coding-oauth-core-0.1.2.tgz"
        );
        assert_eq!(
            overrides["undici"],
            "file:./.hanamesh-bundles/undici-7.29.0.tgz"
        );
        assert!(profile
            .join(".hanamesh-bundles/undici-7.29.0.tgz")
            .is_file());
        let _ = std::fs::remove_dir_all(profile);
    }

    #[test]
    fn suite_upgrade_rejects_unclosed_registry_dependency_without_manifest_mutation() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let profile =
            std::env::temp_dir().join(format!("hanamesh-suite-unclosed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).unwrap();
        let manifest = r#"{"dependencies":{"hanamesh-core":"file:./old.tgz","another-plugin":"1.2.3"},"dsh":{"profile":{"bundles":["hanamesh-core","another-plugin"]}}}"#;
        std::fs::write(profile.join("package.json"), manifest).unwrap();

        let error = prepare_suite_existing_dependencies_at(
            &profile,
            &[root.join("resources")],
            &HashMap::new(),
        )
        .unwrap_err();
        assert!(error.contains("SUITE_LOCAL_CLOSURE_UNAVAILABLE"));
        assert!(error.contains("another-plugin"));
        assert_eq!(
            std::fs::read_to_string(profile.join("package.json")).unwrap(),
            manifest
        );
        let _ = std::fs::remove_dir_all(profile);
    }

    #[test]
    fn upgrading_core_does_not_load_its_app_host_twice_from_a_legacy_profile() {
        let suite = BundledPluginInfo {
            package: "hanamesh-core".to_string(),
            artifact: "core.tgz".to_string(),
            sha256: "0".repeat(64),
            overrides: HashMap::from([(
                "@hanamesh/dsh-app-host".to_string(),
                BundledArtifactInfo {
                    artifact: "app-host.tgz".to_string(),
                    sha256: "0".repeat(64),
                },
            )]),
            support_dependencies: HashMap::new(),
        };
        let before = serde_json::json!({
            "dependencies": {
                "hanamesh-core": "file:./.hanamesh-bundles/core.tgz",
                "@hanamesh/dsh-app-host": "file:./.hanamesh-bundles/app-host.tgz"
            },
            "dsh": {"profile": {"bundles": [
                "@deepseek-ai/dsh-base", "hanamesh-core",
                "@hanamesh/app-vibe-trading", "@hanamesh/dsh-app-host"
            ]}}
        });
        let rendered =
            remove_bundled_override_root_entries(&before.to_string(), &[suite.clone()]).unwrap();
        let after: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            after["dsh"]["profile"]["bundles"],
            serde_json::json!([
                "@deepseek-ai/dsh-base",
                "hanamesh-core",
                "@hanamesh/app-vibe-trading"
            ])
        );
        assert_eq!(after["dependencies"], before["dependencies"]);
        assert_eq!(
            remove_bundled_override_root_entries(&rendered, &[suite]).unwrap(),
            rendered,
        );
    }

    #[test]
    fn standalone_app_host_is_preserved_when_core_is_not_an_active_bundle() {
        let suite = BundledPluginInfo {
            package: "hanamesh-core".to_string(),
            artifact: "core.tgz".to_string(),
            sha256: "0".repeat(64),
            overrides: HashMap::from([(
                "@hanamesh/dsh-app-host".to_string(),
                BundledArtifactInfo {
                    artifact: "app-host.tgz".to_string(),
                    sha256: "0".repeat(64),
                },
            )]),
            support_dependencies: HashMap::new(),
        };
        let before = serde_json::json!({
            "dependencies": {"@hanamesh/dsh-app-host": "0.1.0-rc.36"},
            "dsh": {"profile": {"bundles": ["@hanamesh/dsh-app-host"]}}
        });
        assert_eq!(
            remove_bundled_override_root_entries(&before.to_string(), &[suite]).unwrap(),
            before.to_string(),
        );
    }

    #[test]
    fn offline_overrides_preserve_workspace_settings_and_are_idempotent() {
        let base = "packages:\n  - .\nnodeLinker: hoisted\nallowBuilds:\n  esbuild: true\n";
        let overrides = HashMap::from([
            (
                "hanamesh-usage".to_string(),
                "file:///profile/.hanamesh-bundles/hanamesh-usage.tgz".to_string(),
            ),
            (
                "@hanamesh/dsh-app-host".to_string(),
                "file:///profile/.hanamesh-bundles/app-host.tgz".to_string(),
            ),
        ]);
        let rendered = merge_offline_overrides(base, &overrides).unwrap();
        let doc: serde_yaml::Value = serde_yaml::from_str(&rendered).unwrap();
        assert!(doc.get("packages").is_some());
        assert_eq!(doc["allowBuilds"]["esbuild"], serde_yaml::Value::Bool(true));
        assert_eq!(
            doc["overrides"]["hanamesh-usage"],
            serde_yaml::Value::String(
                "file:///profile/.hanamesh-bundles/hanamesh-usage.tgz".to_string(),
            ),
        );
        assert_eq!(
            merge_offline_overrides(&rendered, &overrides).unwrap(),
            rendered
        );
    }

    #[test]
    fn bundled_artifact_digest_is_enforced() {
        let dir = std::env::temp_dir().join(format!(
            "hanamesh-offline-artifact-test-{}",
            std::process::id(),
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let artifact = dir.join("artifact.tgz");
        std::fs::write(&artifact, b"trusted artifact").unwrap();
        let expected = "29dcd450ef0324ad1a5a65092c7c36a05d064b549c08d32b5583675e78cea936";
        verify_bundled_artifact(&artifact, expected).unwrap();
        let error = verify_bundled_artifact(&artifact, &"0".repeat(64)).unwrap_err();
        assert!(error.starts_with("BUNDLED_PLUGIN_INTEGRITY_FAILED"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn verified_artifact_is_materialized_into_stable_profile_storage() {
        let dir = std::env::temp_dir().join(format!(
            "hanamesh-offline-materialize-test-{}",
            std::process::id(),
        ));
        let source = dir.join("resources/core.tgz");
        let target = dir.join("profile/.hanamesh-bundles/core.tgz");
        let digest = write_test_tgz(&source, b"trusted artifact");
        let expected = std::fs::read(&source).unwrap();

        materialize_verified_artifact(&source, &target, &digest).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), expected);

        std::fs::write(&target, b"corrupt stale bytes").unwrap();
        materialize_verified_artifact(&source, &target, &digest).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), expected);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn bundled_suite_prepares_local_main_spec_and_dependency_overrides() {
        let dir = std::env::temp_dir().join(format!(
            "hanamesh-offline-suite-test-{}",
            std::process::id(),
        ));
        let resources = dir.join("resources");
        let artifacts = resources.join("first-party-plugins");
        let profile = dir.join("profile");
        std::fs::create_dir_all(&artifacts).unwrap();
        let digest = write_test_tgz(&artifacts.join("core.tgz"), b"trusted artifact");
        write_test_tgz(&artifacts.join("usage.tgz"), b"trusted artifact");
        let bundle = BundledPluginInfo {
            package: "hanamesh-core".to_string(),
            artifact: "core.tgz".to_string(),
            sha256: digest.clone(),
            overrides: HashMap::from([(
                "hanamesh-usage".to_string(),
                BundledArtifactInfo {
                    artifact: "usage.tgz".to_string(),
                    sha256: digest,
                },
            )]),
            support_dependencies: HashMap::new(),
        };

        let prepared = prepare_bundled_install_at(&resources, &profile, &bundle).unwrap();
        assert_eq!(prepared.spec, "file:./.hanamesh-bundles/core.tgz");
        assert_eq!(
            prepared.overrides["hanamesh-usage"],
            "file:./.hanamesh-bundles/usage.tgz"
        );
        assert!(profile.join(".hanamesh-bundles/core.tgz").is_file());
        assert!(profile.join(".hanamesh-bundles/usage.tgz").is_file());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn support_dependencies_are_root_dependencies_without_becoming_bundles() {
        let input = r#"{
  "name": "dsh-profile-tauri",
  "private": true,
  "dependencies": { "dsh-tauri": "link:/app/dsh-tauri" },
  "dsh": { "profile": { "bundles": ["@deepseek-ai/dsh-base", "dsh-tauri"] } }
}"#;
        let support = HashMap::from([
            (
                "@hanamesh/lib-provision".to_string(),
                "file:///profile/.hanamesh-bundles/lib-provision.tgz".to_string(),
            ),
            (
                "zod".to_string(),
                "file:///profile/.hanamesh-bundles/zod.tgz".to_string(),
            ),
        ]);
        let rendered = merge_support_dependencies(input, &support).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            manifest["dependencies"]["@hanamesh/lib-provision"],
            support["@hanamesh/lib-provision"],
        );
        assert_eq!(manifest["dependencies"]["zod"], support["zod"]);
        assert_eq!(
            manifest["dsh"]["profile"]["bundles"],
            serde_json::json!(["@deepseek-ai/dsh-base", "dsh-tauri"]),
        );
        assert_eq!(
            merge_support_dependencies(&rendered, &support).unwrap(),
            rendered
        );
    }

    #[test]
    fn cleanup_removes_only_support_dependencies_still_owned_by_bundle() {
        let input = r#"{
  "name": "dsh-profile-tauri",
  "dependencies": {
    "@hanamesh/lib-provision": "file:///profile/.hanamesh-bundles/lib-provision.tgz",
    "zod": "^4.5.4",
    "user-plugin": "1.0.0"
  }
}"#;
        let expected = HashMap::from([
            (
                "@hanamesh/lib-provision".to_string(),
                "file:///profile/.hanamesh-bundles/lib-provision.tgz".to_string(),
            ),
            (
                "zod".to_string(),
                "file:///profile/.hanamesh-bundles/zod.tgz".to_string(),
            ),
        ]);

        let rendered = remove_support_dependencies(input, &expected).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert!(manifest["dependencies"]
            .get("@hanamesh/lib-provision")
            .is_none());
        assert_eq!(manifest["dependencies"]["zod"], "^4.5.4");
        assert_eq!(manifest["dependencies"]["user-plugin"], "1.0.0");
    }

    #[test]
    fn cleanup_removes_only_offline_overrides_still_owned_by_bundle() {
        let input = "packages:\n  - .\noverrides:\n  hanamesh-usage: file:///profile/.hanamesh-bundles/usage.tgz\n  zod: ^4.5.4\n  user-package: 2.0.0\nnodeLinker: hoisted\n";
        let expected = HashMap::from([
            (
                "hanamesh-usage".to_string(),
                "file:///profile/.hanamesh-bundles/usage.tgz".to_string(),
            ),
            (
                "zod".to_string(),
                "file:///profile/.hanamesh-bundles/zod.tgz".to_string(),
            ),
        ]);

        let rendered = remove_offline_overrides(input, &expected).unwrap();
        let workspace: serde_yaml::Value = serde_yaml::from_str(&rendered).unwrap();
        assert!(workspace["overrides"].get("hanamesh-usage").is_none());
        assert_eq!(workspace["overrides"]["zod"], "^4.5.4");
        assert_eq!(workspace["overrides"]["user-package"], "2.0.0");
        assert_eq!(workspace["nodeLinker"], "hoisted");
    }

    #[test]
    fn finalize_normalizes_dsh_absolute_main_spec_without_touching_user_values() {
        let expected = HashMap::from([(
            "hanamesh-core".to_string(),
            "file:./.hanamesh-bundles/core.tgz".to_string(),
        )]);
        let manifest = r#"{"dependencies":{"hanamesh-core":"file:/old/profile/.hanamesh-bundles/core.tgz","user-plugin":"file:/old/profile/other.tgz"}}"#;
        let rendered = normalize_direct_bundled_dependencies(manifest, &expected).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            value["dependencies"]["hanamesh-core"],
            "file:./.hanamesh-bundles/core.tgz"
        );
        assert_eq!(
            value["dependencies"]["user-plugin"],
            "file:/old/profile/other.tgz"
        );
    }

    #[test]
    fn finalize_normalizes_only_owned_lock_importer_specifier() {
        let expected = HashMap::from([(
            "hanamesh-core".to_string(),
            "file:./.hanamesh-bundles/core.tgz".to_string(),
        )]);
        let lock = "lockfileVersion: '9.0'\nimporters:\n  .:\n    dependencies:\n      hanamesh-core:\n        specifier: file:/old/profile/.hanamesh-bundles/core.tgz\n        version: file:.hanamesh-bundles/core.tgz\n      user-plugin:\n        specifier: file:/old/profile/other.tgz\n        version: file:other.tgz\n";
        let rendered = normalize_bundled_lockfile(lock, &expected).unwrap();
        let value: Value = serde_yaml::from_str(&rendered).unwrap();
        assert_eq!(
            value["importers"]["."]["dependencies"]["hanamesh-core"]["specifier"],
            "file:./.hanamesh-bundles/core.tgz"
        );
        assert_eq!(
            value["importers"]["."]["dependencies"]["user-plugin"]["specifier"],
            "file:/old/profile/other.tgz"
        );
    }
}
