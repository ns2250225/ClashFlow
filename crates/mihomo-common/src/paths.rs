use anyhow::{Context, Result};
use directories::BaseDirs;
use std::path::{Path, PathBuf};

pub const APP_DIR_NAME: &str = "MihomoFlow";
pub const MIHOMO_BIN_NAME: &str = "mihomo.exe";
pub const WINTUN_DLL_NAME: &str = "wintun.dll";
pub const SERVICE_BIN_NAME: &str = "mihomo-flow-service.exe";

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
        let base = if let Some(dirs) = BaseDirs::new() {
            dirs.config_dir().join(APP_DIR_NAME)
        } else {
            std::env::current_dir()?.join("data")
        };

        let paths = Self {
            profiles_dir: base.join("profiles"),
            runtime_dir: base.join("runtime"),
            logs_dir: base.join("logs"),
            state_file: base.join("state.json"),
            data_dir: base,
        };
        paths.ensure_dirs()?;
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
        self.logs_dir.join("mihomo.log")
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

pub fn installed_service_mihomo_exe() -> PathBuf {
    installed_service_dir().join(MIHOMO_BIN_NAME)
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

pub fn find_mihomo_bin() -> Option<PathBuf> {
    for dir in candidate_resource_dirs() {
        let p = dir.join(MIHOMO_BIN_NAME);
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
