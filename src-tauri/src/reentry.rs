//! Fail-closed path contract for the isolated P06 native test bundle.
//! This module is compiled only into the explicitly featured `.p06` build.

use std::fs;
use std::path::{Component, Path, PathBuf};

use objc2_foundation::{
    NSHomeDirectory, NSSearchPathDirectory, NSSearchPathDomainMask,
    NSSearchPathForDirectoriesInDomains,
};
use tauri::{AppHandle, Manager, Runtime};

const ALLOWED_BASE: &str = "/Volumes/hm-p06-cargo/native-rc24";
const ISOLATED_IDENTIFIER: &str = "com.hanamesh.desktop.p06.reentry2";

struct GuardValues {
    root: PathBuf,
    home: PathBuf,
    fixed_home: Option<PathBuf>,
    dsh_home: PathBuf,
    tmpdir: PathBuf,
    foundation_home: PathBuf,
    foundation_support: PathBuf,
}

fn validate_values(values: &GuardValues) -> Result<(), &'static str> {
    let base = Path::new(ALLOWED_BASE);
    if !values.root.is_absolute() || !values.root.starts_with(base) || values.root == base {
        return Err("ROOT_OUTSIDE_ALLOWED_BASE");
    }
    if values
        .root
        .components()
        .any(|part| matches!(part, Component::CurDir | Component::ParentDir))
    {
        return Err("ROOT_TRAVERSAL");
    }
    let expected_home = values.root.join("home");
    if values.home != expected_home || values.fixed_home.as_ref() != Some(&expected_home) {
        return Err("HOME_MISMATCH");
    }
    if values.dsh_home != values.root.join("dsh") || values.tmpdir != values.root.join("tmp") {
        return Err("CHILD_DIR_MISMATCH");
    }
    if values.foundation_home != expected_home {
        return Err("FOUNDATION_HOME_MISMATCH");
    }
    if values.foundation_support != expected_home.join("Library/Application Support") {
        return Err("FOUNDATION_SUPPORT_MISMATCH");
    }
    Ok(())
}

/// Reject every symlink from `/` to the target, then reject any realpath alias.
/// All checked directories are created by the external, isolated preflight.
fn validate_existing_tree(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute() {
        return Err("PATH_NOT_ABSOLUTE");
    }
    let mut cursor = PathBuf::new();
    for part in path.components() {
        if matches!(part, Component::CurDir | Component::ParentDir) {
            return Err("PATH_TRAVERSAL");
        }
        cursor.push(part.as_os_str());
        let metadata = fs::symlink_metadata(&cursor).map_err(|_| "PATH_NOT_EXISTING")?;
        if metadata.file_type().is_symlink() {
            return Err("PATH_SYMLINK");
        }
        if !metadata.is_dir() {
            return Err("PATH_NOT_DIRECTORY");
        }
    }
    let canonical = fs::canonicalize(path).map_err(|_| "PATH_REALPATH_FAILED")?;
    if canonical.to_str() != path.to_str() || path.to_str().is_none() {
        return Err("PATH_REALPATH_ALIAS");
    }
    Ok(())
}

fn env_path(key: &str) -> Result<PathBuf, &'static str> {
    let value = std::env::var_os(key).ok_or("REQUIRED_ENV_MISSING")?;
    if value.is_empty() {
        return Err("REQUIRED_ENV_EMPTY");
    }
    Ok(PathBuf::from(value))
}

fn expected_root() -> Result<PathBuf, &'static str> {
    env_path("HM_P06_ISOLATION_ROOT")
}

fn current_values() -> Result<GuardValues, &'static str> {
    let support = NSSearchPathForDirectoriesInDomains(
        NSSearchPathDirectory::ApplicationSupportDirectory,
        NSSearchPathDomainMask::UserDomainMask,
        true,
    );
    let support = support.firstObject().ok_or("FOUNDATION_SUPPORT_MISSING")?;
    Ok(GuardValues {
        root: expected_root()?,
        home: env_path("HOME")?,
        fixed_home: std::env::var_os("CFFIXED_USER_HOME").map(PathBuf::from),
        dsh_home: env_path("DSH_HOME")?,
        tmpdir: env_path("TMPDIR")?,
        foundation_home: PathBuf::from(NSHomeDirectory().to_string()),
        foundation_support: PathBuf::from(support.to_string()),
    })
}

/// Called as the first statement of `run()`, before logger or Tauri initialization.
pub(crate) fn enforce_early() {
    let result = (|| {
        let values = current_values()?;
        validate_values(&values)?;
        for path in [
            &values.root,
            &values.home,
            &values.dsh_home,
            &values.tmpdir,
            &values.foundation_support,
        ] {
            validate_existing_tree(path)?;
        }
        Ok::<(), &'static str>(())
    })();
    if let Err(code) = result {
        eprintln!("P06_REENTRY_FAIL code={code} pid={}", std::process::id());
        std::process::exit(78);
    }
}

