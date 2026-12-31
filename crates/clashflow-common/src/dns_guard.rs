/// Detect Windows network interfaces whose statically configured IPv4 DNS (`NameServer`)
/// is stranded exclusively on loopback / FakeIP hijack addresses (`127.0.0.1` or `198.18.0.2`).
///
/// Pure Win32 Registry read — requires no admin privileges and spawns no subprocesses.
pub fn is_stranded_loopback_dns_value(raw: &str) -> bool {
    let entries: Vec<&str> = raw
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if entries.is_empty() {
        return false;
    }
    entries
        .iter()
        .all(|ip| *ip == "127.0.0.1" || *ip == "198.18.0.2")
}

#[cfg(windows)]
pub fn detect_stranded_loopback_dns() -> Vec<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_QUERY_VALUE, RegCloseKey,
        RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn read_reg_sz(parent: HKEY, subkey: &str, value_name: &str) -> Option<String> {
        let sub_w = to_wide(subkey);
        let mut hkey: HKEY = std::ptr::null_mut();
        let rc = unsafe {
            RegOpenKeyExW(parent, sub_w.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey)
        };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let val_w = to_wide(value_name);
        let mut buf = [0u16; 512];
        let mut buf_bytes = (buf.len() * 2) as u32;
        let qrc = unsafe {
            RegQueryValueExW(
                hkey,
                val_w.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut u8,
                &mut buf_bytes,
            )
        };
        unsafe { RegCloseKey(hkey) };
        if qrc != ERROR_SUCCESS || buf_bytes == 0 {
            return None;
        }
        let len = (buf_bytes as usize / 2).min(buf.len());
        Some(
            String::from_utf16_lossy(&buf[..len])
                .trim_end_matches('\0')
                .to_string(),
        )
    }

    let root_path = to_wide(r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces");
    let mut root_key: HKEY = std::ptr::null_mut();
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            root_path.as_ptr(),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE,
            &mut root_key,
        )
    };
    if rc != ERROR_SUCCESS {
        return Vec::new();
    }

    let mut stranded = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let erc = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                name_buf.as_mut_ptr(),
                &mut name_len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if erc != ERROR_SUCCESS {
            break;
        }
        idx += 1;

        let guid = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if let Some(ns) = read_reg_sz(root_key, &guid, "NameServer") {
            if is_stranded_loopback_dns_value(&ns) {
                let conn_sub = format!(
                    r"SYSTEM\CurrentControlSet\Control\Network\{{4D36E972-E325-11CE-BFC1-08002BE10318}}\{guid}\Connection"
                );
                if let Some(iface_name) = read_reg_sz(HKEY_LOCAL_MACHINE, &conn_sub, "Name") {
                    let trimmed = iface_name.trim();
                    if !trimmed.is_empty() && !stranded.iter().any(|x| x == trimmed) {
                        stranded.push(trimmed.to_string());
                    }
                }
            }
        }
    }

    unsafe { RegCloseKey(root_key) };
    stranded
}

#[cfg(not(windows))]
pub fn detect_stranded_loopback_dns() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_only_pure_loopback_or_fakeip_dns() {
        assert!(is_stranded_loopback_dns_value("127.0.0.1"));
        assert!(is_stranded_loopback_dns_value("198.18.0.2"));
        assert!(is_stranded_loopback_dns_value("127.0.0.1, 198.18.0.2"));
        assert!(!is_stranded_loopback_dns_value(""));
        assert!(!is_stranded_loopback_dns_value("223.5.5.5"));
        assert!(!is_stranded_loopback_dns_value("127.0.0.1,223.5.5.5"));
        assert!(!is_stranded_loopback_dns_value("10.0.0.53"));
    }
}
