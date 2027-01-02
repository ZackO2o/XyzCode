//! External CLI Drivers, Provider Connectivity & Model Discovery.

use crate::tools::shell::kill_process_tree;
use crate::types::{CliDriverInfo, ProviderConfig, ProviderKind};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const EXTERNAL_CLI_TIMEOUT_SECS: u64 = 180;

/// Shared HTTP/2 + TLS keep-alive client pool across all agent turns (eliminates 150-400ms TLS cold start per turn!).
/// Uses connect_timeout + per-request TTFB & per-chunk SSE idle timeouts instead of a hard 120s total-stream timeout.
pub(super) fn shared_agent_http_client() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(15))
                .pool_idle_timeout(Duration::from_secs(90))
                .pool_max_idle_per_host(8)
                .tcp_nodelay(true)
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Normalizes user-entered OpenAI-compatible Base URLs so common mistakes NEVER cause 404s:
/// - Trims whitespace & trailing slashes
/// - Strips accidental `/chat/completions`, `/completions`, or `/models` suffixes
/// - Auto-appends `/v1` for bare local Ollama hosts (`http://localhost:11434`)
pub fn normalize_openai_base_url(raw: &str) -> String {
    let mut s = raw.trim().trim_end_matches('/').to_string();
    for suffix in ["/chat/completions", "/completions", "/models"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim_end_matches('/').to_string();
        }
    }
    let low = s.to_ascii_lowercase();
    if (low == "http://localhost:11434" || low == "http://127.0.0.1:11434") && !low.ends_with("/v1") {
        s.push_str("/v1");
    }
    s
}

pub fn discover_cli_drivers() -> Vec<CliDriverInfo> {
    let specs = [
        ("dsh", "DeepSeek Harness (dsh)", "dsh", "DeepSeek 官方 Harness CLI"),
        ("claude", "Claude Code CLI", "claude", "Anthropic 官方终端编码 Agent"),
        ("codex", "OpenAI Codex CLI", "codex", "OpenAI 官方终端编码 Agent"),
        ("gemini", "Google Gemini CLI", "gemini", "Google Gemini 终端编码 Agent"),
        ("agy", "Google Antigravity CLI", "agy", "Google Antigravity 终端编码 Agent"),
        ("opencode", "OpenCode CLI", "opencode", "开源多模型终端编码 Agent"),
    ];
    let finder = if cfg!(target_os = "windows") { "where.exe" } else { "which" };
    specs
        .iter()
        .map(|(id, name, cmd, tagline)| {
            let resolved = Command::new(finder)
                .arg(cmd)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| {
                    let lines: Vec<String> = String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    lines
                        .iter()
                        .find(|l| {
                            let low = l.to_lowercase();
                            low.ends_with(".exe") || low.ends_with(".cmd") || low.ends_with(".bat")
                        })
                        .cloned()
                        .or_else(|| lines.into_iter().next())
                });
            CliDriverInfo {
                id: (*id).into(),
                name: (*name).into(),
                command: (*cmd).into(),
                installed: resolved.is_some(),
                resolved_path: resolved,
                tagline: (*tagline).into(),
            }
        })
        .collect()
}

/// Resolves an npm-generated Windows `.cmd` shim directly to its target Node.js script so we can
/// invoke `node.exe <script>` without ever spawning `cmd.exe /C` (completely immune to batch injection).
pub(super) fn resolve_npm_cmd_node_target(cmd_path: &Path) -> Option<(PathBuf, PathBuf)> {
    let dir = cmd_path.parent()?;
    let raw = std::fs::read_to_string(cmd_path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if !lower.contains("%dp0%") {
            continue;
        }
        // Typical npm shim: `"%_prog%"  "%dp0%\node_modules\...\cli.js" %*`
        let mut rest = trimmed;
        while let Some(pos) = rest.to_ascii_lowercase().find("%dp0%") {
            let after = &rest[pos + 5..];
            let end = after.find('"').or_else(|| after.find(' ')).unwrap_or(after.len());
            let rel = after[..end].trim_start_matches(['\\', '/']);
            let low_rel = rel.to_ascii_lowercase();
            if low_rel.ends_with(".js") || low_rel.ends_with(".mjs") || low_rel.ends_with(".cjs") {
                let mut script = dir.to_path_buf();
                for seg in rel.split(['\\', '/']).filter(|s| !s.is_empty()) {
                    script.push(seg);
                }
                if script.is_file() {
                    let local_node = dir.join("node.exe");
                    let node_bin = if local_node.is_file() {
                        local_node
                    } else {
                        PathBuf::from("node")
                    };
                    return Some((node_bin, script));
                }
            }
            rest = &after[end..];
        }
    }
    None
}

