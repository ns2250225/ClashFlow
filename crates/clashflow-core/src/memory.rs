use clashflow_common::MemorySnapshot;

/// Read the working set memory (in bytes) of a Windows process by PID.
#[cfg(windows)]
pub fn query_process_memory_bytes(pid: u32) -> Option<u64> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let is_self = pid == std::process::id();
        let handle = if is_self {
            GetCurrentProcess()
        } else {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
        };
        if handle.is_null() {
            return None;
        }

        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(handle, &mut counters, counters.cb);
        if !is_self {
            CloseHandle(handle);
        }
        if ok != 0 {
            Some(counters.WorkingSetSize as u64)
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn query_process_memory_bytes(_pid: u32) -> Option<u64> {
    None
}

/// Capture live memory usage of the GUI app, Mihomo core, and optional TUN service.
pub fn collect_memory_snapshot(
    core_pid: Option<u32>,
    core_api_inuse_bytes: u64,
    service_pid: Option<u32>,
) -> MemorySnapshot {
    let app_pid = std::process::id();
    let app_bytes = query_process_memory_bytes(app_pid).unwrap_or(0);

    let core_bytes = core_pid
        .and_then(query_process_memory_bytes)
        .filter(|&b| b > 0)
        .unwrap_or(core_api_inuse_bytes);

    let service_bytes = service_pid
        .and_then(query_process_memory_bytes)
        .unwrap_or(0);

    MemorySnapshot {
        app_pid,
        app_bytes,
        core_pid,
        core_bytes,
        service_pid,
        service_bytes,
    }
}
