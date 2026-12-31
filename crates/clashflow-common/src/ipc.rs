use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};

pub const SERVICE_NAME: &str = "ClashFlowService";
pub const LEGACY_SERVICE_NAME: &str = "MihomoFlowService";
pub const SERVICE_DISPLAY_NAME: &str = "ClashFlow TUN Enhancement Service";
pub const SERVICE_DESCRIPTION: &str =
    "为 ClashFlow 提供免管理员权限的 TUN 虚拟网卡核心托管服务 (meow-rs)。";
pub const PIPE_NAME: &str = r"\\.\pipe\clashflow-service";
pub const PROTOCOL_VERSION: &str = "0.3.0-meow";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ServiceRequest {
    Ping,
    StartCore {
        /// Optional override in console dev mode; Windows Service mode always uses trusted installed meow.exe
        bin_path: Option<String>,
        config_dir: String,
        config_file: String,
        log_file: String,
    },
    StopCore,
    GetCoreStatus,
    RestoreSystemDns,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ServiceResponse {
    Pong {
        version: String,
        service_pid: u32,
        core_running: bool,
        core_pid: Option<u32>,
        config_file: Option<String>,
    },
    CoreStarted {
        pid: u32,
    },
    CoreStopped,
    DnsRestored {
        restored: Vec<String>,
    },
    CoreStatus {
        running: bool,
        pid: Option<u32>,
        config_file: Option<String>,
        last_error: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Encode a message as a single JSON line (`\n`-terminated).
pub fn encode_json_line<T: Serialize>(msg: &T) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(msg)?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// Send a single synchronous RPC request to the Windows Named Pipe service.
#[cfg(windows)]
pub fn send_pipe_request(req: &ServiceRequest) -> Result<ServiceResponse> {
    use std::fs::OpenOptions;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Duration;
    use windows_sys::Win32::System::Pipes::WaitNamedPipeW;

    let pipe_wide: Vec<u16> = std::ffi::OsStr::new(PIPE_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Retry briefly if pipe instance is momentarily busy handling another request
    let mut last_err = None;
    for attempt in 0..5 {
        match OpenOptions::new().read(true).write(true).open(PIPE_NAME) {
            Ok(mut pipe) => {
                let payload = encode_json_line(req)?;
                pipe.write_all(&payload)
                    .context("向 TUN 增强服务管道写入请求失败")?;
                pipe.flush()?;

                let mut reader = BufReader::new(pipe);
                let mut line = String::new();
                let n = reader
                    .read_line(&mut line)
                    .context("读取 TUN 增强服务响应失败")?;
                if n == 0 {
                    return Err(anyhow!("TUN 增强服务关闭了连接，未返回响应"));
                }
                let resp: ServiceResponse = serde_json::from_str(line.trim())
                    .with_context(|| format!("解析 TUN 服务响应失败: {}", line.trim()))?;
                return Ok(resp);
            }
            Err(err) => {
                last_err = Some(err);
                unsafe {
                    WaitNamedPipeW(pipe_wide.as_ptr(), 400);
                }
                if attempt < 4 {
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
        }
    }

    Err(anyhow!(
        "无法连接到 TUN 增强服务 ({}): {}",
        PIPE_NAME,
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "未知错误".to_string())
    ))
}

#[cfg(not(windows))]
pub fn send_pipe_request(_req: &ServiceRequest) -> Result<ServiceResponse> {
    Err(anyhow!("Windows Named Pipe 服务仅在 Windows 平台受支持"))
}
