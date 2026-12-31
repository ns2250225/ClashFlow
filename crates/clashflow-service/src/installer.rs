use anyhow::{Context, Result, anyhow};
use clashflow_common::{
    LEGACY_SERVICE_NAME, SERVICE_DESCRIPTION, SERVICE_DISPLAY_NAME, SERVICE_NAME, ServiceRequest,
    VC_RUNTIME_DLLS, find_core_bin, find_wintun_dll, installed_service_core_exe,
    installed_service_dir, installed_service_exe, installed_service_wintun_dll, send_pipe_request,
};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows_service::{
    service::{
        ServiceAccess, ServiceErrorControl, ServiceInfo, ServiceStartType, ServiceState,
        ServiceType,
    },
    service_manager::{ServiceManager, ServiceManagerAccess},
};

#[cfg(windows)]
pub fn install_service(
    core_src: Option<PathBuf>,
    wintun_src: Option<PathBuf>,
) -> Result<()> {
    let dst_dir = installed_service_dir();
    std::fs::create_dir_all(&dst_dir)
        .with_context(|| format!("创建服务目录失败: {}", dst_dir.display()))?;

    // If an old version (or legacy MihomoFlowService) is installed, stop and remove it cleanly first.
    let _ = stop_and_delete_service(LEGACY_SERVICE_NAME);
    let _ = stop_and_delete_service(SERVICE_NAME);

    // Stage service executable into C:\ProgramData\ClashFlow\service\
    let current_exe = std::env::current_exe()?;
    let target_exe = installed_service_exe();
    if !same_path(&current_exe, &target_exe) {
        std::fs::copy(&current_exe, &target_exe).with_context(|| {
            format!(
                "复制服务程序 {} -> {} 失败",
                current_exe.display(),
                target_exe.display()
            )
        })?;
    }

    // Stage trusted meow.exe alongside the service binary so LocalSystem never executes untrusted paths
    let core_source = core_src
        .filter(|p| p.is_file())
        .or_else(find_core_bin)
        .ok_or_else(|| anyhow!("未找到 meow.exe，请先确保 resources/meow.exe 存在"))?;
    let target_core = installed_service_core_exe();
    if !same_path(&core_source, &target_core) {
        std::fs::copy(&core_source, &target_core).with_context(|| {
            format!(
                "复制 meow-rs 内核 {} -> {} 失败",
                core_source.display(),
                target_core.display()
            )
        })?;
    }

    // Remove legacy Mihomo binary from service dir if upgrading from pre-meow-rs service
    let _ = std::fs::remove_file(dst_dir.join("mihomo.exe"));

    // Stage bundled VC++ runtime DLLs next to trusted meow.exe so LocalSystem works on clean Windows PCs
    if let Some(core_parent) = core_source.parent() {
        for dll in VC_RUNTIME_DLLS {
            let src = core_parent.join(dll);
            let dst = dst_dir.join(dll);
            if src.is_file() && !same_path(&src, &dst) {
                let _ = std::fs::copy(&src, &dst);
            }
        }
    }

    // Stage wintun.dll next to the trusted meow.exe
    if let Some(wintun_source) = wintun_src.filter(|p| p.is_file()).or_else(find_wintun_dll) {
        let target_wintun = installed_service_wintun_dll();
        if !same_path(&wintun_source, &target_wintun) {
            std::fs::copy(&wintun_source, &target_wintun).with_context(|| {
                format!(
                    "复制 wintun.dll {} -> {} 失败",
                    wintun_source.display(),
                    target_wintun.display()
                )
            })?;
        }
    }

    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .context("打开 Windows 服务管理器失败（需要管理员权限）")?;

    let service_info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(SERVICE_DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: target_exe,
        launch_arguments: vec![OsString::from("run")],
        dependencies: vec![],
        account_name: None, // LocalSystem
        account_password: None,
    };

    let service = manager
        .create_service(
            &service_info,
            ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS,
        )
        .context("注册 ClashFlowService 系统服务失败")?;

    let _ = service.set_description(SERVICE_DESCRIPTION);

    service
        .start(&[] as &[&str])
        .context("启动 ClashFlowService 系统服务失败")?;

    // Wait up to 8 seconds for SCM running state + responsive Named Pipe
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if let Ok(status) = service.query_status() {
            if status.current_state == ServiceState::Running
                && send_pipe_request(&ServiceRequest::Ping).is_ok()
            {
                println!("ClashFlowService 安装并启动成功！");
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    println!("ClashFlowService 已安装并请求启动。");
    Ok(())
}

#[cfg(windows)]
pub fn uninstall_service() -> Result<()> {
    // Ask the running service to stop meow.exe cleanly first
    let _ = send_pipe_request(&ServiceRequest::StopCore);

    stop_and_delete_service(SERVICE_NAME)?;
    let _ = stop_and_delete_service(LEGACY_SERVICE_NAME);

    // Best-effort cleanup of staged files
    let dst_dir = installed_service_dir();
    let _ = std::fs::remove_file(installed_service_core_exe());
    let _ = std::fs::remove_file(dst_dir.join("mihomo.exe"));
    let _ = std::fs::remove_file(installed_service_wintun_dll());
    for dll in VC_RUNTIME_DLLS {
        let _ = std::fs::remove_file(dst_dir.join(dll));
    }
    let _ = std::fs::remove_file(installed_service_exe());
    let _ = std::fs::remove_dir(dst_dir);

    println!("ClashFlowService 已卸载。");
    Ok(())
}

#[cfg(windows)]
pub fn start_existing_service() -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .context("打开 Windows 服务管理器失败")?;
    let service = manager
        .open_service(
            SERVICE_NAME,
            ServiceAccess::START | ServiceAccess::QUERY_STATUS,
        )
        .context("未找到 ClashFlowService，请先安装")?;
    let status = service.query_status()?;
    if status.current_state != ServiceState::Running {
        service.start(&[] as &[&str])?;
    }
    Ok(())
}

#[cfg(windows)]
fn stop_and_delete_service(service_name: &str) -> Result<()> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .context("打开 Windows 服务管理器失败（需要管理员权限）")?;

    let Ok(service) = manager.open_service(
        service_name,
        ServiceAccess::STOP | ServiceAccess::QUERY_STATUS | ServiceAccess::DELETE,
    ) else {
        return Ok(());
    };

    if let Ok(status) = service.query_status() {
        if status.current_state != ServiceState::Stopped {
            let _ = service.stop();
            let deadline = Instant::now() + Duration::from_secs(8);
            while Instant::now() < deadline {
                if let Ok(st) = service.query_status() {
                    if st.current_state == ServiceState::Stopped {
                        break;
                    }
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }

    service.delete().context("删除服务失败")?;
    drop(service);

    // Wait briefly so SCM finishes purging the deleted service before reinstall
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if manager
            .open_service(service_name, ServiceAccess::QUERY_STATUS)
            .is_err()
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
    }

    Ok(())
}

fn same_path(a: &PathBuf, b: &PathBuf) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}
