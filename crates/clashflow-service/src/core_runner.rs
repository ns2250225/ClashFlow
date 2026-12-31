use anyhow::{Context, Result, anyhow};
use clashflow_common::{
    CORE_BIN_NAME, ServiceResponse, detect_stranded_loopback_dns, find_core_bin,
    installed_service_core_exe, installed_service_wintun_dll,
};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

struct RunningCore {
    child: Child,
    pid: u32,
    config_file: String,
    controller_port: Option<u16>,
    controller_secret: String,
    tun_enabled: bool,
    #[cfg(windows)]
    job_handle: isize,
}

impl Drop for RunningCore {
    fn drop(&mut self) {
        // Gracefully disable TUN via REST API BEFORE killing meow.exe so Windows physical NIC DNS
        // and Wintun routes are cleanly restored instead of being orphaned at 127.0.0.1.
        if let Some(port) = self.controller_port {
            graceful_disable_tun_sync(port, &self.controller_secret);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(windows)]
        if self.job_handle != 0 {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.job_handle as _);
            }
        }
        // Final safety net: if TUN was enabled and any NIC remained stranded on 127.0.0.1/198.18.0.2, reset to DHCP.
        if self.tun_enabled {
            let _ = restore_stranded_loopback_dns();
        }
    }
}

struct RunnerState {
    core: Option<RunningCore>,
    last_error: Option<String>,
}

pub struct CoreRunner {
    strict_trusted_bin: bool,
    state: Mutex<RunnerState>,
}

impl CoreRunner {
    pub fn new(strict_trusted_bin: bool) -> Self {
        Self {
            strict_trusted_bin,
            state: Mutex::new(RunnerState {
                core: None,
                last_error: None,
            }),
        }
    }

    pub fn start_core(
        &self,
        requested_bin: Option<String>,
        config_dir: String,
        config_file: String,
        log_file: String,
    ) -> Result<u32> {
        let cfg_path = PathBuf::from(&config_file);
        if !cfg_path.is_file() {
            return Err(anyhow!("配置文件不存在: {}", config_file));
        }
        let ext = cfg_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "yaml" && ext != "yml" {
            return Err(anyhow!("配置文件必须是 .yaml 或 .yml 格式"));
        }

        let cfg_dir_path = PathBuf::from(&config_dir);
        std::fs::create_dir_all(&cfg_dir_path)
            .with_context(|| format!("创建运行目录失败: {}", config_dir))?;

        let core_bin = self.resolve_core_bin(requested_bin)?;

        // Ensure wintun.dll is available both next to meow.exe and in config_dir
        ensure_wintun_available(&core_bin, &cfg_dir_path);

        // Stop any existing managed core before starting a new instance
        self.stop_core();

        let log_path = PathBuf::from(&log_file);
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let stdout_file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&log_path)
            .with_context(|| format!("无法创建内核日志文件: {}", log_file))?;
        let stderr_file = stdout_file.try_clone()?;

        let mut cmd = Command::new(&core_bin);
        cmd.arg("-d")
            .arg(&cfg_dir_path)
            .arg("-f")
            .arg(&cfg_path)
            .current_dir(&cfg_dir_path)
            .stdin(Stdio::null())
            .stdout(Stdio::from(stdout_file))
            .stderr(Stdio::from(stderr_file));

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .with_context(|| format!("启动 meow-rs 内核失败: {}", core_bin.display()))?;
        let pid = child.id();

        #[cfg(windows)]
        let job_handle = attach_kill_on_close_job(&child).unwrap_or(0);

        // Wait briefly to catch immediate fatal startup errors (e.g. bad YAML or port conflict)
        std::thread::sleep(Duration::from_millis(280));
        if let Ok(Some(exit_status)) = child.try_wait() {
            #[cfg(windows)]
            if job_handle != 0 {
                unsafe {
                    windows_sys::Win32::Foundation::CloseHandle(job_handle as _);
                }
            }
            let log_tail = read_log_tail(&log_path, 600);
            let msg = format!(
                "meow-rs 内核启动后立即退出 ({exit_status}){}",
                if log_tail.is_empty() {
                    String::new()
                } else {
                    format!(": {log_tail}")
                }
            );
            if let Ok(mut guard) = self.state.lock() {
                guard.last_error = Some(msg.clone());
            }
            return Err(anyhow!(msg));
        }

        let (controller_port, controller_secret, tun_enabled) =
            parse_runtime_yaml_hints(&cfg_path);

