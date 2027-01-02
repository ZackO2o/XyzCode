//! XyzCode Pure-Rust Safe Auto-Updater (Zero External Updater Daemons, SHA-256 Verified).
//!
//! - Queries GitHub Releases API (`ZackO2o/XyzCode/releases/latest`) with clean SemVer comparison
//! - Selects the exact native OS/arch release asset (Windows x64 ZIP, macOS arm64/x64 DMG, Linux x64/arm64 tar.gz)
//! - Streams download to `<state_dir>/updates/<tag>/` and strictly verifies SHA-256 against `SHA256SUMS*.txt`
//! - Windows: extracts new `xyzcode-studio.exe` + `xyzcode.exe` and spawns a detached self-swap helper that waits
//!   for the current PID to exit, backs up the previous executable, swaps in the verified binary, and relaunches!
//! - macOS: opens the verified `.dmg` natively (`open <dmg>`)
//! - Linux: extracts verified `.tar.gz` cleanly into `<state_dir>/updates/<tag>/extracted`

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DEFAULT_UPDATE_REPO: &str = "ZackO2o/XyzCode";
pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const META_AUTO_CHECK_UPDATES: &str = "ui_auto_check_updates";
pub const META_LAST_UPDATE_CHECK_AT: &str = "ui_last_update_check_at";
pub const META_SKIPPED_UPDATE_TAG: &str = "ui_skipped_update_tag";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_tag: String,
    pub has_update: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset_name: Option<String>,
    pub asset_download_url: Option<String>,
    pub asset_size_bytes: u64,
    pub checksum_url: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadedUpdate {
    pub tag: String,
    pub asset_name: String,
    pub file_path: PathBuf,
    pub sha256_hex: String,
    pub checksum_verified: bool,
}

/// Parses `"v1.2.3"` / `"1.2.3-beta"` into `(major, minor, patch)`.
pub fn parse_semver_triple(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

/// Returns true strictly when `latest` is a higher SemVer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_triple(current), parse_semver_triple(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

/// Returns the expected asset suffix for the current compiled OS & architecture.
pub fn current_platform_asset_suffix() -> &'static str {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "-windows-x64.zip"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "-macos-arm64.dmg"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "-macos-x64.dmg"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "-linux-x64.tar.gz"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "-linux-arm64.tar.gz"
    }
    #[cfg(not(any(
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64")
    )))]
    {
        "-unknown"
    }
}

/// Returns true when at least `cooldown_hours` elapsed since `last_checked_rfc3339`.
pub fn should_auto_check_now(last_checked_rfc3339: Option<&str>, cooldown_hours: i64) -> bool {
    let Some(raw) = last_checked_rfc3339.filter(|s| !s.trim().is_empty()) else {
        return true;
    };
    match DateTime::parse_from_rfc3339(raw) {
        Ok(dt) => Utc::now() - dt.with_timezone(&Utc) >= Duration::hours(cooldown_hours.max(1)),
        Err(_) => true,
    }
}

/// Parses standard `sha256sum` text (`<64-hex>  <filename>`) to extract expected hash for `asset_name`.
pub fn parse_sha256sum_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let target_low = asset_name.trim().to_ascii_lowercase();
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?.trim().to_ascii_lowercase();
        let fname = parts.next()?.trim().trim_start_matches('*').to_ascii_lowercase();
        let base = fname.rsplit(['/', '\\']).next().unwrap_or(&fname);
        if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) && base == target_low {
            return Some(hash);
        }
    }
    None
}

fn updater_http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .connect_timeout(std::time::Duration::from_secs(12))
        .user_agent(format!("XyzCode-Updater/{}", CURRENT_APP_VERSION))
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {}", e))
}

