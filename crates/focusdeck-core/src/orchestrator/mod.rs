//! XyzCode Pure-Rust Orchestrator — Modularized Architecture:
//! - `mod.rs`: State lifecycle, workspace/mode/provider/settings/ledger/workflows
//! - `chat.rs`: Permanent single-thread chat, L0 FS-Direct `@file` mentions, Diff notes, Terminal
//! - `workers.rs`: Isolated Worker dispatch, Worktree lifecycle, 4-stage verification & L2 emission
//! - `review.rs`: L2 Outbox decisions, F1 Atomic Fork, F2 Drift Guard, F5 Flat GC, L5 Evolution, ROI

mod bank_oracle;
mod chat;
mod companion;
mod epistemic;
mod github_radar;
mod hybrid_review;
mod mind_read;
mod plugins;
mod review;
mod workers;

use crate::agent::detect_env_provider_keys;
use crate::arena::{
    adopt_arena_winner as arena_adopt_winner, inspect_contender_metrics, load_arena_leaderboard,
    load_arena_races, ArenaLiveMetrics, ArenaModelStat, ArenaRace,
};
use crate::capabilities::{
    build_capability_prompt_section, guard_permanent_memory_write, list_active_memory_tombstones,
    list_pack_states, record_memory_tombstone_14d, save_pack_mode, CapabilityPackState,
    InputTrustSource, MemoryTombstone, PackMode,
};
use crate::mcp_client::{
    build_external_mcp_prompt_section, call_external_mcp_tool as mcp_call_tool,
    import_mcp_json as mcp_import_json, load_external_mcp_servers,
    probe_external_mcp_server as mcp_probe_server, remove_external_mcp_server as mcp_remove_server,
    set_external_mcp_mode as mcp_set_mode, upsert_external_mcp_server as mcp_upsert_server,
    ExternalMcpServer,
};
use crate::modes::{
    active_role_mode as modes_active, advance_boomerang_step, clear_active_boomerang,
    create_boomerang_preset, list_all_role_modes, load_active_boomerang,
    save_custom_role_mode as modes_save_custom, set_active_role_mode as modes_set_active,
    BoomerangPipeline, RoleModeDef,
};
use crate::project_rules::{
    create_xyz_project_rule, evaluate_project_rules, RulesEvalReport, DEFAULT_RULES_BUDGET_CHARS,
};
use crate::repo_map::{build_repo_map, RepoMapSummary, DEFAULT_REPOMAP_MAX_CHARS};
use crate::worktree_env::{
    allocate_worktree_port_slot, ensure_default_worktreeinclude, generate_pr_draft, PrDraft,
    WorktreePortAllocation,
};
use crate::companion::{
    CompanionAction, CompanionRuntime, CompanionState, FloatingPetMode, PetMotionTier,
};
use crate::epistemic_memory::SearchTrace;
use crate::local_gateway::{
    start_local_gateway, ExternalEventItem, GatewayHandle, DEFAULT_GATEWAY_PORT,
};
use crate::mind_read::PiiShieldSession;
use crate::tools::ImageAttachment;
use crate::notify::{
    send_channel_message, send_desktop_popup, NotificationRecord, NotifyEventKind, NotifyPolicy,
};
use crate::secrets_vault::{SecretMetadata, SecretsVault};
use crate::context_bank::{
    compute_bank_stats, default_seed_entries, distill_context_l0, BankStats, DistillReport,
};
use crate::oracle::{predict_draft_prompt, OracleCalibration, TaskPrediction};
use crate::pet_ecosystem::check_anniversary_and_holiday;
use crate::pet_retention::check_warm_return;
use crate::store::FocusStore;
use crate::types::{
    provider_presets, ChatMessage, CliDriverInfo, ComputeSpec, CustomWorkflow, DeadEndEntry,
    DecoupledTelemetry, InteractionMode, LedgerEntry, NotifyChannelConfig, PermissionLevel,
    PlanStep, PortableSettings, ProviderConfig, ProviderKind, ReasoningEffort, ToolCallRecord,
    COORDINATOR_SESSION_ID,
};
use anyhow::Result;
use chrono::{Timelike, Utc};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicU64},
    Arc, Mutex,
};
use uuid::Uuid;

