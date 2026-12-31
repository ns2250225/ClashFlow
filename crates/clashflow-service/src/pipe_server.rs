use crate::core_runner::CoreRunner;
use anyhow::{Result, anyhow};
use clashflow_common::{
    PIPE_NAME, PROTOCOL_VERSION, ServiceRequest, ServiceResponse, encode_json_line,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
pub struct ShutdownSignal {
    event: isize,
    stopped: AtomicBool,
}

#[cfg(windows)]
unsafe impl Send for ShutdownSignal {}
#[cfg(windows)]
unsafe impl Sync for ShutdownSignal {}

#[cfg(windows)]
impl ShutdownSignal {
    pub fn new() -> Result<Self> {
        use windows_sys::Win32::System::Threading::CreateEventW;
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if event.is_null() {
            return Err(anyhow!("CreateEventW 失败"));
        }
        Ok(Self {
            event: event as isize,
            stopped: AtomicBool::new(false),
        })
    }

    pub fn trigger(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        unsafe {
            windows_sys::Win32::System::Threading::SetEvent(self.event as _);
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    fn raw_handle(&self) -> *mut core::ffi::c_void {
        self.event as _
    }
}

#[cfg(windows)]
impl Drop for ShutdownSignal {
    fn drop(&mut self) {
        if self.event != 0 {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.event as _);
            }
        }
    }
}

#[cfg(windows)]
pub fn run_pipe_server(runner: Arc<CoreRunner>, shutdown: Arc<ShutdownSignal>) -> Result<()> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
        LocalFree, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, FlushFileBuffers, PIPE_ACCESS_DUPLEX,
    };
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, WaitForMultipleObjects,
    };

    let pipe_wide: Vec<u16> = OsStr::new(PIPE_NAME)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // Grant SYSTEM & Builtin Admins full control, and Authenticated Users read/write access
    // so non-admin desktop clients can send IPC commands without UAC elevation.
    let sddl_wide: Vec<u16> = OsStr::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    tracing::info!("TUN 增强服务管道监听中: {}", PIPE_NAME);

    while !shutdown.is_stopped() {
        let mut sd_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let sd_ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl_wide.as_ptr(),
                1, // SDDL_REVISION_1
                &mut sd_ptr,
                std::ptr::null_mut(),
            )
        };
        if sd_ok == 0 {
            return Err(anyhow!("构建管道安全描述符失败"));
        }

        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd_ptr,
            bInheritHandle: 0,
        };

        let pipe = unsafe {
            CreateNamedPipeW(
                pipe_wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                &sa,
            )
        };

        unsafe {
            LocalFree(sd_ptr);
        }

        if pipe == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            tracing::error!("CreateNamedPipeW 失败: error={err}");
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
        }

        let io_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if io_event.is_null() {
            unsafe { CloseHandle(pipe) };
            continue;
        }

        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = io_event;

        let connected = unsafe {
            let res = ConnectNamedPipe(pipe, &mut overlapped);
            if res != 0 {
                true
            } else {
                let err = GetLastError();
                if err == ERROR_PIPE_CONNECTED {
                    true
                } else if err == ERROR_IO_PENDING {
                    let handles = [io_event, shutdown.raw_handle()];
                    let wait = WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE);
                    if wait == WAIT_OBJECT_0 {
                        let mut dummy = 0u32;
                        GetOverlappedResult(pipe, &overlapped, &mut dummy, 0) != 0
                    } else {
                        // Shutdown signaled
                        CancelIoEx(pipe, &overlapped);
                        false
                    }
                } else {
                    false
                }
            }
        };

        unsafe { CloseHandle(io_event) };

        if !connected {
            unsafe { CloseHandle(pipe) };
            if shutdown.is_stopped() {
                break;
            }
            continue;
        }

        let runner_clone = Arc::clone(&runner);
        let pipe_raw = pipe as isize;
        std::thread::spawn(move || {
            handle_client_pipe(pipe_raw as _, &runner_clone);
            unsafe {
                FlushFileBuffers(pipe_raw as _);
                DisconnectNamedPipe(pipe_raw as _);
                CloseHandle(pipe_raw as _);
            }
        });
    }

    runner.stop_core();
    tracing::info!("TUN 增强服务管道监听已停止");
    Ok(())
}