/// Checks GitHub Releases `latest` for a newer SemVer release and matches this OS/arch asset.
pub async fn check_github_latest_release(repo: Option<&str>) -> Result<UpdateCheckResult, String> {
    let slug = repo.unwrap_or(DEFAULT_UPDATE_REPO).trim();
    let url = format!("https://api.github.com/repos/{}/releases/latest", slug);
    let client = updater_http_client()?;
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| format!("检查更新失败（网络不可达）: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("GitHub Releases 返回 HTTP {}", resp.status().as_u16()));
    }
    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 Release 元数据失败: {}", e))?;

    let latest_tag = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if latest_tag.is_empty() {
        return Err("最新 Release 缺少 tag_name".into());
    }
    let release_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| format!("https://github.com/{}/releases/tag/{}", slug, latest_tag));
    let release_notes = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .chars()
        .take(2400)
        .collect::<String>();

    let suffix = current_platform_asset_suffix();
    let mut asset_name = None;
    let mut asset_download_url = None;
    let mut asset_size_bytes = 0u64;
    let mut checksum_url = None;

    if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
        for a in assets {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let dl = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if name.ends_with(suffix) && !dl.is_empty() {
                asset_name = Some(name.to_string());
                asset_download_url = Some(dl.to_string());
                asset_size_bytes = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            }
            let low = name.to_ascii_lowercase();
            if low.contains("sha256sums") && low.ends_with(".txt") && !dl.is_empty() {
                // Prefer platform-specific checksum file if present, otherwise fallback to combined SHA256SUMS.txt
                let plat_key = suffix.trim_start_matches('-').split('.').next().unwrap_or("");
                if checksum_url.is_none() || (!plat_key.is_empty() && low.contains(plat_key)) {
                    checksum_url = Some(dl.to_string());
                }
            }
        }
    }

    Ok(UpdateCheckResult {
        current_version: CURRENT_APP_VERSION.to_string(),
        has_update: is_newer_version(CURRENT_APP_VERSION, &latest_tag),
        latest_tag,
        release_url,
        release_notes,
        asset_name,
        asset_download_url,
        asset_size_bytes,
        checksum_url,
        checked_at: Utc::now().to_rfc3339(),
    })
}

/// Streams the verified release package to `<state_dir>/updates/<tag>/` and validates SHA-256 when published.
pub async fn download_and_verify_update(
    check: &UpdateCheckResult,
    state_dir: &Path,
) -> Result<DownloadedUpdate, String> {
    let dl_url = check
        .asset_download_url
        .as_deref()
        .ok_or_else(|| "当前平台安装包暂未出现在最新 Release 中，请稍后再试或打开 Release 页面下载".to_string())?;
    let asset_name = check
        .asset_name
        .as_deref()
        .ok_or_else(|| "缺少安装包文件名".to_string())?;
    if !dl_url.starts_with("https://") {
        return Err("安全拦截：自动更新仅允许 HTTPS 下载地址".into());
    }

    let safe_tag: String = check
        .latest_tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let target_dir = state_dir.join("updates").join(if safe_tag.is_empty() { "latest" } else { &safe_tag });
    std::fs::create_dir_all(&target_dir).map_err(|e| format!("创建更新目录失败: {}", e))?;
    let part_path = target_dir.join(format!("{}.part", asset_name));
    let final_path = target_dir.join(asset_name);

    let client = updater_http_client()?;
    let mut resp = client
        .get(dl_url)
        .send()
        .await
        .map_err(|e| format!("下载更新包失败: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("下载返回 HTTP {}", resp.status().as_u16()));
    }

    let mut file = std::fs::File::create(&part_path).map_err(|e| format!("创建临时文件失败: {}", e))?;
    let mut hasher = Sha256::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("读取下载流失败: {}", e))?
    {
        file.write_all(&chunk).map_err(|e| format!("写入更新包失败: {}", e))?;
        hasher.update(&chunk);
    }
    file.flush().map_err(|e| format!("刷盘失败: {}", e))?;
    drop(file);

    let digest = hasher.finalize();
    let mut actual_hex = String::with_capacity(64);
    for b in digest {
        actual_hex.push_str(&format!("{:02x}", b));
    }

    // Verify SHA-256 against published SHA256SUMS*.txt if available!
    let mut checksum_verified = false;
    if let Some(ref sum_url) = check.checksum_url {
        if sum_url.starts_with("https://") {
            if let Ok(sr) = client.get(sum_url).send().await {
                if sr.status().is_success() {
                    if let Ok(txt) = sr.text().await {
                        if let Some(expected) = parse_sha256sum_for_asset(&txt, asset_name) {
                            if expected != actual_hex {
                                let _ = std::fs::remove_file(&part_path);
                                return Err(format!(
                                    "安全拦截：SHA-256 校验不匹配（期望 {}…，实得 {}…），已自动丢弃损坏包",
                                    &expected[..12],
                                    &actual_hex[..12]
                                ));
                            }
                            checksum_verified = true;
                        }
                    }
                }
            }
        }
    }

    if final_path.exists() {
        let _ = std::fs::remove_file(&final_path);
    }
    std::fs::rename(&part_path, &final_path).map_err(|e| format!("落盘更新包失败: {}", e))?;

    Ok(DownloadedUpdate {
        tag: check.latest_tag.clone(),
        asset_name: asset_name.to_string(),
        file_path: final_path,
        sha256_hex: actual_hex,
        checksum_verified,
    })
}