/// Validates arguments before any unavoidable `.cmd`/`.bat` fallback on Windows.
pub(super) fn validate_batch_safe_args(args: &[&str]) -> Result<(), String> {
    for a in args {
        if a.contains('\0') || a.contains('\r') || a.contains('\n') {
            return Err("安全拦截：Windows 批处理驱动禁止参数包含换行或 NUL 字符，请改用原生 .exe 或内置 BYOK 模型".into());
        }
        if a.chars().any(|c| matches!(c, '&' | '|' | '<' | '>' | '^' | '%' | '!')) {
            return Err("安全拦截：检测到 Windows 批处理元字符（& | < > ^ % !），已阻止经 cmd.exe /C 执行；请安装原生 .exe 或改用内置 BYOK".into());
        }
    }
    Ok(())
}

fn spawn_with_timeout(mut cmd: Command, timeout_secs: u64) -> Result<std::process::Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("CLI 启动失败: {}", e))?;
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|e| format!("读取 CLI 输出失败: {}", e));
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_process_tree(&mut child);
                    return Err(format!("外部 CLI 执行超过 {} 秒超时，已终止进程树", timeout_secs));
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => {
                kill_process_tree(&mut child);
                return Err(format!("等待 CLI 进程失败: {}", e));
            }
        }
    }
}

pub fn discover_cli_drivers_with_custom(
    customs: &[crate::t3_powerpack::CustomCliAgentSpec],
) -> Vec<CliDriverInfo> {
    let mut out = discover_cli_drivers();
    let finder = if cfg!(target_os = "windows") { "where.exe" } else { "which" };
    for spec in customs {
        if out.iter().any(|d| d.id == spec.id) {
            continue;
        }
        let resolved = if Path::new(&spec.command).is_file() {
            Some(spec.command.clone())
        } else {
            Command::new(finder)
                .arg(&spec.command)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .and_then(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .map(|l| l.trim().to_string())
                        .find(|l| !l.is_empty())
                })
        };
        out.push(CliDriverInfo {
            id: spec.id.clone(),
            name: if spec.is_acp {
                format!("{} [ACP]", spec.name)
            } else {
                spec.name.clone()
            },
            command: spec.command.clone(),
            installed: resolved.is_some(),
            resolved_path: resolved,
            tagline: if spec.tagline.is_empty() {
                "自定义 / ACP 通用本地 Agent".into()
            } else {
                spec.tagline.clone()
            },
        });
    }
    out
}

/// Runs a user-registered custom / generic ACP CLI agent with literal argv (ZERO shell expansion!).
pub fn run_custom_cli_agent(
    spec: &crate::t3_powerpack::CustomCliAgentSpec,
    cwd: &Path,
    prompt: &str,
) -> Result<String, String> {
    if prompt.contains('\0') || spec.command.contains('\0') {
        return Err("安全拦截：自定义 CLI 命令或提示词含非法 NUL 字节".into());
    }
    let mut built_args: Vec<String> = Vec::new();
    let mut substituted = false;
    for a in &spec.args {
        if a.contains('\0') {
            return Err("安全拦截：自定义 CLI 参数含非法 NUL 字节".into());
        }
        if a.contains("{prompt}") {
            built_args.push(a.replace("{prompt}", prompt));
            substituted = true;
        } else {
            built_args.push(a.clone());
        }
    }
    if !substituted {
        built_args.push(prompt.to_string());
    }
    let mut cmd = Command::new(&spec.command);
    cmd.args(&built_args).current_dir(cwd);
    let out = spawn_with_timeout(cmd, EXTERNAL_CLI_TIMEOUT_SECS)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("{} 退出码 {}", spec.command, out.status.code().unwrap_or(-1))
        } else {
            err
        })
    }
}

