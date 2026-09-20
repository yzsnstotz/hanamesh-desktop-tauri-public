mod core;
mod extractor;
mod github;
mod installable;
mod progress;
mod utils;

// 导出公共接口
pub use core::{
    download_file, download_file_from_sources, ensure_extract, ensure_extract_bundled_dsh,
    verify_sha256,
};
pub use github::{is_preview_tag, parse_version_from_tag, LatestDshPkg};
// 供核心面板切换版本时使用（跨模块内部接口，不进公共 API）
pub(crate) use core::{ensure_install_space_for_archive, remove_dir_with_retry, rename_with_retry};
#[cfg(windows)]
pub use installable::Git;
pub use installable::{Dsh, InstallKind, Installable, Nodejs, Pnpm};
pub use progress::ProgressTracker;
