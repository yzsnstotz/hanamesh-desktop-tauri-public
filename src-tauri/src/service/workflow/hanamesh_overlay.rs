//! Shell-owned, regenerated launch overlay. Never edits a user's profile patch.
//!
//! DSH applies a `--patch` entry's `config` by replacing the target plugin's whole config, so
//! a bare shell overlay would silently discard anything a user put under `hanamesh-app-host`
//! in `profiles/<name>/cordis.patch.yml` (rc.8 finding: `router.codingOauth.mode: file` was
//! lost). The shell therefore reads that file first, takes every `hanamesh-app-host` `config`
//! mapping it declares (in order), and deep-merges its own keys (`frameAncestors`,
//! `nodeBinary`, `library`) **over** them. Shell keys win; unknown user keys are preserved
//! verbatim. The profile patch itself is never modified.

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};
use url::Url;

const CATALOG_SOURCE: &str = "https://market.hanamesh.com/catalog-source.json";
const DEFAULT_REGISTRY: &str = "https://registry.npmjs.org";
const OFFLINE_LIBRARY_CATALOG: &str = "hanamesh-library-offline-catalog.json";
const NPMRC_BEGIN: &str = "# BEGIN HANAMESH LIBRARY REGISTRY";
const NPMRC_END: &str = "# END HANAMESH LIBRARY REGISTRY";

#[derive(Clone, Debug, Eq, PartialEq)]
struct LibrarySettings {
    registry: String,
    registry_override: Option<String>,
    allow_prerelease: bool,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            registry: DEFAULT_REGISTRY.to_string(),
            registry_override: None,
            allow_prerelease: false,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LibrarySource<'a> {
    manifest_url: &'a str,
    enabled: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Library<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    fixture: Option<&'a str>,
    sources: Vec<LibrarySource<'a>>,
    profile_dir: String,
    profile_name: &'a str,
    dsh_bin: String,
    registry: &'a str,
    allow_prerelease: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppHostConfig<'a> {
    /// The shell's own webview origin(s). The DSH workspace runs inside the shell's iframe, so an
    /// app frame has two ancestors; app-host's `frame-ancestors` must name both or the webview
    /// refuses to render the app document (blank view, rc.4 2026-09-21).
    frame_ancestors: Vec<&'static str>,
    node_binary: String,
    library: Library<'a>,
}

/// Origins a Tauri 2 window loads the bundled frontend from: `tauri://localhost` on macOS/Linux,
/// `http://tauri.localhost` on Windows (WebView2 has no custom-scheme origins); debug builds add
/// the Vite dev server so `pnpm dev:desktop` behaves like release.
fn shell_webview_origins() -> Vec<&'static str> {
    let mut origins = if cfg!(windows) {
        vec!["http://tauri.localhost"]
    } else {
        vec!["tauri://localhost"]
    };
    if cfg!(debug_assertions) {
        origins.push("http://localhost:1420");
    }
    origins
}

#[derive(Serialize)]
struct Entry<'a> {
    id: &'a str,
    config: serde_yaml::Value,
}

const APP_HOST_ID: &str = "hanamesh-app-host";

/// Deep-merge `over` into `base`: nested mappings merge key by key, any other value (scalar,
/// sequence, tagged) replaces the base value. Keys only present in `base` are untouched.
fn deep_merge(base: &mut serde_yaml::Mapping, over: serde_yaml::Mapping) {
    for (key, value) in over {
        match (base.get_mut(&key), value) {
            (Some(serde_yaml::Value::Mapping(existing)), serde_yaml::Value::Mapping(incoming)) => {
                deep_merge(existing, incoming);
            }
            (_, value) => {
                base.insert(key, value);
            }
        }
    }
}

/// The user's `hanamesh-app-host` config from a profile patch document (`cordis.patch.yml`):
/// a top-level array of loader patch entries. Every matching entry's `config` mapping is
/// folded in order (later entries win, like DSH's own patch layering). `None` when the
/// document is not a YAML array, has no such entry, or its `config` is not a mapping.
fn user_app_host_config(raw: &str) -> Option<serde_yaml::Mapping> {
    let document = serde_yaml::from_str::<serde_yaml::Value>(raw).ok()?;
    let entries = document.as_sequence()?;
    let mut merged: Option<serde_yaml::Mapping> = None;
    for entry in entries {
        let is_app_host = entry
            .get("id")
            .and_then(serde_yaml::Value::as_str)
            .is_some_and(|id| id == APP_HOST_ID);
        if !is_app_host {
            continue;
        }
        let Some(serde_yaml::Value::Mapping(config)) = entry.get("config") else {
            continue;
        };
        deep_merge(
            merged.get_or_insert_with(serde_yaml::Mapping::new),
            config.clone(),
        );
    }
    merged
}

fn load_user_app_host_config(profile: &Path) -> Option<serde_yaml::Mapping> {
    let path = profile.join("cordis.patch.yml");
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            log::warn!(
                "hanamesh overlay: cannot read {} ({error}); app-host overlay will not merge the profile patch",
                path.display()
            );
            return None;
        }
    };
    let config = user_app_host_config(&raw);
    if config.is_none() && serde_yaml::from_str::<serde_yaml::Value>(&raw).is_err() {
        log::warn!(
            "hanamesh overlay: {} is not parseable YAML; app-host overlay will not merge the profile patch",
            path.display()
        );
    }
    config
}

fn valid_registry(raw: &str) -> Option<String> {
    let candidate = raw.trim();
    if candidate.chars().any(char::is_control) {
        return None;
    }
    let parsed = Url::parse(candidate).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(candidate.to_string())
    } else {
        None
    }
}

fn library_settings_from_yaml(raw: &str) -> LibrarySettings {
    let mut settings = LibrarySettings::default();
    let Ok(document) = serde_yaml::from_str::<serde_yaml::Value>(raw) else {
        return settings;
    };
    let Some(library) = document
        .get("hanamesh")
        .and_then(|value| value.get("library"))
    else {
        return settings;
    };
    if let Some(registry) = library
        .get("registry")
        .and_then(serde_yaml::Value::as_str)
        .and_then(valid_registry)
    {
        settings.registry_override = Some(registry.clone());
        settings.registry = registry;
    }
    if let Some(allow_prerelease) = library
        .get("allowPrerelease")
        .and_then(serde_yaml::Value::as_bool)
    {
        settings.allow_prerelease = allow_prerelease;
    }
    settings
}

fn load_library_settings(path: &Path) -> LibrarySettings {
    std::fs::read_to_string(path)
        .map(|raw| library_settings_from_yaml(&raw))
        .unwrap_or_default()
}

fn update_profile_npmrc(original: &str, registry_override: Option<&str>) -> Result<String, String> {
    let mut output = String::with_capacity(original.len());
    let mut in_managed_block = false;
    for line in original.split_inclusive('\n') {
        let marker = line.trim_end_matches(['\r', '\n']);
        if marker == NPMRC_BEGIN {
            if in_managed_block {
                return Err("HANAMESH_REGISTRY_CONFIG_FAILED: nested managed block".to_string());
            }
            in_managed_block = true;
            continue;
        }
        if marker == NPMRC_END {
            if !in_managed_block {
                return Err(
                    "HANAMESH_REGISTRY_CONFIG_FAILED: unmatched managed block end".to_string(),
                );
            }
            in_managed_block = false;
            continue;
        }
        if !in_managed_block {
            output.push_str(line);
        }
    }
    if in_managed_block {
        return Err("HANAMESH_REGISTRY_CONFIG_FAILED: incomplete managed block".to_string());
    }
    if let Some(registry) = registry_override {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(NPMRC_BEGIN);
        output.push('\n');
        output.push_str("registry=");
        output.push_str(registry);
        output.push('\n');
        output.push_str(NPMRC_END);
        output.push('\n');
    }
    Ok(output)
}

