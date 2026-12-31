use anyhow::{Context, Result};
use directories::BaseDirs;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "ClashFlow";
pub const LEGACY_APP_DIR_NAME: &str = "MihomoFlow";
pub const CORE_BIN_NAME: &str = "meow.exe";
pub const WINTUN_DLL_NAME: &str = "wintun.dll";
pub const SERVICE_BIN_NAME: &str = "clashflow-service.exe";
pub const VC_RUNTIME_DLLS: &[&str] = &[
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
];

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub profiles_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub state_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self> {
        let (base, legacy_base) = if let Some(dirs) = BaseDirs::new() {
            (
                dirs.config_dir().join(APP_DIR_NAME),
                Some(dirs.config_dir().join(LEGACY_APP_DIR_NAME)),
            )
        } else {
            (std::env::current_dir()?.join("data"), None)
        };

        let paths = Self {
            profiles_dir: base.join("profiles"),
            runtime_dir: base.join("runtime"),
            logs_dir: base.join("logs"),
            state_file: base.join("state.json"),
            data_dir: base,
        };
        paths.ensure_dirs()?;
        if let Some(legacy) = legacy_base {
            migrate_legacy_data_if_needed(&legacy, &paths);
        }
        Ok(paths)
    }

    pub fn ensure_dirs(&self) -> Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.profiles_dir)?;
        std::fs::create_dir_all(&self.runtime_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        Ok(())
    }

    pub fn runtime_config_file(&self) -> PathBuf {
        self.runtime_dir.join("runtime.yaml")
    }

    pub fn core_log_file(&self) -> PathBuf {
        self.logs_dir.join("meow.log")
    }

    pub fn core_dir(&self) -> PathBuf {
        self.data_dir.join("core")
    }

    pub fn traffic_stats_file(&self) -> PathBuf {
        self.data_dir.join("traffic_stats.json")
    }

    pub fn profile_path(&self, file_name: &str) -> PathBuf {
        self.profiles_dir.join(file_name)
    }
}

/// System-wide privileged directory where the Windows Service and trusted core binary live.
pub fn installed_service_dir() -> PathBuf {
    let program_data =
        std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".to_string());
    PathBuf::from(program_data).join(APP_DIR_NAME).join("service")
}

pub fn installed_service_exe() -> PathBuf {
    installed_service_dir().join(SERVICE_BIN_NAME)
}

pub fn installed_service_core_exe() -> PathBuf {
    installed_service_dir().join(CORE_BIN_NAME)
}

pub fn installed_service_wintun_dll() -> PathBuf {
    installed_service_dir().join(WINTUN_DLL_NAME)
}

/// Build candidate search directories around the running executable and current working directory.
fn candidate_resource_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            dirs.push(exe_dir.join("resources"));
            dirs.push(exe_dir.to_path_buf());
            // Support running from `target/debug` or `target/release` during development
            if let Some(p1) = exe_dir.parent() {
                dirs.push(p1.join("resources"));
                if let Some(p2) = p1.parent() {
                    dirs.push(p2.join("resources"));
                }
            }
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("resources"));
        dirs.push(cwd);
    }

    dirs.push(installed_service_dir());

    if let Some(base) = BaseDirs::new() {
        dirs.push(base.config_dir().join(APP_DIR_NAME).join("core"));
    }

    dirs
}

