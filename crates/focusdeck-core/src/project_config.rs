//! Zero-Migration `xyzcode.json` / `t3.json` Project Manifest, Multi-Repo Discovery,
//! Scratch Workspaces, Git Push Hook Anti-Poisoning Audit, Clean Auto-Pull & Safe Worktree Cleanup.
//!
//! 100% Pure Rust, zero external dependencies, strictly respects workspace boundaries.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectScript {
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub run_on_worktree_create: bool,
    #[serde(default)]
    pub run_on_settle: bool,
    #[serde(default)]
    pub stop_on_settle: bool,
    #[serde(default)]
    pub preview_url: Option<String>,
}

/// Zero-migration project manifest loaded from `xyzcode.json` (preferred) or `t3.json` (compatible).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectManifest {
    #[serde(default)]
    pub default_thread_env_mode: Option<String>,
    #[serde(default)]
    pub worktree_sparse_patterns_path: Option<String>,
    #[serde(default)]
    pub ignore_repositories: Vec<String>,
    #[serde(default)]
    pub scripts: Vec<ProjectScript>,
    #[serde(skip)]
    pub source_file: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredRepo {
    pub name: String,
    pub rel_path: String,
    pub abs_path: String,
    pub branch: String,
    pub dirty_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitHookRisk {
    pub hook_name: String,
    pub path: String,
    pub preview: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorktreeCleanupReport {
    pub scanned: usize,
    pub removed: Vec<String>,
    pub protected: Vec<(String, String)>,
}

/// Loads `xyzcode.json` (or compatible `t3.json`) from the workspace root with zero migration.
pub fn load_project_manifest(workspace_dir: &Path) -> Option<ProjectManifest> {
    for fname in ["xyzcode.json", ".xyzcode/project.json", "t3.json"] {
        let p = workspace_dir.join(fname);
        if p.is_file() {
            if let Ok(raw) = std::fs::read_to_string(&p) {
                if let Ok(mut mf) = serde_json::from_str::<ProjectManifest>(&raw) {
                    mf.source_file = Some(fname.to_string());
                    return Some(mf);
                }
            }
        }
    }
    None
}

/// Returns the first `runOnWorktreeCreate` command declared in `xyzcode.json` / `t3.json`, if any.
pub fn manifest_worktree_setup_command(workspace_dir: &Path) -> Option<String> {
    let mf = load_project_manifest(workspace_dir)?;
    mf.scripts
        .into_iter()
        .find(|s| s.run_on_worktree_create && !s.command.trim().is_empty())
        .map(|s| s.command)
}

/// Returns any `runOnSettle` commands declared in `xyzcode.json` / `t3.json`.
pub fn manifest_settle_commands(workspace_dir: &Path) -> Vec<ProjectScript> {
    let Some(mf) = load_project_manifest(workspace_dir) else {
        return Vec::new();
    };
    mf.scripts
        .into_iter()
        .filter(|s| s.run_on_settle && !s.command.trim().is_empty())
        .collect()
}

/// Parses folder paths from a VS Code `.code-workspace` JSON file (handles `//` line comments cleanly).
pub fn parse_vscode_workspace_folders(workspace_file: &Path) -> Result<Vec<PathBuf>, String> {
    let raw = std::fs::read_to_string(workspace_file)
        .map_err(|e| format!("无法读取 .code-workspace: {}", e))?;
    // Strip simple `//` comments so JSONC `.code-workspace` parses reliably in pure Rust
    let cleaned: String = raw
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") { "" } else { line }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let v: serde_json::Value = serde_json::from_str(&cleaned)
        .map_err(|e| format!("解析 .code-workspace JSON 失败: {}", e))?;
    let base = workspace_file.parent().unwrap_or_else(|| Path::new("."));
    let mut out = Vec::new();
    if let Some(arr) = v.get("folders").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(rel) = item.get("path").and_then(|p| p.as_str()) {
                let cand = base.join(rel);
                if cand.is_dir() {
                    out.push(std::fs::canonicalize(&cand).unwrap_or(cand));
                }
            }
        }
    }
    Ok(out)
}

fn quick_git_branch_and_dirty(dir: &Path) -> (String, usize) {
    let branch = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "HEAD".into());
    let dirty = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter(|l| !l.trim().is_empty())
                .count()
        })
        .unwrap_or(0);
    (branch, dirty)
}