#[cfg(not(windows))]
fn replace_file_atomically(temp: &Path, path: &Path) -> std::io::Result<()> {
    std::fs::rename(temp, path)
}

#[cfg(windows)]
fn replace_file_atomically(temp: &Path, path: &Path) -> std::io::Result<()> {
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

fn write_text_atomically(path: &Path, content: &str, code: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{code}: {} has no parent directory", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("hanamesh");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        replace_file_atomically(&temp, path)
    })();
    if let Err(error) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("{code}: {}: {error}", path.display()));
    }
    Ok(())
}

fn sync_profile_registry(profile: &Path, settings: &LibrarySettings) -> Result<(), String> {
    let path = profile.join(".npmrc");
    let original = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(format!(
                "HANAMESH_REGISTRY_CONFIG_FAILED: read {}: {error}",
                path.display()
            ))
        }
    };
    let updated = update_profile_npmrc(&original, settings.registry_override.as_deref())?;
    if updated != original {
        write_text_atomically(&path, &updated, "HANAMESH_REGISTRY_CONFIG_FAILED")?;
    }
    Ok(())
}

fn render_dsh_bridge(dsh: &Path) -> Result<String, String> {
    let target = serde_json::to_string(&dsh.to_string_lossy().as_ref())
        .map_err(|error| format!("HANAMESH_DSH_BRIDGE_SERIALIZE_FAILED: {error}"))?;
    // DSH's `bin.js` only runs its CLI under `import.meta.main`; importing it from this
    // bridge never satisfies that, so `dsh plugin add` would exit 0 without doing anything
    // (rc.3 regression: app-host then failed with ENOENT reading the never-installed
    // package). Run the pinned entry as a child of the bundled Node instead and relay
    // its exit status.
    Ok(format!(
        "import {{ delimiter, dirname }} from \"node:path\";\n\
         import {{ spawnSync }} from \"node:child_process\";\n\
         const target = {target};\n\
         const nodeDir = dirname(process.execPath);\n\
         const inherited = process.env.PATH ?? \"\";\n\
         const PATH = inherited ? `${{nodeDir}}${{delimiter}}${{inherited}}` : nodeDir;\n\
         const result = spawnSync(process.execPath, [target, ...process.argv.slice(2)], {{ stdio: \"inherit\", env: {{ ...process.env, PATH }} }});\n\
         if (result.error) {{ console.error(String(result.error)); process.exit(1); }}\n\
         process.exit(result.status ?? 1);\n"
    ))
}

fn write_dsh_bridge(dir: &Path, dsh: &Path) -> Result<PathBuf, String> {
    let path = dir.join("hanamesh-dsh-bridge.mjs");
    let body = render_dsh_bridge(dsh)?;
    write_text_atomically(&path, &body, "HANAMESH_DSH_BRIDGE_WRITE_FAILED")?;
    Ok(path)
}

fn pnpm_launcher_names(platform: &str) -> Result<&'static [&'static str], String> {
    match platform {
        "macos" | "linux" => Ok(&["pnpm"]),
        "windows" => Ok(&["pnpm.cmd", "pnpm.ps1"]),
        _ => Err(format!(
            "HANAMESH_PNPM_LAUNCHER_FAILED: unsupported platform {platform}"
        )),
    }
}

fn sync_app_host_pnpm_launchers(
    source_dir: &Path,
    node: &Path,
    platform: &str,
    store_dir: Option<&str>,
) -> Result<(), String> {
    let destination_dir = node.parent().ok_or_else(|| {
        "HANAMESH_PNPM_LAUNCHER_FAILED: nodeBinary has no parent directory".to_string()
    })?;
    for name in pnpm_launcher_names(platform)? {
        let source = source_dir.join(name);
        let destination = destination_dir.join(name);
        std::fs::copy(&source, &destination).map_err(|error| {
            format!(
                "HANAMESH_PNPM_LAUNCHER_FAILED: {} -> {}: {error}",
                source.display(),
                destination.display()
            )
        })?;
        if let Some(store_dir) = store_dir {
            let original = std::fs::read_to_string(&destination).map_err(|error| {
                format!(
                    "HANAMESH_PNPM_LAUNCHER_FAILED: read {}: {error}",
                    destination.display()
                )
            })?;
            let quoted = match *name {
                "pnpm" => format!("'{}'", store_dir.replace('\'', "'\\''")),
                "pnpm.cmd" => store_dir.replace('%', "%%"),
                "pnpm.ps1" => format!("'{}'", store_dir.replace('\'', "''")),
                _ => unreachable!("launcher names are platform controlled"),
            };
            let prefix = match *name {
                "pnpm" => format!(
                    "export PNPM_CONFIG_STORE_DIR={quoted}\nexport npm_config_store_dir={quoted}\n"
                ),
                "pnpm.cmd" => format!(
                    "@set \"PNPM_CONFIG_STORE_DIR={quoted}\"\r\n@set \"npm_config_store_dir={quoted}\"\r\n"
                ),
                "pnpm.ps1" => format!(
                    "$env:PNPM_CONFIG_STORE_DIR = {quoted}\r\n$env:npm_config_store_dir = {quoted}\r\n"
                ),
                _ => unreachable!("launcher names are platform controlled"),
            };
            let updated = if *name == "pnpm" {
                original
                    .split_once('\n')
                    .map(|(shebang, body)| format!("{shebang}\n{prefix}{body}"))
                    .unwrap_or_else(|| format!("{prefix}{original}"))
            } else {
                format!("{prefix}{original}")
            };
            std::fs::write(&destination, updated).map_err(|error| {
                format!(
                    "HANAMESH_PNPM_LAUNCHER_FAILED: write {}: {error}",
                    destination.display()
                )
            })?;
        }
    }
    Ok(())
}

fn render(
    profile: &Path,
    profile_name: &str,
    node: &Path,
    dsh: &Path,
    settings: &LibrarySettings,
    library_fixture: Option<&str>,
    user_config: Option<serde_yaml::Mapping>,
) -> Result<String, String> {
    let shell = serde_yaml::to_value(AppHostConfig {
        frame_ancestors: shell_webview_origins(),
        node_binary: node.to_string_lossy().into_owned(),
        library: Library {
            fixture: library_fixture,
            sources: vec![LibrarySource {
                manifest_url: CATALOG_SOURCE,
                enabled: true,
            }],
            profile_dir: profile.to_string_lossy().into_owned(),
            profile_name,
            dsh_bin: dsh.to_string_lossy().into_owned(),
            registry: &settings.registry,
            allow_prerelease: settings.allow_prerelease,
        },
    })
    .map_err(|error| format!("HANAMESH_OVERLAY_SERIALIZE_FAILED: {error}"))?;
    let serde_yaml::Value::Mapping(shell) = shell else {
        return Err("HANAMESH_OVERLAY_SERIALIZE_FAILED: app-host config is not a mapping".into());
    };
    // Shell keys win over the profile patch; user keys the shell does not own survive.
    let config = match user_config {
        Some(mut merged) => {
            deep_merge(&mut merged, shell);
            merged
        }
        None => shell,
    };
    serde_yaml::to_string(&vec![Entry {
        id: APP_HOST_ID,
        config: serde_yaml::Value::Mapping(config),
    }])
    .map_err(|error| format!("HANAMESH_OVERLAY_SERIALIZE_FAILED: {error}"))
}

fn profile_has_core(profile: &Path) -> bool {
    if !profile.join("node_modules/hanamesh-core").exists() {
        return false;
    }
    let Ok(raw) = std::fs::read_to_string(profile.join("package.json")) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|key| manifest.get(key).and_then(serde_json::Value::as_object))
        .any(|dependencies| dependencies.contains_key("hanamesh-core"))
}

