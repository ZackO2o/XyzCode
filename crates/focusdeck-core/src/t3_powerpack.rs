//! XyzCode T3-Inspired Pure-Rust Powerpack (Zero Heavy Dependencies, 0% Idle Overhead):
//! 1. Paste Secret Guard (`detect_pasted_secrets` + 1-click lock into `secrets.vault`)
//! 2. 32 KiB Large-Paste Auto-Chip Folding (`LARGE_PASTE_THRESHOLD_BYTES`)
//! 3. Universal 7-Ecosystem Local Skill Auto-Discovery (`.agents` / `.claude` / `.gemini` / `.cursor` / `.opencode` / `.xyzcode`)
//! 4. Custom / Generic ACP CLI Agent Registry (persisted in SQLite, zero shell expansion)
//! 5. Dedicated Fast Auxiliary Text Engine Config (point titles/commits/PRs to free local Ollama or Flash!)
//! 6. Scheduled Catch-Up Pet Tasks (catches up missed runs after sleep/shutdown!)
//! 7. SnapShots Active Desktop Window Capture (screenshot + process/window title + UI text tree)
//! 8. Zero-Token `/wrapped` Engineering & Token Savings Digest

use crate::tools::{desktop::run_desktop_screenshot, ImageAttachment};
use chrono::{DateTime, Duration, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const LARGE_PASTE_THRESHOLD_BYTES: usize = 32 * 1024;
pub const META_CUSTOM_CLI_AGENTS: &str = "custom_cli_agents";
pub const META_FAST_AUX_ENGINE: &str = "fast_aux_engine";
pub const META_SCHEDULED_PET_TASKS: &str = "scheduled_pet_tasks";
pub const META_AUTO_PULL_WORKTREE: &str = "auto_pull_before_worktree";

// ============================================================================
// 1. Paste Secret Guard (Never paste plaintext API keys into cloud LLMs!)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedPasteSecret {
    pub suggested_name: String,
    pub masked_preview: String,
    pub raw_value: String,
    pub kind: String,
}

