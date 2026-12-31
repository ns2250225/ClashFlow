use crate::api::CoreApi;
use crate::config::build_runtime_config;
use crate::service_client::{
    is_current_process_elevated, query_service_status, service_start_core, service_stop_core,
};
use anyhow::{Context, Result, anyhow};
use clashflow_common::{
    AppPaths, AppSettings, CoreRunMode, ServiceInstallStatus, ensure_wintun_in_dir,
    find_core_bin,
};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct SidecarProcess {
    child: Child,
    #[cfg(windows)]
    job_handle: isize,
}

impl Drop for SidecarProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(windows)]
        if self.job_handle != 0 {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.job_handle as _);
            }
        }
    }
}

struct ManagerInner {
    mode: CoreRunMode,
    sidecar: Option<SidecarProcess>,
    controller_port: u16,
    controller_secret: String,
    tun_enabled: bool,
}

pub struct CoreManager {
    paths: AppPaths,
    inner: Mutex<ManagerInner>,
}

impl CoreManager {
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            inner: Mutex::new(ManagerInner {
                mode: CoreRunMode::Stopped,
                sidecar: None,
                controller_port: 19090,
                controller_secret: String::new(),
                tun_enabled: false,
            }),
        }
    }

    pub fn run_mode(&self) -> CoreRunMode {
        self.inner
            .lock()
            .map(|g| g.mode)
            .unwrap_or(CoreRunMode::Stopped)
    }

    pub fn sidecar_pid(&self) -> Option<u32> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.sidecar.as_ref().map(|s| s.child.id()))
    }

    /// Generate runtime.yaml and start meow-rs core via Service Mode (if TUN enhancement plugin is running)
    /// or Sidecar Mode (user-space process). Automatically picks a free local controller port if occupied.
    pub async fn start_or_restart(
        &self,
        profile_yaml: &str,
        settings: &AppSettings,
    ) -> Result<(CoreRunMode, String, u16)> {
        let mut effective = settings.clone();
        effective.controller_port = resolve_available_port(settings.controller_port);

        let runtime_yaml = build_runtime_config(profile_yaml, &effective)?;
        let runtime_file = self.paths.runtime_config_file();
        std::fs::write(&runtime_file, runtime_yaml)
            .with_context(|| format!("写入运行时配置失败: {}", runtime_file.display()))?;

        let _ = ensure_wintun_in_dir(&self.paths.runtime_dir);

        let service_status = query_service_status();
        let use_service = matches!(service_status, ServiceInstallStatus::Running { .. });

        if effective.tun_mode && !use_service && !is_current_process_elevated() {
            return Err(anyhow!(
                "开启 TUN 虚拟网卡需要先安装并运行「TUN 增强服务插件」（安装一次后即可永久免管理员权限启停 TUN）"
            ));
        }

        // Stop any running core cleanly (tearing down TUN DNS before killing process)
        self.stop();

        let mode = if use_service {
            let core_bin = find_core_bin().map(|p| p.to_string_lossy().to_string());
            service_start_core(
                core_bin,
                &self.paths.runtime_dir,
                &runtime_file,
                &self.paths.core_log_file(),
            )?;
            if let Ok(mut guard) = self.inner.lock() {
                guard.mode = CoreRunMode::Service;
            }
            CoreRunMode::Service
        } else {
            self.start_sidecar(&runtime_file)?;
            CoreRunMode::Sidecar
        };

        if let Ok(mut guard) = self.inner.lock() {
            guard.controller_port = effective.controller_port;
            guard.controller_secret = effective.controller_secret.clone();
            guard.tun_enabled = effective.tun_mode;
        }

        // Wait until meow-rs REST controller responds with version
        let api = CoreApi::new(effective.controller_port, effective.controller_secret.clone())?;
        let version = wait_for_controller(&api, Duration::from_secs(6)).await?;
        Ok((mode, version, effective.controller_port))
    }

    /// Hot-reload runtime.yaml into an already running core when mode does not need to change.
    pub async fn reload_runtime_config(
        &self,
        profile_yaml: &str,
        settings: &AppSettings,
    ) -> Result<()> {
        let runtime_yaml = build_runtime_config(profile_yaml, settings)?;
        let runtime_file = self.paths.runtime_config_file();
        std::fs::write(&runtime_file, runtime_yaml)?;
        let _ = ensure_wintun_in_dir(&self.paths.runtime_dir);

        let api = CoreApi::new(settings.controller_port, settings.controller_secret.clone())?;
        api.reload_config(&runtime_file).await?;
        if let Ok(mut guard) = self.inner.lock() {
            guard.controller_port = settings.controller_port;
            guard.controller_secret = settings.controller_secret.clone();
            guard.tun_enabled = settings.tun_mode;
        }
        Ok(())
    }

    pub fn set_tun_active(&self, enabled: bool) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.tun_enabled = enabled;
        }
    }

    pub fn stop(&self) {
        let (prev_mode, ctrl_port, ctrl_secret, tun_was_on) = {
            let Ok(guard) = self.inner.lock() else {
                return;
            };
            (
                guard.mode,
                guard.controller_port,
                guard.controller_secret.clone(),
                guard.tun_enabled,
            )
        };

        // Gracefully turn off TUN via REST API BEFORE terminating meow.exe so Windows physical NIC DNS
        // and Wintun routes are restored cleanly instead of being orphaned by TerminateProcess.
        if prev_mode != CoreRunMode::Stopped && tun_was_on && ctrl_port > 0 {
            graceful_disable_tun_sync(ctrl_port, &ctrl_secret);
        }

        let prev_mode = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            let prev = guard.mode;
            guard.sidecar.take();
            guard.mode = CoreRunMode::Stopped;
            guard.tun_enabled = false;
            prev
        };

        if prev_mode == CoreRunMode::Service {
            let _ = service_stop_core();
        }
    }

    fn start_sidecar(&self, runtime_file: &std::path::Path) -> Result<()> {
        let core_bin = find_core_bin().ok_or_else(|| {
            anyhow!("未找到 meow.exe，请运行 scripts/download-core.ps1 或将其放入 resources 目录")
        })?;

        let log_path = self.paths.core_log_file();
        let stdout_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_path)?;
        let stderr_file = stdout_file.try_clone()?;

        let mut cmd = Command::new(&core_bin);
        cmd.arg("-d")
            .arg(&self.paths.runtime_dir)
            .arg("-f")
            .arg(runtime_file)
            .current_dir(&self.paths.runtime_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file));

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("启动 meow-rs 内核失败: {}", core_bin.display()))?;

        #[cfg(windows)]
        let job_handle = attach_kill_on_close_job(&child).unwrap_or(0);

        std::thread::sleep(Duration::from_millis(220));
        if let Ok(Some(exit_status)) = child.try_wait() {
            #[cfg(windows)]
            if job_handle != 0 {
                unsafe {
                    windows_sys::Win32::Foundation::CloseHandle(job_handle as _);
                }
            }
            let log_text = std::fs::read_to_string(&log_path).unwrap_or_default();
            let missing_dll = exit_status.code() == Some(-1073741515); // 0xC0000135 STATUS_DLL_NOT_FOUND
            if missing_dll {
                return Err(anyhow!(
                    "meow-rs 内核启动失败（缺少系统运行库 DLL，请安装最新单文件版或 VC++ 运行库）"
                ));
            }
            return Err(anyhow!(
                "meow-rs 内核启动失败并退出 ({exit_status}): {}",
                log_text.trim()
            ));
        }

        let mut guard = self.inner.lock().map_err(|_| anyhow!("核心锁异常"))?;
        guard.sidecar = Some(SidecarProcess {
            child,
            #[cfg(windows)]
            job_handle,
        });
        guard.mode = CoreRunMode::Sidecar;
        Ok(())
    }
}