fn validate_tauri_values(
    root: &Path,
    identifier: &str,
    app_data: &Path,
    dsh_home: &Path,
) -> Result<(), &'static str> {
    if identifier != ISOLATED_IDENTIFIER {
        return Err("BUNDLE_IDENTIFIER_MISMATCH");
    }
    if app_data
        != root
            .join("home/Library/Application Support")
            .join(identifier)
    {
        return Err("TAURI_APPDATA_MISMATCH");
    }
    if dsh_home != root.join("dsh") {
        return Err("TAURI_DSH_HOME_MISMATCH");
    }
    Ok(())
}

/// Called before `detect_first_install()` and all desktop setup actions.
pub(crate) fn enforce_tauri<R: Runtime>(app: &AppHandle<R>) {
    let result = (|| {
        let root = expected_root()?;
        let app_data = app
            .path()
            .app_data_dir()
            .map_err(|_| "TAURI_APPDATA_UNAVAILABLE")?;
        validate_tauri_values(
            &root,
            &app.config().identifier,
            &app_data,
            &crate::config::get_dsh_data_path(app),
        )
    })();
    if let Err(code) = result {
        eprintln!("P06_REENTRY_FAIL code={code} pid={}", std::process::id());
        std::process::exit(78);
    }
    eprintln!("P06_REENTRY_PREFLIGHT_OK pid={}", std::process::id());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> GuardValues {
        let root = PathBuf::from("/Volumes/hm-p06-cargo/native-rc24/reentry-test");
        let home = root.join("home");
        GuardValues {
            root: root.clone(),
            home: home.clone(),
            fixed_home: Some(home.clone()),
            dsh_home: root.join("dsh"),
            tmpdir: root.join("tmp"),
            foundation_home: home.clone(),
            foundation_support: home.join("Library/Application Support"),
        }
    }

    #[test]
    fn accepts_only_matching_isolated_foundation_paths() {
        assert_eq!(validate_values(&valid()), Ok(()));
    }

    #[test]
    fn rejects_missing_fixed_home() {
        let mut values = valid();
        values.fixed_home = None;
        assert!(validate_values(&values).is_err());
    }

    #[test]
    fn rejects_foundation_personal_home_when_home_env_is_isolated() {
        let mut values = valid();
        values.foundation_home = PathBuf::from("$HOME");
        assert!(validate_values(&values).is_err());
    }

    #[test]
    fn rejects_foundation_support_outside_isolation() {
        let mut values = valid();
        values.foundation_support = PathBuf::from("$HOME/Library/Application Support");
        assert!(validate_values(&values).is_err());
    }

    #[test]
    fn rejects_dsh_home_outside_isolation() {
        let mut values = valid();
        values.dsh_home = PathBuf::from("$HOME/.hanamesh");
        assert!(validate_values(&values).is_err());
    }

    #[test]
    fn rejects_root_outside_isolated_volume() {
        let mut values = valid();
        values.root = PathBuf::from("$HOME/p06");
        assert!(validate_values(&values).is_err());
    }

    #[test]
    fn rejects_tauri_appdata_or_bundle_mismatch() {
        let values = valid();
        assert_eq!(ISOLATED_IDENTIFIER, "com.hanamesh.desktop.p06.reentry2");
        let app_data = values.foundation_support.join(ISOLATED_IDENTIFIER);
        assert_eq!(
            validate_tauri_values(
                &values.root,
                ISOLATED_IDENTIFIER,
                &app_data,
                &values.dsh_home
            ),
            Ok(())
        );
        assert!(validate_tauri_values(
            &values.root,
            "com.hanamesh.desktop.p06",
            &app_data,
            &values.dsh_home
        )
        .is_err());
        assert!(validate_tauri_values(
            &values.root,
            "com.hanamesh.desktop",
            &app_data,
            &values.dsh_home
        )
        .is_err());
        assert!(validate_tauri_values(
            &values.root,
            ISOLATED_IDENTIFIER,
            Path::new("$HOME/Library/Application Support/com.hanamesh.desktop.p06"),
            &values.dsh_home
        )
        .is_err());
    }

    #[test]
    fn rejects_symlinked_ancestor_and_realpath_alias() {
        use std::os::unix::fs::symlink;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = PathBuf::from(ALLOWED_BASE)
            .join("test-fixtures")
            .join(format!("{}-{nonce}", std::process::id()));
        let real = base.join("real");
        let link = base.join("link");
        fs::create_dir_all(real.join("child")).expect("fixture");
        symlink(&real, &link).expect("fixture symlink");
        assert_eq!(validate_existing_tree(&real.join("child")), Ok(()));
        assert!(validate_existing_tree(&link.join("child")).is_err());
        assert!(validate_existing_tree(&real.join("child/../child")).is_err());
        fs::remove_dir_all(&base).expect("cleanup fixture");
    }
}
