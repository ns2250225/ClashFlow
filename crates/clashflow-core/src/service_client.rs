use anyhow::{Result, anyhow};
use clashflow_common::{
    PROTOCOL_VERSION, SERVICE_NAME, ServiceInstallStatus, ServiceRequest, ServiceResponse,
    find_core_bin, find_service_bin, find_wintun_dll, send_pipe_request,
};
use std::path::Path;

/// Query the live status of the TUN Enhancement Windows Service (`ClashFlowService`).
/// Works cleanly from a non-elevated user process.
pub fn query_service_status() -> ServiceInstallStatus {
    // Fast path: if the Named Pipe responds to Ping, verify protocol/core version matches meow-rs.
    if let Ok(ServiceResponse::Pong {
        version,
        service_pid,
        core_running,
        core_pid,
        ..
    }) = send_pipe_request(&ServiceRequest::Ping)
    {
        if version != PROTOCOL_VERSION {
            return ServiceInstallStatus::Outdated { version };
        }
        return ServiceInstallStatus::Running {
            version,
            service_pid,
            core_running,
            core_pid,
        };
    }

    #[cfg(windows)]
    {
        query_scm_status()
    }
    #[cfg(not(windows))]
    {
        ServiceInstallStatus::NotInstalled
    }
}

#[cfg(windows)]
fn query_scm_status() -> ServiceInstallStatus {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, GetLastError};
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START_PENDING,
        SERVICE_STATUS,
    };

    let svc_name: Vec<u16> = std::ffi::OsStr::new(SERVICE_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return ServiceInstallStatus::Error("无法连接 Windows 服务管理器".to_string());
        }

        let svc = OpenServiceW(scm, svc_name.as_ptr(), SERVICE_QUERY_STATUS);
        if svc.is_null() {
            let err = GetLastError();
            CloseServiceHandle(scm);
            if err == ERROR_SERVICE_DOES_NOT_EXIST {
                return ServiceInstallStatus::NotInstalled;
            }
            return ServiceInstallStatus::Error(format!("查询服务状态失败 (code={err})"));
        }

        let mut status: SERVICE_STATUS = std::mem::zeroed();
        let ok = QueryServiceStatus(svc, &mut status);
        CloseServiceHandle(svc);
        CloseServiceHandle(scm);

        if ok == 0 {
            return ServiceInstallStatus::Error("QueryServiceStatus 调用失败".to_string());
        }

        if status.dwCurrentState == SERVICE_RUNNING
            || status.dwCurrentState == SERVICE_START_PENDING
        {
            ServiceInstallStatus::Error("服务正在运行但管道暂未就绪".to_string())
        } else {
            ServiceInstallStatus::Stopped
        }
    }
}

/// Check if the current desktop process is already running with Administrator privileges.
#[cfg(windows)]
pub fn is_current_process_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

#[cfg(not(windows))]
pub fn is_current_process_elevated() -> bool {
    false
}

/// Trigger a single UAC prompt to install & start `ClashFlowService`.
/// After this succeeds, starting/stopping TUN never requires admin rights again.
pub fn install_service_elevated() -> Result<()> {
    let service_exe = find_service_bin().ok_or_else(|| {
        anyhow!("未找到 clashflow-service.exe，请先编译或确保服务组件与主程序在同一目录")
    })?;
    let core_bin = find_core_bin()
        .ok_or_else(|| anyhow!("未找到 meow.exe，请先运行下载脚本或检查 resources 目录"))?;

    let mut params = format!("install --core \"{}\"", core_bin.display());
    if let Some(wintun) = find_wintun_dll() {
        params.push_str(&format!(" --wintun \"{}\"", wintun.display()));
    }

    run_elevated_and_wait(&service_exe, &params)?;

    // Verify service responds after installation
    match query_service_status() {
        ServiceInstallStatus::Running { .. } => Ok(()),
        other => Err(anyhow!("服务安装完成但状态异常: {:?}", other)),
    }
}

