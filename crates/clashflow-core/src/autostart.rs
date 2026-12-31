use anyhow::{Result, anyhow};

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const RUN_VALUE_NAME: &str = "ClashFlow";
#[cfg(windows)]
const LEGACY_RUN_VALUE_NAME: &str = "MihomoFlow";

#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };

    let subkey = to_wide(RUN_KEY);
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

    let name = to_wide(RUN_VALUE_NAME);
    let mut size = 0u32;
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    unsafe { RegCloseKey(hkey) };
    rc == ERROR_SUCCESS && size > 0
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<()> {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
        RegOpenKeyExW, RegSetValueExW,
    };

    let subkey = to_wide(RUN_KEY);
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
        return Err(anyhow!("打开开机启动注册表失败 (code={status})"));
    }

    let name = to_wide(RUN_VALUE_NAME);
    let legacy_name = to_wide(LEGACY_RUN_VALUE_NAME);
    let res = if enabled {
        let exe = std::env::current_exe()?;
        let cmd_str = format!("\"{}\" --minimized", exe.display());
        let cmd_wide = to_wide(&cmd_str);
        let rc = unsafe {
            RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                cmd_wide.as_ptr() as *const u8,
                (cmd_wide.len() * 2) as u32,
            )
        };
        if rc != ERROR_SUCCESS {
            Err(anyhow!("写入开机启动项失败 (code={rc})"))
        } else {
            let _ = unsafe { RegDeleteValueW(hkey, legacy_name.as_ptr()) };
            Ok(())
        }
    } else {
        let _ = unsafe { RegDeleteValueW(hkey, legacy_name.as_ptr()) };
        let rc = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
        if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
            Err(anyhow!("移除开机启动项失败 (code={rc})"))
        } else {
            Ok(())
        }
    };

    unsafe { RegCloseKey(hkey) };
    res
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool) -> Result<()> {
    Ok(())
}