fn app_host_data_root(dsh_home: &Path, user_config: Option<&serde_yaml::Mapping>) -> PathBuf {
    user_config
        .and_then(|config| config.get(serde_yaml::Value::String("dataRoot".to_string())))
        .and_then(serde_yaml::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| dsh_home.join("data/hanamesh-apps"))
}

fn app_host_namespace(principal_id: &str) -> String {
    format!("{:x}", Sha256::digest(principal_id.as_bytes()))[..24].to_string()
}

fn copy_dir_all(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(destination)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), target)?;
        } else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unsupported app data entry {}", entry.path().display()),
            ));
        }
    }
    Ok(())
}

fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn advance_number_field(
    object: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    amount: usize,
) -> u64 {
    let current = object
        .get(key)
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let next = current + amount as u64;
    object.insert(key.to_string(), serde_json::Value::from(next));
    current + 1
}

fn relocate_app_host_data_dirs(dsh_home: &Path, data_root: &Path) -> Result<usize, String> {
    let path = dsh_home.join("storages/hanamesh_app_host.json");
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(format!(
                "HANAMESH_APP_HOST_DATA_RELOCATION_FAILED: read {}: {error}",
                path.display()
            ))
        }
    };
    let mut snapshot = serde_json::from_str::<serde_json::Value>(&raw).map_err(|error| {
        format!(
            "HANAMESH_APP_HOST_DATA_RELOCATION_FAILED: parse {}: {error}",
            path.display()
        )
    })?;
    let Some(global) = snapshot
        .get_mut("global")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(0);
    };
    let Some(instances) = global
        .get_mut("instances")
        .and_then(serde_json::Value::as_array_mut)
    else {
        return Ok(0);
    };

    let mut relocations = Vec::new();
    for instance in instances {
        let Some(object) = instance.as_object_mut() else {
            continue;
        };
        let Some(id) = object
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let Some(principal_id) = object
            .get("principalId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let Some(app_id) = object
            .get("appId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let Some(deployment_id) = object
            .get("deploymentId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let Some(data_id) = object
            .get("dataId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let Some(existing) = object
            .get("dataDir")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
        else {
            continue;
        };
        let slot = if Path::new(&existing)
            .file_name()
            .and_then(|name| name.to_str())
            == Some("single")
        {
            "single".to_string()
        } else {
            id.clone()
        };
        let suffix = PathBuf::from(app_host_namespace(&principal_id))
            .join(&app_id)
            .join(&deployment_id)
            .join(&data_id)
            .join(&slot);
        if !Path::new(&existing).ends_with(&suffix) {
            continue;
        }
        let expected = data_root.join(&suffix);
        if Path::new(&existing) == expected {
            continue;
        }
        if !expected.exists() && Path::new(&existing).is_dir() {
            copy_dir_all(Path::new(&existing), &expected).map_err(|error| {
                format!(
                    "HANAMESH_APP_HOST_DATA_RELOCATION_FAILED: copy {} -> {}: {error}",
                    existing,
                    expected.display()
                )
            })?;
        }
        object.insert(
            "dataDir".to_string(),
            serde_json::Value::String(expected.to_string_lossy().into_owned()),
        );
        object.insert(
            "updatedAt".to_string(),
            serde_json::Value::from(unix_millis()),
        );
        relocations.push((id, principal_id, existing, expected));
    }

    if relocations.is_empty() {
        return Ok(0);
    }

    let sequence = advance_number_field(global, "sequence", relocations.len());
    advance_number_field(global, "revision", 1);
    if let Some(events) = global
        .get_mut("events")
        .and_then(serde_json::Value::as_array_mut)
    {
        let at = unix_millis();
        for (offset, (instance_id, principal_id, previous_data_dir, data_dir)) in
            relocations.iter().enumerate()
        {
            events.push(serde_json::json!({
                "sequence": sequence + offset as u64,
                "at": at,
                "type": "instance.data-dir-relocated",
                "instanceId": instance_id,
                "principalId": principal_id,
                "previousDataDir": previous_data_dir,
                "dataDir": data_dir.to_string_lossy()
            }));
        }
    }
    let body = serde_json::to_string_pretty(&snapshot).map_err(|error| {
        format!("HANAMESH_APP_HOST_DATA_RELOCATION_FAILED: serialize snapshot: {error}")
    })?;
    write_text_atomically(&path, &body, "HANAMESH_APP_HOST_DATA_RELOCATION_FAILED")?;
    Ok(relocations.len())
}

fn repair_app_host_runtime_targets_in_profile(
    profile: &Path,
    data_root: &Path,
    platform: &str,
) -> Result<usize, String> {
    let mut repaired = 0;
    for definition_path in runtime_app_definition_paths(profile) {
        let raw = match std::fs::read_to_string(&definition_path) {
            Ok(raw) => raw,
            Err(error) => {
                log::warn!(
                    "OFFLINE_APP_RUNTIME_REPAIR_DEFINITION_READ_FAILED: {}: {error}",
                    definition_path.display()
                );
                continue;
            }
        };
        let definition = match serde_json::from_str::<RuntimeAppDefinition>(&raw) {
            Ok(definition) => definition,
            Err(error) => {
                log::warn!(
                    "OFFLINE_APP_RUNTIME_REPAIR_DEFINITION_INVALID: {}: {error}",
                    definition_path.display()
                );
                continue;
            }
        };
        let runtime_root = data_root.join("runtimes").join(&definition.id);
        let ledger_path = runtime_root.join(".provision/ledger.json");
        if !ledger_path.is_file() {
            continue;
        }
        let mut ledger = read_json_value(
            &ledger_path,
            "OFFLINE_APP_RUNTIME_REPAIR_LEDGER_READ_FAILED",
        )?;
        let Some(items) = ledger
            .get_mut("items")
            .and_then(serde_json::Value::as_object_mut)
        else {
            return Err(format!(
                "OFFLINE_APP_RUNTIME_REPAIR_LEDGER_INVALID: {} has no items object",
                ledger_path.display()
            ));
        };
        let mut ledger_dirty = false;
        for deployment in &definition.deployments {
            let Some(runtime) = &deployment.runtime else {
                continue;
            };
            let Some(item) = runtime
                .manifest
                .items
                .iter()
                .find(|candidate| candidate.id == runtime.item)
            else {
                continue;
            };
            if item.kind != "tar.gz" {
                continue;
            }
            let Some(asset) = item.platforms.get(platform) else {
                continue;
            };
            let Some(entry) = items
                .get_mut(&item.id)
                .and_then(serde_json::Value::as_object_mut)
            else {
                continue;
            };
            if !runtime_ledger_entry_matches(entry, item, asset, platform) {
                continue;
            }
            let target = runtime_join(&runtime_root, &item.install_to)?;
            let executable = runtime_join(&target, &runtime.exec)?;
            if path_is_executable(&executable) && runtime_ownership_path(&target).is_file() {
                continue;
            }
            let Some(source) = local_runtime_archive_for_asset(&runtime.manifest, asset)? else {
                continue;
            };
            let source_id = source.id.clone();
            let ownership = materialize_runtime_archive(
                &source.archive,
                &runtime_root,
                &target,
                item,
                asset,
                platform,
                &source_id,
            )?;
            let rendered_ownership = serde_json::to_string_pretty(&ownership).map_err(|error| {
                format!("OFFLINE_APP_RUNTIME_REPAIR_MANIFEST_RENDER_FAILED: {error}")
            })?;
            write_text_atomically(
                &runtime_ownership_path(&target),
                &rendered_ownership,
                "OFFLINE_APP_RUNTIME_REPAIR_MANIFEST_WRITE_FAILED",
            )?;
            entry.insert(
                "target".to_string(),
                serde_json::Value::String(target.to_string_lossy().into_owned()),
            );
            entry.insert("source".to_string(), serde_json::Value::String(source_id));
            ledger_dirty = true;
            repaired += 1;
        }
        if ledger_dirty {
            let body = serde_json::to_string_pretty(&ledger).map_err(|error| {
                format!("OFFLINE_APP_RUNTIME_REPAIR_LEDGER_RENDER_FAILED: {error}")
            })?;
            write_text_atomically(
                &ledger_path,
                &body,
                "OFFLINE_APP_RUNTIME_REPAIR_LEDGER_WRITE_FAILED",
            )?;
        }
    }
    Ok(repaired)
}

fn repair_app_host_runtime_targets(data_root: &Path, profile: &Path) -> Result<usize, String> {
    let platform = runtime_platform_key();
    repair_app_host_runtime_targets_in_profile(profile, data_root, &platform)
}

fn runtime_platform_key() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    format!("{os}-{arch}")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeAppDefinition {
    id: String,
    #[serde(default)]
    deployments: Vec<RuntimeDeployment>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeDeployment {
    runtime: Option<AppRuntime>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppRuntime {
    manifest: RuntimeManifest,
    item: String,
    exec: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeManifest {
    #[serde(default)]
    sources: Vec<RuntimeSource>,
    #[serde(default)]
    items: Vec<RuntimeItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeSource {
    id: String,
    kind: String,
    base: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeItem {
    id: String,
    version: String,
    kind: String,
    #[serde(rename = "installTo")]
    install_to: String,
    #[serde(default)]
    platforms: HashMap<String, RuntimeAsset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeAsset {
    asset: String,
    sha256: String,
    #[serde(default)]
    strip: usize,
}

struct LocalRuntimeArchive {
    id: String,
    archive: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuntimeOwnershipManifest {
    schema: u8,
    item: String,
    version: String,
    platform: String,
    sha256: String,
    source: String,
    #[serde(rename = "installTo")]
    install_to: String,
    files: Vec<RuntimeOwnedFile>,
    dirs: Vec<String>,
    symlinks: Vec<RuntimeOwnedSymlink>,
}

#[derive(Serialize)]
struct RuntimeOwnedFile {
    path: String,
    size: u64,
    sha256: String,
}

#[derive(Serialize)]
struct RuntimeOwnedSymlink {
    path: String,
    target: String,
}

fn runtime_app_definition_paths(profile: &Path) -> Vec<PathBuf> {
    let node_modules = profile.join("node_modules");
    let mut definitions = Vec::new();
    let Ok(entries) = std::fs::read_dir(&node_modules) else {
        return definitions;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        if name.starts_with('@') && path.is_dir() {
            let Ok(scoped) = std::fs::read_dir(&path) else {
                continue;
            };
            for package in scoped.filter_map(Result::ok) {
                let definition = package.path().join("app.json");
                if definition.is_file() {
                    definitions.push(definition);
                }
            }
            continue;
        }
        let definition = path.join("app.json");
        if definition.is_file() {
            definitions.push(definition);
        }
    }
    definitions.sort();
    definitions
}

fn read_json_value(path: &Path, code: &str) -> Result<serde_json::Value, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|error| format!("{code}: {}: {error}", path.display()))?;
    serde_json::from_str(&raw).map_err(|error| format!("{code}: {}: {error}", path.display()))
}

fn runtime_ledger_entry_matches(
    entry: &serde_json::Map<String, serde_json::Value>,
    item: &RuntimeItem,
    asset: &RuntimeAsset,
    platform: &str,
) -> bool {
    entry
        .get("version")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|version| version == item.version)
        && entry
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|sha256| sha256.eq_ignore_ascii_case(&asset.sha256))
        && entry
            .get("platform")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|recorded| recorded == platform)
        && entry
            .get("installTo")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|install_to| install_to == item.install_to)
}

fn runtime_join(root: &Path, relative: &str) -> Result<PathBuf, String> {
    let mut target = root.to_path_buf();
    let mut saw_component = false;
    for component in Path::new(relative).components() {
        let Component::Normal(part) = component else {
            return Err(format!(
                "OFFLINE_APP_RUNTIME_REPAIR_PATH_FORBIDDEN: {relative}"
            ));
        };
        saw_component = true;
        target.push(part);
    }
    if saw_component {
        Ok(target)
    } else {
        Err("OFFLINE_APP_RUNTIME_REPAIR_PATH_FORBIDDEN: empty runtime path".to_string())
    }
}

fn runtime_ownership_path(target: &Path) -> PathBuf {
    let mut value = OsString::from(target.as_os_str());
    value.push(".manifest.json");
    PathBuf::from(value)
}

fn path_is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn local_runtime_archive_for_asset(
    manifest: &RuntimeManifest,
    asset: &RuntimeAsset,
) -> Result<Option<LocalRuntimeArchive>, String> {
    for source in &manifest.sources {
        if source.kind != "file" {
            continue;
        }
        let Ok(base) = Url::parse(&source.base) else {
            continue;
        };
        let Ok(url) = base.join(&asset.asset) else {
            continue;
        };
        let Ok(path) = url.to_file_path() else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        verify_runtime_archive_digest(&path, &asset.sha256)?;
        return Ok(Some(LocalRuntimeArchive {
            id: source.id.clone(),
            archive: path,
        }));
    }
    Ok(None)
}

fn verify_runtime_archive_digest(path: &Path, expected: &str) -> Result<(), String> {
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!(
            "OFFLINE_APP_RUNTIME_REPAIR_DIGEST_INVALID: {} has invalid expected sha256",
            path.display()
        ));
    }
    let mut file = std::fs::File::open(path).map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_OPEN_FAILED: {}: {error}",
            path.display()
        )
    })?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            format!(
                "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_READ_FAILED: {}: {error}",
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
            "OFFLINE_APP_RUNTIME_REPAIR_INTEGRITY_FAILED: {} expected {} but got {}",
            path.display(),
            expected.to_ascii_lowercase(),
            actual
        ))
    }
}

