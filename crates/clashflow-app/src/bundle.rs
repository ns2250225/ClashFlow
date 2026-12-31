use anyhow::Result;
use std::path::Path;

/// Extract embedded compressed runtime components (`meow.exe`, `wintun.dll`, `clashflow-service.exe`,
/// plus bundled VC++ CRT DLLs required by `meow.exe`) into `%APPDATA%\ClashFlow\core\` on first launch
/// so the single standalone `.exe` runs on clean Windows 10/11 machines without VC++ Redistributable.
#[cfg(feature = "embed-bundle")]
pub fn ensure_extracted_bundle(core_dir: &Path) -> Result<()> {
    use anyhow::Context;
    use flate2::read::GzDecoder;
    use std::io::Read;

    const BUNDLE_SHA: &str = include_str!("../../../target/bundle/bundle.sha");
    const CORE_GZ: &[u8] = include_bytes!("../../../target/bundle/meow.exe.gz");
    const WINTUN_GZ: &[u8] = include_bytes!("../../../target/bundle/wintun.dll.gz");
    const SERVICE_GZ: &[u8] = include_bytes!("../../../target/bundle/clashflow-service.exe.gz");
    const MSVCP140_GZ: &[u8] = include_bytes!("../../../target/bundle/msvcp140.dll.gz");
    const VCRUNTIME140_GZ: &[u8] = include_bytes!("../../../target/bundle/vcruntime140.dll.gz");
    const VCRUNTIME140_1_GZ: &[u8] = include_bytes!("../../../target/bundle/vcruntime140_1.dll.gz");

    std::fs::create_dir_all(core_dir)
        .with_context(|| format!("创建内核缓存目录失败: {}", core_dir.display()))?;

    let stamp_path = core_dir.join(".bundle_sha");
    let core_path = core_dir.join(clashflow_common::CORE_BIN_NAME);
    let wintun_path = core_dir.join(clashflow_common::WINTUN_DLL_NAME);
    let service_path = core_dir.join(clashflow_common::SERVICE_BIN_NAME);
    let msvcp140_path = core_dir.join("msvcp140.dll");
    let vcruntime140_path = core_dir.join("vcruntime140.dll");
    let vcruntime140_1_path = core_dir.join("vcruntime140_1.dll");

    let expected_sha = BUNDLE_SHA.trim();
    let already_ok = stamp_path.is_file()
        && core_path.is_file()
        && wintun_path.is_file()
        && service_path.is_file()
        && msvcp140_path.is_file()
        && vcruntime140_path.is_file()
        && vcruntime140_1_path.is_file()
        && std::fs::read_to_string(&stamp_path)
            .map(|s| s.trim() == expected_sha)
            .unwrap_or(false);

    let _ = std::fs::remove_file(core_dir.join("mihomo.exe"));
    if already_ok {
        return Ok(());
    }

    let extract = |gz_bytes: &[u8], dst: &Path| -> Result<()> {
        let mut decoder = GzDecoder::new(gz_bytes);
        let mut out = Vec::new();
        decoder.read_to_end(&mut out)?;
        let tmp = dst.with_extension("tmp");
        std::fs::write(&tmp, &out)?;
        // If destination is currently locked (e.g. already running), leave existing intact
        if std::fs::rename(&tmp, dst).is_err() {
            let _ = std::fs::remove_file(dst);
            std::fs::rename(&tmp, dst)?;
        }
        Ok(())
    };

    extract(CORE_GZ, &core_path).context("解压内置 meow.exe 失败")?;
    extract(WINTUN_GZ, &wintun_path).context("解压内置 wintun.dll 失败")?;
    extract(SERVICE_GZ, &service_path).context("解压内置 clashflow-service.exe 失败")?;
    extract(MSVCP140_GZ, &msvcp140_path).context("解压内置 msvcp140.dll 失败")?;
    extract(VCRUNTIME140_GZ, &vcruntime140_path).context("解压内置 vcruntime140.dll 失败")?;
    extract(VCRUNTIME140_1_GZ, &vcruntime140_1_path).context("解压内置 vcruntime140_1.dll 失败")?;
    std::fs::write(&stamp_path, expected_sha)?;
    Ok(())
}

#[cfg(not(feature = "embed-bundle"))]
pub fn ensure_extracted_bundle(_core_dir: &Path) -> Result<()> {
    Ok(())
}
