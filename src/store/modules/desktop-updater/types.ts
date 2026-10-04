/** Rust 侧 check_desktop_update 返回的桌面端新版本信息 */
export interface DesktopUpdateInfo {
  /** Signed update version selected by the user. */
  version: string
  currentVersion: string
}

/** Rust 侧 desktop-update-progress 事件载荷 */
export interface DesktopDownloadProgress {
  percentage: number
  downloaded: number
  total: number
}

/** Rust 侧 get_desktop_about 返回的关于信息 */
export interface DesktopAboutInfo {
  version: string
  published_at: string
  copyright: string
  repo: string
  powered_by: string
}