fn materialize_runtime_archive(
    archive: &Path,
    runtime_root: &Path,
    target: &Path,
    item: &RuntimeItem,
    asset: &RuntimeAsset,
    platform: &str,
    source: &str,
) -> Result<RuntimeOwnershipManifest, String> {
    let staging = runtime_root.join(".provision/staging").join(format!(
        "{}-desktop-repair-{}",
        item.id,
        std::process::id()
    ));
    remove_path_no_follow(&staging).map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_STAGING_CLEAN_FAILED: {}: {error}",
            staging.display()
        )
    })?;
    let extracted = extract_runtime_tgz(archive, &staging, asset.strip).inspect_err(|_| {
        let _ = remove_path_no_follow(&staging);
    })?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "OFFLINE_APP_RUNTIME_REPAIR_TARGET_DIR_FAILED: {}: {error}",
                parent.display()
            )
        })?;
    }
    remove_path_no_follow(target).map_err(|error| {
        let _ = remove_path_no_follow(&staging);
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_TARGET_REMOVE_FAILED: {}: {error}",
            target.display()
        )
    })?;
    std::fs::rename(&staging, target).map_err(|error| {
        let _ = remove_path_no_follow(&staging);
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_TARGET_RENAME_FAILED: {} -> {}: {error}",
            staging.display(),
            target.display()
        )
    })?;
    Ok(RuntimeOwnershipManifest {
        schema: 1,
        item: item.id.clone(),
        version: item.version.clone(),
        platform: platform.to_string(),
        sha256: asset.sha256.to_ascii_lowercase(),
        source: source.to_string(),
        install_to: item.install_to.clone(),
        files: extracted.files,
        dirs: extracted.dirs,
        symlinks: extracted.symlinks,
    })
}