fn mask_secret(v: &str) -> String {
    let chars: Vec<char> = v.chars().collect();
    if chars.len() <= 8 {
        return "••••••".into();
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("{}…{}", head, tail)
}

/// Scans a chat draft/paste for plaintext API keys (`sk-...`, `ghp_...`, `github_pat_...`, `AIza...`,
/// `AKIA...`, `xoxb-...`, or `*_KEY=...` / `*_TOKEN=...` env lines).
pub fn detect_pasted_secrets(text: &str) -> Vec<DetectedPasteSecret> {
    static TOKEN_RE: OnceLock<Regex> = OnceLock::new();
    static ENV_RE: OnceLock<Regex> = OnceLock::new();

    let token_re = TOKEN_RE.get_or_init(|| {
        Regex::new(r"\b(sk-(?:proj-|ant-|live-)?[A-Za-z0-9_\-]{18,}|github_pat_[A-Za-z0-9_]{20,}|gh[pous]_[A-Za-z0-9]{20,}|AIza[0-9A-Za-z_\-]{28,}|AKIA[0-9A-Z]{16}|xox[baprs]-[A-Za-z0-9\-]{16,})\b")
            .expect("valid token regex")
    });
    let env_re = ENV_RE.get_or_init(|| {
        Regex::new(r#"(?m)^\s*([A-Z][A-Z0-9_]{2,32}(?:KEY|TOKEN|SECRET|PASSWORD))\s*=\s*([^\s'"]{12,})\s*$"#)
            .expect("valid env regex")
    });

    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for cap in env_re.captures_iter(text) {
        let name = cap[1].to_string();
        let val = cap[2].trim_matches(|c| c == '"' || c == '\'').to_string();
        if val.starts_with("${") || val.starts_with('$') || !seen.insert(val.clone()) {
            continue;
        }
        out.push(DetectedPasteSecret {
            suggested_name: name,
            masked_preview: mask_secret(&val),
            raw_value: val,
            kind: "ENV 密钥行".into(),
        });
    }

    let mut idx = 1usize;
    for m in token_re.find_iter(text) {
        let val = m.as_str().to_string();
        if !seen.insert(val.clone()) {
            continue;
        }
        let kind = if val.starts_with("sk-ant-") {
            "Anthropic Key"
        } else if val.starts_with("sk-") {
            "OpenAI/DeepSeek Key"
        } else if val.starts_with("gh") || val.starts_with("github_pat_") {
            "GitHub Token"
        } else if val.starts_with("AIza") {
            "Google API Key"
        } else if val.starts_with("AKIA") {
            "AWS Access Key"
        } else {
            "API Token"
        };
        let suggested = format!(
            "{}_{}",
            kind.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_uppercase(),
            idx
        );
        idx += 1;
        out.push(DetectedPasteSecret {
            suggested_name: suggested,
            masked_preview: mask_secret(&val),
            raw_value: val,
            kind: kind.into(),
        });
    }
    out.truncate(8);
    out
}

/// Replaces raw secret values in a draft with safe `${XYZ_SECRET_<NAME>}` vault references.
pub fn replace_secrets_with_vault_refs(text: &str, items: &[DetectedPasteSecret]) -> String {
    let mut out = text.to_string();
    for s in items {
        let ref_tok = format!("${{XYZ_SECRET_{}}}", s.suggested_name);
        out = out.replace(&s.raw_value, &ref_tok);
    }
    out
}

// ============================================================================
// 2. 32 KiB Large-Paste Auto-Chip Folding
// ============================================================================

#[derive(Debug, Clone)]
pub struct LargePasteAttachment {
    pub id: String,
    pub label: String,
    pub byte_len: usize,
    pub line_count: usize,
    pub preview: String,
    pub saved_path: PathBuf,
    pub content: String,
}

pub fn fold_large_paste_to_chip(state_dir: &Path, raw: &str) -> Result<LargePasteAttachment, String> {
    let id = format!("paste_{}", &uuid::Uuid::new_v4().simple().to_string()[..8]);
    let dir = state_dir.join("pastes");
    std::fs::create_dir_all(&dir).map_err(|e| format!("保存大段粘贴失败: {}", e))?;
    let path = dir.join(format!("{}.txt", id));
    std::fs::write(&path, raw).map_err(|e| format!("写入大段粘贴失败: {}", e))?;
    let line_count = raw.lines().count().max(1);
    let kb = (raw.len() as f64) / 1024.0;
    let preview: String = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("大型文本附件")
        .chars()
        .take(48)
        .collect();
    Ok(LargePasteAttachment {
        id,
        label: format!("大段粘贴 ({:.1} KB · {} 行)", kb, line_count),
        byte_len: raw.len(),
        line_count,
        preview,
        saved_path: path,
        content: raw.to_string(),
    })
}

// ============================================================================
// 3. Universal 7-Ecosystem Local Skill Auto-Discovery
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredLocalSkill {
    pub name: String,
    pub description: String,
    pub ecosystem: String,
    pub scope: String, // "project" | "global"
    pub skill_md_path: String,
}

fn parse_skill_md_frontmatter(path: &Path) -> (String, String) {
    let fallback_name = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "skill".into());
    let Ok(raw) = std::fs::read_to_string(path) else {
        return (fallback_name, String::new());
    };
    let mut name = fallback_name;
    let mut desc = String::new();
    let mut in_fm = false;
    for (idx, line) in raw.lines().enumerate() {
        let t = line.trim();
        if idx == 0 && t == "---" {
            in_fm = true;
            continue;
        }
        if in_fm {
            if t == "---" {
                break;
            }
            if let Some(v) = t.strip_prefix("name:") {
                let c = v.trim().trim_matches('"').trim_matches('\'');
                if !c.is_empty() {
                    name = c.to_string();
                }
            } else if let Some(v) = t.strip_prefix("description:") {
                let c = v.trim().trim_matches('"').trim_matches('\'');
                if !c.is_empty() {
                    desc = c.chars().take(120).collect();
                }
            }
        } else if desc.is_empty() && !t.is_empty() && !t.starts_with('#') {
            desc = t.chars().take(120).collect();
            break;
        }
    }
    (name, desc)
}

/// Zero-migration discovery of local `SKILL.md` skills across ALL major agent ecosystems
/// (`.agents`, `.claude`, `.gemini`, `.cursor`, `.opencode`, `.xyzcode`, Antigravity CLI).
pub fn discover_all_local_skills(workspace_dir: &Path) -> Vec<DiscoveredLocalSkill> {
    let mut roots: Vec<(PathBuf, &str, &str)> = vec![
        (workspace_dir.join(".xyzcode/skills"), "XyzCode", "project"),
        (workspace_dir.join(".agents/skills"), "Agents", "project"),
        (workspace_dir.join(".claude/skills"), "Claude Code", "project"),
        (workspace_dir.join(".gemini/skills"), "Gemini", "project"),
        (workspace_dir.join(".cursor/skills"), "Cursor", "project"),
        (workspace_dir.join(".opencode/skills"), "OpenCode", "project"),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.push((home.join(".agents/skills"), "Agents", "global"));
        roots.push((home.join(".claude/skills"), "Claude Code", "global"));
        roots.push((home.join(".gemini/config/skills"), "Gemini", "global"));
        roots.push((home.join(".gemini/antigravity-cli/skills"), "Antigravity", "global"));
        roots.push((home.join(".cursor/skills"), "Cursor", "global"));
        roots.push((home.join(".opencode/skills"), "OpenCode", "global"));
    }

    let mut seen_paths = HashSet::new();
    let mut out = Vec::new();
    for (dir, eco, scope) in roots {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut ents: Vec<_> = rd.flatten().collect();
        ents.sort_by_key(|e| e.file_name());
        for ent in ents {
            let p = ent.path();
            let skill_md = if p.is_dir() {
                let c = p.join("SKILL.md");
                if c.is_file() { Some(c) } else { None }
            } else if p.file_name().map(|n| n.eq_ignore_ascii_case("SKILL.md")).unwrap_or(false) {
                Some(p)
            } else {
                None
            };
            if let Some(md) = skill_md {
                let canon = std::fs::canonicalize(&md).unwrap_or(md);
                let key = canon.to_string_lossy().to_string();
                if seen_paths.insert(key.clone()) {
                    let (name, description) = parse_skill_md_frontmatter(&canon);
                    out.push(DiscoveredLocalSkill {
                        name,
                        description,
                        ecosystem: eco.to_string(),
                        scope: scope.to_string(),
                        skill_md_path: key,
                    });
                }
            }
        }
    }
    out
}

// ============================================================================
// 4. Custom / Generic ACP CLI Agent Spec (Zero Hardcoded Release Needed!)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomCliAgentSpec {
    pub id: String,
    pub name: String,
    pub command: String,
    /// Literal argv elements (no shell expansion!). Use `{prompt}` placeholder where prompt should be placed.
    #[serde(default)]
    pub args: Vec<String>,
    /// True if agent speaks ACP (`--acp` / stdio JSON-RPC style) or custom headless CLI
    #[serde(default)]
    pub is_acp: bool,
    #[serde(default)]
    pub tagline: String,
}