pub fn find_core_bin() -> Option<PathBuf> {
    // Prefer the self-extracted bundle core dir first when present (it ships side-by-side VC++ CRT DLLs & wintun.dll)
    if let Some(base) = BaseDirs::new() {
        let core_dir = base.config_dir().join(APP_DIR_NAME).join("core");
        let bundled = core_dir.join(CORE_BIN_NAME);
        if core_dir.join(".bundle_sha").is_file() && bundled.is_file() {
            return Some(bundled);
        }
    }
    for dir in candidate_resource_dirs() {
        let p = dir.join(CORE_BIN_NAME);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_wintun_dll() -> Option<PathBuf> {
    for dir in candidate_resource_dirs() {
        let p = dir.join(WINTUN_DLL_NAME);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn find_service_bin() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(base) = BaseDirs::new() {
        candidates.push(
            base.config_dir()
                .join(APP_DIR_NAME)
                .join("core")
                .join(SERVICE_BIN_NAME),
        );
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            candidates.push(exe_dir.join(SERVICE_BIN_NAME));
            candidates.push(exe_dir.join("resources").join(SERVICE_BIN_NAME));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("target").join("release").join(SERVICE_BIN_NAME));
        candidates.push(cwd.join("target").join("debug").join(SERVICE_BIN_NAME));
        candidates.push(cwd.join("resources").join(SERVICE_BIN_NAME));
        candidates.push(cwd.join(SERVICE_BIN_NAME));
    }
    candidates.push(installed_service_exe());

    candidates.into_iter().find(|p| p.is_file())
}

/// Ensure `wintun.dll` exists inside `target_dir` if we can locate it anywhere.
pub fn ensure_wintun_in_dir(target_dir: &Path) -> Result<bool> {
    let dst = target_dir.join(WINTUN_DLL_NAME);
    if dst.is_file() {
        return Ok(true);
    }
    if let Some(src) = find_wintun_dll() {
        if src != dst {
            std::fs::copy(&src, &dst)
                .with_context(|| format!("复制 wintun.dll 到 {} 失败", dst.display()))?;
        }
        return Ok(true);
    }
    Ok(false)
}

/// One-time migration from legacy `%APPDATA%\MihomoFlow` to `%APPDATA%\ClashFlow`
/// when the new directory does not yet contain `state.json`.
pub fn migrate_legacy_data_if_needed(legacy_dir: &Path, new_paths: &AppPaths) {
    if new_paths.state_file.is_file() {
        return;
    }
    let legacy_state = legacy_dir.join("state.json");
    if !legacy_state.is_file() {
        return;
    }

    let _ = std::fs::copy(&legacy_state, &new_paths.state_file);

    let legacy_stats = legacy_dir.join("traffic_stats.json");
    let new_stats = new_paths.traffic_stats_file();
    if legacy_stats.is_file() && !new_stats.is_file() {
        let _ = std::fs::copy(&legacy_stats, &new_stats);
    }

    let legacy_profiles = legacy_dir.join("profiles");
    if let Ok(entries) = std::fs::read_dir(&legacy_profiles) {
        for entry in entries.flatten() {
            let src = entry.path();
            if src.is_file() {
                let dst = new_paths.profiles_dir.join(entry.file_name());
                if !dst.is_file() {
                    let _ = std::fs::copy(&src, &dst);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_mihomo_flow_data_once() {
        let root = std::env::temp_dir().join(format!(
            "clashflow_migrate_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let legacy = root.join("MihomoFlow");
        let new_dir = root.join("ClashFlow");
        std::fs::create_dir_all(legacy.join("profiles")).unwrap();
        std::fs::write(legacy.join("state.json"), r#"{"initialized":true}"#).unwrap();
        std::fs::write(legacy.join("traffic_stats.json"), r#"{"days":{}}"#).unwrap();
        std::fs::write(legacy.join("profiles").join("sub1.yaml"), "proxies: []\n").unwrap();

        let paths = AppPaths {
            profiles_dir: new_dir.join("profiles"),
            runtime_dir: new_dir.join("runtime"),
            logs_dir: new_dir.join("logs"),
            state_file: new_dir.join("state.json"),
            data_dir: new_dir.clone(),
        };
        paths.ensure_dirs().unwrap();

        migrate_legacy_data_if_needed(&legacy, &paths);

        assert_eq!(
            std::fs::read_to_string(&paths.state_file).unwrap(),
            r#"{"initialized":true}"#
        );
        assert!(paths.traffic_stats_file().is_file());
        assert!(paths.profiles_dir.join("sub1.yaml").is_file());

        let _ = std::fs::remove_dir_all(&root);
    }
}