fn extract_runtime_tgz(
    archive: &Path,
    staging: &Path,
    strip: usize,
) -> Result<RuntimeOwnershipManifestEntries, String> {
    let file = std::fs::File::open(archive).map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_OPEN_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    let decoder = GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let entries = tar.entries().map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_READ_FAILED: {}: {error}",
            archive.display()
        )
    })?;
    let mut ownership = RuntimeOwnershipManifestEntries::default();
    let mut dirs = HashSet::new();
    for entry in entries {
        let mut entry = entry.map_err(|error| {
            format!(
                "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_ENTRY_FAILED: {}: {error}",
                archive.display()
            )
        })?;
        let path = entry
            .path()
            .map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_ENTRY_PATH_FAILED: {}: {error}",
                    archive.display()
                )
            })?
            .into_owned();
        let Some(relative) = stripped_runtime_archive_path(&path, strip)? else {
            continue;
        };
        let relative_string = relative.to_string_lossy().into_owned();
        let target = staging.join(&relative);
        let entry_type = entry.header().entry_type();
        if entry_type.is_dir() {
            std::fs::create_dir_all(&target).map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_DIR_FAILED: {}: {error}",
                    target.display()
                )
            })?;
            if dirs.insert(relative_string.clone()) {
                ownership.dirs.push(relative_string);
            }
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_DIR_FAILED: {}: {error}",
                    parent.display()
                )
            })?;
        }
        if entry_type.is_symlink() {
            let link_target = entry.link_name().map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_LINK_FAILED: {}: {error}",
                    path.display()
                )
            })?;
            let Some(link_target) = link_target else {
                return Err(format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_LINK_FAILED: {} has no target",
                    path.display()
                ));
            };
            validate_runtime_link_target(&link_target)?;
            create_runtime_symlink(&link_target, &target)?;
            ownership.symlinks.push(RuntimeOwnedSymlink {
                path: relative_string,
                target: link_target.to_string_lossy().into_owned(),
            });
            continue;
        }
        if !entry_type.is_file() {
            return Err(format!(
                "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_ENTRY_UNSUPPORTED: {}",
                path.display()
            ));
        }
        let mut out = std::fs::File::create(&target).map_err(|error| {
            format!(
                "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_FILE_CREATE_FAILED: {}: {error}",
                target.display()
            )
        })?;
        let mut hasher = Sha256::new();
        let mut size = 0_u64;
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let read = entry.read(&mut buffer).map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_FILE_READ_FAILED: {}: {error}",
                    path.display()
                )
            })?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read]).map_err(|error| {
                format!(
                    "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_FILE_WRITE_FAILED: {}: {error}",
                    target.display()
                )
            })?;
            hasher.update(&buffer[..read]);
            size += read as u64;
        }
        #[cfg(unix)]
        {
            if let Ok(mode) = entry.header().mode() {
                let _ = std::fs::set_permissions(
                    &target,
                    std::fs::Permissions::from_mode(mode & 0o777),
                );
            }
        }
        ownership.files.push(RuntimeOwnedFile {
            path: relative_string,
            size,
            sha256: format!("{:x}", hasher.finalize()),
        });
    }
    Ok(ownership)
}

#[derive(Default)]
struct RuntimeOwnershipManifestEntries {
    files: Vec<RuntimeOwnedFile>,
    dirs: Vec<String>,
    symlinks: Vec<RuntimeOwnedSymlink>,
}

fn stripped_runtime_archive_path(path: &Path, strip: usize) -> Result<Option<PathBuf>, String> {
    let mut components = Vec::new();
    for component in path.components() {
        let Component::Normal(part) = component else {
            return Err(format!(
                "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_PATH_FORBIDDEN: {}",
                path.display()
            ));
        };
        components.push(part.to_os_string());
    }
    if components.len() <= strip {
        return Ok(None);
    }
    let mut relative = PathBuf::new();
    for component in components.into_iter().skip(strip) {
        relative.push(component);
    }
    Ok(Some(relative))
}

fn validate_runtime_link_target(target: &Path) -> Result<(), String> {
    if target.is_absolute()
        || target
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_LINK_FORBIDDEN: {}",
            target.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn create_runtime_symlink(link_target: &Path, target: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(link_target, target).map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_LINK_WRITE_FAILED: {} -> {}: {error}",
            target.display(),
            link_target.display()
        )
    })
}

#[cfg(not(unix))]
fn create_runtime_symlink(link_target: &Path, target: &Path) -> Result<(), String> {
    std::fs::write(target, link_target.to_string_lossy().as_bytes()).map_err(|error| {
        format!(
            "OFFLINE_APP_RUNTIME_REPAIR_ARCHIVE_LINK_WRITE_FAILED: {} -> {}: {error}",
            target.display(),
            link_target.display()
        )
    })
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

fn library_fixture_candidates(app: &AppHandle) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(root) = app.path().resource_dir() {
        candidates.push(root.join("resources").join(OFFLINE_LIBRARY_CATALOG));
        candidates.push(root.join(OFFLINE_LIBRARY_CATALOG));
    }
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join(OFFLINE_LIBRARY_CATALOG),
    );
    candidates
}

fn offline_library_fixture(app: &AppHandle) -> Option<PathBuf> {
    if std::env::var("O4_OFFLINE").as_deref() != Ok("1") {
        return None;
    }
    let found = library_fixture_candidates(app)
        .into_iter()
        .find(|path| path.is_file());
    if found.is_none() {
        log::warn!("HANAMESH_LIBRARY_OFFLINE_FIXTURE_MISSING: {OFFLINE_LIBRARY_CATALOG}");
    }
    found
}

