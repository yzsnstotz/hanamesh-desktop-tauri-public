//! 桌面端应用自身的检查与更新。
//!
//! 检查桌面端是否有新版本、下载安装包（含进度事件推送）、打开已下载的安装包，
//! 以及关于对话框信息。

use crate::service::update;
use tauri::AppHandle;

/// 检查桌面端自身是否有新版本（含安装包是否已下载）
#[tauri::command]
pub async fn check_desktop_update(
    app_handle: AppHandle,
) -> Result<Option<update::DesktopUpdateInfo>, String> {
    update::check(&app_handle).await
}

/// 用户显式确认后下载、验签、停 owned Harness，并就地安装桌面端更新。
#[tauri::command]
pub async fn install_desktop_update(
    app_handle: AppHandle,
    selected_version: String,
) -> Result<(), String> {
    update::install(&app_handle, selected_version).await
}

/// 关于对话框信息（版本 / 发布时间 / 版权 / 仓库）
#[tauri::command]
pub async fn get_desktop_about() -> Result<update::DesktopAboutInfo, String> {
    Ok(update::about().await)
}
