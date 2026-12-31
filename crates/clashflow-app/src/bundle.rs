use anyhow::Result;
use std::path::Path;

/// Extract embedded compressed runtime components (`mihomo.exe`, `wintun.dll`, `clashflow-service.exe`)
/// into `%APPDATA%\ClashFlow\core\` on first launch when compiled as a single standalone `.exe`.
#[cfg(feature = "embed-bundle")]
pub fn ensure_extracted_bundle(core_dir: &Path) -> Result<()> {
    use anyhow::Context;
    use flate2::read::GzDecoder;
    use std::io::Read;

    const BUNDLE_SHA: &str = include_str!("../../../target/bundle/bundle.sha");
    const MIHOMO_GZ: &[u8] = include_bytes!("../../../target/bundle/mihomo.exe.gz");
    const WINTUN_GZ: &[u8] = include_bytes!("../../../target/bundle/wintun.dll.gz");
    const SERVICE_GZ: &[u8] = include_bytes!("../../../target/bundle/clashflow-service.exe.gz");

    std::fs::create_dir_all(core_dir)
        .with_context(|| format!("创建内核缓存目录失败: {}", core_dir.display()))?;

    let stamp_path = core_dir.join(".bundle_sha");
    let mihomo_path = core_dir.join(clashflow_common::MIHOMO_BIN_NAME);
    let wintun_path = core_dir.join(clashflow_common::WINTUN_DLL_NAME);
    let service_path = core_dir.join(clashflow_common::SERVICE_BIN_NAME);

    let expected_sha = BUNDLE_SHA.trim();
    let already_ok = stamp_path.is_file()
        && mihomo_path.is_file()
        && wintun_path.is_file()
        && service_path.is_file()
        && std::fs::read_to_string(&stamp_path)
            .map(|s| s.trim() == expected_sha)
            .unwrap_or(false);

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
        if let Err(_) = std::fs::rename(&tmp, dst) {
            let _ = std::fs::remove_file(dst);
            std::fs::rename(&tmp, dst)?;
        }
        Ok(())
    };

    extract(MIHOMO_GZ, &mihomo_path).context("解压内置 mihomo.exe 失败")?;
    extract(WINTUN_GZ, &wintun_path).context("解压内置 wintun.dll 失败")?;
    extract(SERVICE_GZ, &service_path).context("解压内置 clashflow-service.exe 失败")?;
    std::fs::write(&stamp_path, expected_sha)?;
    Ok(())
}

#[cfg(not(feature = "embed-bundle"))]
pub fn ensure_extracted_bundle(_core_dir: &Path) -> Result<()> {
    Ok(())
}