pub fn run_external_cli(driver_id: &str, cwd: &Path, prompt: &str) -> Result<String, String> {
    if prompt.contains('\0') {
        return Err("安全拦截：外部 CLI 提示词包含非法 NUL 字节".into());
    }
    let drivers = discover_cli_drivers();
    let Some(drv) = drivers.into_iter().find(|d| d.id == driver_id) else {
        return Err(format!("不支持的 CLI 驱动: {}", driver_id));
    };
    let Some(exe) = drv.resolved_path else {
        return Err(format!("本机未安装 {}，请改用内置 BYOK 模型", drv.command));
    };
    let args: Vec<&str> = match driver_id {
        "claude" => vec!["-p", prompt],
        "codex" => vec!["exec", prompt],
        "gemini" => vec!["-p", prompt],
        "agy" => vec!["-p", prompt],
        "opencode" => vec!["run", prompt],
        "dsh" => vec!["run", "--prompt", prompt],
        _ => vec![prompt],
    };
    let low_exe = exe.to_lowercase();
    let mut cmd = if cfg!(target_os = "windows") && (low_exe.ends_with(".cmd") || low_exe.ends_with(".bat")) {
        if let Some((node_bin, script)) = resolve_npm_cmd_node_target(Path::new(&exe)) {
            let mut c = Command::new(node_bin);
            c.arg(script).args(&args).current_dir(cwd);
            c
        } else {
            validate_batch_safe_args(&args)?;
            let mut c = Command::new("cmd.exe");
            c.arg("/D").arg("/C").arg(&exe).args(&args).current_dir(cwd);
            c
        }
    } else {
        let mut c = Command::new(&exe);
        c.args(&args).current_dir(cwd);
        c
    };
    // T3 Code Issue #41973 hardening: headless/SSH `agy` needs file token storage fallback!
    if driver_id == "agy" && std::env::var("SSH_CONNECTION").is_ok() {
        cmd.env("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1");
    }

    let out = spawn_with_timeout(cmd, EXTERNAL_CLI_TIMEOUT_SECS)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.is_empty() {
            Err(format!("{} 退出码 {}", drv.command, out.status.code().unwrap_or(-1)))
        } else {
            Err(err)
        }
    }
}

/// Scans standard environment variables to 1-click import local API keys without manual copy-paste.
pub fn detect_env_provider_keys() -> Vec<(ProviderKind, &'static str, String)> {
    let candidates = [
        (ProviderKind::DeepSeek, "DEEPSEEK_API_KEY"),
        (ProviderKind::MiniMax, "MINIMAX_API_KEY"),
        (ProviderKind::Zhipu, "ZHIPU_API_KEY"),
        (ProviderKind::OpenAI, "OPENAI_API_KEY"),
        (ProviderKind::Gemini, "GEMINI_API_KEY"),
        (ProviderKind::OpenRouter, "OPENROUTER_API_KEY"),
        (ProviderKind::SiliconFlow, "SILICONFLOW_API_KEY"),
    ];
    let mut found = Vec::new();
    for (kind, var) in candidates {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim().to_string();
            if !trimmed.is_empty() {
                found.push((kind, var, trimmed));
            }
        }
    }
    found
}

pub async fn test_provider_connectivity(p: &ProviderConfig) -> Result<String, String> {
    let t0 = Instant::now();
    let client = shared_agent_http_client()?;
    let url = format!("{}/chat/completions", normalize_openai_base_url(&p.base_url));
    let model = if p.fast_model.is_empty() { &p.default_model } else { &p.fast_model };
    let mut req = client
        .post(&url)
        .timeout(Duration::from_secs(15))
        .json(&json!({
            "model": model,
            "messages": [{ "role": "user", "content": "Reply OK" }],
            "max_tokens": 8,
            "stream": false
        }));
    if !p.api_key.trim().is_empty() {
        req = req.bearer_auth(p.api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("连接失败: {}", e))?;
    let ms = t0.elapsed().as_millis();
    if resp.status().is_success() {
        Ok(format!("{} · {}ms", model, ms))
    } else {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        Err(format!("HTTP {}: {}", code, body.chars().take(160).collect::<String>()))
    }
}

/// Fetches live model IDs from any OpenAI-compatible `GET {base_url}/models` endpoint.
pub async fn fetch_provider_models(base_url: &str, api_key: &str) -> Result<Vec<String>, String> {
    let base = normalize_openai_base_url(base_url);
    if base.is_empty() {
        return Err("Base URL 不能为空".into());
    }
    let client = shared_agent_http_client()?;
    let url = format!("{}/models", base);
    let mut req = client.get(&url).timeout(Duration::from_secs(12));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let resp = req.send().await.map_err(|e| format!("拉取模型列表失败: {}", e))?;
    if !resp.status().is_success() {
        let code = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("GET /models HTTP {}: {}", code, body.chars().take(160).collect::<String>()));
    }
    let v: Value = resp.json().await.map_err(|e| format!("解析 /models JSON 失败: {}", e))?;
    let mut ids: Vec<String> = Vec::new();
    if let Some(arr) = v.get("data").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(id) = item.get("id").and_then(|x| x.as_str()) {
                if !id.trim().is_empty() {
                    ids.push(id.trim().to_string());
                }
            }
        }
    } else if let Some(arr) = v.get("models").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(id) = item.get("name").or_else(|| item.get("id")).and_then(|x| x.as_str()) {
                if !id.trim().is_empty() {
                    ids.push(id.trim().to_string());
                }
            }
        }
    }
    ids.sort();
    ids.dedup();
    if ids.is_empty() {
        Err("端点返回成功但未解析到模型 ID".into())
    } else {
        Ok(ids)
    }
}