// ============================================================================
// 5. Dedicated Fast Auxiliary Text Engine (Ollama / Flash for Titles, Commits, PRs)
// ============================================================================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FastAuxEngineConfig {
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

// ============================================================================
// 6. Scheduled Catch-Up Pet Tasks (Survives Sleep / Restart!)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduledTaskAction {
    /// Sync GitHub 7-Dim Overlooked Radar + post morning/periodic digest
    GithubRadarBrief,
    /// Audit stale worktrees + deliver zero-token Pet SQLite progress report
    PetProgressBrief,
    /// Queue a custom prompt into the coordinator
    PromptTurn,
}

impl ScheduledTaskAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::GithubRadarBrief => "GitHub 防漏巡检早报",
            Self::PetProgressBrief => "宠物 SQLite 进度简报",
            Self::PromptTurn => "定时发起 AI 指令",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScheduledPetTask {
    pub id: String,
    pub title: String,
    pub action: ScheduledTaskAction,
    #[serde(default)]
    pub prompt: String,
    /// Interval in minutes (0 = one-shot catch-up task!)
    pub interval_mins: u64,
    pub enabled: bool,
    pub next_run_at: String,
    #[serde(default)]
    pub last_run_at: Option<String>,
    #[serde(default)]
    pub run_count: u64,
}

impl ScheduledPetTask {
    pub fn is_due(&self, now: DateTime<Utc>) -> bool {
        if !self.enabled {
            return false;
        }
        DateTime::parse_from_rfc3339(&self.next_run_at)
            .map(|dt| dt.with_timezone(&Utc) <= now)
            .unwrap_or(false)
    }

