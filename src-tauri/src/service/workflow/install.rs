//! 安装环境（Node.js 运行时 + 打包的 Harness 发行版 + pnpm；Windows 缺失
//! 系统 Git 时再自动安装免安装 MinGit）。原 `workflow::install`。

use crate::config;
use crate::service::download;
use crate::service::download::Installable;
use tauri::Manager;

use super::process::{has_owned_process, stop, terminate_stale_harness_processes};

/// 安装环境（Node.js 运行时 + 打包的 Harness 发行版 + pnpm；Windows 缺失
/// 系统 Git 时再自动安装免安装 MinGit）。
///
/// 返回是否真正落盘更新了 Harness（dsh 任务实际下载并解压）；仅重装
/// Node/pnpm/Git 或全部任务被跳过时返回 false，供调用方决定是否重启页面。
pub async fn install(
    app_handle: &tauri::AppHandle,
    dsh_release: Option<download::LatestDshPkg>,
) -> Result<bool, String> {
    log::info!("Starting installation process");
    // dsh 任务实际下载解压时置 true
    let mut dsh_updated = false;

    // 安装前先停止本应用持有的 Harness 服务：运行中的 node 进程会把
    // 原生模块 DLL（如 sharp 的 libvips-42.dll）加载进内存并锁住文件，
    // 不停止的话覆盖解压必然失败（Windows os error 32）。
    // 进程归属以启动时记录的 PID 为准，不根据端口结束未知程序。
    if has_owned_process() {
        log::info!("Stopping running Harness service before installation");
        stop(app_handle.clone()).await?;
    }
    // 只停本应用持有的进程还不够：历史崩溃/强杀残留的孤儿 Harness 实例
    // （不在 .harness.pid 标记中）同样从 dependencies/dsh 启动、占用目录文件
    // 句柄，会导致更新切换目录失败（INSTALL_BACKUP_FAILED, os error 32）。
    // 按命令行路径精确清扫所有本应用 dsh 安装目录启动的进程。
    // 枚举/结束涉及 powershell 枚举与 taskkill（同步阻塞），移出 Tokio 线程。
    {
        let handle = app_handle.clone();
        tauri::async_runtime::spawn_blocking(move || {
            terminate_stale_harness_processes(&handle);
        })
        .await
        .map_err(|e| format!("STOP_FAILED: {e}"))?;
    }

    let window = app_handle
        .get_webview_window("main")
        .ok_or("Failed to get main window")?;
    log::debug!("Main window obtained");
    // 仅 Windows 会继续 push MinGit 任务（见下方 `#[cfg(windows)]`），
    // 异平台的 `mut` 因此多余，按平台放行。
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut tasks: Vec<Box<dyn download::Installable>> = vec![
        Box::new(download::Nodejs),
        Box::new(download::Dsh),
        Box::new(download::Pnpm),
    ];
    // DSH 下载地址与摘要只接受当前应用内置锁文件给出的同一条固定记录。
    let dsh_missing = !download::Dsh.check_installed(app_handle);
    let bundled_dsh = config::pinned_dsh_runtime(app_handle)
        .and_then(|asset| config::bundled_runtime_path(app_handle, &asset.artifact));
    if dsh_missing && dsh_release.is_none() && bundled_dsh.is_none() {
        return Err(
            "HANAMESH_RUNTIME_LOCK_INVALID: pinned DSH download metadata is required".to_string(),
        );
    }
    // Windows Sandbox 等空白环境没有 Git；仅 Windows 加入第 4 项，若系统 Git
    // 可真实执行则 Installable 会跳过，不重复下载也不修改系统 PATH。
    #[cfg(windows)]
    tasks.push(Box::new(download::Git));
    // 每项均有下载/解压两个阶段，按实际平台任务数计算，避免进度提前到 100%。
    let mut tracker = download::ProgressTracker::new(&window, tasks.len() * 2);
    log::info!("Task list created, {} tasks total", tasks.len());

    for (index, task) in tasks.iter().enumerate() {
        let kind = task.kind();
        log::debug!("Processing task {}/{}", index + 1, tasks.len());
        if task.check_installed(app_handle) {
            log::debug!(
                "Task {} already installed and up to date, skipping",
                index + 1
            );
            tracker.skip_phases(2);
            continue;
        }

        log::info!("Task {} not installed, starting installation", index + 1);

        // 1. 下载
        tracker.start_phase(
            "download",
            &format!(
                "{} {}",
                config::i18n::t("install.downloading"),
                task.title()
            ),
        );
        let pinned = match kind {
            download::InstallKind::Node => config::pinned_node_asset(app_handle),
            download::InstallKind::Pnpm => config::pinned_pnpm_asset(app_handle),
            download::InstallKind::Dsh => {
                config::pinned_dsh_runtime(app_handle).map(|asset| config::PinnedRuntimeAsset {
                    file: asset.artifact,
                    sha256: asset.sha256,
                    download_url: asset.download_url,
                })
            }
            #[cfg(windows)]
            download::InstallKind::Git => None,
            #[cfg(not(windows))]
            download::InstallKind::Git => None,
        };
        let bundled = pinned.as_ref().and_then(|asset| {
            config::bundled_runtime_path(app_handle, &asset.file).map(|path| (path, asset))
        });

        // DSH 只使用锁文件中的固定资产 URL；其余任务使用各自固定源。
        let (urls, name) = if let Some((_, asset)) = &bundled {
            (Vec::new(), asset.file.clone())
        } else if kind == download::InstallKind::Dsh {
            let primary = dsh_release
                .as_ref()
                .map(|info| info.asset_url.clone())
                .filter(|url| !url.is_empty())
                .ok_or_else(|| {
                    "HANAMESH_RUNTIME_LOCK_INVALID: pinned DSH URL is required".to_string()
                })?;
            let name = primary.rsplit('/').next().unwrap_or("").to_string();
            let urls = vec![primary.clone(), config::mirror_download_url(&primary)];
            (urls, name)
        } else {
            let url = task.get_download_url()?;
            let name = url.rsplit('/').next().unwrap_or("").to_string();
            (vec![url], name)
        };
        // 取文件名用于解压类型判定；下载 URL 正常必含 '/'，但这里不 panic，
        // 防御性兜底为空串（后续 ensure_extract 会因无法判定类型而报错返回，
        // 不再让进程崩溃）。
        log::debug!("Download URL: {}", urls.join(" -> "));
        log::debug!("File name: {}", name);
        let buffer = if let Some((path, _)) = &bundled {
            log::info!("Using bundled runtime asset: {}", path.display());
            std::fs::read(path).map_err(|error| format!("BUNDLED_RUNTIME_READ_FAILED: {error}"))?
        } else {
            let bundled_required = matches!(
                kind,
                download::InstallKind::Node
                    | download::InstallKind::Dsh
                    | download::InstallKind::Pnpm
            );
            if bundled_required
                && (!cfg!(debug_assertions) || std::env::var("O4_OFFLINE").as_deref() == Ok("1"))
            {
                return Err(format!("BUNDLED_RUNTIME_MISSING: {name}"));
            }
            download::download_file_from_sources(&tracker, urls).await?
        };
        log::info!("Download completed, file size: {} bytes", buffer.len());
        let expected_digest = match kind {
            download::InstallKind::Node => pinned
                .as_ref()
                .map(|asset| asset.sha256.clone())
                .ok_or_else(|| {
                    "HANAMESH_RUNTIME_LOCK_INVALID: pinned Node asset is required".to_string()
                })?,
            download::InstallKind::Dsh => {
                // 元数据已在安装任务开始前获取，确保下载地址与摘要来自同一 release。
                dsh_release
                    .as_ref()
                    .and_then(|info| info.digest.clone())
                    .or_else(|| pinned.as_ref().map(|asset| asset.sha256.clone()))
                    .ok_or_else(|| {
                        "DSH_INTEGRITY_UNAVAILABLE: trusted release digest is required".to_string()
                    })?
            }
            download::InstallKind::Pnpm => pinned
                .as_ref()
                .map(|asset| asset.sha256.clone())
                .unwrap_or_else(|| config::PNPM_SHA256.to_string()),
            #[cfg(windows)]
            download::InstallKind::Git => config::get_mingit_sha256()?.to_string(),
            #[cfg(not(windows))]
            download::InstallKind::Git => {
                return Err(
                    "INSTALL_TASK_INVALID: Git task not supported on this platform".to_string(),
                )
            }
        };
        download::verify_sha256(&buffer, &expected_digest)?;
        log::info!("Download integrity verified for task {}", index + 1);
        tracker.end_phase();

        // 2. 解压
        tracker.start_phase(
            "extract",
            &format!("{} {}", config::i18n::t("install.extracting"), task.title()),
        );
        let dest = task.get_install_path(app_handle);
        log::debug!("Installation path: {:?}", dest);
        if kind == download::InstallKind::Dsh && bundled.is_some() {
            download::ensure_extract_bundled_dsh(&tracker, buffer, dest).await?;
        } else {
            download::ensure_extract(&tracker, name, buffer, dest).await?;
        }
        log::info!("Extraction completed");
        tracker.end_phase();

        // 记录本次安装对应的 release tag 与 commit，供下次启动比对
        if kind == download::InstallKind::Dsh {
            dsh_updated = true;
            if let Some(info) = &dsh_release {
                config::set_dsh_pkg_commit(app_handle, info.commit.clone());
                config::set_dsh_pkg_tag(app_handle, info.tag.clone());
            }
        }
    }

    log::info!("All installation tasks completed");
    tracker.update(
        100.0,
        config::i18n::t("install.done"),
        "All tasks completed".into(),
    );

    Ok(dsh_updated)
}
