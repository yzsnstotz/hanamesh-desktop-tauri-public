//! 依赖安装、自愈与 Harness 服务生命周期管理。
//!
//! 覆盖三块：依赖（Node.js / 打包 Harness / pnpm）的安装与「记录滞后」自愈、
//! Harness 服务进程的启停与状态查询，以及运行时三件套的就绪判断。

use std::sync::OnceLock;

use crate::config;
use crate::service::cli;
use crate::service::download::{self, Installable};
use crate::service::workflow;
use tauri::AppHandle;

/// 并发安装互斥：状态位守卫进程的“是否正在安装”判断
/// （status::Status::Installing 会被失败路径/其它流程改写，不能作为互斥依据），
/// 改用独立的进程内互斥锁覆盖完整安装生命周期，避免两路并发 install 的
/// TOCTOU 与安装失败后状态卡死导致后续请求被静默跳过。
static INSTALL_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

fn install_lock() -> &'static tokio::sync::Mutex<()> {
    INSTALL_LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// 安装失败后把状态从 Installing 复位，避免后续调用被“正在安装”卡死。
/// 仅在失败路径调用；成功路径保持原有状态语义（由前端随后 launch 续接）。
fn reset_install_status(app_handle: &AppHandle) {
    workflow::status::set_status(workflow::status::Status::Stopped);
    workflow::status::emit_status(app_handle);
}

/// 按当前设置同步命令行集成（shim + PATH 注册）。
///
/// 安装/更新流程的收尾步骤，失败只记日志、不阻断主流程。
fn sync_cli_link(app_handle: &AppHandle) {
    let setting = config::get_store_dat_setting(app_handle);
    let result = if setting.cli_link_enabled {
        cli::ensure(app_handle)
    } else {
        cli::remove(app_handle)
    };
    if let Err(e) = result {
        log::warn!("cli link sync failed: {e}");
    }
}

