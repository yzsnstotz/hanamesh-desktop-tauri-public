//! Shell-owned, regenerated launch overlay. Never edits a user's profile patch.

use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

const CATALOG_SOURCE: &str = "https://market.hanamesh.com/catalog-source.json";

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
    node_binary: String,
    library: Library<'a>,
}

#[derive(Serialize)]
struct Entry<'a> {
    id: &'a str,
    config: AppHostConfig<'a>,
}

fn render(profile: &Path, profile_name: &str, node: &Path, dsh: &Path) -> Result<String, String> {
    serde_yaml::to_string(&vec![Entry {
        id: "hanamesh-app-host",
        config: AppHostConfig {
            node_binary: node.to_string_lossy().into_owned(),
            library: Library {
                sources: vec![LibrarySource {
                    manifest_url: CATALOG_SOURCE,
                    enabled: true,
                }],
                profile_dir: profile.to_string_lossy().into_owned(),
                profile_name,
                dsh_bin: dsh.to_string_lossy().into_owned(),
                registry: "https://registry.npmjs.org",
                allow_prerelease: false,
            },
        },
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
    let body = render(&profile, profile_name, node, dsh)?;
    std::fs::write(&path, body)
        .map_err(|error| format!("HANAMESH_OVERLAY_WRITE_FAILED: {error}"))?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::{profile_has_core, render};
    use std::path::Path;

    #[test]
    fn renders_read_only_app_host_contract() {
        let yaml = render(
            Path::new("/tmp/profile"),
            "tauri",
            Path::new("/tmp/node"),
            Path::new("/tmp/dsh"),
        )
        .expect("render overlay");
        assert!(yaml.contains("id: hanamesh-app-host"));
        assert!(yaml.contains("manifestUrl: https://market.hanamesh.com/catalog-source.json"));
        assert!(yaml.contains("profileName: tauri"));
        assert!(yaml.contains("registry: https://registry.npmjs.org"));
        assert!(yaml.contains("allowPrerelease: false"));
        assert!(!yaml.contains("cordis.patch.yml"));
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