    pub fn advance_after_run(&mut self, now: DateTime<Utc>) {
        self.last_run_at = Some(now.to_rfc3339());
        self.run_count = self.run_count.saturating_add(1);
        if self.interval_mins == 0 {
            self.enabled = false;
        } else {
            self.next_run_at = (now + Duration::minutes(self.interval_mins as i64)).to_rfc3339();
        }
    }
}

// ============================================================================
// 7. SnapShots Active Window + UI Context Capture
// ============================================================================

#[derive(Debug, Clone)]
pub struct WindowSnapshotCapture {
    pub image: ImageAttachment,
    pub app_name: String,
    pub window_title: String,
    pub ui_text_snippet: String,
}

/// Captures desktop screenshot + foreground app name + window title (+ UI text when exposed).
pub fn capture_active_window_snapshot(workspace_dir: &Path) -> Result<WindowSnapshotCapture, String> {
    let (app_name, window_title, ui_text_snippet) = probe_foreground_window_context();
    let outcome = run_desktop_screenshot(workspace_dir, &serde_json::json!({}));
    let image = outcome
        .attached_images
        .into_iter()
        .next()
        .ok_or_else(|| outcome.summary)?;
    Ok(WindowSnapshotCapture {
        image,
        app_name,
        window_title,
        ui_text_snippet,
    })
}

fn probe_foreground_window_context() -> (String, String, String) {
    #[cfg(target_os = "windows")]
    {
        let script = r#"
Add-Type @"
using System;
using System.Text;
using System.Runtime.InteropServices;
public class XyzFgWin {
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, StringBuilder s, int m);
  [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
"@
$h = [XyzFgWin]::GetForegroundWindow()
$sb = New-Object System.Text.StringBuilder 512
[void][XyzFgWin]::GetWindowText($h, $sb, 512)
[uint32]$pid = 0
[void][XyzFgWin]::GetWindowThreadProcessId($h, [ref]$pid)
$proc = (Get-Process -Id $pid -ErrorAction SilentlyContinue).ProcessName
Write-Output "$proc|||$($sb.ToString())"
"#;
        if let Ok(o) = Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
        {
            if o.status.success() {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if let Some((app, title)) = s.split_once("|||") {
                    return (app.trim().to_string(), title.trim().to_string(), String::new());
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(o) = Command::new("osascript")
            .args([
                "-e",
                r#"tell application "System Events" to set p to first application process whose frontmost is true
                   set aName to name of p
                   set wTitle to ""
                   try
                     set wTitle to name of front window of p
                   end try
                   return aName & "|||" & wTitle"#,
            ])
            .output()
        {
            if o.status.success() {
                let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
                if let Some((app, title)) = s.split_once("|||") {
                    return (app.trim().to_string(), title.trim().to_string(), String::new());
                }
            }
        }
    }
    ("Desktop".into(), "Active Window".into(), String::new())
}

// ============================================================================
// 8. Zero-Token `/wrapped` Engineering & Token ROI Digest
// ============================================================================

pub fn build_wrapped_digest_markdown(
    total_msgs: usize,
    accepted_tasks: usize,
    first_pass_pct: u32,
    aci_chars_saved: usize,
    dead_end_hits: usize,
    pet_nick: &str,
    pet_xp: u64,
    taste_rules_n: usize,
    top_phrases: &[String],
) -> String {
    let phrases_line = if top_phrases.is_empty() {
        "（暂无高频口头禅）".to_string()
    } else {
        top_phrases.join(" · ")
    };
    format!(
        "# XyzCode `/wrapped` 专注复盘战报\n\n\
         - **SQLite 永久记忆**：共沉淀 **{}** 条对话上下文（0 丢失 · 离线 FTS5 秒查）\n\
         - **专注交付成绩**：验收通过 **{}** 项后台隔离任务 · 一次通过率 **{}%**\n\
         - **Token 手术刀省量**：ACI 累计压缩 **{}** 字冗余噪音 · 避坑墓碑拦截 **{}** 次重复踩坑\n\
         - **宠物管家成长**：🐾 **{}**（经验 **{} XP** · 已牢记 **{}** 条个人拍板红线）\n\
         - **你最常说的指令**：{}\n",
        total_msgs,
        accepted_tasks,
        first_pass_pct,
        aci_chars_saved,
        dead_end_hits,
        pet_nick,
        pet_xp,
        taste_rules_n,
        phrases_line
    )
}