/// 一键安装依赖（Node.js 运行时 + 打包的 Harness 发行版）
///
/// 返回是否真正执行了安装：`true` 表示本次调用落盘了固定 DSH 运行时（前端
/// 需重启服务以加载），`false` 表示运行时已就绪或只补装了其它依赖。
///
/// 启动逻辑由前端显式调用 `launch_harness` 完成，避免重复拉起进程。
#[tauri::command]
pub async fn install_dependencies(app_handle: AppHandle) -> Result<bool, String> {
    // 并发/重入防护：使用独立互斥锁而非依赖 Status::Installing——
    // 失败路径会复位状态，若用状态判断则一次失败后所有后续调用都会被
    // “Installation process already running” 静默跳过直到重启应用。
    let Ok(_install_guard) = install_lock().try_lock() else {
        log::info!("Installation process already running, skipping");
        return Ok(false);
    };

    // 以实际安装状态为准。运行时版本属于当前桌面发布，不在启动时联网比较。
    let node_ok = download::Nodejs.check_installed(&app_handle);
    let dsh_files_ok = download::Dsh.check_installed(&app_handle);
    // pnpm 是 dsh plugin 子命令的运行时依赖（v0.3.0 起随环境安装）；老版本
    // 升级后 `installed` 已为 true 会跳过环境安装，捆绑 pnpm 可能从未落盘，
    // 需一并纳入"已就绪"判定，缺失时由 workflow::install 按任务补齐。
    let pnpm_ok = download::Pnpm.check_installed(&app_handle);
    // Windows 空白环境还必须有可执行的 Git，才能安装 github:/git+ssh: 插件。
    // 非 Windows 返回 true，保持原有依赖集合不变。
    let git_ok = config::git_runtime_ready(&app_handle);

    // 启动自愈捷径：记录显示未安装、但运行时文件已全部在盘。常见于桌面端自更新
    // 安装器强杀进程，或上次启动时核心文件短暂缺失被 workflow::start 复位
    // `installed`（一旦复位，此后每次启动都会走进安装分支）。此时直接补记
    // installed 收尾：不做联网核对、绝不整包重下——联网核对可能把「记录滞后」
    // 误判为真更新，而重下整目录在 Windows 上极易破坏 node_modules（历史 issue：
    // 重解压后启动报找不到 @deepseek-ai/dsh-client-ui-settings）。真更新一律由
    // 启动后的 check_dsh_update 提示用户手动安装，启动路径不该自行下载。
    if node_ok && dsh_files_ok && pnpm_ok && git_ok {
        let setting = config::get_store_dat_setting(&app_handle);
        if !setting.installed {
            log::info!(
                "Runtime files already present although store says not installed, healing installed flag"
            );
            let mut setting = config::get_store_dat_setting(&app_handle);
            setting.installed = true;
            config::set_store_dat_setting(&app_handle, setting);
            sync_cli_link(&app_handle);
            return Ok(false);
        }
    }

    // 老版本升级后 installed 仍为 true，但可能缺少新版新增的 Windows Git 依赖。
    // 其余三项均就绪时直接走本地任务跳过 + Git 补装，不查询 Harness 最新版本，
    // 避免一次依赖自愈意外触发核心更新。
    if node_ok && dsh_files_ok && pnpm_ok && !git_ok {
        log::info!("Git dependency missing, provisioning bundled MinGit without core update check");
        workflow::status::set_status(workflow::status::Status::Installing);
        workflow::status::emit_status(&app_handle);
        if let Err(e) = workflow::install(&app_handle, None).await {
            log::error!("Git dependency installation failed, resetting status: {e}");
            reset_install_status(&app_handle);
            return Err(e);
        }
        sync_cli_link(&app_handle);
        return Ok(false);
    }

    let locked_runtime = if dsh_files_ok {
        None
    } else {
        let pinned = config::pinned_dsh_runtime(&app_handle).ok_or_else(|| {
            "HANAMESH_RUNTIME_LOCK_INVALID: missing or invalid pinned DSH metadata".to_string()
        })?;
        Some(download::LatestDshPkg {
            tag: pinned.tag,
            commit: pinned.commit,
            asset_url: pinned.download_url,
            digest: Some(pinned.sha256),
        })
    };

    if node_ok && dsh_files_ok && pnpm_ok && git_ok {
        log::info!("Pinned dependencies already installed, skipping installation");
        let mut setting = config::get_store_dat_setting(&app_handle);
        if !setting.installed {
            setting.installed = true;
            config::set_store_dat_setting(&app_handle, setting);
        }
        sync_cli_link(&app_handle);
        return Ok(false);
    }

    log::info!("Pinned dependencies missing, starting installation process");
    workflow::status::set_status(workflow::status::Status::Installing);
    workflow::status::emit_status(&app_handle);
    let updated = match workflow::install(&app_handle, locked_runtime).await {
        Ok(updated) => updated,
        Err(e) => {
            // 安装失败把状态复位，避免后续 install_dependencies 命中
            // “正在安装”被静默跳过（否则必须重启应用才能重试）
            log::error!("Installation failed, resetting status: {e}");
            reset_install_status(&app_handle);
            if !node_ok || !dsh_files_ok {
                return Err(format!("RUNTIME_NOT_DOWNLOADED: 固定运行时未下载；{e}"));
            }
            return Err(e);
        }
    };
    log::debug!("Installation completed, marked as installed");
    let mut setting = config::get_store_dat_setting(&app_handle);
    setting.installed = true;
    config::set_store_dat_setting(&app_handle, setting);
    sync_cli_link(&app_handle);
    Ok(updated)
}

/// 固定运行时不在应用内独立更新；新锁文件只能随新的桌面版本交付。
#[tauri::command]
pub async fn check_dsh_update(
    app_handle: AppHandle,
) -> Result<Option<download::LatestDshPkg>, String> {
    let _ = app_handle;
    // The runtime is immutable for this app release. A new lock ships only with
    // a new signed HanaMesh Desktop build.
    Ok(None)
}

/// 启动 Harness 服务
#[tauri::command]
pub async fn launch_harness(app_handle: AppHandle) -> Result<(), String> {
    workflow::launch(app_handle).await
}

/// 停止 Harness 服务
#[tauri::command]
pub async fn shutdown_harness(app_handle: AppHandle) -> Result<(), String> {
    workflow::stop(app_handle).await
}

/// 重启 Harness 服务
#[tauri::command]
pub async fn restart_harness(app_handle: AppHandle) -> Result<(), String> {
    workflow::restart(app_handle).await
}