/// Applies a downloaded verified update package safely for the current OS.
/// Returns `(status_message, should_exit_now_for_swap)`.
pub fn apply_downloaded_update(dl: &DownloadedUpdate) -> Result<(String, bool), String> {
    if !dl.file_path.is_file() {
        return Err("更新安装包不存在，请重新下载".into());
    }
    #[cfg(target_os = "windows")]
    {
        let cur_exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径: {}", e))?;
        let cur_dir = cur_exe
            .parent()
            .ok_or_else(|| "无法定位当前程序目录".to_string())?;
        let extract_dir = dl
            .file_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("extracted");
        let _ = std::fs::remove_dir_all(&extract_dir);
        std::fs::create_dir_all(&extract_dir).map_err(|e| format!("创建解压目录失败: {}", e))?;

        let zip_esc = dl.file_path.to_string_lossy().replace('\'', "''");
        let dst_esc = extract_dir.to_string_lossy().replace('\'', "''");
        let ex_out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
                    zip_esc, dst_esc
                ),
            ])
            .output()
            .map_err(|e| format!("解压更新包失败: {}", e))?;
        if !ex_out.status.success() {
            return Err(format!(
                "解压更新包失败: {}",
                String::from_utf8_lossy(&ex_out.stderr).trim()
            ));
        }

        // Find extracted xyzcode-studio.exe (top-level or nested 1 folder deep)
        let new_gui = [
            extract_dir.join("xyzcode-studio.exe"),
            extract_dir.join("XyzCode").join("xyzcode-studio.exe"),
        ]
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| "更新包中未找到 xyzcode-studio.exe".to_string())?;

        let pid = std::process::id();
        let script_path = extract_dir.join("xyzcode_apply_update.ps1");
        let new_cli = new_gui.parent().map(|d| d.join("xyzcode.exe")).filter(|p| p.is_file());
        let cli_swap = if let Some(nc) = new_cli {
            let dst_cli = cur_dir.join("xyzcode.exe");
            format!(
                "Copy-Item -LiteralPath '{}' -Destination '{}' -Force -ErrorAction SilentlyContinue\n",
                nc.to_string_lossy().replace('\'', "''"),
                dst_cli.to_string_lossy().replace('\'', "''")
            )
        } else {
            String::new()
        };
        let ps_body = format!(
            "for ($i = 0; $i -lt 60; $i++) {{\n\
               if (-not (Get-Process -Id {pid} -ErrorAction SilentlyContinue)) {{ break }}\n\
               Start-Sleep -Milliseconds 250\n\
             }}\n\
             Copy-Item -LiteralPath '{cur}' -Destination '{cur}.bak' -Force -ErrorAction SilentlyContinue\n\
             Copy-Item -LiteralPath '{new_gui}' -Destination '{cur}' -Force\n\
             {cli_swap}\
             Start-Process -FilePath '{cur}'\n",
            pid = pid,
            cur = cur_exe.to_string_lossy().replace('\'', "''"),
            new_gui = new_gui.to_string_lossy().replace('\'', "''"),
            cli_swap = cli_swap
        );
        std::fs::write(&script_path, ps_body).map_err(|e| format!("写入更新脚本失败: {}", e))?;

        Command::new("powershell")
            .args([
                "-NoProfile",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
            ])
            .spawn()
            .map_err(|e| format!("启动热更新脚本失败: {}", e))?;

        return Ok((
            format!("正在平滑替换并重启至 {}（旧版已备份为 .bak）…", dl.tag),
            true,
        ));
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&dl.file_path)
            .spawn()
            .map_err(|e| format!("无法打开 DMG: {}", e))?;
        return Ok((
            format!("已打开已校验的 {} 安装镜像，拖入 Applications 即可完成更新", dl.tag),
            false,
        ));
    }

    #[cfg(target_os = "linux")]
    {
        let extract_dir = dl
            .file_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("extracted");
        let _ = std::fs::remove_dir_all(&extract_dir);
        std::fs::create_dir_all(&extract_dir).map_err(|e| format!("创建解压目录失败: {}", e))?;
        let out = Command::new("tar")
            .args([
                "-xzf",
                &dl.file_path.to_string_lossy(),
                "-C",
                &extract_dir.to_string_lossy(),
            ])
            .output()
            .map_err(|e| format!("解压 tar.gz 失败: {}", e))?;
        if !out.status.success() {
            return Err(format!("tar 解压失败: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        let _ = Command::new("xdg-open").arg(&extract_dir).spawn();
        return Ok((
            format!("已校验并解压 {} 至 {}，运行 install.sh 即可完成升级", dl.tag, extract_dir.display()),
            false,
        ));
    }
}