#[cfg(windows)]
fn handle_client_pipe(pipe: *mut core::ffi::c_void, runner: &CoreRunner) {
    let request_line = match read_line_overlapped(pipe, 64 * 1024) {
        Ok(line) => line,
        Err(err) => {
            tracing::warn!("读取管道请求失败: {err}");
            return;
        }
    };

    let response = match serde_json::from_str::<ServiceRequest>(request_line.trim()) {
        Ok(req) => dispatch_request(req, runner),
        Err(err) => ServiceResponse::Error {
            message: format!("无效的请求格式: {err}"),
        },
    };

    if let Ok(bytes) = encode_json_line(&response) {
        if let Err(err) = write_all_overlapped(pipe, &bytes) {
            tracing::warn!("写入管道响应失败: {err}");
        }
    }
}

fn dispatch_request(req: ServiceRequest, runner: &CoreRunner) -> ServiceResponse {
    match req {
        ServiceRequest::Ping => {
            let (core_running, core_pid, config_file, _) = runner.status();
            ServiceResponse::Pong {
                version: PROTOCOL_VERSION.to_string(),
                service_pid: std::process::id(),
                core_running,
                core_pid,
                config_file,
            }
        }
        ServiceRequest::StartCore {
            bin_path,
            config_dir,
            config_file,
            log_file,
        } => match runner.start_core(bin_path, config_dir, config_file, log_file) {
            Ok(pid) => ServiceResponse::CoreStarted { pid },
            Err(err) => ServiceResponse::Error {
                message: err.to_string(),
            },
        },
        ServiceRequest::StopCore => {
            runner.stop_core();
            ServiceResponse::CoreStopped
        }
        ServiceRequest::GetCoreStatus => runner.core_status_response(),
        ServiceRequest::RestoreSystemDns => match crate::core_runner::restore_stranded_loopback_dns() {
            Ok(restored) => ServiceResponse::DnsRestored { restored },
            Err(err) => ServiceResponse::Error {
                message: err.to_string(),
            },
        },
    }
}

#[cfg(windows)]
fn read_line_overlapped(pipe: *mut core::ffi::c_void, max_len: usize) -> Result<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::ReadFile;
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    let mut out = Vec::with_capacity(512);
    let mut chunk = [0u8; 4096];

    loop {
        let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if ev.is_null() {
            return Err(anyhow!("CreateEventW 失败"));
        }
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = ev;

        let mut bytes_read = 0u32;
        let ok = unsafe {
            let r = ReadFile(
                pipe,
                chunk.as_mut_ptr(),
                chunk.len() as u32,
                &mut bytes_read,
                &mut ov,
            );
            if r != 0 {
                true
            } else if GetLastError() == ERROR_IO_PENDING {
                let w = WaitForSingleObject(ev, 5000);
                if w == WAIT_OBJECT_0 {
                    GetOverlappedResult(pipe, &ov, &mut bytes_read, 0) != 0
                } else {
                    CancelIoEx(pipe, &ov);
                    false
                }
            } else {
                false
            }
        };
        unsafe { CloseHandle(ev) };

        if !ok || bytes_read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..bytes_read as usize]);
        if out.contains(&b'\n') || out.len() >= max_len {
            break;
        }
    }

    String::from_utf8(out).map_err(|e| anyhow!("请求不是合法 UTF-8: {e}"))
}

#[cfg(windows)]
fn write_all_overlapped(pipe: *mut core::ffi::c_void, mut data: &[u8]) -> Result<()> {
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, GetLastError, WAIT_OBJECT_0};
    use windows_sys::Win32::Storage::FileSystem::WriteFile;
    use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    while !data.is_empty() {
        let ev = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if ev.is_null() {
            return Err(anyhow!("CreateEventW 失败"));
        }
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = ev;

        let mut written = 0u32;
        let ok = unsafe {
            let r = WriteFile(
                pipe,
                data.as_ptr(),
                data.len() as u32,
                &mut written,
                &mut ov,
            );
            if r != 0 {
                true
            } else if GetLastError() == ERROR_IO_PENDING {
                let w = WaitForSingleObject(ev, 5000);
                if w == WAIT_OBJECT_0 {
                    GetOverlappedResult(pipe, &ov, &mut written, 0) != 0
                } else {
                    CancelIoEx(pipe, &ov);
                    false
                }
            } else {
                false
            }
        };
        unsafe { CloseHandle(ev) };

        if !ok || written == 0 {
            return Err(anyhow!("WriteFile 写入失败"));
        }
        data = &data[written as usize..];
    }
    Ok(())
}