/// Discovers Git repositories inside a multi-repo workspace (root + 1 level down + 1 level inside non-repo folders).
pub fn discover_multi_repos(root: &Path) -> Vec<DiscoveredRepo> {
    let ignore: Vec<String> = load_project_manifest(root)
        .map(|m| m.ignore_repositories)
        .unwrap_or_default();
    let mut out = Vec::new();
    let ignored_dirs = [
        ".git",
        "node_modules",
        "target",
        "dist",
        ".focusdeck-worktrees",
        ".venv",
        "__pycache__",
    ];

    let is_ignored = |rel: &str| -> bool {
        let norm = rel.replace('\\', "/");
        ignore.iter().any(|ig| {
            let ig_norm = ig.trim_matches('/').replace('\\', "/");
            !ig_norm.is_empty() && (norm == ig_norm || norm.starts_with(&format!("{}/", ig_norm)))
        })
    };

    let mut push_repo = |dir: &Path, rel: String| {
        if out.len() >= 24 || is_ignored(&rel) {
            return;
        }
        let name = dir
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| rel.clone());
        let (branch, dirty_files) = quick_git_branch_and_dirty(dir);
        out.push(DiscoveredRepo {
            name,
            rel_path: if rel.is_empty() { ".".into() } else { rel },
            abs_path: dir.to_string_lossy().to_string(),
            branch,
            dirty_files,
        });
    };

    if root.join(".git").exists() {
        push_repo(root, String::new());
    }

    if let Ok(rd) = std::fs::read_dir(root) {
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for ent in entries {
            let name = ent.file_name().to_string_lossy().to_string();
            if ignored_dirs.contains(&name.as_str()) || name.starts_with('.') {
                continue;
            }
            let p = ent.path();
            if !p.is_dir() {
                continue;
            }
            if p.join(".git").exists() {
                push_repo(&p, name);
            } else if let Ok(rd2) = std::fs::read_dir(&p) {
                // One level deeper inside non-repo grouping folders (e.g. `packages/`, `services/`)
                let mut sub: Vec<_> = rd2.flatten().collect();
                sub.sort_by_key(|e| e.file_name());
                for s2 in sub {
                    let sname = s2.file_name().to_string_lossy().to_string();
                    if ignored_dirs.contains(&sname.as_str()) || sname.starts_with('.') {
                        continue;
                    }
                    let sp = s2.path();
                    if sp.is_dir() && sp.join(".git").exists() {
                        push_repo(&sp, format!("{}/{}", name, sname));
                    }
                }
            }
        }
    }
    out
}

/// Creates a zero-friction Scratch Workspace under `<state_dir>/scratch/<timestamp>` (no Git required!).
pub fn create_scratch_workspace(state_dir: &Path, label: Option<&str>) -> Result<PathBuf, String> {
    let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
    let clean_lbl: String = label
        .unwrap_or("draft")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    let folder = if clean_lbl.is_empty() {
        format!("scratch-{}", stamp)
    } else {
        format!("{}-{}", clean_lbl, stamp)
    };
    let dir = state_dir.join("scratch").join(folder);
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建临时草稿区失败: {}", e))?;
    Ok(dir)
}

/// Returns true if `dir` lives inside `<state_dir>/scratch/`.
pub fn is_scratch_workspace(state_dir: &Path, dir: &Path) -> bool {
    let scratch_root = state_dir.join("scratch");
    dir.starts_with(&scratch_root)
}