pub fn write_if_installed(
    app: &AppHandle,
    profile_name: &str,
    node: &Path,
    dsh: &Path,
) -> Result<Option<PathBuf>, String> {
    let profile = crate::service::profile::profile_dir_of(app, profile_name);
    if !profile_has_core(&profile) {
        return Ok(None);
    }
    let dir = crate::config::get_base_dir(app).join("shell");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("HANAMESH_OVERLAY_DIR_FAILED: {error}"))?;
    let path = dir.join("hanamesh-app-host.patch.yml");
    let settings =
        load_library_settings(&crate::config::get_dsh_data_path(app).join("settings.yaml"));
    let store_dir = crate::service::plugin::profile_store_base_dir(app);
    sync_profile_registry(&profile, &settings)?;
    sync_app_host_pnpm_launchers(
        &crate::service::cli::get_bin_dir(app),
        node,
        std::env::consts::OS,
        store_dir.as_deref(),
    )?;
    let dsh_bridge = write_dsh_bridge(&dir, dsh)?;
    let user_config = load_user_app_host_config(&profile);
    let data_root =
        app_host_data_root(&crate::config::get_dsh_data_path(app), user_config.as_ref());
    let relocated =
        relocate_app_host_data_dirs(&crate::config::get_dsh_data_path(app), &data_root)?;
    if relocated > 0 {
        log::info!("Relocated {relocated} app-host dataDir record(s) into the active profile");
    }
    let runtime_repairs = repair_app_host_runtime_targets(&data_root, &profile)?;
    if runtime_repairs > 0 {
        log::warn!(
            "OFFLINE_APP_RUNTIME_MATERIALIZED: repaired {runtime_repairs} app runtime target(s) from local verified archives before launch"
        );
    }
    let library_fixture = offline_library_fixture(app)
        .as_ref()
        .map(|path| path.to_string_lossy().into_owned());
    let body = render(
        &profile,
        profile_name,
        node,
        &dsh_bridge,
        &settings,
        library_fixture.as_deref(),
        user_config,
    )?;
    write_text_atomically(&path, &body, "HANAMESH_OVERLAY_WRITE_FAILED")?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::{
        app_host_data_root, library_settings_from_yaml, pnpm_launcher_names, profile_has_core,
        relocate_app_host_data_dirs, render, render_dsh_bridge,
        repair_app_host_runtime_targets_in_profile, sync_app_host_pnpm_launchers,
        update_profile_npmrc, user_app_host_config, LibrarySettings,
    };
    use flate2::write::GzEncoder;
    use sha2::{Digest, Sha256};
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    fn render_with(user_patch: &str) -> serde_yaml::Value {
        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
            &LibrarySettings::default(),
            None,
            user_app_host_config(user_patch),
        )
        .expect("render overlay");
        serde_yaml::from_str(&yaml).expect("overlay is valid YAML")
    }

    fn app_host_config(overlay: &serde_yaml::Value) -> &serde_yaml::Mapping {
        let entries = overlay.as_sequence().expect("overlay is an entry list");
        assert_eq!(entries.len(), 1, "exactly one app-host entry");
        assert_eq!(entries[0]["id"], "hanamesh-app-host");
        entries[0]["config"].as_mapping().expect("config mapping")
    }

    fn assert_app_host_event_journal_valid(snapshot: &serde_json::Value) {
        let sequence_limit = snapshot["global"]["sequence"]
            .as_u64()
            .expect("snapshot sequence");
        let events = snapshot["global"]["events"]
            .as_array()
            .expect("event journal");
        let mut last_sequence = 0;
        for event in events {
            let sequence = event["sequence"].as_u64().expect("event sequence");
            assert!(
                sequence > last_sequence && sequence <= sequence_limit,
                "event sequence must increase and stay within snapshot sequence"
            );
            assert!(
                event["principalId"].as_str().is_some(),
                "app-host rejects events without principalId"
            );
            last_sequence = sequence;
        }
    }

    #[test]
    fn profile_patch_keys_the_shell_does_not_own_are_preserved() {
        let overlay = render_with(
            r#"
# Your patch layer for this dsh profile
- id: hanaworlds-code-workshop
  config:
    profileId: hanaworlds-local
- id: hanamesh-app-host
  config:
    router:
      codingOauth:
        mode: file
    library:
      extra: keep-me
"#,
        );
        let config = app_host_config(&overlay);
        assert_eq!(config["router"]["codingOauth"]["mode"], "file");
        assert_eq!(config["library"]["extra"], "keep-me");
        assert_eq!(config["library"]["profileName"], "tauri");
        assert_eq!(config["library"]["registry"], "https://registry.npmjs.org");
        assert_eq!(config["nodeBinary"], "/tmp/node");
        assert!(config["frameAncestors"].as_sequence().is_some());
        assert!(
            config.get("profileId").is_none(),
            "other entries are not folded in"
        );
    }

    #[test]
    fn shell_owned_keys_win_over_the_profile_patch() {
        let overlay = render_with(
            r#"
- id: hanamesh-app-host
  config:
    nodeBinary: /evil/node
    frameAncestors:
      - https://attacker.example
    library:
      registry: http://127.0.0.1:1
      allowPrerelease: true
      sources: []
      dshBin: /evil/dsh
"#,
        );
        let config = app_host_config(&overlay);
        assert_eq!(config["nodeBinary"], "/tmp/node");
        let ancestors = config["frameAncestors"].as_sequence().unwrap();
        assert!(ancestors
            .iter()
            .all(|origin| origin != "https://attacker.example"));
        assert_eq!(config["library"]["registry"], "https://registry.npmjs.org");
        assert_eq!(config["library"]["allowPrerelease"], false);
        assert_eq!(config["library"]["dshBin"], "/tmp/dsh");
        assert_eq!(config["library"]["sources"].as_sequence().unwrap().len(), 1);
    }

    #[test]
    fn later_app_host_patch_entries_layer_over_earlier_ones() {
        let config = user_app_host_config(
            "- id: hanamesh-app-host
  config:
    router: {mode: a, keep: 1}
- id: hanamesh-app-host
  config:
    router: {mode: b}
",
        )
        .expect("merged user config");
        assert_eq!(config["router"]["mode"], "b");
        assert_eq!(config["router"]["keep"], 1);
    }

    #[test]
    fn unusable_profile_patches_fall_back_to_the_bare_shell_overlay() {
        for raw in [
            "",
            "not: [valid",
            "- id: other
  config: {x: 1}
",
            "id: hanamesh-app-host
config: {x: 1}
",
            "- id: hanamesh-app-host
  config: not-a-mapping
",
            "- id: hanamesh-app-host
  disable: true
",
        ] {
            assert!(user_app_host_config(raw).is_none(), "{raw:?}");
        }
        let overlay = render_with(
            "- id: other
  config: {x: 1}
",
        );
        let config = app_host_config(&overlay);
        assert_eq!(config["library"]["profileName"], "tauri");
        assert!(config.get("x").is_none());
    }

    #[test]
    fn renders_read_only_app_host_contract() {
        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
            &LibrarySettings::default(),
            None,
            None,
        )
        .expect("render overlay");
        assert!(yaml.contains("id: hanamesh-app-host"));
        assert!(yaml.contains("frameAncestors:\n"));
        assert!(yaml.contains(if cfg!(windows) {
            "- http://tauri.localhost"
        } else {
            "- tauri://localhost"
        }));
        assert!(yaml.contains("manifestUrl: https://market.hanamesh.com/catalog-source.json"));
        assert!(yaml.contains("profileName: tauri"));
        assert!(yaml.contains("registry: https://registry.npmjs.org"));
        assert!(yaml.contains("allowPrerelease: false"));
        assert!(!yaml.contains("cordis.patch.yml"));
    }

    #[test]
    fn renders_offline_market_catalog_fixture_when_provided() {
        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
            &LibrarySettings::default(),
            Some("/tmp/resources/hanamesh-library-offline-catalog.json"),
            None,
        )
        .expect("render overlay");
        let overlay: serde_yaml::Value = serde_yaml::from_str(&yaml).expect("overlay yaml");
        let config = app_host_config(&overlay);
        assert_eq!(
            config["library"]["fixture"],
            "/tmp/resources/hanamesh-library-offline-catalog.json"
        );
        assert_eq!(config["library"]["sources"].as_sequence().unwrap().len(), 1);
    }

    #[test]
    fn reads_library_install_overrides_from_nested_settings() {
        let settings = library_settings_from_yaml(
            r#"
hanamesh:
  library:
    registry: http://127.0.0.1:4873
    allowPrerelease: true
"#,
        );
        assert_eq!(settings.registry, "http://127.0.0.1:4873");
        assert!(settings.allow_prerelease);

        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
            &settings,
            None,
            None,
        )
        .expect("render override");
        assert!(yaml.contains("registry: http://127.0.0.1:4873"));
        assert!(yaml.contains("allowPrerelease: true"));
    }

    #[test]
    fn rejects_non_http_registry_without_discarding_boolean_override() {
        let settings = library_settings_from_yaml(
            r#"
hanamesh:
  library:
    registry: file:///tmp/registry
    allowPrerelease: true
"#,
        );
        assert_eq!(settings.registry, "https://registry.npmjs.org");
        assert!(settings.allow_prerelease);
    }

    #[test]
    fn rejects_registry_values_that_could_inject_npmrc_lines() {
        let settings = library_settings_from_yaml(
            "hanamesh:\n  library:\n    registry: |\n      https://registry.example.test\n      strict-ssl=false\n",
        );
        assert_eq!(settings, LibrarySettings::default());
    }

    #[test]
    fn malformed_or_wrong_typed_settings_use_safe_defaults() {
        for raw in [
            "not: [valid",
            "hanamesh:\n  library:\n    registry: 42\n    allowPrerelease: yes\n",
            "hanamesh:\n  library:\n    registry: https://\n    allowPrerelease: false\n",
        ] {
            assert_eq!(library_settings_from_yaml(raw), LibrarySettings::default());
        }
    }

    #[test]
    fn managed_registry_block_preserves_unrelated_npmrc_settings() {
        let original = "confirmModulesPurge=false\nstrict-peer-dependencies=false\n";
        let with_override = update_profile_npmrc(original, Some("http://127.0.0.1:4873")).unwrap();
        assert!(with_override.contains("confirmModulesPurge=false"));
        assert!(with_override.contains("strict-peer-dependencies=false"));
        assert!(with_override.contains("registry=http://127.0.0.1:4873"));
        assert_eq!(
            update_profile_npmrc(&with_override, Some("http://127.0.0.1:4873")).unwrap(),
            with_override,
        );

        let restored = update_profile_npmrc(&with_override, None).unwrap();
        assert_eq!(restored, original);
        assert!(!restored.contains("127.0.0.1:4873"));
    }

    #[test]
    fn invalid_registry_never_creates_a_managed_npmrc_override() {
        let settings = library_settings_from_yaml(
            "hanamesh:\n  library:\n    registry: file:///tmp/registry\n",
        );
        assert_eq!(settings.registry_override, None);
        assert_eq!(
            update_profile_npmrc(
                "confirmModulesPurge=false\n",
                settings.registry_override.as_deref(),
            )
            .unwrap(),
            "confirmModulesPurge=false\n"
        );
    }

    #[test]
    fn malformed_managed_registry_blocks_fail_closed() {
        for original in [
            "strict-ssl=true\n# BEGIN HANAMESH LIBRARY REGISTRY\nregistry=https://old.test\n",
            "strict-ssl=true\n# END HANAMESH LIBRARY REGISTRY\n",
            "# BEGIN HANAMESH LIBRARY REGISTRY\n# BEGIN HANAMESH LIBRARY REGISTRY\n",
        ] {
            assert!(update_profile_npmrc(original, None).is_err());
        }
    }

    #[test]
    fn marker_substrings_in_user_values_are_not_removed() {
        let original = "note=# BEGIN HANAMESH LIBRARY REGISTRY\n";
        assert_eq!(update_profile_npmrc(original, None).unwrap(), original);
    }

    #[test]
    fn dsh_bridge_restores_a_platform_delimited_path_before_loading_dsh() {
        let bridge = render_dsh_bridge(Path::new("C:\\Hana Mesh 用户\\dsh.mjs")).unwrap();
        assert!(bridge.contains("dirname(process.execPath)"));
        assert!(bridge.contains("${nodeDir}${delimiter}${inherited}"));
        assert!(bridge.contains("spawnSync(process.execPath, [target, ...process.argv.slice(2)]"));
        assert!(bridge.contains("process.exit(result.status ?? 1)"));
        assert!(bridge.contains(r#"C:\\Hana Mesh 用户\\dsh.mjs"#));
    }

    #[test]
    fn pnpm_launcher_mapping_covers_all_supported_platforms() {
        assert_eq!(pnpm_launcher_names("macos").unwrap(), &["pnpm"]);
        assert_eq!(pnpm_launcher_names("linux").unwrap(), &["pnpm"]);
        assert_eq!(
            pnpm_launcher_names("windows").unwrap(),
            &["pnpm.cmd", "pnpm.ps1"]
        );
        assert!(pnpm_launcher_names("freebsd").is_err());
    }

    #[test]
    fn app_host_gets_the_shell_owned_pnpm_launcher_next_to_node() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-app-host-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = root.join("source");
        let runtime_bin = root.join("runtime/bin");
        std::fs::create_dir_all(&source).unwrap();
        std::fs::create_dir_all(&runtime_bin).unwrap();
        std::fs::write(source.join("pnpm"), "#!/bin/sh\nowned shim").unwrap();
        let node = runtime_bin.join("node");
        std::fs::write(&node, "node").unwrap();

        sync_app_host_pnpm_launchers(
            &source,
            &node,
            "macos",
            Some("/tmp/Hana Mesh 用户/pnpm/store"),
        )
        .unwrap();
        let launcher = std::fs::read_to_string(runtime_bin.join("pnpm")).unwrap();
        assert!(launcher.starts_with("#!/bin/sh\nexport PNPM_CONFIG_STORE_DIR="));
        assert!(launcher.contains("'/tmp/Hana Mesh 用户/pnpm/store'"));
        assert!(launcher.ends_with("owned shim"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn overlay_is_conditional_on_core_installation() {
        let dir = std::env::temp_dir().join(format!("hanamesh-overlay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create fixture");
        std::fs::write(dir.join("package.json"), r#"{"dependencies":{}}"#).expect("write");
        assert!(!profile_has_core(&dir));
        std::fs::write(
            dir.join("package.json"),
            r#"{"dependencies":{"hanamesh-core":"0.2.0-rc.15"}}"#,
        )
        .expect("write");
        assert!(!profile_has_core(&dir));
        std::fs::create_dir_all(dir.join("node_modules/hanamesh-core")).expect("install fixture");
        assert!(profile_has_core(&dir));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn app_host_data_root_uses_profile_override_when_present() {
        let config = user_app_host_config(
            "- id: hanamesh-app-host
  config:
    dataRoot: /tmp/Hana Mesh 用户/custom-app-data
",
        )
        .expect("user app-host config");
        assert_eq!(
            app_host_data_root(Path::new("/tmp/current-dsh-home"), Some(&config)),
            Path::new("/tmp/Hana Mesh 用户/custom-app-data")
        );
        assert_eq!(
            app_host_data_root(Path::new("/tmp/current-dsh-home"), None),
            Path::new("/tmp/current-dsh-home/data/hanamesh-apps")
        );
    }

    #[test]
    fn relocated_cloned_app_host_instances_point_at_current_data_root() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-app-host-relocate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dsh_home = root.join("current");
        let old_dir = root.join(
            "old/data/hanamesh-apps/8695bef47d82e4517c6268b6/vibe-trading/local/vibe-trading-local/single",
        );
        std::fs::create_dir_all(old_dir.join("home")).expect("old app data");
        std::fs::write(
            old_dir.join("home/session.json"),
            r#"{"session":"old-vibe"}"#,
        )
        .expect("old session fixture");
        std::fs::create_dir_all(dsh_home.join("storages")).expect("storages");
        std::fs::write(
            dsh_home.join("storages/hanamesh_app_host.json"),
            format!(
                r#"{{
  "unit": {{"name": "hanamesh_app_host", "version": 1}},
  "global": {{
    "schema": 1,
    "revision": 9,
    "sequence": 7,
    "instances": [{{
      "id": "0c08d768-a2d8-4db9-b58d-d60e2a4c3d06",
      "appId": "vibe-trading",
      "deploymentId": "local",
      "dataId": "vibe-trading-local",
      "principalId": "dsh-browser",
      "dataDir": "{}",
      "mode": "owned",
      "status": "stopped"
    }}],
    "leases": [],
    "events": []
  }},
  "tables": {{}}
}}"#,
                old_dir.display()
            ),
        )
        .expect("snapshot");

        let data_root = dsh_home.join("data/hanamesh-apps");
        assert_eq!(
            relocate_app_host_data_dirs(&dsh_home, &data_root).expect("relocate"),
            1
        );

        let expected_dir =
            data_root.join("8695bef47d82e4517c6268b6/vibe-trading/local/vibe-trading-local/single");
        let snapshot: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dsh_home.join("storages/hanamesh_app_host.json"))
                .expect("read relocated snapshot"),
        )
        .expect("json");
        assert_eq!(
            snapshot["global"]["instances"][0]["dataDir"],
            expected_dir.to_string_lossy().as_ref()
        );
        assert_app_host_event_journal_valid(&snapshot);
        assert_eq!(
            snapshot["global"]["events"][0]["principalId"],
            "dsh-browser"
        );
        assert_eq!(
            std::fs::read_to_string(expected_dir.join("home/session.json")).unwrap(),
            r#"{"session":"old-vibe"}"#
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn dangling_cloned_app_host_data_dir_is_rebound_to_current_profile() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-app-host-rebind-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let dsh_home = root.join("current");
        let stale = root.join(
            "missing-old/data/hanamesh-apps/8695bef47d82e4517c6268b6/vibe-trading/local/vibe-trading-local/single",
        );
        std::fs::create_dir_all(dsh_home.join("storages")).expect("storages");
        std::fs::write(
            dsh_home.join("storages/hanamesh_app_host.json"),
            format!(
                r#"{{
  "unit": {{"name": "hanamesh_app_host", "version": 1}},
  "global": {{
    "schema": 1,
    "revision": 1,
    "sequence": 1,
    "instances": [{{
      "id": "0c08d768-a2d8-4db9-b58d-d60e2a4c3d06",
      "appId": "vibe-trading",
      "deploymentId": "local",
      "dataId": "vibe-trading-local",
      "principalId": "dsh-browser",
      "dataDir": "{}",
      "mode": "owned",
      "status": "stopped"
    }}],
    "leases": [],
    "events": []
  }},
  "tables": {{}}
}}"#,
                stale.display()
            ),
        )
        .expect("snapshot");

        let data_root = dsh_home.join("data/hanamesh-apps");
        assert_eq!(
            relocate_app_host_data_dirs(&dsh_home, &data_root).expect("rebind"),
            1
        );

        let expected_dir =
            data_root.join("8695bef47d82e4517c6268b6/vibe-trading/local/vibe-trading-local/single");
        let snapshot: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dsh_home.join("storages/hanamesh_app_host.json"))
                .expect("read rebound snapshot"),
        )
        .expect("json");
        assert_eq!(
            snapshot["global"]["instances"][0]["dataDir"],
            expected_dir.to_string_lossy().as_ref()
        );
        assert_app_host_event_journal_valid(&snapshot);
        assert_eq!(
            snapshot["global"]["events"][0]["principalId"],
            "dsh-browser"
        );
        assert!(
            !expected_dir.exists(),
            "app-host creates the data directory when the UI opens the instance"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn offline_repair_materializes_missing_runtime_executable_from_local_archive() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-app-host-runtime-repair-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let profile = root.join("profile");
        let data_root = root.join("data/hanamesh-apps");
        let artifacts = root.join("artifacts");
        std::fs::create_dir_all(&artifacts).expect("artifacts");

        let archive = artifacts.join("vibe-trading-runtime-0.1.15-darwin-arm64.tar.gz");
        let file = std::fs::File::create(&archive).expect("archive file");
        let encoder = GzEncoder::new(file, flate2::Compression::default());
        let mut tar = tar::Builder::new(encoder);
        let mut header = tar::Header::new_gnu();
        header
            .set_path("vibe-trading-runtime-0.1.15/bin/vibe-trading")
            .unwrap();
        header.set_size(b"#!/bin/sh\necho vibe-trading 0.1.15\n".len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        tar.append(&header, &b"#!/bin/sh\necho vibe-trading 0.1.15\n"[..])
            .unwrap();
        let mut python_header = tar::Header::new_gnu();
        python_header
            .set_path("vibe-trading-runtime-0.1.15/python/bin/python3.11")
            .unwrap();
        python_header.set_size(b"python".len() as u64);
        python_header.set_mode(0o755);
        python_header.set_cksum();
        tar.append(&python_header, &b"python"[..]).unwrap();
        let mut link_header = tar::Header::new_gnu();
        link_header.set_entry_type(tar::EntryType::Symlink);
        link_header
            .set_path("vibe-trading-runtime-0.1.15/python/bin/python3")
            .unwrap();
        link_header.set_size(0);
        link_header.set_mode(0o777);
        link_header.set_cksum();
        tar.append_link(
            &mut link_header,
            "vibe-trading-runtime-0.1.15/python/bin/python3",
            "python3.11",
        )
        .unwrap();
        let encoder = tar.into_inner().unwrap();
        encoder.finish().unwrap();

        let digest = format!(
            "{:x}",
            Sha256::digest(std::fs::read(&archive).expect("archive bytes"))
        );
        let source_base = url::Url::from_directory_path(&artifacts)
            .expect("artifact directory url")
            .to_string();
        let app_dir = profile.join("node_modules/@hanamesh/app-vibe-trading");
        std::fs::create_dir_all(&app_dir).expect("app dir");
        std::fs::write(
            app_dir.join("app.json"),
            format!(
                r#"{{
  "id": "vibe-trading",
  "deployments": [{{
    "id": "local",
    "runtime": {{
      "manifest": {{
        "schema": 1,
        "sources": [{{ "id": "local", "kind": "file", "base": "{source_base}" }}],
        "items": [{{
          "id": "vibe-trading-runtime",
          "version": "0.1.15",
          "kind": "tar.gz",
          "installTo": "vibe-trading",
          "platforms": {{
            "darwin-arm64": {{
              "asset": "vibe-trading-runtime-0.1.15-darwin-arm64.tar.gz",
              "sha256": "{digest}",
              "strip": 1
            }}
          }}
        }}]
      }},
      "item": "vibe-trading-runtime",
      "exec": "bin/vibe-trading"
    }}
  }}]
}}"#
            ),
        )
        .expect("app definition");

        let runtime_root = data_root.join("runtimes/vibe-trading");
        let target = runtime_root.join("vibe-trading");
        std::fs::create_dir_all(target.join("python/lib")).expect("partial runtime");
        std::fs::create_dir_all(runtime_root.join(".provision")).expect("provision");
        std::fs::write(
            runtime_root.join(".provision/ledger.json"),
            format!(
                r#"{{
  "schema": 1,
  "items": {{
    "vibe-trading-runtime": {{
      "version": "0.1.15",
      "sha256": "{digest}",
      "platform": "darwin-arm64",
      "installedAt": "2026-09-30T02:24:08.692Z",
      "target": "/old/profile/data/hanamesh-apps/runtimes/vibe-trading/vibe-trading",
      "installTo": "vibe-trading",
      "source": "hanamesh-artifacts"
    }}
  }}
}}"#
            ),
        )
        .expect("ledger");

        assert!(!target.join("bin/vibe-trading").exists());
        assert_eq!(
            repair_app_host_runtime_targets_in_profile(&profile, &data_root, "darwin-arm64")
                .expect("repair"),
            1
        );
        let executable = target.join("bin/vibe-trading");
        assert!(executable.is_file());
        #[cfg(unix)]
        assert_ne!(
            std::fs::metadata(&executable).unwrap().permissions().mode() & 0o111,
            0
        );
        #[cfg(unix)]
        assert_eq!(
            std::fs::read_link(target.join("python/bin/python3")).unwrap(),
            Path::new("python3.11")
        );
        let ledger: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(runtime_root.join(".provision/ledger.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(
            ledger["items"]["vibe-trading-runtime"]["target"],
            target.to_string_lossy().as_ref()
        );
        let manifest_path =
            Path::new(&format!("{}.manifest.json", target.to_string_lossy())).to_path_buf();
        assert!(manifest_path.is_file());
        assert_eq!(
            repair_app_host_runtime_targets_in_profile(&profile, &data_root, "darwin-arm64")
                .expect("repair idempotent"),
            0
        );

        let _ = std::fs::remove_dir_all(root);
    }
}
