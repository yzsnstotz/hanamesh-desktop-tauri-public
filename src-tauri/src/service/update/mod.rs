//! Signed, in-place desktop updates through the official Tauri v2 updater.
//! Missing build-time trust configuration leaves every update command closed.

mod about;
mod trusted;

pub use about::{about, DesktopAboutInfo};
pub use trusted::{check, install, DesktopUpdateInfo};

pub fn trusted_public_key() -> Option<String> {
    trusted::build_trusted_config()
        .ok()
        .map(|config| config.pubkey)
}