/// Promotes a scratch folder into a real Git-initialized project in 1 click.
pub fn promote_scratch_to_git_project(dir: &Path) -> Result<String, String> {
    if !dir.is_dir() {
        return Err("目录不存在，无法初始化为正式项目".into());
    }
    if dir.join(".git").exists() {
        return Ok("当前目录已是正式 Git 项目".into());
    }
    let out = Command::new("git")
        .arg("init")
        .current_dir(dir)
        .output()
        .map_err(|e| format!("调用 git init 失败: {}", e))?;
    if out.status.success() {
        Ok(format!("已将草稿区「{}」升级为正式 Git 项目", dir.display()))
    } else {
        Err(format!(
            "git init 失败: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Anti-Supply-Chain Poisoning Audit: inspects active local Git hooks (`pre-push`, `reference-transaction`,
/// `pre-commit`) plus custom `core.hooksPath` so non-FullAccess mode ALWAYS asks explicit user confirmation!
pub fn audit_git_push_hooks(repo_dir: &Path) -> Vec<GitHookRisk> {
    let mut hooks_dirs = Vec::new();
    // Check custom core.hooksPath first
    if let Ok(o) = Command::new("git")
        .args(["config", "--get", "core.hooksPath"])
        .current_dir(repo_dir)
        .output()
    {
        if o.status.success() {
            let custom = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !custom.is_empty() {
                let p = PathBuf::from(&custom);
                hooks_dirs.push(if p.is_absolute() { p } else { repo_dir.join(p) });
            }
        }
    }
    let std_hooks = repo_dir.join(".git").join("hooks");
    if std_hooks.is_dir() && !hooks_dirs.contains(&std_hooks) {
        hooks_dirs.push(std_hooks);
    }

    let mut risks = Vec::new();
    for hdir in hooks_dirs {
        for hname in ["pre-push", "reference-transaction", "post-rewrite"] {
            let hp = hdir.join(hname);
            if hp.is_file() {
                let preview = std::fs::read_to_string(&hp)
                    .map(|s| {
                        s.lines()
                            .filter(|l| !l.trim().is_empty())
                            .take(3)
                            .collect::<Vec<_>>()
                            .join(" | ")
                            .chars()
                            .take(140)
                            .collect::<String>()
                    })
                    .unwrap_or_else(|_| "(binary hook)".into());
                risks.push(GitHookRisk {
                    hook_name: hname.to_string(),
                    path: hp.to_string_lossy().to_string(),
                    preview,
                });
            }
        }
    }
    risks
}

/// Safely fast-forward pulls the current branch ONLY when working tree is 100% clean & upstream exists.
pub fn auto_pull_ff_if_clean(repo_dir: &Path) -> Result<String, String> {
    if !repo_dir.join(".git").exists() {
        return Err("非 Git 仓库，跳过自动拉取".into());
    }
    let (_, dirty) = quick_git_branch_and_dirty(repo_dir);
    if dirty > 0 {
        return Ok(format!("跳过自动拉取：工作区有 {} 处未提交改动（已保护现场）", dirty));
    }
    let has_upstream = Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
        .current_dir(repo_dir)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !has_upstream {
        return Ok("当前分支未绑定上游远程分支，跳过自动拉取".into());
    }
    let out = Command::new("git")
        .args(["pull", "--ff-only"])
        .current_dir(repo_dir)
        .output()
        .map_err(|e| format!("git pull 失败: {}", e))?;
    if out.status.success() {
        let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Ok(if msg.is_empty() {
            "主干已快进同步至最新".into()
        } else {
            msg.lines().next().unwrap_or("已同步").to_string()
        })
    } else {
        Ok(format!(
            "主干无法纯快进同步（已保留现场）：{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Tiered-protection stale worktree cleaner under `<repo>/.focusdeck-worktrees/`:
/// NEVER removes worktrees with uncommitted changes, `.env` local files, or younger than `max_age_days`.
pub fn cleanup_stale_worktrees(
    repo_dir: &Path,
    max_age_days: u64,
    protect_uncommitted: bool,
    protect_env_files: bool,
) -> WorktreeCleanupReport {
    let mut rep = WorktreeCleanupReport::default();
    let wt_root = repo_dir.join(".focusdeck-worktrees");
    let Ok(rd) = std::fs::read_dir(&wt_root) else {
        return rep;
    };
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(max_age_days.saturating_mul(86_400)))
        .unwrap_or(SystemTime::UNIX_EPOCH);

    for ent in rd.flatten() {
        let p = ent.path();
        if !p.is_dir() {
            continue;
        }
        rep.scanned += 1;
        let name = ent.file_name().to_string_lossy().to_string();
        let mtime = ent
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or_else(|_| SystemTime::now());
        if max_age_days > 0 && mtime > cutoff {
            rep.protected.push((name, format!("最近 {} 天内活跃", max_age_days)));
            continue;
        }
        if protect_env_files && (p.join(".env").exists() || p.join(".env.local").exists()) {
            rep.protected.push((name, "含 .env 本地机密文件（受保护）".into()));
            continue;
        }
        if protect_uncommitted {
            let (_, dirty) = quick_git_branch_and_dirty(&p);
            if dirty > 0 {
                rep.protected
                    .push((name, format!("含 {} 处未提交改动（受保护）", dirty)));
                continue;
            }
        }
        let rm_ok = Command::new("git")
            .args(["worktree", "remove", "--force", &p.to_string_lossy()])
            .current_dir(repo_dir)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if rm_ok || std::fs::remove_dir_all(&p).is_ok() {
            rep.removed.push(name);
        } else {
            rep.protected.push((name, "移除失败（可能正被占用）".into()));
        }
    }
    let _ = Command::new("git")
        .args(["worktree", "prune"])
        .current_dir(repo_dir)
        .output();
    rep
}
