use anyhow::{Result, anyhow};

#[cfg(windows)]
const INTERNET_SETTINGS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

#[cfg(windows)]
const DEFAULT_PROXY_OVERRIDE: &str = "localhost;127.*;10.*;172.16.*;172.17.*;172.18.*;172.19.*;172.20.*;172.21.*;172.22.*;172.23.*;172.24.*;172.25.*;172.26.*;172.27.*;172.28.*;172.29.*;172.30.*;172.31.*;192.168.*;<local>";

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Enable or disable the Windows per-user system proxy (WinInet / Internet Settings).
#[cfg(windows)]
pub fn set_system_proxy(enabled: bool, port: u16) -> Result<()> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Networking::WinInet::{
        INTERNET_OPTION_REFRESH, INTERNET_OPTION_SETTINGS_CHANGED, InternetSetOptionW,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_SZ, RegCloseKey, RegOpenKeyExW,
        RegSetValueExW,
    };

    let subkey = to_wide(INTERNET_SETTINGS_KEY);
    let mut hkey: HKEY = std::ptr::null_mut();

    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(anyhow!("打开系统代理注册表项失败 (code={status})"));
    }

    let result = (|| -> Result<()> {
        let enable_name = to_wide("ProxyEnable");
        let enable_val: u32 = if enabled { 1 } else { 0 };
        let rc = unsafe {
            RegSetValueExW(
                hkey,
                enable_name.as_ptr(),
                0,
                REG_DWORD,
                &enable_val as *const u32 as *const u8,
                std::mem::size_of::<u32>() as u32,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(anyhow!("写入 ProxyEnable 失败 (code={rc})"));
        }

        if enabled {
            let server_name = to_wide("ProxyServer");
            let server_val = to_wide(&format!("127.0.0.1:{port}"));
            let rc = unsafe {
                RegSetValueExW(
                    hkey,
                    server_name.as_ptr(),
                    0,
                    REG_SZ,
                    server_val.as_ptr() as *const u8,
                    (server_val.len() * 2) as u32,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(anyhow!("写入 ProxyServer 失败 (code={rc})"));
            }

            let override_name = to_wide("ProxyOverride");
            let override_val = to_wide(DEFAULT_PROXY_OVERRIDE);
            let rc = unsafe {
                RegSetValueExW(
                    hkey,
                    override_name.as_ptr(),
                    0,
                    REG_SZ,
                    override_val.as_ptr() as *const u8,
                    (override_val.len() * 2) as u32,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(anyhow!("写入 ProxyOverride 失败 (code={rc})"));
            }
        }

        unsafe {
            InternetSetOptionW(
                std::ptr::null_mut(),
                INTERNET_OPTION_SETTINGS_CHANGED,
                std::ptr::null_mut(),
                0,
            );
            InternetSetOptionW(
                std::ptr::null_mut(),
                INTERNET_OPTION_REFRESH,
                std::ptr::null_mut(),
                0,
            );
        }
        Ok(())
    })();

    unsafe {
        RegCloseKey(hkey);
    }

    result
}

/// Query whether Windows system proxy is currently enabled and points to our local port.
#[cfg(windows)]
pub fn is_system_proxy_enabled_for_port(port: u16) -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };

    let subkey = to_wide(INTERNET_SETTINGS_KEY);
    let mut hkey: HKEY = std::ptr::null_mut();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
    };
    if status != ERROR_SUCCESS {
        return false;
    }

    let enable_name = to_wide("ProxyEnable");
    let mut value: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            enable_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut value as *mut u32 as *mut u8,
            &mut size,
        )
    };

    if rc != ERROR_SUCCESS || value == 0 {
        unsafe { RegCloseKey(hkey) };
        return false;
    }

    let server_name = to_wide("ProxyServer");
    let mut buf = [0u16; 256];
    let mut buf_bytes = (buf.len() * 2) as u32;
    let rc2 = unsafe {
        RegQueryValueExW(
            hkey,
            server_name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut u8,
            &mut buf_bytes,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }

    if rc2 != ERROR_SUCCESS {
        return false;
    }

    let len = (buf_bytes as usize / 2).min(buf.len());
    let server = String::from_utf16_lossy(&buf[..len])
        .trim_end_matches('\0')
        .to_string();
    let expected = format!("127.0.0.1:{port}");
    server.eq_ignore_ascii_case(&expected)
        || server.eq_ignore_ascii_case(&format!("http://{expected}"))
}

#[cfg(not(windows))]
pub fn set_system_proxy(_enabled: bool, _port: u16) -> Result<()> {
    Ok(())
}

#[cfg(not(windows))]
pub fn is_system_proxy_enabled_for_port(_port: u16) -> bool {
    false
}
