use std::path::PathBuf;

/// Show native Windows Open File dialog to choose a custom rules file (`.yaml`/`.yml`/`.json`/`.txt`).
#[cfg(windows)]
pub fn pick_open_rules_file() -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };

    let filter = encode_filter(&[
        ("自定义规则文件 (*.yaml;*.yml;*.json;*.txt;*.list)", "*.yaml;*.yml;*.json;*.txt;*.list"),
        ("YAML 规则 (*.yaml;*.yml)", "*.yaml;*.yml"),
        ("JSON 规则 (*.json)", "*.json"),
        ("纯文本规则 (*.txt;*.list)", "*.txt;*.list"),
        ("所有文件 (*.*)", "*.*"),
    ]);
    let title: Vec<u16> = OsStr::new("导入自定义分流规则")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut file_buf = vec![0u16; 4096];
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }

    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let s = String::from_utf16_lossy(&file_buf[..len]);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(s))
    }
}

/// Show native Windows Save File dialog to export custom rules as `.yaml`, `.json`, or `.txt`.
#[cfg(windows)]
pub fn pick_save_rules_file() -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
        OPENFILENAMEW,
    };

    let filter = encode_filter(&[
        ("YAML 规则文件 (*.yaml)", "*.yaml"),
        ("JSON 规则文件 (*.json)", "*.json"),
        ("纯文本规则 (*.txt)", "*.txt"),
    ]);
    let title: Vec<u16> = OsStr::new("导出自定义分流规则")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let def_ext: Vec<u16> = OsStr::new("yaml")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut file_buf = vec![0u16; 4096];
    let default_name: Vec<u16> = OsStr::new("clashflow-custom-rules.yaml")
        .encode_wide()
        .collect();
    file_buf[..default_name.len()].copy_from_slice(&default_name);

    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.lpstrDefExt = def_ext.as_ptr();
    ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    let ok = unsafe { GetSaveFileNameW(&mut ofn) };
    if ok == 0 {
        return None;
    }

    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    let s = String::from_utf16_lossy(&file_buf[..len]);
    if s.is_empty() {
        return None;
    }

    let mut path = PathBuf::from(s);
    if path.extension().is_none() {
        let ext = match ofn.nFilterIndex {
            2 => "json",
            3 => "txt",
            _ => "yaml",
        };
        path.set_extension(ext);
    }
    Some(path)
}

#[cfg(windows)]
fn encode_filter(pairs: &[(&str, &str)]) -> Vec<u16> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    let mut out = Vec::new();
    for (desc, pat) in pairs {
        out.extend(OsStr::new(desc).encode_wide());
        out.push(0);
        out.extend(OsStr::new(pat).encode_wide());
        out.push(0);
    }
    out.push(0);
    out
}

#[cfg(not(windows))]
pub fn pick_open_rules_file() -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
pub fn pick_save_rules_file() -> Option<PathBuf> {
    None
}
