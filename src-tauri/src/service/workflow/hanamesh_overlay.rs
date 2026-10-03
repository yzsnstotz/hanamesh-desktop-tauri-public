//! Shell-owned, regenerated launch overlay. Never edits a user's profile patch.
//!
//! DSH applies a `--patch` entry's `config` by replacing the target plugin's whole config, so
//! a bare shell overlay would silently discard anything a user put under `hanamesh-app-host`
//! in `profiles/<name>/cordis.patch.yml` (rc.8 finding: `router.codingOauth.mode: file` was
//! lost). The shell therefore reads that file first, takes every `hanamesh-app-host` `config`
//! mapping it declares (in order), and deep-merges its own keys (`frameAncestors`,
//! `nodeBinary`, `library`) **over** them. Shell keys win; unknown user keys are preserved
//! verbatim. The profile patch itself is never modified.

use serde::Serialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::AppHandle;
use url::Url;

const CATALOG_SOURCE: &str = "https://market.hanamesh.com/catalog-source.json";
const DEFAULT_REGISTRY: &str = "https://registry.npmjs.org";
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
    app_dir: &Path,
    public_bin_dir: &Path,
    node: &Path,
    platform: &str,
    store_dir: Option<&str>,
) -> Result<(), String> {
    let destination_dir = node.parent().ok_or_else(|| {
        "HANAMESH_PNPM_LAUNCHER_FAILED: nodeBinary has no parent directory".to_string()
    })?;
    for name in pnpm_launcher_names(platform)? {
        let destination = destination_dir.join(name);
        let mut launcher =
            crate::service::cli::build_private_pnpm_launcher(app_dir, public_bin_dir, name)
                .ok_or_else(|| format!("HANAMESH_PNPM_LAUNCHER_FAILED: unknown launcher {name}"))?;
        if let Some(store_dir) = store_dir {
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
            launcher = if *name == "pnpm" {
                launcher
                    .split_once('\n')
                    .map(|(shebang, body)| format!("{shebang}\n{prefix}{body}"))
                    .unwrap_or_else(|| format!("{prefix}{launcher}"))
            } else {
                format!("{prefix}{launcher}")
            };
        }
        write_text_atomically(&destination, &launcher, "HANAMESH_PNPM_LAUNCHER_FAILED")?;
        #[cfg(unix)]
        if *name == "pnpm" {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&destination, std::fs::Permissions::from_mode(0o755))
                .map_err(|error| {
                    format!(
                        "HANAMESH_PNPM_LAUNCHER_FAILED: chmod {}: {error}",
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
    user_config: Option<serde_yaml::Mapping>,
) -> Result<String, String> {
    let shell = serde_yaml::to_value(AppHostConfig {
        frame_ancestors: shell_webview_origins(),
        node_binary: node.to_string_lossy().into_owned(),
        library: Library {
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
        &crate::config::get_base_dir(app),
        &crate::service::cli::get_bin_dir(app),
        node,
        std::env::consts::OS,
        store_dir.as_deref(),
    )?;
    let dsh_bridge = write_dsh_bridge(&dir, dsh)?;
    let user_config = load_user_app_host_config(&profile);
    let body = render(
        &profile,
        profile_name,
        node,
        &dsh_bridge,
        &settings,
        user_config,
    )?;
    write_text_atomically(&path, &body, "HANAMESH_OVERLAY_WRITE_FAILED")?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::{
        library_settings_from_yaml, pnpm_launcher_names, profile_has_core, render,
        render_dsh_bridge, sync_app_host_pnpm_launchers, update_profile_npmrc,
        user_app_host_config, LibrarySettings,
    };
    use std::path::Path;

    fn render_with(user_patch: &str) -> serde_yaml::Value {
        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
            &LibrarySettings::default(),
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
        let app_dir = root.join("app data");
        let public_bin = root.join("public bin");
        let runtime_bin = root.join("runtime/bin");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&public_bin).unwrap();
        std::fs::create_dir_all(&runtime_bin).unwrap();
        let node = runtime_bin.join("node");
        std::fs::write(&node, "node").unwrap();

        sync_app_host_pnpm_launchers(
            &app_dir,
            &public_bin,
            &node,
            "macos",
            Some("/tmp/Hana Mesh 用户/pnpm/store"),
        )
        .unwrap();
        let launcher = std::fs::read_to_string(runtime_bin.join("pnpm")).unwrap();
        assert!(launcher.starts_with("#!/bin/sh\nexport PNPM_CONFIG_STORE_DIR="));
        assert!(launcher.contains("'/tmp/Hana Mesh 用户/pnpm/store'"));
        assert!(launcher.contains("dependencies/pnpm/bin/pnpm.cjs"));
        assert!(launcher.contains("PUBLIC_BIN_DIR="));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn app_host_pnpm_launcher_survives_cli_off_cold_restart() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-app-host-cli-off-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app_dir = root.join("app data");
        let runtime_bin = root.join("runtime/bin");
        std::fs::create_dir_all(&app_dir).unwrap();
        std::fs::create_dir_all(&runtime_bin).unwrap();
        let node = runtime_bin.join("node");
        std::fs::write(&node, "node").unwrap();

        // No public CLI shim exists: the CLI-off setting removes it before cold restart.
        for _ in 0..2 {
            sync_app_host_pnpm_launchers(&app_dir, &root.join("public bin"), &node, "macos", None)
                .unwrap();
            let launcher = std::fs::read_to_string(runtime_bin.join("pnpm")).unwrap();
            assert!(launcher.contains("dependencies/pnpm/bin/pnpm.cjs"));
            assert!(launcher.contains("DSH_PNPM"));
        }
        assert!(!app_dir.join("pnpm").exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn private_pnpm_launcher_preserves_user_and_bundled_selection_across_cli_toggle() {
        use std::os::unix::fs::PermissionsExt;
        use std::process::Command;

        let root = std::env::temp_dir().join(format!(
            "hanamesh-private-pnpm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let app_dir = root.join("app O'Brien data");
        let public_bin = root.join("public CLI bin");
        let user_bin = root.join("user pnpm bin");
        let runtime_bin = root.join("runtime/bin");
        for dir in [&app_dir, &public_bin, &user_bin, &runtime_bin] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let bundled = app_dir.join("dependencies/pnpm/bin/pnpm.cjs");
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, "bundled fixture").unwrap();
        let node = runtime_bin.join("node");
        std::fs::write(&node, "#!/bin/sh\nprintf 'BUNDLED:%s\\n' \"$2\"\n").unwrap();
        std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
        let public = public_bin.join("pnpm");
        let user = user_bin.join("pnpm");
        std::fs::write(&public, "#!/bin/sh\nprintf 'PUBLIC\\n'\n").unwrap();
        std::fs::write(&user, "#!/bin/sh\nprintf 'USER:%s\\n' \"$1\"\n").unwrap();
        for path in [&public, &user] {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        let run = |prefer_bundled: bool| {
            let mut command = Command::new(runtime_bin.join("pnpm"));
            command
                .env_clear()
                .env(
                    "PATH",
                    std::env::join_paths([
                        public_bin.as_path(),
                        user_bin.as_path(),
                        Path::new("/usr/bin"),
                        Path::new("/bin"),
                    ])
                    .unwrap(),
                )
                .env("DSH_NODE", &node)
                .arg("--version");
            if prefer_bundled {
                command.env("DSH_PREFER_BUNDLED_PNPM", "1");
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8(output.stdout).unwrap()
        };

        sync_app_host_pnpm_launchers(&app_dir, &public_bin, &node, "macos", None).unwrap();
        assert_eq!(run(false), "USER:--version\n");
        assert_eq!(run(true), "BUNDLED:--version\n");
        std::fs::remove_file(&public).unwrap();
        std::fs::remove_file(&user).unwrap();
        sync_app_host_pnpm_launchers(&app_dir, &public_bin, &node, "macos", None).unwrap();
        assert_eq!(run(false), "BUNDLED:--version\n");
        assert!(!public.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn private_pnpm_launcher_names_and_store_paths_cover_linux_and_windows() {
        let root = std::env::temp_dir().join(format!(
            "hanamesh-private-pnpm-platforms-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let runtime_bin = root.join("runtime/bin");
        std::fs::create_dir_all(&runtime_bin).unwrap();
        let node = runtime_bin.join("node");
        let app_dir = Path::new(r"C:\Users\O'Brien %owner%\Hana Mesh");
        let public_bin = Path::new(r"C:\Users\O'Brien %owner%\public bin");
        let store_dir = r"C:\Users\O'Brien %owner%\pnpm store";

        sync_app_host_pnpm_launchers(&app_dir, &public_bin, &node, "linux", Some(store_dir))
            .unwrap();
        let sh = std::fs::read_to_string(runtime_bin.join("pnpm")).unwrap();
        assert!(sh.contains("PUBLIC_BIN_DIR='C:\\Users\\O'\\''Brien %owner%\\public bin'"));
        assert!(sh
            .contains("export PNPM_CONFIG_STORE_DIR='C:\\Users\\O'\\''Brien %owner%\\pnpm store'"));

        sync_app_host_pnpm_launchers(&app_dir, &public_bin, &node, "windows", Some(store_dir))
            .unwrap();
        let cmd = std::fs::read_to_string(runtime_bin.join("pnpm.cmd")).unwrap();
        let ps1 = std::fs::read_to_string(runtime_bin.join("pnpm.ps1")).unwrap();
        assert!(cmd.contains("set \"PUBLIC_PREFIX=C:\\Users\\O'Brien %%owner%%\\public bin\""));
        assert!(
            cmd.contains("@set \"PNPM_CONFIG_STORE_DIR=C:\\Users\\O'Brien %%owner%%\\pnpm store\"")
        );
        assert!(cmd.contains("\r\n"));
        assert!(ps1.contains("$publicBinDir = 'C:\\Users\\O''Brien %owner%\\public bin'"));
        assert!(
            ps1.contains("$env:PNPM_CONFIG_STORE_DIR = 'C:\\Users\\O''Brien %owner%\\pnpm store'")
        );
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
}
