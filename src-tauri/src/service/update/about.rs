//! About 对话框信息；不从旧的 GitHub 页面更新源读取发布元数据。

/// 关于对话框信息。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopAboutInfo {
    pub version: String,
    pub published_at: String,
    pub copyright: String,
    pub repo: String,
    pub powered_by: String,
}

/// 关于信息：版本来自编译常量；可信更新不从旧 Release 页面取发布时间。
pub async fn about() -> DesktopAboutInfo {
    DesktopAboutInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        published_at: String::new(),
        copyright: "Copyright © 2026 HanaMesh contributors; based on Deepseek Harness Desktop"
            .to_string(),
        repo: "https://github.com/yzsnstotz/hanamesh-desktop-tauri".to_string(),
        powered_by: "HanaMesh".to_string(),
    }
}