pub fn default_state_dir() -> PathBuf {
    for env_key in ["XYZCODE_STATE_DIR", "FOCUSDECK_STATE_DIR"] {
        if let Ok(custom) = std::env::var(env_key) {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".focusdeck-studio-rs")
}

#[derive(Debug, Clone)]
pub struct TerminalBlock {
    pub id: String,
    pub command: String,
    pub output: String,
    pub exit_code: i32,
    pub duration_ms: u64,
    pub created_at: String,
}

/// 15-second Undo Safety Net record captured immediately before an L2 Worktree merge.
#[derive(Debug, Clone)]
pub struct L2MergeUndoRecord {
    pub outbox_id: String,
    pub task_id: String,
    pub task_title: String,
    pub repo_cwd: PathBuf,
    pub prev_head: String,
    pub merged_at: std::time::Instant,
}

pub struct FocusOrchestrator {
    pub state_dir: PathBuf,
    pub store: Arc<FocusStore>,
    pub coordinator_busy: AtomicBool,
    pub coordinator_cancel: Arc<AtomicBool>,
    pub aci_chars_saved: AtomicU64,
    pub streaming_preview: Mutex<String>,
    pub streaming_reasoning: Arc<Mutex<String>>,
    pub live_turn_started: Mutex<Option<std::time::Instant>>,
    pub live_tool_calls: Arc<Mutex<Vec<ToolCallRecord>>>,
    pub live_plan_steps: Arc<Mutex<Vec<PlanStep>>>,
    pub live_heartbeat: Mutex<String>,
    pub terminal_history: Mutex<Vec<(String, String, i32)>>, // (command, full raw output, exit_code)
    pub terminal_blocks: Mutex<Vec<TerminalBlock>>,
    pub cli_drivers: Mutex<Vec<CliDriverInfo>>,
    pub companion_rt: Mutex<CompanionRuntime>,
    pub wellness_tracker: Mutex<crate::wellness::WellnessTracker>,
    /// Encrypted local secrets vault (locked by default until passphrase unlock).
    pub secrets_vault: Arc<Mutex<SecretsVault>>,
    /// Mid-flight Enter-Steer queue drained cleanly between agent tool steps.
    pub steer_queue: Arc<Mutex<Vec<String>>>,
    /// Per-session dynamically mounted `Manifest` capability packs (`use_pack` / `drop_pack`).
    pub mounted_packs: Arc<Mutex<BTreeSet<String>>>,
    /// Transient external untrusted event inbox (NEVER auto-writes permanent memory!).
    pub external_events: Mutex<Vec<ExternalEventItem>>,
    /// Live Desktop-Control takeover banner active flag + 1-click pause switch.
    pub desktop_control_active: Arc<AtomicBool>,
    pub desktop_control_paused: Arc<AtomicBool>,
    /// Optional Local Unified API & MCP Gateway handle (OFF by default).
    pub gateway_handle: Mutex<Option<GatewayHandle>>,
    /// P2-8: Toggle attaching Pure-Rust RepoMap architectural skeleton to prompts.
    pub attach_repo_map: AtomicBool,
    /// v3.0: Local 0-Token Privacy Shield (PII redaction outbound -> lossless restore inbound).
    pub pii_shield: Mutex<PiiShieldSession>,
    /// v3.0 Phase 2: Pinned Moodboard visual reference wall images (attachable via `@moodboard`).
    pub moodboard_images: Mutex<Vec<ImageAttachment>>,
    /// v3.1: Latest 4-Way Epistemic Recall X-Ray trace (displayed in Chat capsule & Inspector).
    pub last_recall_trace: Mutex<Option<SearchTrace>>,
    /// v3.1: Cumulative count of historical Dead-Ends intercepted before rework!
    pub total_dead_end_intercepts: AtomicU64,
    /// v3.5: 15-second Undo Safety Net for the most recent L2 Worktree merge.
    pub last_l2_merge_undo: Mutex<Option<L2MergeUndoRecord>>,
}

impl FocusOrchestrator {
    pub fn open(state_dir: Option<PathBuf>, default_workspace: Option<PathBuf>) -> Result<Arc<Self>> {
        let dir = state_dir.unwrap_or_else(default_state_dir);
        std::fs::create_dir_all(&dir)?;
        let store = Arc::new(FocusStore::open(&dir.join("focusdeck.sqlite"))?);

        if let Some(ws) = default_workspace {
            store.set_meta("workspace_dir", &ws.to_string_lossy())?;
        } else if store.get_meta("workspace_dir").is_none() {
            let ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            store.set_meta("workspace_dir", &ws.to_string_lossy())?;
        }
        if store.get_meta("interaction_mode").is_none() {
            store.set_meta("interaction_mode", "steward")?;
        }
        if store.get_meta("profession_id").is_none() {
            store.set_meta("profession_id", "fullstack")?;
        }

        // Seed or seamlessly upgrade built-in welcome message to calm XyzCode copy
        let welcome_body = [
            "XyzCode 工作台已就绪。",
            "",
            "直接输入你的任务，或使用 `@文件` 引用代码、`#快捷词` 调用上下文银行、`Ctrl+K` 派发后台并发任务；右侧会实时展示代码改动与检查点。",
        ]
        .join("\n");
        if store.list_messages(COORDINATOR_SESSION_ID, false, 1).is_empty() {
            let welcome = ChatMessage {
                id: "msg_welcome_0".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 1,
                role: "assistant".into(),
                content: welcome_body,
                mode: InteractionMode::Steward,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: Some("XyzCode".into()),
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: Utc::now().to_rfc3339(),
            };
            let _ = store.append_message(&welcome);
        } else {
            store.migrate_welcome_message(&welcome_body, "XyzCode");
        }

        // Startup Orphan Worker Healer (T3 `01_architecture.md` iron rule):
        // cleanly recover any tasks left in Running/Verifying from a previous abrupt crash.
        for mut t in store.list_tasks() {
            if matches!(
                t.status,
                crate::types::TaskStatus::Running
                    | crate::types::TaskStatus::Verifying
                    | crate::types::TaskStatus::Reworking
            ) {
                t.status = crate::types::TaskStatus::NeedsReview;
                t.last_summary = format!(
                    "检测到上次异常中断遗留的运行中任务，已安全恢复为待复核。{}",
                    t.last_summary
                );
                t.live_heartbeat = None;
                t.updated_at = Utc::now().to_rfc3339();
                let _ = store.save_task(&t);
            }
        }

        // Seed 6 out-of-the-box Context Bank entries on first initialization (never re-seeds if user intentionally cleared)
        if store.get_meta("context_bank_seeded").is_none() {
            if store.list_bank_entries().is_empty() {
                for seed in default_seed_entries() {
                    let _ = store.upsert_bank_entry(&seed);
                }
            }
            let _ = store.set_meta("context_bank_seeded", "1");
        }

        // Lightweight startup: do NOT spawn 5x synchronous `where.exe` CLI probes on the UI startup thread!
        // Background startup task populates `cli_drivers` cleanly within ~50ms.
        let drivers = Vec::new();
        let vault = Arc::new(Mutex::new(SecretsVault::open_locked(&dir)));
        let now_local = chrono::Local::now();
        let initial_wellness = store
            .get_meta("xyz_wellness_runtime_json")
            .and_then(|s| serde_json::from_str::<crate::wellness::WellnessRuntimeSnapshot>(&s).ok())
            .map(|snap| crate::wellness::WellnessTracker::from_snapshot(now_local, snap))
            .unwrap_or_else(|| crate::wellness::WellnessTracker::new(now_local));
        let orch = Arc::new(Self {
            state_dir: dir,
            store,
            coordinator_busy: AtomicBool::new(false),
            coordinator_cancel: Arc::new(AtomicBool::new(false)),
            aci_chars_saved: AtomicU64::new(0),
            streaming_preview: Mutex::new(String::new()),
            streaming_reasoning: Arc::new(Mutex::new(String::new())),
            live_turn_started: Mutex::new(None),
            live_tool_calls: Arc::new(Mutex::new(Vec::new())),
            live_plan_steps: Arc::new(Mutex::new(Vec::new())),
            live_heartbeat: Mutex::new(String::new()),
            terminal_history: Mutex::new(Vec::new()),
            terminal_blocks: Mutex::new(Vec::new()),
            cli_drivers: Mutex::new(drivers),
            companion_rt: Mutex::new(CompanionRuntime::default()),
            wellness_tracker: Mutex::new(initial_wellness),
            secrets_vault: vault,
            steer_queue: Arc::new(Mutex::new(Vec::new())),
            mounted_packs: Arc::new(Mutex::new(BTreeSet::new())),
            external_events: Mutex::new(Vec::new()),
            desktop_control_active: Arc::new(AtomicBool::new(false)),
            desktop_control_paused: Arc::new(AtomicBool::new(false)),
            gateway_handle: Mutex::new(None),
            attach_repo_map: AtomicBool::new(false),
            pii_shield: Mutex::new(PiiShieldSession::default()),
            moodboard_images: Mutex::new(Vec::new()),
            last_recall_trace: Mutex::new(None),
            total_dead_end_intercepts: AtomicU64::new(0),
            last_l2_merge_undo: Mutex::new(None),
        });
        // Non-punitive 48h warm return + real-world holiday/anniversary check
        let mut comp_st = orch.companion_state();
        let mut dirty = false;
        let mut greeting = None;
        if let Some(reunion_line) = check_warm_return(&mut comp_st) {
            greeting = Some(reunion_line);
            dirty = true;
        }
        if let Some(hol_line) = check_anniversary_and_holiday(&mut comp_st) {
            if greeting.is_none() {
                greeting = Some(hol_line);
            }
            dirty = true;
        }
        if dirty {
            let _ = orch.save_companion_state(&comp_st);
            if let Some(line) = greeting {
                if let Ok(mut rt) = orch.companion_rt.lock() {
                    rt.trigger_action(CompanionAction::Celebrating, Some(line), 0, false, 12);
                }
            }
        }
        Ok(orch)
    }

    // ========================================================================
    pub fn workspace_dir(&self) -> PathBuf {
        self.store
            .get_meta("workspace_dir")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    pub fn set_workspace_dir(&self, path: &Path) -> Result<()> {
        let s = path.to_string_lossy().to_string();
        self.store.set_meta("workspace_dir", &s)?;
        let mut recent = self.recent_workspaces();
        recent.retain(|p| !p.eq_ignore_ascii_case(&s));
        recent.insert(0, s);
        recent.truncate(8);
        let _ = self
            .store
            .set_meta("recent_workspaces", &serde_json::to_string(&recent)?);
        Ok(())
    }

    pub fn recent_workspaces(&self) -> Vec<String> {
        let mut list: Vec<String> = self
            .store
            .get_meta("recent_workspaces")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let cur = self.workspace_dir().to_string_lossy().to_string();
        if !list.iter().any(|p| p.eq_ignore_ascii_case(&cur)) {
            list.insert(0, cur);
        }
        list
    }

    pub fn mode(&self) -> InteractionMode {
        match self.store.get_meta("interaction_mode").as_deref() {
            Some("direct") => InteractionMode::Direct,
            _ => InteractionMode::Steward,
        }
    }

    pub fn set_mode(&self, m: InteractionMode) -> Result<()> {
        let s = match m {
            InteractionMode::Direct => "direct",
            InteractionMode::Steward => "steward",
        };
        self.store.set_meta("interaction_mode", s)
    }

    pub fn profession_id(&self) -> String {
        self.store
            .get_meta("profession_id")
            .unwrap_or_else(|| "fullstack".into())
    }

    pub fn set_profession_id(&self, id: &str) -> Result<()> {
        let customs = self.list_custom_professions();
        let resolved = crate::professions::resolve_profession(id, &customs);
        self.store.set_meta("profession_id", &resolved.id)
    }

    pub fn reasoning_effort(&self) -> ReasoningEffort {
        match self.store.get_meta("reasoning_effort").as_deref() {
            Some("off") | Some("none") => ReasoningEffort::Off,
            Some("low") => ReasoningEffort::Low,
            Some("medium") => ReasoningEffort::Medium,
            Some("high") => ReasoningEffort::High,
            Some("max") | Some("xhigh") => ReasoningEffort::Max,
            _ => ReasoningEffort::Auto,
        }
    }

    pub fn set_reasoning_effort(&self, effort: ReasoningEffort) -> Result<()> {
        let s = match effort {
            ReasoningEffort::Off => "off",
            ReasoningEffort::Auto => "auto",
            ReasoningEffort::Low => "low",
            ReasoningEffort::Medium => "medium",
            ReasoningEffort::High => "high",
            ReasoningEffort::Max => "max",
        };
        self.store.set_meta("reasoning_effort", s)
    }

    /// Active execution permission level (`WorkspaceDefault` | `FullAccess` | `ReadOnly`).
    pub fn permission_level(&self) -> PermissionLevel {
        self.store
            .get_meta("permission_level")
            .as_deref()
            .map(PermissionLevel::from_str_lossy)
            .unwrap_or_default()
    }

    pub fn set_permission_level(&self, level: PermissionLevel) -> Result<()> {
        self.store.set_meta("permission_level", level.as_str())?;
        // Keep high-stakes guardrail aligned cleanly with WorkspaceDefault vs FullAccess
        let mut g = self.store.get_guardrails();
        g.enforce_high_stakes = level != PermissionLevel::FullAccess;
        let _ = self.store.save_guardrails(&g);
        Ok(())
    }

    pub fn save_provider(
        &self,
        kind: ProviderKind,
        name: String,
        base_url: String,
        api_key: String,
        default_model: String,
        fast_model: String,
        is_default: bool,
    ) -> Result<ProviderConfig> {
        let now = Utc::now().to_rfc3339();
        let existing = self.store.list_providers();
        let cfg = ProviderConfig {
            id: format!("prov_{}", &Uuid::new_v4().to_string()[..8]),
            kind,
            name: name.trim().to_string(),
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: api_key.trim().to_string(),
            default_model: default_model.trim().to_string(),
            fast_model: fast_model.trim().to_string(),
            enabled: true,
            is_default: is_default || existing.is_empty(),
            created_at: now.clone(),
            updated_at: now,
        };
        self.store.upsert_provider(&cfg)?;
        Ok(cfg)
    }

    /// Edits an existing provider in-place; leaving `api_key` blank preserves the previously saved key.
    #[allow(clippy::too_many_arguments)]
    pub fn update_provider(
        &self,
        id: &str,
        kind: ProviderKind,
        name: String,
        base_url: String,
        api_key: String,
        default_model: String,
        fast_model: String,
        is_default: bool,
    ) -> Result<ProviderConfig> {
        let existing = self
            .store
            .list_providers()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("未找到提供商 {}", id))?;
        let final_key = if api_key.trim().is_empty() {
            existing.api_key
        } else {
            api_key.trim().to_string()
        };
        let cfg = ProviderConfig {
            id: existing.id,
            kind,
            name: name.trim().to_string(),
            base_url: base_url.trim().trim_end_matches('/').to_string(),
            api_key: final_key,
            default_model: default_model.trim().to_string(),
            fast_model: fast_model.trim().to_string(),
            enabled: existing.enabled,
            is_default,
            created_at: existing.created_at,
            updated_at: Utc::now().to_rfc3339(),
        };
        self.store.upsert_provider(&cfg)?;
        Ok(cfg)
    }

    /// One-click switch default flagship BYOK provider.
    pub fn set_default_provider(&self, id: &str) -> Result<ProviderConfig> {
        let mut target = self
            .store
            .list_providers()
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| anyhow::anyhow!("未找到提供商 {}", id))?;
        target.is_default = true;
        target.enabled = true;
        target.updated_at = Utc::now().to_rfc3339();
        self.store.upsert_provider(&target)?;
        Ok(target)
    }

    /// Refreshes local CLI driver discovery off the UI thread and updates the cached list.
    pub fn refresh_cli_drivers(&self) -> Vec<CliDriverInfo> {
        let found = crate::agent::discover_cli_drivers();
        if let Ok(mut g) = self.cli_drivers.lock() {
            *g = found.clone();
        }
        found
    }

    /// Zero-network startup probe returning ready local model sources: `(source_kind, label)`
    /// (`"env"` for detected API key env vars, `"cli"` for installed local CLI engines).
    pub fn detect_ready_startup_sources(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let presets = provider_presets();
        for (kind, var_name, _key) in detect_env_provider_keys() {
            let name = presets
                .iter()
                .find(|p| p.kind == kind)
                .map(|p| p.name)
                .unwrap_or("API");
            out.push(("env".into(), format!("{} ({})", name, var_name)));
        }
        if let Ok(drivers) = self.cli_drivers.lock() {
            for d in drivers.iter().filter(|d| d.installed) {
                out.push((format!("cli:{}", d.id), d.name.clone()));
            }
        }
        out
    }

    /// Scans local environment variables (`DEEPSEEK_API_KEY`, `OPENAI_API_KEY`, etc.) and imports them cleanly.
    pub fn import_env_providers(&self) -> Result<Vec<String>> {
        let found = detect_env_provider_keys();
        let presets = provider_presets();
        let existing = self.store.list_providers();
        let mut imported = Vec::new();
        for (kind, var_name, key) in found {
            let Some(preset) = presets.iter().find(|p| p.kind == kind) else { continue };
            if let Some(prev) = existing.iter().find(|p| p.kind == kind) {
                let _ = self.update_provider(
                    &prev.id,
                    kind,
                    prev.name.clone(),
                    prev.base_url.clone(),
                    key,
                    prev.default_model.clone(),
                    prev.fast_model.clone(),
                    prev.is_default,
                )?;
                imported.push(format!("{} (更新自 {})", prev.name, var_name));
            } else {
                let is_first = self.store.list_providers().is_empty();
                let _ = self.save_provider(
                    kind,
                    preset.name.to_string(),
                    preset.base_url.to_string(),
                    key,
                    preset.default_model.to_string(),
                    preset.fast_model.to_string(),
                    is_first,
                )?;
                imported.push(format!("{} (导入自 {})", preset.name, var_name));
            }
        }
        Ok(imported)
    }

    /// XyzCode Dotfiles Parity: exports sanitized preferences (zero API keys) to `~/.xyzcode/settings.json` or custom path.
    pub fn export_portable_settings(&self, custom_path: Option<&Path>) -> Result<PathBuf> {
        let path = custom_path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.state_dir.join("settings.json"));
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let settings = PortableSettings {
            version: env!("CARGO_PKG_VERSION").into(),
            interaction_mode: self.mode(),
            profession_id: self.profession_id(),
            reasoning_effort: self.reasoning_effort(),
            default_compute_spec: self.default_compute_spec(),
            guardrails: self.store.get_guardrails(),
            ui_dark_mode: self.store.get_meta("ui_dark_mode").map(|v| v != "0").unwrap_or(true),
            ui_split_ratio: self
                .store
                .get_meta("ui_split_ratio")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.50)
                .clamp(0.32, 0.72),
            ui_sidebar_open: self.store.get_meta("ui_sidebar_open").map(|v| v != "0").unwrap_or(true),
            ui_split_diff_open: self.store.get_meta("ui_split_diff_open").map(|v| v != "0").unwrap_or(true),
            ui_inspector_open: self.store.get_meta("ui_inspector_open").map(|v| v != "0").unwrap_or(true),
        };
        std::fs::write(&path, serde_json::to_string_pretty(&settings)?)?;
        Ok(path)
    }

    /// XyzCode Dotfiles Parity: imports sanitized preferences from `settings.json`.
    pub fn import_portable_settings(&self, custom_path: Option<&Path>) -> Result<PortableSettings> {
        let path = custom_path
            .map(PathBuf::from)
            .unwrap_or_else(|| self.state_dir.join("settings.json"));
        let raw = std::fs::read_to_string(&path)?;
        let s: PortableSettings = serde_json::from_str(&raw)?;
        self.set_mode(s.interaction_mode)?;
        self.set_profession_id(&s.profession_id)?;
        self.set_reasoning_effort(s.reasoning_effort)?;
        self.set_default_compute_spec(&s.default_compute_spec)?;
        self.store.save_guardrails(&s.guardrails)?;
        let _ = self.store.set_meta("ui_dark_mode", if s.ui_dark_mode { "1" } else { "0" });
        let _ = self.store.set_meta("ui_split_ratio", &format!("{:.3}", s.ui_split_ratio.clamp(0.32, 0.72)));
        let _ = self.store.set_meta("ui_sidebar_open", if s.ui_sidebar_open { "1" } else { "0" });
        let _ = self.store.set_meta("ui_split_diff_open", if s.ui_split_diff_open { "1" } else { "0" });
        let _ = self.store.set_meta("ui_inspector_open", if s.ui_inspector_open { "1" } else { "0" });
        Ok(s)
    }

    pub fn add_ledger_rule(&self, kind: &str, content: &str) -> Result<LedgerEntry> {
        self.add_ledger_rule_guarded(kind, content, &InputTrustSource::OwnerInteractive, true)
            .map_err(|e| anyhow::anyhow!(e))
    }

    /// Trust-boundary & 14-day anti-resurrection guarded permanent memory write.
    pub fn add_ledger_rule_guarded(
        &self,
        kind: &str,
        content: &str,
        source: &InputTrustSource,
        force_owner_override: bool,
    ) -> Result<LedgerEntry, String> {
        guard_permanent_memory_write(&self.store, source, content, force_owner_override)?;
        let model_label = self
            .store
            .get_default_provider()
            .map(|p| format!("{}/{}", p.name, p.default_model));
        let entry = LedgerEntry {
            id: format!("led_{}", &Uuid::new_v4().to_string()[..8]),
            kind: kind.to_string(),
            content: content.trim().to_string(),
            status: "active".into(),
            hit_count: 0,
            last_hit_at: None,
            created_model: model_label,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store
            .save_ledger(&entry)
            .map_err(|e| e.to_string())?;
        Ok(entry)
    }

    pub fn resolve_ledger_rule(&self, id: &str) -> Result<()> {
        for mut e in self.store.list_ledger(true) {
            if e.id == id {
                e.status = "resolved".into();
                self.store.save_ledger(&e)?;
                // Record 14-day anti-resurrection tombstone so automated reviews never re-add it!
                let _ = record_memory_tombstone_14d(&self.store, &e.content);
                break;
            }
        }
        Ok(())
    }

    pub fn list_memory_tombstones_14d(&self) -> Vec<MemoryTombstone> {
        list_active_memory_tombstones(&self.store)
    }

    // ========================================================================
    // Mid-Flight Enter-Steer, 3-State Capability Packs, Secrets Vault,
    // Desktop-Control Banner, Motion Tier & Local API/MCP Gateway
    // ========================================================================

    pub fn push_steer(&self, message: &str) -> usize {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return self.pending_steer_count();
        }
        if let Ok(mut q) = self.steer_queue.lock() {
            q.push(trimmed.to_string());
            let len = q.len();
            if let Ok(mut hb) = self.live_heartbeat.lock() {
                *hb = format!("已排入中途纠偏 (Steer #{}): {}", len, trimmed.chars().take(28).collect::<String>());
            }
            return len;
        }
        0
    }

    pub fn drain_steers(&self) -> Vec<String> {
        self.steer_queue
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default()
    }

    pub fn pending_steer_count(&self) -> usize {
        self.steer_queue.lock().map(|q| q.len()).unwrap_or(0)
    }

    pub fn list_capability_packs(&self) -> Vec<CapabilityPackState> {
        let mounted = self
            .mounted_packs
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        list_pack_states(&self.store, &mounted)
    }

    pub fn set_capability_pack_mode(&self, pack_id: &str, mode: PackMode) -> Result<()> {
        save_pack_mode(&self.store, pack_id, mode)
    }

    pub fn use_capability_pack(&self, pack_id: &str) -> bool {
        if let Ok(mut set) = self.mounted_packs.lock() {
            return set.insert(pack_id.to_string());
        }
        false
    }

    pub fn drop_capability_pack(&self, pack_id: &str) -> bool {
        if let Ok(mut set) = self.mounted_packs.lock() {
            return set.remove(pack_id);
        }
        false
    }

    pub fn capability_prompt_section(&self) -> String {
        let mounted = self
            .mounted_packs
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        build_capability_prompt_section(&self.store, &mounted)
    }

    pub fn vault_exists(&self) -> bool {
        self.secrets_vault
            .lock()
            .map(|v| v.exists_on_disk())
            .unwrap_or(false)
    }

    pub fn vault_is_unlocked(&self) -> bool {
        self.secrets_vault
            .lock()
            .map(|v| v.is_unlocked())
            .unwrap_or(false)
    }

    pub fn vault_unlock(&self, passphrase: &str) -> Result<usize> {
        let mut v = self
            .secrets_vault
            .lock()
            .map_err(|_| anyhow::anyhow!("保险箱锁异常"))?;
        v.init_or_unlock(passphrase)
    }

    pub fn vault_lock(&self) {
        if let Ok(mut v) = self.secrets_vault.lock() {
            v.lock();
        }
    }

    pub fn vault_set_secret(&self, name: &str, value: &str, note: &str) -> Result<SecretMetadata> {
        let mut v = self
            .secrets_vault
            .lock()
            .map_err(|_| anyhow::anyhow!("保险箱锁异常"))?;
        v.set_secret(name, value, note)
    }

    pub fn vault_delete_secret(&self, name: &str) -> Result<bool> {
        let mut v = self
            .secrets_vault
            .lock()
            .map_err(|_| anyhow::anyhow!("保险箱锁异常"))?;
        v.delete_secret(name)
    }

    pub fn vault_list_meta(&self) -> Vec<SecretMetadata> {
        self.secrets_vault
            .lock()
            .map(|v| v.list_meta())
            .unwrap_or_default()
    }

    pub fn ingest_external_event(
        &self,
        source: &str,
        summary: &str,
        trust: InputTrustSource,
    ) -> ExternalEventItem {
        let item = ExternalEventItem {
            id: format!("evt_{}", &Uuid::new_v4().simple().to_string()[..8]),
            source: source.to_string(),
            trust_tag: trust.tag(),
            summary: summary.chars().take(240).collect(),
            received_at: Utc::now().to_rfc3339(),
        };
        if let Ok(mut list) = self.external_events.lock() {
            list.insert(0, item.clone());
            list.truncate(40);
        }
        item
    }

    pub fn list_external_events(&self) -> Vec<ExternalEventItem> {
        self.external_events
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default()
    }

    pub fn set_companion_motion_tier(&self, tier: PetMotionTier) -> Result<CompanionState> {
        let mut st = self.companion_state();
        st.motion_tier = tier;
        self.save_companion_state(&st)?;
        Ok(st)
    }

    pub fn set_floating_pet_mode(&self, mode: FloatingPetMode) -> Result<CompanionState> {
        let mut st = self.companion_state();
        st.floating_mode = mode;
        st.visible = mode != FloatingPetMode::Off;
        self.save_companion_state(&st)?;
        Ok(st)
    }

    pub fn bank_stats(&self) -> BankStats {
        let entries = self.store.list_bank_entries();
        compute_bank_stats(&entries)
    }

    /// Pulls recent main-thread dialogue and runs 0-Token L0 "抽丝剥茧" distillation for 1-click bank deposit!
    pub fn extract_recent_session_for_bank(&self) -> DistillReport {
        let recent = self.store.list_messages(COORDINATOR_SESSION_ID, true, 6);
        let raw = recent
            .into_iter()
            .filter(|m| m.id != "msg_welcome_0")
            .map(|m| format!("[{}] {}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n\n");
        distill_context_l0(&raw)
    }

    /// Pre-Flight Draft Oracle (0 Tokens): predicts ETA, cost & risk BEFORE dispatching a task!
    pub fn predict_draft_oracle(
        &self,
        prompt: &str,
        expected_files: &[String],
        check_commands: &[String],
        profile: crate::types::ComputeProfile,
    ) -> TaskPrediction {
        let cal = self.oracle_calibration();
        let dead_ends = self.store.list_dead_ends();
        predict_draft_prompt(prompt, expected_files, check_commands, profile, &dead_ends, &cal)
    }

    pub fn reset_oracle_calibration(&self) -> Result<()> {
        self.store
            .set_meta("oracle_calibration", &serde_json::to_string(&OracleCalibration::default())?)
    }

    // ========================================================================
    // Notification Hub: Policy, Quiet Hours, In-App Inbox & Multi-Channel Dispatch
    // ========================================================================

    pub fn notify_policy(&self) -> NotifyPolicy {
        self.store
            .get_meta("notify_policy_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_notify_policy(&self, pol: &NotifyPolicy) -> Result<()> {
        self.store
            .set_meta("notify_policy_json", &serde_json::to_string(pol)?)
    }

    pub fn list_notifications(&self) -> Vec<NotificationRecord> {
        self.store
            .get_meta("notify_inbox_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_notifications(&self, list: &[NotificationRecord]) -> Result<()> {
        let trimmed = if list.len() > 60 { &list[..60] } else { list };
        self.store
            .set_meta("notify_inbox_json", &serde_json::to_string(trimmed)?)
    }

    pub fn unread_notification_count(&self) -> usize {
        self.list_notifications().iter().filter(|n| !n.read).count()
    }

    pub fn mark_all_notifications_read(&self) -> Result<()> {
        let mut list = self.list_notifications();
        for item in &mut list {
            item.read = true;
        }
        self.save_notifications(&list)
    }

    pub fn clear_notifications(&self) -> Result<()> {
        self.save_notifications(&[])
    }

    pub fn toggle_notify_channel_enabled(&self, id: &str) -> Result<bool> {
        for mut ch in self.store.list_notify_channels() {
            if ch.id == id {
                ch.enabled = !ch.enabled;
                self.store.save_notify_channel(&ch)?;
                return Ok(ch.enabled);
            }
        }
        Ok(false)
    }

    /// Central Notification Hub: enforces `NotifyPolicy` & Quiet Hours, stores into In-App Inbox,
    /// triggers native OS desktop popup, and fans out asynchronously to all enabled external channels!
    pub fn dispatch_notification(
        &self,
        kind: NotifyEventKind,
        title: &str,
        body: &str,
    ) -> NotificationRecord {
        let pol = self.notify_policy();
        let hour = chrono::Local::now().hour() as u8;
        let (should_interrupt, reason) = pol.should_interrupt(kind, hour);
        let suppressed_by_quiet = !should_interrupt && pol.is_in_quiet_hours(hour);

        let mut results = Vec::new();
        if !should_interrupt {
            results.push(format!("静默拦截：{}", reason));
        } else {
            if pol.desktop_popup_enabled {
                match send_desktop_popup(title, body) {
                    Ok(()) => results.push("桌面弹窗：已送达".into()),
                    Err(e) => results.push(format!("桌面弹窗失败：{}", e)),
                }
            }
            let enabled_chs: Vec<_> = self
                .store
                .list_notify_channels()
                .into_iter()
                .filter(|c| c.enabled)
                .collect();
            if enabled_chs.is_empty() {
                results.push("站内通知箱已记录（未配置外部推送渠道）".into());
            } else {
                results.push(format!("已排入 {} 个外部渠道异步推送", enabled_chs.len()));
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    let t = title.to_string();
                    let b = body.to_string();
                    handle.spawn(async move {
                        for ch in enabled_chs {
                            let _ = send_channel_message(&ch, &t, &b).await;
                        }
                    });
                }
            }
        }

        let rec = NotificationRecord {
            id: format!("ntf_{}", &Uuid::new_v4().simple().to_string()[..8]),
            kind,
            title: title.to_string(),
            body: body.chars().take(280).collect(),
            created_at: Utc::now().to_rfc3339(),
            read: false,
            suppressed_by_quiet,
            delivery_results: results,
        };
        if pol.in_app_feed_enabled {
            let mut list = self.list_notifications();
            list.insert(0, rec.clone());
            let _ = self.save_notifications(&list);
        }
        rec
    }

    pub fn is_desktop_takeover_active(&self) -> bool {
        self.desktop_control_active.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn is_desktop_takeover_paused(&self) -> bool {
        self.desktop_control_paused.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_desktop_takeover_paused(&self, paused: bool) {
        self.desktop_control_paused
            .store(paused, std::sync::atomic::Ordering::SeqCst);
        if paused {
            self.desktop_control_active
                .store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    pub async fn start_gateway(self: &Arc<Self>, bind_addr: Option<&str>) -> Result<String> {
        if let Some(addr) = self.gateway_addr() {
            return Ok(addr);
        }
        let target = bind_addr
            .map(String::from)
            .unwrap_or_else(|| format!("127.0.0.1:{}", DEFAULT_GATEWAY_PORT));
        let handle = start_local_gateway(Arc::clone(self), &target).await?;
        let addr_str = handle.addr.to_string();
        if let Ok(mut guard) = self.gateway_handle.lock() {
            *guard = Some(handle);
        }
        Ok(addr_str)
    }

    pub fn stop_gateway(&self) {
        if let Ok(mut guard) = self.gateway_handle.lock() {
            if let Some(mut h) = guard.take() {
                h.stop();
            }
        }
    }

    pub fn gateway_addr(&self) -> Option<String> {
        self.gateway_handle
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|h| h.addr.to_string()))
    }

    pub fn add_dead_end(&self, problem: &str, approach: &str, reason: &str) -> Result<DeadEndEntry> {
        let entry = DeadEndEntry {
            id: format!("de_{}", &Uuid::new_v4().to_string()[..8]),
            cwd: self.workspace_dir().to_string_lossy().to_string(),
            problem: problem.trim().to_string(),
            attempted_approach: approach.trim().to_string(),
            reason: reason.trim().to_string(),
            hit_count: 0,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store.save_dead_end(&entry)?;
        Ok(entry)
    }

    pub fn default_compute_spec(&self) -> ComputeSpec {
        self.store
            .get_meta("default_compute_spec")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn set_default_compute_spec(&self, spec: &ComputeSpec) -> Result<()> {
        self.store
            .set_meta("default_compute_spec", &serde_json::to_string(spec)?)
    }

    pub fn get_decoupled_telemetry(&self) -> DecoupledTelemetry {
        self.store.compute_decoupled_telemetry()
    }


    pub fn save_notify_channel(
        &self,
        name: String,
        channel_type: String,
        two_way: bool,
        config: HashMap<String, String>,
    ) -> Result<NotifyChannelConfig> {
        let ch = NotifyChannelConfig {
            id: format!("ch_{}", &Uuid::new_v4().to_string()[..8]),
            name,
            channel_type,
            enabled: true,
            two_way_enabled: two_way,
            config,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store.save_notify_channel(&ch)?;
        Ok(ch)
    }

    pub fn save_custom_workflow(
        &self,
        title: String,
        prompt: String,
        criteria: String,
        expected_files: Vec<String>,
        check_commands: Vec<String>,
        force_flagship: bool,
    ) -> Result<CustomWorkflow> {
        let wf = CustomWorkflow {
            id: format!("wf_{}", &Uuid::new_v4().to_string()[..8]),
            title,
            profession_id: self.profession_id(),
            prompt_skeleton: prompt,
            acceptance_criteria: criteria,
            expected_files,
            check_commands,
            force_flagship,
            use_count: 0,
            created_at: Utc::now().to_rfc3339(),
        };
        self.store.save_workflow(&wf)?;
        Ok(wf)
    }

    // ========================================================================
    // P0-1: Pure Rust Outbound MCP Client (Stdio + Streamable HTTP + 3-State Lazy)
    // ========================================================================

    pub fn list_external_mcp_servers(&self) -> Vec<ExternalMcpServer> {
        load_external_mcp_servers(&self.store)
    }

    pub fn upsert_external_mcp_server(&self, srv: ExternalMcpServer) -> Result<ExternalMcpServer> {
        mcp_upsert_server(&self.store, srv)
    }

    pub fn remove_external_mcp_server(&self, id: &str) -> Result<bool> {
        mcp_remove_server(&self.store, id)
    }

    pub fn set_external_mcp_mode(&self, id: &str, mode: PackMode) -> Result<bool> {
        mcp_set_mode(&self.store, id, mode)
    }

    pub fn import_external_mcp_json(&self, raw_json: &str) -> std::result::Result<Vec<ExternalMcpServer>, String> {
        mcp_import_json(&self.store, raw_json)
    }

    pub fn probe_external_mcp(&self, id: &str) -> std::result::Result<ExternalMcpServer, String> {
        mcp_probe_server(&self.store, id, Some(&self.secrets_vault))
    }

    pub fn call_external_mcp(
        &self,
        server_id: &str,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> std::result::Result<String, String> {
        mcp_call_tool(&self.store, server_id, tool_name, arguments, Some(&self.secrets_vault))
    }

    pub fn external_mcp_prompt_section(&self) -> String {
        let mounted = self
            .mounted_packs
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let mut out = build_external_mcp_prompt_section(&self.store, &mounted);
        let plg_sec = crate::plugin_marketplace::build_active_plugins_prompt_section(&self.store);
        if !plg_sec.is_empty() {
            out.push_str(&plg_sec);
        }
        out
    }

    // ========================================================================
    // P0-2: Zero-Migration Project-Native Rules Engine
    // ========================================================================

    pub fn evaluate_workspace_rules(&self, extra_files: &[String]) -> RulesEvalReport {
        let cwd = self.workspace_dir();
        let mut ctx_files: Vec<String> = extra_files.to_vec();
        let (_, _, diffs) = crate::git::get_workspace_diff(&cwd);
        for d in diffs {
            if !ctx_files.contains(&d.path) {
                ctx_files.push(d.path);
            }
        }
        evaluate_project_rules(&cwd, &ctx_files, DEFAULT_RULES_BUDGET_CHARS)
    }

    pub fn create_workspace_rule(
        &self,
        name: &str,
        description: &str,
        globs: &[String],
        body: &str,
    ) -> std::result::Result<String, String> {
        create_xyz_project_rule(&self.workspace_dir(), name, description, globs, body)
    }

    // ========================================================================
    // P0-3: Parallel Worktree Production Loop (Port Deconfliction & PR Draft)
    // ========================================================================

    pub fn current_worktree_port_allocation(&self) -> WorktreePortAllocation {
        let cwd = self.workspace_dir();
        let cwd_str = cwd.to_string_lossy().to_string();
        let is_primary = !cwd_str.contains(".focusdeck-worktrees");
        allocate_worktree_port_slot(&cwd_str, is_primary)
    }

    pub fn ensure_worktreeinclude(&self) -> std::result::Result<String, String> {
        ensure_default_worktreeinclude(&self.workspace_dir())
    }

    pub fn generate_workspace_pr_draft(&self) -> PrDraft {
        let cwd = self.workspace_dir();
        let tasks = self.store.list_tasks();
        generate_pr_draft(&cwd, &tasks)
    }

    // ========================================================================
    // P1-5: Custom Role Modes + Hard Permission Locks + Boomerang Pipelines
    // ========================================================================

    pub fn list_role_modes(&self) -> Vec<RoleModeDef> {
        list_all_role_modes(&self.store)
    }

    pub fn active_role_mode(&self) -> RoleModeDef {
        modes_active(&self.store)
    }

    pub fn set_active_role_mode(&self, mode_id: &str) -> std::result::Result<RoleModeDef, String> {
        modes_set_active(&self.store, mode_id)
    }

    pub fn save_custom_role_mode(&self, def: RoleModeDef) -> std::result::Result<RoleModeDef, String> {
        modes_save_custom(&self.store, def)
    }

    pub fn start_boomerang_pipeline(
        &self,
        preset_id: &str,
        goal: &str,
    ) -> std::result::Result<BoomerangPipeline, String> {
        create_boomerang_preset(&self.store, preset_id, goal)
    }

    pub fn active_boomerang_pipeline(&self) -> Option<BoomerangPipeline> {
        load_active_boomerang(&self.store)
    }

    pub fn advance_boomerang_pipeline(
        &self,
        handoff_summary: &str,
    ) -> std::result::Result<Option<BoomerangPipeline>, String> {
        advance_boomerang_step(&self.store, handoff_summary)
    }

    pub fn clear_boomerang_pipeline(&self) {
        clear_active_boomerang(&self.store);
    }

    // ========================================================================
    // P1-7: Multi-Model Arena Leaderboard & Winner Adoption
    // ========================================================================

    pub fn list_arena_races(&self) -> Vec<ArenaRace> {
        load_arena_races(&self.store)
    }

    pub fn inspect_arena_contender(&self, c: &crate::arena::ArenaContender) -> ArenaLiveMetrics {
        inspect_contender_metrics(&self.store, c)
    }

    pub fn arena_leaderboard(&self) -> Vec<ArenaModelStat> {
        load_arena_leaderboard(&self.store)
    }

    pub fn adopt_arena_winner(
        &self,
        race_id: &str,
        winner_slot: &str,
    ) -> std::result::Result<String, String> {
        arena_adopt_winner(&self.store, &self.workspace_dir(), race_id, winner_slot)
    }

    // ========================================================================
    // P2-8: Pure-Rust Zero-Dep RepoMap Indexer
    // ========================================================================

    pub fn build_workspace_repo_map(&self) -> RepoMapSummary {
        build_repo_map(&self.workspace_dir(), DEFAULT_REPOMAP_MAX_CHARS)
    }

    pub fn repo_map_attached(&self) -> bool {
        self.attach_repo_map.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_repo_map_attached(&self, enabled: bool) {
        self.attach_repo_map
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
    }

    /// v2.1: Immediately requests cancellation of an active streaming coordinator turn.
    pub fn cancel_coordinator_turn(&self) {
        self.coordinator_cancel
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Ok(mut hb) = self.live_heartbeat.lock() {
            *hb = "正在停止本轮生成...".into();
        }
    }

    /// v2.2 XyzCode Output: Configurable max autonomous steps per turn (default 25, up to 60).
    pub fn max_agent_steps(&self) -> usize {
        self.store.get_guardrails().max_agent_steps.clamp(8, 60)
    }

    pub fn set_max_agent_steps(&self, steps: usize) -> Result<()> {
        let mut g = self.store.get_guardrails();
        g.max_agent_steps = steps.clamp(8, 60);
        self.store.save_guardrails(&g)
    }

    /// v2.2 XyzCode Output: Finds the most recent user message text for 1-click Regenerate (`↻ 重答`).
    pub fn last_user_prompt(&self) -> Option<String> {
        self.store
            .list_messages(COORDINATOR_SESSION_ID, false, 40)
            .into_iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content)
    }

    /// v3.5: Finds the exact user prompt that preceded a specific assistant turn (so clicking `↻ 重答`
    /// on any historical assistant reply regenerates THAT turn instead of mistakenly re-running the latest turn).
    pub fn prompt_for_assistant_turn(&self, assistant_turn: u32) -> Option<String> {
        let msgs = self.store.list_messages(COORDINATOR_SESSION_ID, false, 160);
        msgs.iter()
            .rev()
            .find(|m| m.role == "user" && m.turn <= assistant_turn)
            .map(|m| m.content.clone())
            .or_else(|| self.last_user_prompt())
    }

    /// v3.5: Exports a clean, executive-ready briefing (Markdown or standalone styled HTML)
    /// filtering out raw tool JSON / reasoning noise, saved to `<workspace>/.xyzcode/reports/`.
    pub fn export_clean_executive_report(
        &self,
        up_to_msg_id: Option<&str>,
        as_html: bool,
    ) -> Result<PathBuf, String> {
        let all = self.store.list_messages(COORDINATOR_SESSION_ID, false, 120);
        let mut selected: Vec<&ChatMessage> = Vec::new();
        for m in &all {
            if m.id == "msg_welcome_0" {
                continue;
            }
            selected.push(m);
            if up_to_msg_id == Some(m.id.as_str()) {
                break;
            }
        }
        if selected.is_empty() {
            return Err("当前尚无可供导出的正式对话内容".into());
        }
        let prof = self.resolved_profession();
        let now_str = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let out_dir = self.workspace_dir().join(".xyzcode").join("reports");
        std::fs::create_dir_all(&out_dir).map_err(|e| format!("创建导出目录失败: {}", e))?;

        let last_assistant = selected
            .iter()
            .rev()
            .find(|m| m.role != "user")
            .map(|m| m.content.as_str())
            .unwrap_or("");
        let tool_verified_cnt: usize = selected.iter().map(|m| m.tool_calls.len()).sum();

        let mut md = String::new();
        md.push_str(&format!("# XyzCode 交付汇报稿 · {}\n\n", prof.name));
        md.push_str(&format!(
            "> 生成时间：{} ｜ 工作区：`{}` ｜ 核验工具步数：{}\n\n",
            now_str,
            self.workspace_dir().display(),
            tool_verified_cnt
        ));
        if !last_assistant.trim().is_empty() {
            let lead: String = last_assistant
                .lines()
                .filter(|l| !l.trim().is_empty())
                .take(4)
                .collect::<Vec<_>>()
                .join("\n");
            md.push_str("## 核心结论摘录\n\n");
            md.push_str(&lead);
            md.push_str("\n\n---\n\n");
        }
        md.push_str("## 完整交付记录\n\n");
        for m in &selected {
            if m.role == "user" {
                md.push_str(&format!("### 需求指令（Turn #{}）\n\n{}\n\n", m.turn, m.content.trim()));
            } else {
                let model = m.model_label.as_deref().unwrap_or("XyzCode");
                md.push_str(&format!("### 交付方案（{} · Turn #{}）\n\n{}\n\n", model, m.turn, m.content.trim()));
                if !m.tool_calls.is_empty() {
                    let ok_n = m.tool_calls.iter().filter(|t| t.status == "done").count();
                    md.push_str(&format!(
                        "_本轮已通过 {} / {} 项实机工具核验。_\n\n",
                        ok_n,
                        m.tool_calls.len()
                    ));
                }
            }
        }

        if !as_html {
            let path = out_dir.join(format!("xyzcode-report-{}.md", stamp));
            std::fs::write(&path, md).map_err(|e| format!("写入 Markdown 报告失败: {}", e))?;
            return Ok(path);
        }

        let esc = |s: &str| {
            s.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let mut sections = String::new();
        for m in &selected {
            let is_user = m.role == "user";
            let role_lbl = if is_user {
                format!("需求指令 · Turn #{}", m.turn)
            } else {
                format!("交付方案 · {} · Turn #{}", m.model_label.as_deref().unwrap_or("XyzCode"), m.turn)
            };
            let cls = if is_user { "card user" } else { "card assistant" };
            sections.push_str(&format!(
                "<section class=\"{}\"><div class=\"meta\">{}</div><pre class=\"body\">{}</pre></section>\n",
                cls,
                esc(&role_lbl),
                esc(m.content.trim())
            ));
        }
        let html = format!(
            "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>XyzCode 交付汇报稿 · {}</title>\
<style>body{{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif;background:#f8fafc;color:#0f172a;margin:0;padding:36px 20px;line-height:1.65}}\
.wrap{{max-width:860px;margin:0 auto}}.hdr{{border-bottom:1px solid #e2e8f0;padding-bottom:16px;margin-bottom:24px}}\
.hdr h1{{margin:0 0 6px;font-size:24px}}.hdr p{{margin:0;color:#64748b;font-size:13px}}\
.card{{background:#fff;border:1px solid #e2e8f0;border-radius:12px;padding:18px 20px;margin-bottom:14px}}\
.card.user{{background:#f1f5f9}}.meta{{font-size:12px;font-weight:600;color:#0d9488;margin-bottom:8px}}\
.body{{margin:0;white-space:pre-wrap;word-break:break-word;font-family:inherit;font-size:14px}}</style></head>\
<body><div class=\"wrap\"><header class=\"hdr\"><h1>XyzCode 交付汇报稿 · {}</h1>\
<p>生成时间：{} ｜ 工作区：{} ｜ 实机核验步数：{}</p></header>{}</div></body></html>",
            esc(&prof.name),
            esc(&prof.name),
            esc(&now_str),
            esc(&self.workspace_dir().display().to_string()),
            tool_verified_cnt,
            sections
        );
        let path = out_dir.join(format!("xyzcode-report-{}.html", stamp));
        std::fs::write(&path, html).map_err(|e| format!("写入 HTML 报告失败: {}", e))?;
        Ok(path)
    }

    // =========================================================================
    // XyzCode Cognitive Lens (9 Timeless Principles) & Personal Compound Handbook
    // =========================================================================

    pub fn active_cognitive_lenses(&self) -> crate::cognitive_lens::ActiveLensState {
        self.store
            .get_meta("xyz_active_lenses_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_cognitive_lenses(&self, state: &crate::cognitive_lens::ActiveLensState) -> Result<()> {
        let json = serde_json::to_string(state)?;
        self.store.set_meta("xyz_active_lenses_json", &json)
    }

    pub fn list_custom_lenses(&self) -> Vec<crate::cognitive_lens::CustomLens> {
        self.store
            .get_meta("xyz_custom_lenses_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn add_custom_lens(
        &self,
        name: impl Into<String>,
        motto: impl Into<String>,
        when_to_use: impl Into<String>,
        prompt_contract: impl Into<String>,
    ) -> Result<crate::cognitive_lens::CustomLens> {
        let mut list = self.list_custom_lenses();
        let name_s = name.into();
        let norm = name_s.trim().to_lowercase();
        if let Some(existing) = list.iter().find(|c| c.name.trim().to_lowercase() == norm) {
            return Ok(existing.clone());
        }
        let item = crate::cognitive_lens::new_custom_lens(name_s, motto, when_to_use, prompt_contract);
        list.push(item.clone());
        self.store
            .set_meta("xyz_custom_lenses_json", &serde_json::to_string(&list)?)?;
        Ok(item)
    }

    pub fn delete_custom_lens(&self, id: &str) -> Result<()> {
        let mut list = self.list_custom_lenses();
        list.retain(|c| c.id != id);
        self.store
            .set_meta("xyz_custom_lenses_json", &serde_json::to_string(&list)?)?;
        let mut st = self.active_cognitive_lenses();
        if st.base_lens.as_deref() == Some(id) {
            st.base_lens = None;
        }
        if st.turn_lens.as_deref() == Some(id) {
            st.turn_lens = None;
        }
        let _ = self.save_cognitive_lenses(&st);
        Ok(())
    }

    pub fn set_base_cognitive_lens(&self, lens_id: Option<&str>) -> Result<crate::cognitive_lens::ActiveLensState> {
        let mut st = self.active_cognitive_lenses();
        let custom = self.list_custom_lenses();
        st.base_lens = lens_id
            .and_then(|id| crate::cognitive_lens::resolve_any_lens(id, &custom))
            .map(|(lid, _, _, _)| lid);
        self.save_cognitive_lenses(&st)?;
        Ok(st)
    }

    pub fn set_turn_cognitive_lens(&self, lens_id: Option<&str>) -> Result<crate::cognitive_lens::ActiveLensState> {
        let mut st = self.active_cognitive_lenses();
        let custom = self.list_custom_lenses();
        st.turn_lens = lens_id
            .and_then(|id| crate::cognitive_lens::resolve_any_lens(id, &custom))
            .map(|(lid, _, _, _)| lid);
        self.save_cognitive_lenses(&st)?;
        Ok(st)
    }

    pub fn set_lens_auto_suggest(&self, enabled: bool) -> Result<crate::cognitive_lens::ActiveLensState> {
        let mut st = self.active_cognitive_lenses();
        st.auto_suggest = enabled;
        self.save_cognitive_lenses(&st)?;
        Ok(st)
    }

    pub fn list_compound_rules(&self) -> Vec<crate::cognitive_lens::CompoundRule> {
        self.store
            .get_meta("xyz_compound_rules_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_compound_rules(&self, rules: &[crate::cognitive_lens::CompoundRule]) -> Result<()> {
        let json = serde_json::to_string(rules)?;
        self.store.set_meta("xyz_compound_rules_json", &json)
    }

    pub fn add_compound_rule(
        &self,
        title: impl Into<String>,
        lens_id: impl Into<String>,
        content: impl Into<String>,
    ) -> Result<crate::cognitive_lens::CompoundRule> {
        let mut rules = self.list_compound_rules();
        let content_s = content.into();
        let norm_new = content_s.trim().to_lowercase();
        if !norm_new.is_empty() {
            if let Some(existing) = rules
                .iter_mut()
                .find(|r| r.content.trim().to_lowercase() == norm_new)
            {
                existing.enabled = true;
                existing.hit_count = existing.hit_count.saturating_add(1);
                let out = existing.clone();
                self.save_compound_rules(&rules)?;
                return Ok(out);
            }
        }
        let rule = crate::cognitive_lens::new_compound_rule(title, lens_id, content_s);
        rules.insert(0, rule.clone());
        self.save_compound_rules(&rules)?;
        self.record_companion_merit(
            CompanionAction::Celebrating,
            4,
            crate::companion::GeneAxis::Guard,
            Some("又沉淀了一条跨模型复利原则！"),
        );
        let _ = self.advance_pet_daily_quest(crate::pet_reactions::DailyQuestKind::CraftOrVerify);
        Ok(rule)
    }

    pub fn toggle_compound_rule(&self, id: &str) -> Result<bool> {
        let mut rules = self.list_compound_rules();
        let mut next = false;
        for r in &mut rules {
            if r.id == id {
                r.enabled = !r.enabled;
                next = r.enabled;
                break;
            }
        }
        self.save_compound_rules(&rules)?;
        Ok(next)
    }

    pub fn delete_compound_rule(&self, id: &str) -> Result<()> {
        let mut rules = self.list_compound_rules();
        rules.retain(|r| r.id != id);
        self.save_compound_rules(&rules)
    }

    pub fn sync_compound_handbook_to_workspace(&self) -> Result<PathBuf> {
        let rules = self.list_compound_rules();
        let md = crate::cognitive_lens::render_compound_handbook_markdown(&rules);
        let dir = self.workspace_dir().join(".xyzcode").join("rules");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("compound-handbook.md");
        std::fs::write(&out, md)?;
        Ok(out)
    }

    pub fn cognitive_lens_prompt_section(&self) -> String {
        let st = self.active_cognitive_lenses();
        let custom = self.list_custom_lenses();
        let rules = self.list_compound_rules();
        crate::cognitive_lens::format_cognitive_prompt_section_with_custom(&st, &custom, &rules)
    }

    /// Pareto 80/20 Guardrail Synergy: enables high-stakes + existing-test hard locks while setting Pareto base lens.
    pub fn apply_pareto_guardrail_preset(&self) -> Result<()> {
        let mut g = self.store.get_guardrails();
        g.enforce_high_stakes = true;
        g.protect_existing_tests = true;
        self.store.save_guardrails(&g)?;
        let _ = self.set_base_cognitive_lens(Some("pareto"))?;
        Ok(())
    }

    /// 0-Token Rule Ablation Lab: audits workspace rules, ledger rules & compound handbook rules.
    pub fn run_rule_ablation_audit(&self) -> crate::cognitive_lens::RuleAblationReport {
        let ws = self.workspace_dir();
        let rules_rep = self.evaluate_workspace_rules(&[]);
        let proj_inputs: Vec<(String, String, usize)> = rules_rep
            .discovered
            .iter()
            .map(|r| {
                let raw = std::fs::read_to_string(ws.join(&r.rel_path)).unwrap_or_default();
                let preview: String = raw.chars().take(600).collect();
                (r.rel_path.clone(), preview, r.char_count)
            })
            .collect();

        let now = Utc::now();
        let ledger_inputs: Vec<(String, String, u32, i64)> = self
            .store
            .list_ledger(true)
            .into_iter()
            .map(|e| {
                let age = chrono::DateTime::parse_from_rfc3339(&e.created_at)
                    .ok()
                    .map(|dt| (now - dt.with_timezone(&Utc)).num_days().max(0))
                    .unwrap_or(0);
                (e.id, e.content, e.hit_count, age)
            })
            .collect();

        let cmp_rules = self.list_compound_rules();
        crate::cognitive_lens::evaluate_rule_ablation(&proj_inputs, &ledger_inputs, &cmp_rules)
    }

    /// Upgrades a prose rule to a deterministic XyzCode hard guardrail + `.xyzcode/hooks/guard-*.ps1` script.
    pub fn upgrade_rule_to_hard_hook(&self, label: &str, rule_text: &str) -> Result<PathBuf> {
        let mut g = self.store.get_guardrails();
        g.enforce_high_stakes = true;
        g.protect_existing_tests = true;
        self.store.save_guardrails(&g)?;

        let (fname, body) = crate::cognitive_lens::generate_hard_hook_script(label, rule_text);
        let dir = self.workspace_dir().join(".xyzcode").join("hooks");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join(fname);
        std::fs::write(&out, body)?;
        Ok(out)
    }

    pub fn suggest_cognitive_lenses(
        &self,
        draft: &str,
        changed_files: usize,
        changed_lines: usize,
    ) -> crate::cognitive_lens::LensGuidance {
        let st = self.active_cognitive_lenses();
        if !st.auto_suggest {
            return crate::cognitive_lens::LensGuidance::default();
        }
        let recent_user: Vec<String> = self
            .store
            .list_messages(COORDINATOR_SESSION_ID, true, 16)
            .into_iter()
            .filter(|m| m.role == "user")
            .map(|m| m.content)
            .collect();
        crate::cognitive_lens::analyze_lens_guidance(draft, changed_files, changed_lines, &recent_user)
    }

    // =========================================================================
    // XyzCode Human-Rhythm Wellness & Rest Care Guardian
    // =========================================================================

    pub fn wellness_policy(&self) -> crate::wellness::WellnessPolicy {
        self.store
            .get_meta("xyz_wellness_policy_json")
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_wellness_policy(&self, policy: &crate::wellness::WellnessPolicy) -> Result<()> {
        let json = serde_json::to_string(policy)?;
        self.store.set_meta("xyz_wellness_policy_json", &json)
    }

    fn persist_wellness_snapshot(&self, snap: &crate::wellness::WellnessRuntimeSnapshot) {
        if let Ok(json) = serde_json::to_string(snap) {
            let _ = self.store.set_meta("xyz_wellness_runtime_json", &json);
        }
    }

    pub fn wellness_summary(&self) -> crate::wellness::WellnessSummary {
        let now = chrono::Local::now();
        if let Ok(tr) = self.wellness_tracker.lock() {
            tr.summary(now)
        } else {
            crate::wellness::WellnessTracker::new(now).summary(now)
        }
    }

    pub fn tick_wellness(&self) -> crate::wellness::WellnessSummary {
        let pol = self.wellness_policy();
        let now = chrono::Local::now();
        let mut newly_triggered = None;
        let mut snap_to_save = None;
        let summary = if let Ok(mut tr) = self.wellness_tracker.lock() {
            let had_before = tr.active_prompt.is_some();
            let p = tr.tick(now, &pol);
            if !had_before && p.is_some() {
                newly_triggered = p;
            }
            if tr.should_persist(now) {
                tr.last_persisted_at = now;
                snap_to_save = Some(tr.to_snapshot(now));
            }
            tr.summary(now)
        } else {
            crate::wellness::WellnessTracker::new(now).summary(now)
        };
        if let Some(snap) = snap_to_save {
            self.persist_wellness_snapshot(&snap);
        }
        if let Some(prompt) = newly_triggered {
            if pol.link_pet_mood {
                if let Ok(mut rt) = self.companion_rt.lock() {
                    let cozy = if prompt.is_late_night {
                        "夜深啦，记得早点休息，明天我继续陪你！".to_string()
                    } else {
                        "坐久啦，起来伸个懒腰、喝口水吧~".to_string()
                    };
                    rt.trigger_action(CompanionAction::Celebrating, Some(cozy), 0, false, 14);
                }
            }
        }
        summary
    }

    pub fn take_wellness_break(&self) -> String {
        let pol = self.wellness_policy();
        let now = chrono::Local::now();
        let mut snap_to_save = None;
        let breaks_n = if let Ok(mut tr) = self.wellness_tracker.lock() {
            tr.record_break(now);
            tr.last_persisted_at = now;
            snap_to_save = Some(tr.to_snapshot(now));
            tr.breaks_taken_today
        } else {
            1
        };
        if let Some(snap) = snap_to_save {
            self.persist_wellness_snapshot(&snap);
        }
        if pol.link_pet_mood {
            self.record_companion_merit(
                CompanionAction::Celebrating,
                5,
                crate::companion::GeneAxis::Guard,
                Some("和你一起伸了个大懒腰，精力满格！"),
            );
        }
        format!("太棒了！已重置连续专注计时（今日第 {} 次起身放松），去活动几分钟再回来吧。", breaks_n)
    }

    pub fn snooze_wellness(&self, mins: i64) {
        let now = chrono::Local::now();
        let mut snap_to_save = None;
        if let Ok(mut tr) = self.wellness_tracker.lock() {
            tr.snooze(now, mins);
            tr.last_persisted_at = now;
            snap_to_save = Some(tr.to_snapshot(now));
        }
        if let Some(snap) = snap_to_save {
            self.persist_wellness_snapshot(&snap);
        }
    }

    pub fn mute_wellness_today(&self) {
        let now = chrono::Local::now();
        let mut snap_to_save = None;
        if let Ok(mut tr) = self.wellness_tracker.lock() {
            tr.mute_today(now);
            tr.last_persisted_at = now;
            snap_to_save = Some(tr.to_snapshot(now));
        }
        if let Some(snap) = snap_to_save {
            self.persist_wellness_snapshot(&snap);
        }
    }

    pub fn preview_wellness_care(&self, late_night: bool) -> crate::wellness::WellnessCarePrompt {
        let now = chrono::Local::now();
        if let Ok(mut tr) = self.wellness_tracker.lock() {
            tr.trigger_preview(now, late_night)
        } else {
            crate::wellness::WellnessTracker::new(now).trigger_preview(now, late_night)
        }
    }

    /// Computes live streaming TPS (while generating) or exact last-turn TPS + context waterline
    /// for the bottom composer model switcher & TPS telemetry bar.
    pub fn model_speed_snapshot(&self) -> crate::types::ModelSpeedSnapshot {
        let wl = self.context_waterline();
        let context_pct = (wl.ratio * 100.0).round().clamp(0.0, 100.0) as u32;

        if self.coordinator_busy.load(std::sync::atomic::Ordering::SeqCst) {
            let started = self.live_turn_started.lock().ok().and_then(|g| *g);
            if let Some(t0) = started {
                let secs = t0.elapsed().as_secs_f64();
                let body_chars = self.streaming_preview.lock().map(|s| s.chars().count()).unwrap_or(0);
                let think_chars = self.streaming_reasoning.lock().map(|s| s.chars().count()).unwrap_or(0);
                let est_tok = ((body_chars + think_chars) as f64 / 2.2).round() as u64;
                let tps = if secs >= 0.15 && est_tok > 0 { est_tok as f64 / secs } else { 0.0 };
                return crate::types::ModelSpeedSnapshot {
                    tps,
                    is_live: true,
                    cache_hit_pct: 0,
                    context_tokens: wl.estimated_tokens,
                    context_window: wl.effective_window,
                    context_pct,
                    active_messages: wl.active_messages,
                    last_duration_ms: (secs * 1000.0) as u64,
                    last_completion_tokens: est_tok,
                };
            }
        }

        let last_tm = self
            .store
            .list_messages(COORDINATOR_SESSION_ID, true, 12)
            .into_iter()
            .rev()
            .find_map(|m| if m.role == "assistant" { m.turn_metrics } else { None });
        if let Some(tm) = last_tm {
            crate::types::ModelSpeedSnapshot {
                tps: tm.tokens_per_sec(),
                is_live: false,
                cache_hit_pct: tm.cache_hit_pct(),
                context_tokens: wl.estimated_tokens,
                context_window: wl.effective_window,
                context_pct,
                active_messages: wl.active_messages,
                last_duration_ms: tm.duration_ms,
                last_completion_tokens: tm.completion_tokens,
            }
        } else {
            crate::types::ModelSpeedSnapshot {
                context_tokens: wl.estimated_tokens,
                context_window: wl.effective_window,
                context_pct,
                active_messages: wl.active_messages,
                ..Default::default()
            }
        }
    }

    // ========================================================================
    // Pro Vocabulary & Reference Co-Pilot («行家积木与参考辞典»)
    // ========================================================================

    pub fn active_domain_vocab(&self) -> crate::domain_vocab::DomainVocabKit {
        let prof = self.resolved_profession();
        crate::domain_vocab::resolve_domain_vocab(&prof.id, prof.domain)
    }

    pub fn detect_input_vernacular_upgrade(
        &self,
        draft: &str,
    ) -> Option<crate::domain_vocab::VernacularUpgradeSuggestion> {
        let prof = self.resolved_profession();
        crate::domain_vocab::detect_vernacular_upgrade(draft, &prof.id, prof.domain)
    }

    pub fn save_vocab_combo_to_bank(
        &self,
        kit_label: &str,
        spec_text: &str,
    ) -> Result<crate::context_bank::BankEntry> {
        let existing = self.list_bank_entries();
        let base_sc = format!("pro-{}", self.profession_id());
        let mut sc = base_sc.clone();
        let mut idx = 2usize;
        while existing.iter().any(|e| e.shortcut == sc) {
            sc = format!("{}-{}", base_sc, idx);
            idx += 1;
        }
        let title = format!("{}行家组合", kit_label);
        self.save_bank_entry(
            None,
            &sc,
            &title,
            crate::context_bank::BankCategory::SessionPattern,
            spec_text.trim(),
            false,
            vec!["pro-vocab".into(), self.profession_id()],
            false,
            0,
        )
    }

    // =========================================================================
    // Universal Cross-Industry Anchor Bible, 0-Token Linter & Deliverable Export
    // =========================================================================

    pub fn active_anchor_bible_meta(&self) -> crate::domain_deliverable::AnchorBibleMeta {
        let prof = self.resolved_profession();
        crate::domain_deliverable::anchor_bible_meta(&prof.id, prof.domain)
    }

    pub fn get_anchor_bible(&self) -> String {
        let key = format!("anchor_bible_{}", self.profession_id());
        self.store.get_meta(&key).unwrap_or_default()
    }

    pub fn set_anchor_bible(&self, text: &str) -> Result<()> {
        let key = format!("anchor_bible_{}", self.profession_id());
        self.store.set_meta(&key, text.trim())
    }

    pub fn lint_active_domain_output(&self, text: &str) -> Vec<crate::domain_deliverable::DomainLintHit> {
        let prof = self.resolved_profession();
        crate::domain_deliverable::lint_domain_output(&prof.id, prof.domain, text)
    }

    pub fn export_deliverable_file(&self, filename: &str, content: &str) -> Result<std::path::PathBuf> {
        let safe_name: String = filename
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
            .collect();
        let dir = self.workspace_dir().join(".xyzcode").join("exports");
        std::fs::create_dir_all(&dir)?;
        let out = dir.join(if safe_name.is_empty() { "deliverable.txt".into() } else { safe_name });
        std::fs::write(&out, content)?;
        Ok(out)
    }

    // =========================================================================
    // T3-Inspired Pure-Rust Powerpack Orchestrator APIs
    // =========================================================================

    pub fn project_manifest(&self) -> Option<crate::project_config::ProjectManifest> {
        crate::project_config::load_project_manifest(&self.workspace_dir())
    }

    pub fn discover_multi_repos(&self) -> Vec<crate::project_config::DiscoveredRepo> {
        crate::project_config::discover_multi_repos(&self.workspace_dir())
    }

    pub fn create_and_switch_scratch(&self, label: Option<&str>) -> Result<std::path::PathBuf, String> {
        let dir = crate::project_config::create_scratch_workspace(&self.state_dir, label)?;
        self.set_workspace_dir(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }

    pub fn is_in_scratch_workspace(&self) -> bool {
        crate::project_config::is_scratch_workspace(&self.state_dir, &self.workspace_dir())
    }

    pub fn promote_scratch_workspace(&self) -> Result<String, String> {
        crate::project_config::promote_scratch_to_git_project(&self.workspace_dir())
    }

    pub fn audit_git_push_hooks(&self) -> Vec<crate::project_config::GitHookRisk> {
        crate::project_config::audit_git_push_hooks(&self.workspace_dir())
    }

    pub fn auto_pull_before_worktree_enabled(&self) -> bool {
        self.store
            .get_meta(crate::t3_powerpack::META_AUTO_PULL_WORKTREE)
            .map(|v| v == "1")
            .unwrap_or(false)
    }

    pub fn set_auto_pull_before_worktree(&self, on: bool) -> Result<()> {
        self.store.set_meta(
            crate::t3_powerpack::META_AUTO_PULL_WORKTREE,
            if on { "1" } else { "0" },
        )
    }

    pub fn cleanup_stale_worktrees(&self, max_age_days: u64) -> crate::project_config::WorktreeCleanupReport {
        crate::project_config::cleanup_stale_worktrees(&self.workspace_dir(), max_age_days, true, true)
    }

    pub fn discover_all_local_skills(&self) -> Vec<crate::t3_powerpack::DiscoveredLocalSkill> {
        crate::t3_powerpack::discover_all_local_skills(&self.workspace_dir())
    }

    pub fn custom_cli_agents(&self) -> Vec<crate::t3_powerpack::CustomCliAgentSpec> {
        self.store
            .get_meta(crate::t3_powerpack::META_CUSTOM_CLI_AGENTS)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_custom_cli_agent(&self, spec: crate::t3_powerpack::CustomCliAgentSpec) -> Result<()> {
        let mut list = self.custom_cli_agents();
        list.retain(|x| x.id != spec.id);
        list.push(spec);
        self.store.set_meta(
            crate::t3_powerpack::META_CUSTOM_CLI_AGENTS,
            &serde_json::to_string(&list)?,
        )
    }

    pub fn remove_custom_cli_agent(&self, id: &str) -> Result<()> {
        let mut list = self.custom_cli_agents();
        list.retain(|x| x.id != id);
        self.store.set_meta(
            crate::t3_powerpack::META_CUSTOM_CLI_AGENTS,
            &serde_json::to_string(&list)?,
        )
    }

    pub fn fast_aux_engine(&self) -> crate::t3_powerpack::FastAuxEngineConfig {
        self.store
            .get_meta(crate::t3_powerpack::META_FAST_AUX_ENGINE)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_fast_aux_engine(&self, cfg: &crate::t3_powerpack::FastAuxEngineConfig) -> Result<()> {
        self.store.set_meta(
            crate::t3_powerpack::META_FAST_AUX_ENGINE,
            &serde_json::to_string(cfg)?,
        )
    }

    pub fn scheduled_pet_tasks(&self) -> Vec<crate::t3_powerpack::ScheduledPetTask> {
        self.store
            .get_meta(crate::t3_powerpack::META_SCHEDULED_PET_TASKS)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_scheduled_pet_task(&self, task: crate::t3_powerpack::ScheduledPetTask) -> Result<()> {
        let mut list = self.scheduled_pet_tasks();
        list.retain(|x| x.id != task.id);
        list.insert(0, task);
        list.truncate(20);
        self.store.set_meta(
            crate::t3_powerpack::META_SCHEDULED_PET_TASKS,
            &serde_json::to_string(&list)?,
        )
    }

    pub fn remove_scheduled_pet_task(&self, id: &str) -> Result<()> {
        let mut list = self.scheduled_pet_tasks();
        list.retain(|x| x.id != id);
        self.store.set_meta(
            crate::t3_powerpack::META_SCHEDULED_PET_TASKS,
            &serde_json::to_string(&list)?,
        )
    }

    /// Evaluates due scheduled pet tasks (including Catch-Up runs missed while computer slept!).
    pub fn poll_due_scheduled_pet_tasks(&self) -> Vec<String> {
        let now = Utc::now();
        let mut list = self.scheduled_pet_tasks();
        let mut reports = Vec::new();
        let mut dirty = false;
        for t in &mut list {
            if !t.is_due(now) {
                continue;
            }
            dirty = true;
            t.advance_after_run(now);
            let msg = match t.action {
                crate::t3_powerpack::ScheduledTaskAction::PetProgressBrief => {
                    let brief = self.pet_session_relay_brief();
                    let line = if brief.relay_summary_line.is_empty() {
                        "工作区干净，暂无待办积压".into()
                    } else {
                        brief.relay_summary_line
                    };
                    self.dispatch_notification(
                        crate::notify::NotifyEventKind::TaskDone,
                        &format!("🐾 定时进度简报 · {}", t.title),
                        &line,
                    );
                    format!("🐾 已执行定时简报「{}」", t.title)
                }
                crate::t3_powerpack::ScheduledTaskAction::GithubRadarBrief => {
                    let act = self.github_actionable_count();
                    let line = format!("GitHub 7 维雷达当前有 {} 条待处理 PR/Issue", act);
                    self.dispatch_notification(
                        crate::notify::NotifyEventKind::GitHubDigest,
                        &format!("🐾 GitHub 定时巡检 · {}", t.title),
                        &line,
                    );
                    format!("🐾 已执行 GitHub 巡检「{}」({})", t.title, line)
                }
                crate::t3_powerpack::ScheduledTaskAction::PromptTurn => {
                    let p = if t.prompt.trim().is_empty() {
                        "梳理项目进展并检查潜在隐患".into()
                    } else {
                        t.prompt.clone()
                    };
                    let _ = self.enqueue_speculative_move(
                        "coordinator",
                        crate::oracle::MoveCondition::OnSuccess,
                        &p,
                    );
                    format!("🐾 定时指令「{}」已加入执行队列", t.title)
                }
            };
            reports.push(msg);
        }
        if dirty {
            if let Ok(json) = serde_json::to_string(&list) {
                let _ = self
                    .store
                    .set_meta(crate::t3_powerpack::META_SCHEDULED_PET_TASKS, &json);
            }
        }
        reports
    }

    /// Locks detected plaintext secrets from a draft into `secrets.vault` (if unlocked) or strips them cleanly.
    pub fn vault_and_redact_draft(&self, draft: &str) -> Result<(String, usize, bool), String> {
        let found = crate::t3_powerpack::detect_pasted_secrets(draft);
        if found.is_empty() {
            return Ok((draft.to_string(), 0, false));
        }
        let mut stored_in_vault = false;
        if let Ok(mut v) = self.secrets_vault.lock() {
            if v.is_unlocked() {
                for s in &found {
                    let _ = v.set_secret(&s.suggested_name, &s.raw_value, "粘贴防泄密自动存入");
                }
                stored_in_vault = true;
            }
        }
        let redacted = crate::t3_powerpack::replace_secrets_with_vault_refs(draft, &found);
        Ok((redacted, found.len(), stored_in_vault))
    }

    /// Zero-token `/wrapped` coding & ROI summary report straight from SQLite!
    pub fn build_wrapped_report(&self) -> String {
        let roi = self.compute_roi();
        let brief = self.pet_session_relay_brief();
        let comp = self.companion_state();
        let top: Vec<String> = brief
            .frequent_phrases
            .iter()
            .filter(|p| !p.is_default_hint)
            .take(4)
            .map(|p| format!("「{}」×{}", p.text, p.count))
            .collect();
        crate::t3_powerpack::build_wrapped_digest_markdown(
            brief.total_messages_remembered,
            roi.accepted_tasks as usize,
            roi.first_pass_rate_pct,
            roi.aci_chars_saved as usize,
            roi.dead_end_prune_hits as usize,
            &comp.nickname,
            comp.xp,
            brief.taste_rules_count,
            &top,
        )
    }
}