/// Trigger a single UAC prompt to uninstall `ClashFlowService`.
pub fn uninstall_service_elevated() -> Result<()> {
    let service_exe = find_service_bin().ok_or_else(|| anyhow!("未找到服务程序"))?;
    run_elevated_and_wait(&service_exe, "uninstall")
}

/// Trigger a single UAC prompt to start an already-installed stopped `ClashFlowService`.
pub fn start_service_elevated() -> Result<()> {
    let service_exe = find_service_bin().ok_or_else(|| anyhow!("未找到服务程序"))?;
    run_elevated_and_wait(&service_exe, "start")
}

/// Trigger a single UAC prompt to restore Windows interfaces stranded on `127.0.0.1` DNS back to DHCP.
pub fn restore_system_dns_elevated() -> Result<()> {
    let service_exe = find_service_bin().ok_or_else(|| anyhow!("未找到服务程序"))?;
    run_elevated_and_wait(&service_exe, "restore-dns")
}

#[cfg(windows)]
fn run_elevated_and_wait(exe: &Path, params: &str) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let to_wide = |s: &str| -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };

    let verb = to_wide("runas");
    let file = to_wide(&exe.to_string_lossy());
    let parameters = to_wide(params);

    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = file.as_ptr();
    sei.lpParameters = parameters.as_ptr();
    sei.nShow = SW_HIDE as i32;

    let ok = unsafe { ShellExecuteExW(&mut sei) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == 1223 {
            // ERROR_CANCELLED
            return Err(anyhow!("已取消管理员授权 (UAC)"));
        }
        return Err(anyhow!("请求管理员权限运行服务安装器失败 (code={err})"));
    }

    if !sei.hProcess.is_null() {
        unsafe {
            WaitForSingleObject(sei.hProcess, INFINITE);
            let mut exit_code: u32 = 1;
            GetExitCodeProcess(sei.hProcess, &mut exit_code);
            CloseHandle(sei.hProcess);
            if exit_code != 0 {
                return Err(anyhow!("服务安装/操作命令返回错误代码: {exit_code}"));
            }
        }
    }

    Ok(())
}

#[cfg(not(windows))]
fn run_elevated_and_wait(_exe: &Path, _params: &str) -> Result<()> {
    Err(anyhow!("仅支持 Windows 平台"))
}

pub fn service_start_core(
    bin_path: Option<String>,
    config_dir: &Path,
    config_file: &Path,
    log_file: &Path,
) -> Result<u32> {
    let resp = send_pipe_request(&ServiceRequest::StartCore {
        bin_path,
        config_dir: config_dir.to_string_lossy().to_string(),
        config_file: config_file.to_string_lossy().to_string(),
        log_file: log_file.to_string_lossy().to_string(),
    })?;
    match resp {
        ServiceResponse::CoreStarted { pid } => Ok(pid),
        ServiceResponse::Error { message } => Err(anyhow!(message)),
        other => Err(anyhow!("服务返回了非预期响应: {:?}", other)),
    }
}

pub fn service_stop_core() -> Result<()> {
    let resp = send_pipe_request(&ServiceRequest::StopCore)?;
    match resp {
        ServiceResponse::CoreStopped => Ok(()),
        ServiceResponse::Error { message } => Err(anyhow!(message)),
        other => Err(anyhow!("停止内核时返回非预期响应: {:?}", other)),
    }
}

/// Ask the running LocalSystem TUN service to restore interfaces stranded on loopback DNS (no UAC needed).
pub fn service_restore_system_dns() -> Result<Vec<String>> {
    let resp = send_pipe_request(&ServiceRequest::RestoreSystemDns)?;
    match resp {
        ServiceResponse::DnsRestored { restored } => Ok(restored),
        ServiceResponse::Error { message } => Err(anyhow!(message)),
        other => Err(anyhow!("恢复系统 DNS 时返回非预期响应: {:?}", other)),
    }
}