/// 进入安全模式：确保安全档案存在并切换为当前档案（不重启，由前端走标准重启链路）。
///
/// 错误界面「安全模式」按钮的入口：安全档案只含 web 模板核心 bundles、不带
/// 用户插件/补丁层，启动失败的插件（如 pending waiting for service）被隔离，
/// 应用先恢复可用；用户在档案列表切回原档案即退出安全模式。
///
/// 档案目录一旦存在就绝不重建，因此里面可能残留此前被装进去的用户插件（内置插件
/// 自愈与首次引导安装都作用于「当时的活动档案」）；这些插件由启动前的清除流程卸载
/// （见 `service::plugin::safe::purge_user_plugins_in_safe_profile`），本命令只负责
/// 切档案——服务仍在运行时删除插件目录不安全，必须等重启后的 spawn 之前再清。
///
/// 补丁层是这里唯一的例外：**home 层（`$DSH_HOME/cordis.patch.yml`）作用于所有
/// 档案**，安全档案也不例外，因此一处手写笔误（典型是 `!!js` 表达式含 `: ` 却没加
/// 引号）会让安全模式也起不来，把兜底入口一起废掉（issue #525）。这里在切档案前把
/// 解析不了的补丁文件改名为同名 `.broken-<时间戳>` 备份（只改名、不删除），保证
/// 「安全模式一定起得来」；记录回传前端提示备份路径，用户修好语法后改回原名即可恢复。
///
/// 改名失败（权限/占用）时**不切换档案层**并返回错误：损坏文件还在原地，重启只会
/// 再次解析失败，切过去等于把「安全模式」也变成失败循环。此时让用户先处理文件，
/// 而不是假装已恢复。
#[tauri::command]
pub async fn enter_safe_mode(
    app_handle: AppHandle,
) -> Result<crate::service::plugin::PatchQuarantineReport, String> {
    crate::service::profile::ensure_safe_profile(&app_handle)?;
    let report = crate::service::plugin::quarantine_patch_layers_in(
        &crate::service::profile::profile_dir_of(
            &app_handle,
            crate::service::profile::SAFE_PROFILE,
        ),
        &config::get_dsh_data_path(&app_handle),
    );
    if report.has_failures() {
        return Err(crate::service::plugin::quarantine_failure_message(&report));
    }
    crate::service::profile::set_active(&app_handle, crate::service::profile::SAFE_PROFILE)?;
    Ok(report)
}

/// 隔离解析失败的补丁层：当前档案层 + home 层（错误页「隔离损坏的补丁文件」入口）。
///
/// 与 [`enter_safe_mode`] 共用同一套隔离逻辑，区别只在作用范围——本命令让用户留在
/// 自己的档案里恢复，不切档案、不动插件。补丁文件只改名保存，内容原样保留。
///
/// 与 [`enter_safe_mode`] 同样：只要有损坏层没能移走就返回错误，前端不重启——否则
/// 会立刻回到同一个解析失败。
#[tauri::command]
pub async fn quarantine_broken_patch_layers(
    app_handle: AppHandle,
) -> Result<crate::service::plugin::PatchQuarantineReport, String> {
    let report = crate::service::plugin::quarantine_active_patch_layers(&app_handle);
    if report.has_failures() {
        return Err(crate::service::plugin::quarantine_failure_message(&report));
    }
    Ok(report)
}

/// 获取当前 Harness 服务状态
#[tauri::command]
pub fn get_dsh_status() -> workflow::status::Status {
    workflow::status::get_status()
}

/// 运行时文件是否已全部在盘（Node / Dsh / pnpm；Windows 还要求 Git 可用，
/// 纯本地检查、无网络）。
///
/// 判定条件与 `install_dependencies` 的「启动自愈」捷径完全一致：桌面端自更新
/// （MSI 强杀进程）后 store 可能被复位或损坏显示「未安装」，但运行时文件其实
/// 已就绪——此时前端跳过安装/下载界面，交给 install_dependencies 内部自愈
/// 补记 installed 后直接启动，避免自动重开时闪现误导用户的安装界面。
#[tauri::command]
pub fn runtime_ready(app_handle: AppHandle) -> bool {
    download::Nodejs.check_installed(&app_handle)
        && download::Dsh.check_installed(&app_handle)
        && download::Pnpm.check_installed(&app_handle)
        && config::git_runtime_ready(&app_handle)
}

#[cfg(test)]
mod tests {
    use super::install_lock;

    #[test]
    fn install_lock_is_exclusive_while_held() {
        let lock = install_lock();
        // 首持获得锁
        let guard = lock.try_lock();
        assert!(guard.is_ok());
        // 未释放前再次 try_lock 应失败，排除并发/重入（这正是替换 Status::Installing 守卫的目的）
        assert!(lock.try_lock().is_err());
        // 释放后可重新获取
        drop(guard);
        assert!(lock.try_lock().is_ok());
    }
}