impl Drop for CoreManager {
    fn drop(&mut self) {
        self.stop();
    }
}

fn graceful_disable_tun_sync(port: u16, secret: &str) {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
        return;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));

    let body = r#"{"tun":{"enable":false}}"#;
    let req = format!(
        "PATCH /configs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {secret}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    if stream.write_all(req.as_bytes()).is_ok() {
        let mut buf = [0u8; 256];
        let _ = stream.read(&mut buf);
    }
}

async fn wait_for_controller(api: &CoreApi, timeout: Duration) -> Result<String> {
    let deadline = Instant::now() + timeout;
    let mut last_err = None;
    while Instant::now() < deadline {
        match api.get_version().await {
            Ok(v) => return Ok(v),
            Err(e) => {
                last_err = Some(e);
                tokio::time::sleep(Duration::from_millis(180)).await;
            }
        }
    }
    Err(anyhow!(
        "等待 meow-rs 控制接口就绪超时: {}",
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "未知错误".to_string())
    ))
}

fn resolve_available_port(preferred: u16) -> u16 {
    if std::net::TcpListener::bind(("127.0.0.1", preferred)).is_ok() {
        return preferred;
    }
    for candidate in preferred.saturating_add(1)..preferred.saturating_add(50) {
        if std::net::TcpListener::bind(("127.0.0.1", candidate)).is_ok() {
            return candidate;
        }
    }
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(preferred)
}

#[cfg(windows)]
fn attach_kill_on_close_job(child: &Child) -> Result<isize> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return Err(anyhow!("CreateJobObjectW 失败"));
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            CloseHandle(job);
            return Err(anyhow!("SetInformationJobObject 失败"));
        }
        if AssignProcessToJobObject(job, child.as_raw_handle() as _) == 0 {
            CloseHandle(job);
            return Err(anyhow!("AssignProcessToJobObject 失败"));
        }
        Ok(job as isize)
    }
}