        let mut guard = self.state.lock().map_err(|_| anyhow!("核心状态锁异常"))?;
        guard.last_error = None;
        guard.core = Some(RunningCore {
            child,
            pid,
            config_file,
            controller_port,
            controller_secret,
            tun_enabled,
            #[cfg(windows)]
            job_handle,
        });
        Ok(pid)
    }

    pub fn stop_core(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.core.take();
        }
    }

    pub fn status(&self) -> (bool, Option<u32>, Option<String>, Option<String>) {
        let Ok(mut guard) = self.state.lock() else {
            return (false, None, None, Some("状态锁异常".to_string()));
        };

        let mut exited_err: Option<String> = None;
        if let Some(running) = guard.core.as_mut() {
            match running.child.try_wait() {
                Ok(Some(status)) => {
                    exited_err = Some(format!("meow-rs 内核已退出 ({status})"));
                }
                Ok(None) => {
                    return (
                        true,
                        Some(running.pid),
                        Some(running.config_file.clone()),
                        guard.last_error.clone(),
                    );
                }
                Err(e) => {
                    exited_err = Some(format!("查询 meow-rs 进程状态失败: {e}"));
                }
            }
        }

        if let Some(err) = exited_err {
            guard.core = None;
            guard.last_error = Some(err);
        }

        (false, None, None, guard.last_error.clone())
    }

    pub fn core_status_response(&self) -> ServiceResponse {
        let (running, pid, config_file, last_error) = self.status();
        ServiceResponse::CoreStatus {
            running,
            pid,
            config_file,
            last_error,
        }
    }

    fn resolve_core_bin(&self, requested_bin: Option<String>) -> Result<PathBuf> {
        if self.strict_trusted_bin {
            let trusted = installed_service_core_exe();
            if trusted.is_file() {
                return Ok(trusted);
            }
            return Err(anyhow!(
                "服务目录缺少受信任的 {} ({})，请重新安装 TUN 增强服务",
                CORE_BIN_NAME,
                trusted.display()
            ));
        }

        if let Some(req) = requested_bin {
            let p = PathBuf::from(&req);
            let is_core_name = p
                .file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.eq_ignore_ascii_case(CORE_BIN_NAME))
                .unwrap_or(false);
            if is_core_name && p.is_file() {
                return Ok(p);
            }
        }

        find_core_bin().ok_or_else(|| anyhow!("未找到 {CORE_BIN_NAME} 内核文件"))
    }
}

fn ensure_wintun_available(core_bin: &Path, config_dir: &Path) {
    let dst = config_dir.join("wintun.dll");
    if dst.is_file() {
        return;
    }
    let candidates = [
        core_bin.parent().map(|p| p.join("wintun.dll")),
        Some(installed_service_wintun_dll()),
        clashflow_common::find_wintun_dll(),
    ];
    for src in candidates.into_iter().flatten() {
        if src.is_file() && src != dst {
            let _ = std::fs::copy(&src, &dst);
            break;
        }
    }
}

fn read_log_tail(path: &Path, max_chars: usize) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let trimmed = content.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        trimmed
            .chars()
            .rev()
            .take(max_chars)
            .collect::<String>()
            .chars()
            .rev()
            .collect()
    }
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
        let ok = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if ok == 0 {
            CloseHandle(job);
            return Err(anyhow!("SetInformationJobObject 失败"));
        }
        let proc_handle = child.as_raw_handle() as _;
        if AssignProcessToJobObject(job, proc_handle) == 0 {
            CloseHandle(job);
            return Err(anyhow!("AssignProcessToJobObject 失败"));
        }
        Ok(job as isize)
    }
}

fn parse_runtime_yaml_hints(path: &Path) -> (Option<u16>, String, bool) {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (None, String::new(), false);
    };
    let mut port = None;
    let mut secret = String::new();
    let mut tun_enabled = false;
    let mut in_tun = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') && !line.starts_with('\t') {
            in_tun = trimmed == "tun:" || trimmed.starts_with("tun:");
            if let Some(rest) = trimmed.strip_prefix("external-controller:") {
                let val = rest.trim().trim_matches('"').trim_matches('\'');
                if let Some(p_str) = val.rsplit(':').next() {
                    if let Ok(p) = p_str.parse::<u16>() {
                        port = Some(p);
                    }
                }
            } else if let Some(rest) = trimmed.strip_prefix("secret:") {
                secret = rest.trim().trim_matches('"').trim_matches('\'').to_string();
            }
        } else if in_tun {
            if let Some(rest) = trimmed.strip_prefix("enable:") {
                tun_enabled = rest.trim().eq_ignore_ascii_case("true");
            }
        }
    }
    (port, secret, tun_enabled)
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

/// Reset any Windows interface whose static DNS is stranded exclusively on `127.0.0.1` / `198.18.0.2`
/// back to DHCP automatic DNS. Requires elevated/LocalSystem privileges.
#[cfg(windows)]
pub fn restore_stranded_loopback_dns() -> Result<Vec<String>> {
    let targets = detect_stranded_loopback_dns();
    let mut restored = Vec::new();
    for iface in targets {
        let mut cmd = Command::new("netsh");
        cmd.args([
            "interface",
            "ip",
            "set",
            "dns",
            &format!("name={iface}"),
            "source=dhcp",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
        if let Ok(status) = cmd.status() {
            if status.success() {
                restored.push(iface);
            }
        }
    }
    Ok(restored)
}

#[cfg(not(windows))]
pub fn restore_stranded_loopback_dns() -> Result<Vec<String>> {
    Ok(Vec::new())
}
