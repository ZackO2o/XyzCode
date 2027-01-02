//! XyzCodeApp state container, persisted UI preferences, workspace refresh & local `/` command router.

use crate::i18n::UiLanguage;
use crate::theme::{
    apply_studio_theme, install_studio_fonts, load_brand_logo_textures, Palette, ThemePreset,
};
use eframe::egui;
use focusdeck_core::companion::{EvolutionStage, GeneAxis};
use focusdeck_core::context_bank::BankCategory;
use focusdeck_core::oracle::MoveCondition;
use focusdeck_core::pet_dex::PetFamily;
use focusdeck_core::git::{
    get_workspace_diff, list_git_worktrees, list_workspace_entries, FileDiff, LiveWorktree,
    WorkspaceEntry,
};
use focusdeck_core::notify::all_channel_specs;
use focusdeck_core::orchestrator::FocusOrchestrator;
use focusdeck_core::professions::{ProfessionDomain, WorkspaceCanvasKind};
use focusdeck_core::project_rules::RulesEvalReport;
use focusdeck_core::repo_map::RepoMapSummary;
use focusdeck_core::tools::ImageAttachment;
use focusdeck_core::types::{
    provider_presets, ChatMessage, ComputeProfile, DecoupledTelemetry, InteractionMode,
    ModelSpeedSnapshot, NotifyChannelConfig, OutboxItem, ProviderConfig, RealRoiSummary, Task,
    VerbatimRecallHit, COORDINATOR_SESSION_ID,
};
use focusdeck_core::worktree_env::PrDraft;
use std::collections::{HashMap, HashSet};
use std::sync::{atomic::AtomicBool, Arc, Mutex};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MainTab {
    Chat,
    Cockpit,
    Workers,
    Goldmines,
    Workflows,
    Notify,
    Providers,
    Plugins,
    Bank,
    Gateway,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum InspectorTab {
    Changes,
    FilesAndCkpt,
    Terminal,
    Memory,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftPaneMode {
    Chat,
    Terminal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompanionHallTab {
    Partner,
    Metaverse,
    Dex240,
    StudioDecor,
    RecipesJogress,
    PastureSkills,
}

pub(crate) struct StartupProbeResult {
    pub(crate) diff_cache: (bool, String, Vec<FileDiff>),
    pub(crate) file_entries: Vec<WorkspaceEntry>,
    pub(crate) worktrees: Vec<LiveWorktree>,
    pub(crate) flat_files: Vec<String>,
    pub(crate) rules_report: RulesEvalReport,
    pub(crate) ready_sources: Vec<(String, String)>,
    pub(crate) discovered_repos: Vec<focusdeck_core::project_config::DiscoveredRepo>,
    pub(crate) local_skills: Vec<focusdeck_core::t3_powerpack::DiscoveredLocalSkill>,
}

/// Lock-free revision-keyed frame cache: eliminates redundant per-frame SQLite queries during idle / mouse / typing!
pub(crate) struct UiFrameCache {
    pub(crate) store_rev: u64,
    pub(crate) refreshed_at: std::time::Instant,
    pub(crate) tasks: Vec<Task>,
    pub(crate) unread_l2: Vec<OutboxItem>,
    pub(crate) providers: Vec<ProviderConfig>,
    pub(crate) channels: Vec<NotifyChannelConfig>,
    pub(crate) roi: RealRoiSummary,
    pub(crate) active_msgs: Vec<ChatMessage>,
    pub(crate) all_msgs: Vec<ChatMessage>,
    pub(crate) speed_snap: ModelSpeedSnapshot,
    pub(crate) comp_state: focusdeck_core::companion::CompanionState,
    pub(crate) unread_ntf: usize,
    pub(crate) gh_act: usize,
    pub(crate) bank_cnt: usize,
    pub(crate) plg_cnt: usize,
    pub(crate) has_habits: bool,
    pub(crate) tel: DecoupledTelemetry,
    pub(crate) wl_ratio: f64,
    pub(crate) pet_relay: focusdeck_core::pet_brain::PetSessionRelayBrief,
    pub(crate) pet_delegation: focusdeck_core::pet_brain::PetDelegationMode,
}

impl Default for UiFrameCache {
    fn default() -> Self {
        Self {
            store_rev: 0,
            refreshed_at: std::time::Instant::now() - std::time::Duration::from_secs(60),
            tasks: Vec::new(),
            unread_l2: Vec::new(),
            providers: Vec::new(),
            channels: Vec::new(),
            roi: RealRoiSummary::default(),
            active_msgs: Vec::new(),
            all_msgs: Vec::new(),
            speed_snap: ModelSpeedSnapshot {
                tps: 0.0,
                is_live: false,
                cache_hit_pct: 0,
                context_tokens: 0,
                context_window: 128_000,
                context_pct: 0,
                active_messages: 0,
                last_duration_ms: 0,
                last_completion_tokens: 0,
            },
            comp_state: focusdeck_core::companion::CompanionState::default(),
            unread_ntf: 0,
            gh_act: 0,
            bank_cnt: 0,
            plg_cnt: 0,
            has_habits: false,
            tel: DecoupledTelemetry::default(),
            wl_ratio: 0.0,
            pet_relay: focusdeck_core::pet_brain::PetSessionRelayBrief::default(),
            pet_delegation: focusdeck_core::pet_brain::PetDelegationMode::Advisor,
        }
    }
}

pub(crate) struct FocusDeckApp {
    pub(crate) rt: tokio::runtime::Runtime,
    pub(crate) orch: Arc<FocusOrchestrator>,
    pub(crate) logo_light_tex: Option<egui::TextureHandle>,
    pub(crate) logo_dark_tex: Option<egui::TextureHandle>,
    pub(crate) dark_mode: bool,
    pub(crate) ui_lang: UiLanguage,
    pub(crate) theme_preset: ThemePreset,
    pub(crate) show_first_run_setup: bool,
    pub(crate) show_appearance_popover: bool,
    pub(crate) guide_dismissed: bool,
    pub(crate) visited_cockpit_once: bool,
    pub(crate) pet_relay_dismissed: bool,
    pub(crate) pet_taste_input: String,
    pub(crate) show_pet_ledger: bool,
    // T3-Inspired Powerpack UI State (Secrets Paste Guard · 32KB Chip · Custom ACP CLI · Aux Engine · Scheduler · Multi-Repo)
    pub(crate) pending_large_pastes: Vec<focusdeck_core::t3_powerpack::LargePasteAttachment>,
    pub(crate) paste_secret_dismissed_len: usize,
    pub(crate) custom_cli_name: String,
    pub(crate) custom_cli_cmd: String,
    pub(crate) custom_cli_args: String,
    pub(crate) custom_cli_is_acp: bool,
    pub(crate) aux_engine_enabled: bool,
    pub(crate) aux_engine_url: String,
    pub(crate) aux_engine_model: String,
    pub(crate) aux_engine_key: String,
    pub(crate) sched_title: String,
    pub(crate) sched_interval_mins: u64,
    pub(crate) last_sched_poll: Option<std::time::Instant>,
    pub(crate) discovered_repos: Vec<focusdeck_core::project_config::DiscoveredRepo>,
    pub(crate) local_skills_cache: Vec<focusdeck_core::t3_powerpack::DiscoveredLocalSkill>,
    pub(crate) gw_bind_lan: bool,
    pub(crate) pr_hook_warn_open: bool,
    // Built-in Pure-Rust SHA-256 Auto-Updater state
    pub(crate) auto_check_updates: bool,
    pub(crate) update_check_busy: Arc<AtomicBool>,
    pub(crate) update_download_busy: Arc<AtomicBool>,
    pub(crate) update_available: Arc<Mutex<Option<focusdeck_core::updater::UpdateCheckResult>>>,
    pub(crate) update_downloaded: Arc<Mutex<Option<focusdeck_core::updater::DownloadedUpdate>>>,
    pub(crate) show_update_modal: bool,
    pub(crate) palette: Palette,
    pub(crate) tab: MainTab,
    pub(crate) left_pane_mode: LeftPaneMode,
    pub(crate) sidebar_open: bool,
    pub(crate) split_diff_open: bool,
    pub(crate) split_ratio: f32,
    pub(crate) inspector_open: bool,
    pub(crate) inspector_tab: InspectorTab,
    pub(crate) selected_diff_file: Option<String>,
    pub(crate) sidebar_search: String,
    pub(crate) worktrees: Vec<LiveWorktree>,
    pub(crate) flat_files: Vec<String>,
    pub(crate) collapsed_diff_files: HashSet<String>,
    pub(crate) diff_filter: String,
    pub(crate) show_cmd_palette: bool,
    pub(crate) cmd_palette_query: String,
    pub(crate) cmd_palette_idx: usize,
    pub(crate) cmd_palette_just_opened: bool,
    pub(crate) toast: Arc<Mutex<Option<String>>>,

    // Onboarding & Zero-Friction Auto-Detect
    pub(crate) show_byok_quick_form: bool,
    pub(crate) ob_preset_idx: usize,
    pub(crate) ob_api_key: String,
    pub(crate) pending_send_after_key: Option<String>,
    pub(crate) startup_ready_sources: Vec<(String, String)>,

    // Chat state
    pub(crate) chat_input: String,
    pub(crate) last_saved_draft: String,
    pub(crate) draft_dirty_since: Option<std::time::Instant>,
    pub(crate) show_archived_chat: bool,
    pub(crate) chat_scroll_pinned_bottom: bool,
    pub(crate) editing_user_msg_id: Option<String>,
    pub(crate) editing_user_msg_draft: String,
    pub(crate) expanded_thinking_msgs: HashSet<String>,
    pub(crate) expanded_tool_calls: HashSet<String>,
    pub(crate) selected_cli: String,
    pub(crate) pending_images: Vec<ImageAttachment>,
    // Ephemeral `/side` (`/btw`) Side-Chat drawer (zero main-thread pollution)
    pub(crate) show_side_drawer: bool,
    pub(crate) side_input: String,
    pub(crate) side_busy: Arc<AtomicBool>,
    pub(crate) side_qa: Arc<Mutex<Vec<(String, String)>>>,
    // Security Vault, Local API/MCP Gateway & Remote Pairing inputs
    pub(crate) vault_passphrase: String,
    pub(crate) vault_new_name: String,
    pub(crate) vault_new_value: String,
    pub(crate) gw_token_label: String,
    pub(crate) gw_last_created_token: Option<String>,
    // P0-1 Outbound MCP Client form state
    pub(crate) mcp_new_name: String,
    pub(crate) mcp_new_is_http: bool,
    pub(crate) mcp_new_endpoint: String,
    pub(crate) mcp_new_args: String,
    pub(crate) mcp_import_json: String,
    pub(crate) show_mcp_import: bool,
    // P0-2 Zero-Migration Project Rules cache & form
    pub(crate) rules_report: RulesEvalReport,
    pub(crate) rule_new_name: String,
    pub(crate) rule_new_globs: String,
    pub(crate) rule_new_body: String,
    // P0-3 PR Draft modal
    pub(crate) pr_draft_modal: Option<PrDraft>,
    // P1-5 Boomerang pipeline goal input
    pub(crate) boomerang_goal: String,
    // P1-6 XyzCode Block Terminal expanded set
    pub(crate) expanded_term_blocks: HashSet<String>,
    // P1-7 Multi-Model Arena dispatch state
    pub(crate) d_arena_mode: bool,
    pub(crate) d_arena_prov_a: String,
    pub(crate) d_arena_prov_b: String,
    // P2-8 Pure-Rust RepoMap preview & Floating Pet Micro-Command Popover
    pub(crate) repo_map_modal: Option<RepoMapSummary>,
    pub(crate) floating_pet_expanded: bool,
    pub(crate) floating_pet_quick_q: String,

    // Dispatch modal
    pub(crate) show_dispatch_modal: bool,
    pub(crate) d_title: String,
    pub(crate) d_prompt: String,
    pub(crate) d_criteria: String,
    pub(crate) d_files: String,
    pub(crate) d_checks: String,
    pub(crate) d_flagship: bool,
    pub(crate) d_compute_profile: ComputeProfile,
    pub(crate) d_remote_target: String,
    pub(crate) d_ssh_jump_host: String,

    // Digest & XyzCode Artifact Reader modals
    pub(crate) digest_modal: Option<String>,
    pub(crate) artifact_reader_modal: Option<(String, String, String)>, // (title, rel_path, markdown)
    // v3.0 Mind-Read Universal Workbench state
    pub(crate) show_intent_launchpad: bool,
    pub(crate) launchpad_domain: ProfessionDomain,
    pub(crate) custom_prof_input: String,
    pub(crate) right_canvas_mode: WorkspaceCanvasKind,
    pub(crate) redline_old_text: String,
    pub(crate) redline_new_text: String,
    pub(crate) dropped_doc_names: Vec<String>,
    pub(crate) pii_custom_terms_input: String,
    pub(crate) show_pii_popover: bool,
    pub(crate) artifact_inline_comments: Vec<(usize, String, String)>,
    pub(crate) artifact_comment_target: Option<(usize, String)>,
    pub(crate) artifact_comment_draft: String,

    // Diff / Files / Terminal / Memory
    pub(crate) diff_cache: (bool, String, Vec<FileDiff>),
    pub(crate) rel_dir: String,
    pub(crate) file_entries: Vec<WorkspaceEntry>,
    pub(crate) preview_file: Option<(String, String)>,
    pub(crate) annotate_target: Option<(String, usize, String)>,
    pub(crate) annotate_note: String,
    pub(crate) term_cmd: String,
    pub(crate) recall_query: String,
    pub(crate) recall_hits: Vec<VerbatimRecallHit>,

    // Outbox notes
    pub(crate) outbox_notes: HashMap<String, String>,

    // Provider form
    pub(crate) editing_prov_id: Option<String>,
    pub(crate) prov_preset_idx: usize,
    pub(crate) prov_name: String,
    pub(crate) prov_base_url: String,
    pub(crate) prov_api_key: String,
    pub(crate) prov_model: String,
    pub(crate) prov_fast_model: String,
    pub(crate) prov_is_default: bool,
    pub(crate) fetched_models: Arc<Mutex<Vec<String>>>,
    pub(crate) fetching_models: Arc<AtomicBool>,

    // XyzCode Git / Worktree workflow
    pub(crate) git_commit_msg: String,
    pub(crate) show_worktree_modal: bool,
    pub(crate) wt_branch_name: String,
    pub(crate) wt_setup_cmd: String,

    // Digital Egg Companion & 240-Species Dex modals
    pub(crate) show_companion_adopt: bool,
    pub(crate) show_companion_hall: bool,
    pub(crate) adopt_egg_family: PetFamily,
    pub(crate) adopt_egg_nickname: String,
    pub(crate) companion_hall_tab: CompanionHallTab,
    pub(crate) dex_search: String,
    pub(crate) dex_filter_stage: Option<EvolutionStage>,
    pub(crate) dex_filter_family: Option<PetFamily>,
    pub(crate) dex_selected_species: Option<u16>,
    pub(crate) ascend_next_family: PetFamily,
    pub(crate) jogress_code_input: String,
    pub(crate) duck_issue_input: String,
    pub(crate) duck_reply: Option<focusdeck_core::pet_ecosystem::RubberDuckReply>,
    pub(crate) roadmap_preview_stage: Option<EvolutionStage>,
    pub(crate) roadmap_branch_filter: Option<GeneAxis>,
    pub(crate) roadmap_fx_preview_until: f64,
    pub(crate) pet_catchphrase_input: String,
    pub(crate) pet_quiz_feedback: Option<(bool, String)>,
    // Digital Egg Metaverse live plaza state
    pub(crate) meta_pos_initialized: bool,
    pub(crate) meta_avatar_pos: (f32, f32),
    pub(crate) meta_avatar_target: (f32, f32),
    pub(crate) meta_passport_input: String,

    // Universal Plugin Marketplace state
    pub(crate) plugin_search: String,
    pub(crate) plugin_cat_filter: Option<focusdeck_core::plugin_marketplace::PluginCategory>,
    pub(crate) plugin_show_installed_only: bool,
    pub(crate) plugin_show_free_install: bool,
    pub(crate) plugin_custom_input: String,
    pub(crate) plugin_pending_risk: Option<(
        focusdeck_core::plugin_marketplace::PluginCatalogItem,
        focusdeck_core::plugin_marketplace::PluginSecurityAudit,
        String,
    )>,
    pub(crate) plugin_pending_queue: Vec<(
        focusdeck_core::plugin_marketplace::PluginCatalogItem,
        focusdeck_core::plugin_marketplace::PluginSecurityAudit,
        String,
    )>,

    // Context Bank view state
    pub(crate) bank_editing_id: Option<String>,
    pub(crate) bank_shortcut: String,
    pub(crate) bank_title: String,
    pub(crate) bank_content: String,
    pub(crate) bank_category: BankCategory,
    pub(crate) bank_scope_repo: bool,
    pub(crate) bank_pinned: bool,
    pub(crate) bank_search: String,
    pub(crate) bank_filter_cat: Option<BankCategory>,
    pub(crate) bank_distill_preview: Option<String>,
    pub(crate) bank_var_values: HashMap<String, String>,
    pub(crate) bank_selected_bundle: Vec<String>,
    pub(crate) bank_rev_open_id: Option<String>,
    // v3.1 Bank 3.0 Epistemic Brain & v3.4 Cognitive Lens UI state
    pub(crate) bank_show_epistemic: bool,
    pub(crate) bank_show_lenses: bool,
    pub(crate) lens_hint_dismissed_key: String,
    pub(crate) compound_title_input: String,
    pub(crate) compound_content_input: String,
    pub(crate) custom_lens_name: String,
    pub(crate) custom_lens_motto: String,
    pub(crate) custom_lens_contract: String,
    pub(crate) ep_retain_input: String,
    pub(crate) ep_retain_type_idx: usize,
    pub(crate) ep_directive_title: String,
    pub(crate) ep_directive_rule: String,
    pub(crate) ep_dry_run_preview: Option<focusdeck_core::living_pages::DryRunPreview>,
    pub(crate) ep_selected_page_slug: Option<String>,
    pub(crate) ep_merge_src_id: String,
    pub(crate) ep_mcp_snippet: Option<String>,
    // v3.2 Right-Pane Hybrid Precision Review state
    pub(crate) show_hybrid_review_pane: bool,
    pub(crate) latest_review_snap: Option<focusdeck_core::hybrid_review::ReviewSessionSnapshot>,
    // Progressive-disclosure toggles for calm minimalist main chat experience
    pub(crate) show_expert_strip: bool,
    pub(crate) show_composer_attach: bool,
    pub(crate) show_composer_lenses: bool,
    pub(crate) show_composer_vocab: bool,
    pub(crate) vocab_active_slot: focusdeck_core::domain_vocab::VocabSlot,
    pub(crate) vocab_selected_ids: Vec<String>,
    pub(crate) vocab_target_id: Option<String>,
    pub(crate) vocab_hover_id: Option<String>,
    pub(crate) vocab_undo_backup: Option<String>,
    pub(crate) vocab_hint_dismissed_key: String,
    pub(crate) anchor_bible_draft: String,
    pub(crate) anchor_bible_editing: bool,
    pub(crate) anchor_bible_prof_id: String,
    pub(crate) lens_popover_scenario: Option<String>,
    pub(crate) lens_popover_hover_id: Option<String>,
    pub(crate) lens_popover_quick_compound: bool,
    pub(crate) lens_popover_quick_input: String,
    pub(crate) lens_popover_ablation_line: Option<String>,

    // Task Oracle & Speculative Next-Move Queue input state
    pub(crate) oracle_target_id: String,
    pub(crate) oracle_move_cond: MoveCondition,
    pub(crate) oracle_move_prompt: String,
    pub(crate) oracle_draft_prompt: String,
    pub(crate) oracle_draft_files: String,

    // Background async UI I/O coordination & Cockpit 3s probe cache
    pub(crate) bg_refresh_needed: Arc<AtomicBool>,
    pub(crate) bg_workspace_reset_needed: Arc<AtomicBool>,
    pub(crate) bg_pr_draft_ready: Arc<Mutex<Option<PrDraft>>>,
    pub(crate) startup_bg_slot: Arc<Mutex<Option<StartupProbeResult>>>,
    pub(crate) frame_cache: UiFrameCache,
    pub(crate) cli_probing: Arc<AtomicBool>,
    pub(crate) pending_rollback_ckpt_id: Option<String>,
    pub(crate) cockpit_probe_busy: Arc<AtomicBool>,
    pub(crate) cockpit_cache_at: Option<std::time::Instant>,
    pub(crate) cockpit_arena_cache: Arc<Mutex<HashMap<String, focusdeck_core::arena::ArenaLiveMetrics>>>,
    pub(crate) cockpit_drift_cache: Arc<Mutex<HashMap<String, focusdeck_core::types::WorkspaceDriftReport>>>,
    pub(crate) cockpit_l2_diff_open: HashSet<String>,
    pub(crate) cockpit_l2_diff_cache: Arc<Mutex<HashMap<String, Vec<FileDiff>>>>,
    pub(crate) cockpit_l2_diff_loading: Arc<Mutex<HashSet<String>>>,
    pub(crate) cockpit_selected_l2_idx: usize,
    pub(crate) cockpit_focus_note_id: Option<String>,

    // Workflow form
    pub(crate) wf_domain_filter: Option<focusdeck_core::professions::ProfessionDomain>,
    pub(crate) wf_title: String,
    pub(crate) wf_prompt: String,
    pub(crate) wf_criteria: String,
    pub(crate) wf_checks: String,

    // Notify channel, inbox & v3.3 GitHub Smart Radar state
    pub(crate) ch_spec_idx: usize,
    pub(crate) ch_name: String,
    pub(crate) ch_fields: HashMap<String, String>,
    pub(crate) ch_two_way: bool,
    pub(crate) notify_only_unread: bool,
    pub(crate) notify_show_github: bool,
    pub(crate) gh_token_input: String,
    pub(crate) gh_repo_input: String,
    pub(crate) gh_user_input: String,
    pub(crate) gh_search: String,
    pub(crate) gh_bucket_filter: String,
    pub(crate) gh_sync_busy: bool,
    pub(crate) gh_sync_rx: Option<
        std::sync::mpsc::Receiver<Result<focusdeck_core::github_radar::GitHubRadarSnapshot, String>>,
    >,
    pub(crate) gh_last_auto_poll: Option<std::time::Instant>,

    // Optional native GPU snapshot hook (env FOCUSDECK_SNAPSHOT_OUT)
    pub(crate) snapshot_out: Option<String>,
    pub(crate) snapshot_frame: u32,
    pub(crate) snapshot_force_floating_overlay: bool,
}

impl FocusDeckApp {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_studio_fonts(&cc.egui_ctx);
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        let demo_agy = std::env::var("FOCUSDECK_SNAPSHOT_AGY_DEMO").ok().as_deref() == Some("1");
        let is_snapshot_mode = demo_agy || std::env::var("FOCUSDECK_SNAPSHOT_OUT").is_ok();
        let state_override = if is_snapshot_mode {
            // Snapshot & visual audit runs MUST always use an isolated sandbox DB so they NEVER pollute user state!
            let dir_name = if demo_agy {
                "xyzcode_agy_demo_snap"
            } else {
                "xyzcode_ui_snapshot_sandbox"
            };
            let p = std::env::temp_dir().join(dir_name);
            let _ = std::fs::remove_dir_all(&p);
            Some(p)
        } else {
            None
        };
        let orch = FocusOrchestrator::open(state_override, None).expect("open focusdeck store");

        // Language, 5-Theme Preset & First-Run Setup persistence (+ headless snapshot overrides)
        let saved_lang = orch
            .store
            .get_meta("ui_language")
            .map(|v| UiLanguage::from_code(&v))
            .unwrap_or_else(UiLanguage::detect_system_default);
        let ui_lang = match std::env::var("FOCUSDECK_SNAPSHOT_LANG").ok() {
            Some(v) if !v.trim().is_empty() => UiLanguage::from_code(&v),
            _ => saved_lang,
        };
        let saved_dark = orch
            .store
            .get_meta("ui_dark_mode")
            .map(|v| v == "1")
            .unwrap_or(false);
        let saved_preset = orch
            .store
            .get_meta("ui_theme_preset")
            .and_then(|v| ThemePreset::from_id(&v))
            .unwrap_or(if saved_dark {
                ThemePreset::GlacierNight
            } else {
                ThemePreset::PorcelainMint
            });
        let theme_preset = if let Ok(v) = std::env::var("FOCUSDECK_SNAPSHOT_THEME") {
            ThemePreset::from_id(&v).unwrap_or(saved_preset)
        } else {
            match std::env::var("FOCUSDECK_SNAPSHOT_LIGHT").ok().as_deref() {
                Some("1") => ThemePreset::PorcelainMint,
                Some("0") => ThemePreset::GlacierNight,
                _ => saved_preset,
            }
        };
        let dark_mode = theme_preset.is_dark();
        let onboarding_done = orch
            .store
            .get_meta("ui_onboarding_done")
            .map(|v| v == "1")
            .unwrap_or(false);
        let snap_onboarding =
            std::env::var("FOCUSDECK_SNAPSHOT_ONBOARDING").ok().as_deref() == Some("1");
        let show_first_run_setup = snap_onboarding || (!is_snapshot_mode && !onboarding_done);
        let guide_dismissed = orch
            .store
            .get_meta("ui_guide_dismissed")
            .map(|v| v == "1")
            .unwrap_or(false);
        let saved_split_ratio = orch
            .store
            .get_meta("ui_split_ratio")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|r| r.clamp(0.28, 0.76))
            .unwrap_or(0.51);
        let saved_sidebar = orch.store.get_meta("ui_sidebar_open").map(|v| v != "0").unwrap_or(true);
        let snap_review_env = std::env::var("FOCUSDECK_SNAPSHOT_REVIEW").ok().as_deref() == Some("1");
        let snap_redline_env = std::env::var("FOCUSDECK_SNAPSHOT_REDLINE").ok().as_deref() == Some("1");
        let snap_story_env = std::env::var("FOCUSDECK_SNAPSHOT_STORYBOARD").ok().as_deref() == Some("1");
        let snap_ai_video = std::env::var("FOCUSDECK_SNAPSHOT_AI_VIDEO").ok().as_deref() == Some("1");
        let snap_insp_env = std::env::var("FOCUSDECK_SNAPSHOT_INSP").ok().as_deref() == Some("1")
            || std::env::var("FOCUSDECK_SNAPSHOT_INSP").ok().as_deref() == Some("memory");
        let default_open_diff = demo_agy || snap_review_env || snap_redline_env || snap_story_env || snap_ai_video;
        let saved_diff = orch
            .store
            .get_meta("ui_split_diff_open")
            .map(|v| v != "0")
            .unwrap_or(default_open_diff);
        let saved_insp = orch
            .store
            .get_meta("ui_inspector_open")
            .map(|v| v != "0")
            .unwrap_or(snap_insp_env);

        let palette = theme_preset.palette();
        apply_studio_theme(&cc.egui_ctx, &palette);
        let (logo_light_tex, logo_dark_tex) = load_brand_logo_textures(&cc.egui_ctx);
        let snap_brain = std::env::var("FOCUSDECK_SNAPSHOT_TAB").ok().as_deref() == Some("brain");
        let snap_insp_mem = std::env::var("FOCUSDECK_SNAPSHOT_INSP").ok().as_deref() == Some("memory");
        if snap_brain || snap_insp_mem {
            let meta = orch.ensure_active_memory_bank();
            let _ = orch.epistemic_run_git_archeology(Some(&meta.bank_id));
            let _ = orch.add_bank_directive(
                Some(&meta.bank_id),
                "纯 Rust 零依赖红线",
                "绝不引入 Python / Docker / 外部数据库，全链路 SQLite WAL + FTS5 毫秒级闭环。",
                10,
            );
            let _ = orch.epistemic_retain(
                Some(&meta.bank_id),
                focusdeck_core::epistemic_memory::MemoryFactType::DeadEnd,
                "PowerShell 5.1 不支持 && 命令串联，需改用分号并检查 $LASTEXITCODE。",
                "demo_seed",
                vec!["scope:main".into()],
                None,
                Some(1),
                None,
            );
            let _ = orch.epistemic_recall(Some(&meta.bank_id), "PowerShell 踩坑 规则", None, 5, false);
        }
        let snap_github = std::env::var("FOCUSDECK_SNAPSHOT_GITHUB").ok().as_deref() == Some("1");
        let gh_saved_user = orch.github_radar_config().username;
        if snap_github {
            let _ = orch.load_github_radar_demo(true);
        }
        let initial_tab = if snap_github {
            MainTab::Notify
        } else {
            match std::env::var("FOCUSDECK_SNAPSHOT_TAB").ok().as_deref() {
                Some("cockpit") => MainTab::Cockpit,
                Some("workers") => MainTab::Workers,
                Some("goldmines") => MainTab::Goldmines,
                Some("workflows") => MainTab::Workflows,
                Some("notify") => MainTab::Notify,
                Some("brain") | Some("lenses") => MainTab::Bank,
                Some("providers") => MainTab::Providers,
                Some("plugins") => MainTab::Plugins,
                Some("bank") => MainTab::Bank,
                Some("gateway") => MainTab::Gateway,
                _ => MainTab::Chat,
            }
        };
        let show_side_drawer = std::env::var("FOCUSDECK_SNAPSHOT_SIDE").ok().as_deref() == Some("1");
        if std::env::var("FOCUSDECK_SNAPSHOT_BANNER").ok().as_deref() == Some("1") {
            orch.desktop_control_active.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        match std::env::var("FOCUSDECK_SNAPSHOT_WELLNESS").ok().as_deref() {
            Some("stretch") => {
                let _ = orch.preview_wellness_care(false);
            }
            Some("night") => {
                let _ = orch.preview_wellness_care(true);
            }
            _ => {}
        }
        let snap_vocab = std::env::var("FOCUSDECK_SNAPSHOT_VOCAB").ok().as_deref() == Some("1");
        let snap_vocab_upgrade = std::env::var("FOCUSDECK_SNAPSHOT_VOCAB_UPGRADE").ok().as_deref() == Some("1");
        let snap_cockpit_l2 = std::env::var("FOCUSDECK_SNAPSHOT_COCKPIT_L2").ok().as_deref() == Some("1");
        let snap_pet_brain = std::env::var("FOCUSDECK_SNAPSHOT_PET_BRAIN").ok().as_deref() == Some("1");
        if snap_pet_brain {
            use focusdeck_core::types::ChatMessage;
            let now = chrono::Utc::now().to_rfc3339();
            for (i, (r, txt)) in [
                ("user", "查缺补漏并优化代码"),
                ("assistant", "已完成全面体检与核心热路径收敛。"),
                ("user", "查缺补漏并优化代码"),
                ("user", "把宠物升级为 SQLite 记忆灵魂与全权代批管家"),
                ("assistant", "已完成 pet_brain.rs 与 3 档安全代批闭环，95/95 单测全绿。"),
            ]
            .iter()
            .enumerate()
            {
                let _ = orch.store.append_message(&ChatMessage {
                    id: format!("snap_pb_{}", i),
                    session_id: COORDINATOR_SESSION_ID.into(),
                    turn: (i + 1) as u32,
                    role: (*r).into(),
                    content: (*txt).into(),
                    mode: InteractionMode::Steward,
                    tool_calls: vec![],
                    dispatched_task_ids: vec![],
                    model_label: None,
                    reasoning_summary: None,
                    plan_steps: vec![],
                    artifacts: vec![],
                    turn_metrics: None,
                    compacted: true,
                    created_at: now.clone(),
                });
            }
            let _ = orch.add_pet_taste_rule("不要引入 Python 脚本，保持纯 Rust 零依赖", "人工打回学习");
            let _ = orch.set_pet_delegation_mode(focusdeck_core::pet_brain::PetDelegationMode::GreenAutoApprove);
        }
        if snap_vocab || snap_vocab_upgrade {
            let _ = orch.set_profession_id("frontend");
        }
        if snap_cockpit_l2 {
            use focusdeck_core::types::{ComputeSpec, OutboxItem, OutboxLevel, Task, TaskStatus, TokenLedger};
            let now = chrono::Utc::now().to_rfc3339();
            let t1 = Task {
                id: "task_demo_l2_1".into(),
                session_id: "sess_demo_l2_1".into(),
                title: "优化并发锁与补齐回归单测".into(),
                cwd: orch.workspace_dir().to_string_lossy().to_string(),
                prompt: "将 store.rs 全部锁调用收敛为自愈 helper 并补单测".into(),
                acceptance_criteria: "cargo test 全绿且 0 警告".into(),
                expected_files: vec!["crates/focusdeck-core/src/store.rs".into()],
                check_commands: vec!["cargo test --workspace".into()],
                status: TaskStatus::NeedsReview,
                rework_count: 0,
                escalated: false,
                defect_history: vec![],
                token_ledger: TokenLedger { weighted_tau: 14_200, ..Default::default() },
                token_cap_tau: 300_000,
                routed_model: "DeepSeek/deepseek-chat".into(),
                compute_spec: ComputeSpec::default(),
                worktree: None,
                last_summary: "4 阶段校验全部通过，等待主人拍板合入主干。".into(),
                last_diagnosis: None,
                live_heartbeat: None,
                created_at: now.clone(),
                updated_at: now.clone(),
            };
            let _ = orch.store.save_task(&t1);
            let _ = orch.store.save_outbox(&OutboxItem {
                id: "l2_demo_1".into(),
                task_id: Some(t1.id.clone()),
                level: OutboxLevel::L2,
                kind: "delivery".into(),
                title: "已通过验真：优化并发锁与补齐回归单测".into(),
                summary: "- **结论**：已完成 `store.rs` 81 处互斥锁收敛与 RAII 事务封装，无破坏性变更。\n- **检验证据**：`cargo test --workspace` **92/92 PASS**，**0 编译警告**。\n- **影响面**：仅改动 `store.rs` 与 `tests.rs`，未改既有公开签名，可安全拍板放行。".into(),
                diagnosis: None,
                status: "unread".into(),
                action_note: None,
                checkpoint_id: None,
                base_tree_sha: None,
                budget_fuse_tripped: false,
                high_stakes_blocked: false,
                created_at: now.clone(),
                updated_at: now.clone(),
            });
            let _ = orch.store.save_outbox(&OutboxItem {
                id: "l2_demo_2".into(),
                task_id: None,
                level: OutboxLevel::L2,
                kind: "l5_proposal".into(),
                title: "L5 护栏提案：禁止在 UI 主线程直接调用 git/shell".into(),
                summary: "- **触发根因**：近 3 轮巡检共拦截 6 处同步阻塞主线程的重 I/O。\n- **建议规则**：所有 Git/Shell/MCP 探针统一走 `spawn_bg_io` 后台线程并回传 Toast。".into(),
                diagnosis: None,
                status: "unread".into(),
                action_note: None,
                checkpoint_id: None,
                base_tree_sha: None,
                budget_fuse_tripped: false,
                high_stakes_blocked: false,
                created_at: now.clone(),
                updated_at: now,
            });
        }
        let snap_loading = std::env::var("FOCUSDECK_SNAPSHOT_LOADING").ok().as_deref() == Some("1");
        if snap_loading {
            use focusdeck_core::types::{ChatMessage, PlanStep, ToolCallRecord};
            let _ = orch.store.soft_compact(COORDINATOR_SESSION_ID, 0);
            let _ = orch.store.append_message(&ChatMessage {
                id: "msg_loading_demo_user".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 100,
                role: "user".into(),
                content: "帮我检查全仓库性能瓶颈并优化核心按钮与加载交互体验".into(),
                mode: InteractionMode::Steward,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: None,
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: chrono::Utc::now().to_rfc3339(),
            });
            orch.coordinator_busy.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Ok(mut b) = orch.live_heartbeat.lock() {
                *b = "正在并行分析模块依赖与渲染帧率…".into();
            }
            if let Ok(mut st) = orch.live_plan_steps.lock() {
                *st = vec![
                    PlanStep { title: "扫描核心渲染与状态热路径".into(), status: "done".into() },
                    PlanStep { title: "优化按钮微动效、骨架屏与 Toast 提示".into(), status: "in_progress".into() },
                    PlanStep { title: "运行全量测试与 GPU 实景验收".into(), status: "pending".into() },
                ];
            }
            if let Ok(mut t) = orch.live_tool_calls.lock() {
                *t = vec![
                    ToolCallRecord {
                        id: "tc_1".into(),
                        name: "read_file(widgets/mod.rs)".into(),
                        args_summary: "".into(),
                        result_summary: "ok".into(),
                        status: "done".into(),
                        duration_ms: 42,
                        raw_output_chars: 1200,
                        compressed_chars: 400,
                    },
                    ToolCallRecord {
                        id: "tc_2".into(),
                        name: "cargo test --workspace".into(),
                        args_summary: "".into(),
                        result_summary: "".into(),
                        status: "running".into(),
                        duration_ms: 0,
                        raw_output_chars: 0,
                        compressed_chars: 0,
                    },
                ];
            }
        }
        let snapshot_out = std::env::var("FOCUSDECK_SNAPSHOT_OUT").ok().filter(|s| !s.is_empty());
        let snapshot_force_floating_overlay =
            std::env::var("FOCUSDECK_SNAPSHOT_FLOAT").ok().as_deref() == Some("1");
        if std::env::var("FOCUSDECK_SNAPSHOT_AGY_DEMO").ok().as_deref() == Some("1") {
            use focusdeck_core::types::{ArtifactRef, ChatMessage, PlanStep, ToolCallRecord, TurnMetrics};
            let _ = orch.store.soft_compact(COORDINATOR_SESSION_ID, 0);
            let demo_user = ChatMessage {
                id: "msg_agy_demo_user".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 98,
                role: "user".into(),
                content: "请完成 XyzCode 结构化输出验收并核验核心模块".into(),
                mode: InteractionMode::Steward,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: None,
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            let _ = orch.store.append_message(&demo_user);
            let demo_msg = ChatMessage {
                id: "msg_agy_demo_1".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 99,
                role: "assistant".into(),
                content: concat!(
                    "> [!TIP] 实时思考、步骤清单、代码块一键复制、表格、文档产物与行号跳转已全部就绪。\n\n",
                    "| 模块 | 能力 | 状态 |\n",
                    "| :--- | :--- | :--- |\n",
                    "| `agent.rs` | `update_steps` + `create_artifact` + 实时工具流 | 通过 |\n",
                    "| `text.rs` | 代码块复制 + Callout + 表格 + `file:line` | 通过 |\n\n",
                    "```rust\n",
                    "pub fn done_steps(steps: &[PlanStep]) -> usize {\n",
                    "    steps.iter().filter(|s| s.status == \"done\").count()\n",
                    "}\n",
                    "```\n\n",
                    "- [x] 核验 crates/focusdeck-core/src/agent.rs:340 退避重试与 crates/focusdeck-app/src/widgets/text.rs:78 渲染\n"
                ).into(),
                mode: InteractionMode::Steward,
                tool_calls: vec![
                    ToolCallRecord {
                        id: "tc_demo_1".into(),
                        name: "run_shell".into(),
                        args_summary: r#"{"command":"cargo test --workspace"}"#.into(),
                        result_summary: "41 passed; 0 failed; finished in 6.7s".into(),
                        status: "done".into(),
                        duration_ms: 6700,
                        raw_output_chars: 9800,
                        compressed_chars: 1120,
                    },
                ],
                dispatched_task_ids: vec![],
                model_label: Some("DeepSeek/deepseek-reasoner".into()),
                reasoning_summary: Some(
                    "1. 检查 agent.rs SSE 循环，加入 live_tool_calls 与 update_steps 实时推送。\n2. 升级 text.rs 支持代码块复制、Callout、表格与 file:line 跳转。".into()
                ),
                plan_steps: vec![
                    PlanStep { title: "构建 update_steps 与 create_artifact 核心工具".into(), status: "done".into() },
                    PlanStep { title: "升级 Markdown 富文本（复制代码/表格/Callout）".into(), status: "done".into() },
                    PlanStep { title: "实拍浅色与深色原生 GPU 视觉验收".into(), status: "in_progress".into() },
                ],
                artifacts: vec![ArtifactRef {
                    title: "XyzCode 结构化输出验收文档".into(),
                    path: "README.md".into(),
                    summary: "包含 6 大结构化输出组件设计、实测指标与使用说明".into(),
                }],
                turn_metrics: Some(TurnMetrics {
                    weighted_tau: 1840,
                    prompt_tokens: 4200,
                    cached_tokens: 3360,
                    completion_tokens: 420,
                    duration_ms: 2840,
                    hit_step_limit: false,
                }),
                compacted: false,
                created_at: chrono::Utc::now().to_rfc3339(),
            };
            let _ = orch.store.append_message(&demo_msg);
        }

        let cwd = orch.workspace_dir();
        let startup_bg_slot: Arc<Mutex<Option<StartupProbeResult>>> = Arc::new(Mutex::new(None));
        let (diff_cache, file_entries, worktrees, flat_files, rules_report, startup_ready_sources) =
            if is_snapshot_mode {
                (
                    get_workspace_diff(&cwd),
                    list_workspace_entries(&cwd, ""),
                    list_git_worktrees(&cwd),
                    orch.list_workspace_files_flat(240),
                    orch.evaluate_workspace_rules(&[]),
                    orch.detect_ready_startup_sources(),
                )
            } else {
                // Ultra-lightweight instant startup (<120ms): run Git/FS/CLI probes off the UI thread!
                let orch_bg = Arc::clone(&orch);
                let cwd_bg = cwd.clone();
                let slot_bg = Arc::clone(&startup_bg_slot);
                let ctx_bg = cc.egui_ctx.clone();
                std::thread::spawn(move || {
                    let _ = orch_bg.refresh_cli_drivers();
                    let probe = StartupProbeResult {
                        diff_cache: get_workspace_diff(&cwd_bg),
                        file_entries: list_workspace_entries(&cwd_bg, ""),
                        worktrees: list_git_worktrees(&cwd_bg),
                        flat_files: orch_bg.list_workspace_files_flat(240),
                        rules_report: orch_bg.evaluate_workspace_rules(&[]),
                        ready_sources: orch_bg.detect_ready_startup_sources(),
                        discovered_repos: orch_bg.discover_multi_repos(),
                        local_skills: orch_bg.discover_all_local_skills(),
                    };
                    if let Ok(mut s) = slot_bg.lock() {
                        *s = Some(probe);
                    }
                    ctx_bg.request_repaint();
                });
                (
                    (false, String::new(), Vec::new()),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                    RulesEvalReport::default(),
                    Vec::new(),
                )
            };
        let saved_draft = orch.store.get_meta("ui_chat_draft").unwrap_or_default();
        let all_provs_init = orch.store.list_providers();
        let init_arena_a = all_provs_init.first().map(|x| x.id.clone()).unwrap_or_default();
        let init_arena_b = all_provs_init
            .get(1)
            .or_else(|| all_provs_init.first())
            .map(|x| x.id.clone())
            .unwrap_or_default();
        let show_cmd_palette = std::env::var("FOCUSDECK_SNAPSHOT_PALETTE").ok().as_deref() == Some("1");
        let comp_st = orch.companion_state();
        let snap_adopt = std::env::var("FOCUSDECK_SNAPSHOT_ADOPT").ok().as_deref() == Some("1");
        let snap_hall = std::env::var("FOCUSDECK_SNAPSHOT_HALL").ok().as_deref() == Some("1");
        let snap_dex = std::env::var("FOCUSDECK_SNAPSHOT_DEX").ok().as_deref() == Some("1");
        let snap_studio = std::env::var("FOCUSDECK_SNAPSHOT_STUDIO").ok().as_deref() == Some("1");
        let snap_recipes = std::env::var("FOCUSDECK_SNAPSHOT_RECIPES").ok().as_deref() == Some("1");
        let snap_pasture = std::env::var("FOCUSDECK_SNAPSHOT_PASTURE").ok().as_deref() == Some("1");
        let snap_metaverse = std::env::var("FOCUSDECK_SNAPSHOT_METAVERSE").ok().as_deref() == Some("1");
        if snap_hall {
            if !orch.companion_state().adopted {
                let _ = orch.adopt_egg_family(PetFamily::Verdant, "青岚小芽".into());
                let _ = orch.hatch_companion_egg(true);
            }
            let _ = orch.pet_react_to_command("帮我排查这个 panic 报错并按第一性原理找根因", false);
        }
        // Keep first open calm & lightweight: never block cold launch with a modal (user clicks `领养` anytime in sidebar!)
        let show_companion_adopt = snap_adopt;
        let show_companion_hall = snap_hall || snap_dex || snap_studio || snap_recipes || snap_pasture || snap_metaverse;
        let companion_hall_tab = if snap_metaverse {
            CompanionHallTab::Metaverse
        } else if snap_dex {
            CompanionHallTab::Dex240
        } else if snap_studio {
            CompanionHallTab::StudioDecor
        } else if snap_recipes {
            CompanionHallTab::RecipesJogress
        } else if snap_pasture {
            CompanionHallTab::PastureSkills
        } else {
            CompanionHallTab::Partner
        };
        let left_pane_mode = if std::env::var("FOCUSDECK_SNAPSHOT_TERM").ok().as_deref() == Some("1") {
            LeftPaneMode::Terminal
        } else {
            LeftPaneMode::Chat
        };
        let snap_review = std::env::var("FOCUSDECK_SNAPSHOT_REVIEW").ok().as_deref() == Some("1");
        let snap_review_data = if snap_review {
            let s1 = orch.run_hybrid_workspace_review();
            let s2 = orch.run_hybrid_workspace_review();
            Some(if s2.groups.is_empty() { s1 } else { s2 })
        } else {
            None
        };
        let snap_launchpad = std::env::var("FOCUSDECK_SNAPSHOT_LAUNCHPAD").ok().as_deref() == Some("1");
        let snap_redline = std::env::var("FOCUSDECK_SNAPSHOT_REDLINE").ok().as_deref() == Some("1");
        let snap_storyboard = std::env::var("FOCUSDECK_SNAPSHOT_STORYBOARD").ok().as_deref() == Some("1");
        if snap_redline {
            let _ = orch.switch_profession_with_mind_graph("legal");
            orch.set_pii_shield_enabled(true);
        } else if snap_ai_video {
            let _ = orch.switch_profession_with_mind_graph("ai_video");
            let _ = orch.set_anchor_bible("24yo Asian woman, shoulder-length black wavy hair, beige trench coat, rain-slick neon alley, 35mm Kodak film look");
            use focusdeck_core::types::ChatMessage;
            let _ = orch.store.append_message(&ChatMessage {
                id: "msg_aiv_demo_u".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 10,
                role: "user".into(),
                content: "帮我拆一套雨夜独行科幻短片的 4 镜 AI 视频分镜，适配可灵 I2V".into(),
                mode: InteractionMode::Steward,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: None,
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: chrono::Utc::now().to_rfc3339(),
            });
            let _ = orch.store.append_message(&ChatMessage {
                id: "msg_aiv_demo_a".into(),
                session_id: COORDINATOR_SESSION_ID.into(),
                turn: 11,
                role: "assistant".into(),
                content: "已结合角色 DNA 锁定圣经生成 4 镜可灵/即梦 I2V 分镜表：\n\n| 镜号 | 时长 | 景别与运镜 | 画面动作与光影 | 台词与音效 |\n| --- | --- | --- | --- | --- |\n| S01 | 5s | 特写 · 缓推 Dolly-in | 雨滴滑落透明伞檐，青橙霓虹映在主角眼眸 | 旁白：雨夜第三分钟，信号终于接通 |\n| S02 | 5s | 中景 · 侧跟拍 Tracking | 主角拉紧米白风衣穿过湿润反光巷道，水花飞溅 | 环境音：远处列车低鸣与密集雨声 |\n| S03 | 12s | 全景 · 环绕 Orbit | 全息投影路牌亮起，主角缓缓抬头凝视空中光柱 | 旁白：欢迎回到 2049 记忆终端 |\n| S04 | 4s | 极特写 · 定格 | 指尖轻触悬空微光晶体，暖金色光芒照亮发丝 | 音效：清脆晶体共鸣声收尾 |\n".into(),
                mode: InteractionMode::Steward,
                tool_calls: vec![],
                dispatched_task_ids: vec![],
                model_label: Some("XyzCode Studio".into()),
                reasoning_summary: None,
                plan_steps: vec![],
                artifacts: vec![],
                turn_metrics: None,
                compacted: false,
                created_at: chrono::Utc::now().to_rfc3339(),
            });
        } else if snap_storyboard {
            let _ = orch.switch_profession_with_mind_graph("director");
        }
        let init_prof = orch.resolved_profession();
        let init_canvas = if snap_redline {
            WorkspaceCanvasKind::RedlineDoc
        } else if snap_storyboard || snap_ai_video {
            WorkspaceCanvasKind::Storyboard
        } else {
            init_prof.canvas_kind
        };
        let init_anchor_bible = orch.get_anchor_bible();
        let init_anchor_prof = init_prof.id.clone();
        let (init_redline_old, init_redline_new) = if snap_redline {
            (
                "第8.2条 违约金：乙方违约须赔付合同总额50%违约金，并承担甲方全部间接损失。\n第11.1条 管辖：争议由甲方所在地法院管辖。".into(),
                "第8.2条 违约金：任何一方根本违约的，违约金累计不超过合同总额的20%，不包括间接损失。\n第11.1条 管辖：争议提交合同履行地仲裁委员会仲裁。".into(),
            )
        } else {
            (String::new(), String::new())
        };

        let presets = provider_presets();
        let first = &presets[0];
        let specs = all_channel_specs();
        let snap_cockpit_diff = std::env::var("FOCUSDECK_SNAPSHOT_COCKPIT_DIFF").ok().as_deref() == Some("1");
        let mut init_l2_diff_open = HashSet::new();
        let mut init_l2_diff_map: HashMap<String, Vec<FileDiff>> = HashMap::new();
        if snap_cockpit_l2 && snap_cockpit_diff {
            use focusdeck_core::git::DiffLine;
            init_l2_diff_open.insert("l2_demo_1".into());
            init_l2_diff_map.insert(
                "l2_demo_1".into(),
                vec![
                    FileDiff {
                        path: "crates/focusdeck-core/src/store.rs".into(),
                        status: "M".into(),
                        additions: 14,
                        deletions: 6,
                        lines: vec![
                            DiffLine { kind: '@', text: "@@ -42,8 +42,14 @@ impl FocusStore {".into() },
                            DiffLine { kind: '-', text: "-        let conn = self.conn.lock().unwrap();".into() },
                            DiffLine { kind: '+', text: "+        let conn = self.lock_conn(); // Poison-resilient RAII helper".into() },
                            DiffLine { kind: ' ', text: "         conn.execute(\"BEGIN IMMEDIATE\", [])?;".into() },
                            DiffLine { kind: '+', text: "+        let _guard = TxRollbackGuard::new(&conn);".into() },
                        ],
                    },
                    FileDiff {
                        path: "crates/focusdeck-core/src/tests.rs".into(),
                        status: "M".into(),
                        additions: 28,
                        deletions: 0,
                        lines: vec![
                            DiffLine { kind: '@', text: "@@ -5710,0 +5711,28 @@ fn test_store_poison_recovery() {".into() },
                            DiffLine { kind: '+', text: "+    let store = FocusStore::open_in_memory().expect(\"mem db\");".into() },
                            DiffLine { kind: '+', text: "+    assert_eq!(store.list_tasks().len(), 0);".into() },
                        ],
                    },
                ],
            );
        }

        let init_aux = orch.fast_aux_engine();
        let init_aux_url = if init_aux.base_url.is_empty() {
            "http://localhost:11434/v1".into()
        } else {
            init_aux.base_url.clone()
        };
        let init_aux_model = if init_aux.model.is_empty() {
            "qwen2.5:7b".into()
        } else {
            init_aux.model.clone()
        };
        let (init_repos, init_local_skills) = if is_snapshot_mode {
            (orch.discover_multi_repos(), orch.discover_all_local_skills())
        } else {
            (Vec::new(), Vec::new())
        };

        let auto_check_updates = orch
            .store
            .get_meta(focusdeck_core::updater::META_AUTO_CHECK_UPDATES)
            .map(|v| v != "0")
            .unwrap_or(true);
        let snap_update_modal =
            std::env::var("FOCUSDECK_SNAPSHOT_UPDATE_MODAL").ok().as_deref() == Some("1");
        let update_available: Arc<Mutex<Option<focusdeck_core::updater::UpdateCheckResult>>> =
            Arc::new(Mutex::new(if snap_update_modal {
                Some(focusdeck_core::updater::UpdateCheckResult {
                    current_version: focusdeck_core::updater::CURRENT_APP_VERSION.to_string(),
                    latest_tag: "v1.2.0".into(),
                    has_update: true,
                    release_url: "https://github.com/ZackO2o/XyzCode/releases/tag/v1.2.0".into(),
                    release_notes: "## What's New in v1.2.0\n- 内置纯 Rust SHA-256 自动更新器，支持一键下载校验与无缝重启\n- 手机扫码远程拍板 PWA 支持局域网自动发现\n- 宠物 SQLite 记忆灵魂与 3 档全权代批优化".into(),
                    asset_name: Some("XyzCode-v1.2.0-windows-x64.zip".into()),
                    asset_download_url: Some("https://github.com/ZackO2o/XyzCode/releases/download/v1.2.0/XyzCode-v1.2.0-windows-x64.zip".into()),
                    asset_size_bytes: 8_240_000,
                    checksum_url: Some("https://github.com/ZackO2o/XyzCode/releases/download/v1.2.0/SHA256SUMS.txt".into()),
                    checked_at: chrono::Utc::now().to_rfc3339(),
                })
            } else {
                None
            }));
        let update_check_busy = Arc::new(AtomicBool::new(false));
        if !is_snapshot_mode && auto_check_updates {
            let last_chk = orch.store.get_meta(focusdeck_core::updater::META_LAST_UPDATE_CHECK_AT);
            if focusdeck_core::updater::should_auto_check_now(last_chk.as_deref(), 6) {
                let orch_u = Arc::clone(&orch);
                let avail_u = Arc::clone(&update_available);
                let busy_u = Arc::clone(&update_check_busy);
                let ctx_u = cc.egui_ctx.clone();
                busy_u.store(true, std::sync::atomic::Ordering::SeqCst);
                rt.spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    if let Ok(res) = focusdeck_core::updater::check_github_latest_release(None).await {
                        let _ = orch_u.store.set_meta_quiet(
                            focusdeck_core::updater::META_LAST_UPDATE_CHECK_AT,
                            &res.checked_at,
                        );
                        if let Ok(mut slot) = avail_u.lock() {
                            *slot = Some(res);
                        }
                        ctx_u.request_repaint();
                    }
                    busy_u.store(false, std::sync::atomic::Ordering::SeqCst);
                });
            }
        }

        Self {
            rt,
            orch,
            logo_light_tex,
            logo_dark_tex,
            dark_mode,
            ui_lang,
            theme_preset,
            show_first_run_setup,
            show_appearance_popover: false,
            guide_dismissed,
            visited_cockpit_once: initial_tab == MainTab::Cockpit,
            pet_relay_dismissed: false,
            pet_taste_input: String::new(),
            show_pet_ledger: snap_pet_brain && initial_tab == MainTab::Cockpit,
            pending_large_pastes: Vec::new(),
            paste_secret_dismissed_len: 0,
            custom_cli_name: String::new(),
            custom_cli_cmd: String::new(),
            custom_cli_args: "-p {prompt}".into(),
            custom_cli_is_acp: false,
            aux_engine_enabled: init_aux.enabled,
            aux_engine_url: init_aux_url,
            aux_engine_model: init_aux_model,
            aux_engine_key: init_aux.api_key,
            sched_title: "每日宠物早报与防漏巡检".into(),
            sched_interval_mins: 60,
            last_sched_poll: None,
            discovered_repos: init_repos,
            local_skills_cache: init_local_skills,
            gw_bind_lan: false,
            pr_hook_warn_open: false,
            auto_check_updates,
            update_check_busy,
            update_download_busy: Arc::new(AtomicBool::new(false)),
            update_available,
            update_downloaded: Arc::new(Mutex::new(None)),
            show_update_modal: snap_update_modal,
            palette,
            tab: initial_tab,
            left_pane_mode,
            sidebar_open: saved_sidebar,
            split_diff_open: saved_diff || snap_review,
            split_ratio: saved_split_ratio,
            inspector_open: saved_insp || snap_insp_mem,
            inspector_tab: if snap_insp_mem { InspectorTab::Memory } else { InspectorTab::Changes },
            selected_diff_file: None,
            sidebar_search: String::new(),
            worktrees,
            flat_files,
            collapsed_diff_files: HashSet::new(),
            diff_filter: String::new(),
            show_cmd_palette,
            cmd_palette_query: String::new(),
            cmd_palette_idx: 0,
            cmd_palette_just_opened: show_cmd_palette,
            toast: Arc::new(Mutex::new(if snap_loading {
                Some("已启用 60fps 微动效按钮、实时骨架屏加载与语义倒计时提示！".into())
            } else {
                None
            })),
            show_byok_quick_form: false,
            ob_preset_idx: 0,
            ob_api_key: String::new(),
            pending_send_after_key: None,
            startup_ready_sources,
            chat_input: if snap_vocab_upgrade {
                "帮我做一个好看的页面，带个弹窗能筛选列表和切换导航".into()
            } else {
                saved_draft.clone()
            },
            last_saved_draft: saved_draft,
            draft_dirty_since: None,
            show_archived_chat: false,
            chat_scroll_pinned_bottom: true,
            editing_user_msg_id: None,
            editing_user_msg_draft: String::new(),
            expanded_thinking_msgs: HashSet::new(),
            expanded_tool_calls: HashSet::new(),
            selected_cli: String::new(),
            pending_images: Vec::new(),
            show_side_drawer,
            side_input: String::new(),
            side_busy: Arc::new(AtomicBool::new(false)),
            side_qa: Arc::new(Mutex::new(if show_side_drawer {
                vec![(
                    "主线程正在跑构建时，/side 提问会污染上下文吗？".into(),
                    "完全不会！/side 仅读取当前只读上下文快照作答，绝不写入主会话历史与 FTS5 归档，问完即走。".into(),
                )]
            } else {
                Vec::new()
            })),
            vault_passphrase: String::new(),
            vault_new_name: String::new(),
            vault_new_value: String::new(),
            gw_token_label: String::new(),
            gw_last_created_token: None,
            mcp_new_name: String::new(),
            mcp_new_is_http: true,
            mcp_new_endpoint: String::new(),
            mcp_new_args: String::new(),
            mcp_import_json: String::new(),
            show_mcp_import: false,
            rules_report,
            rule_new_name: String::new(),
            rule_new_globs: String::new(),
            rule_new_body: String::new(),
            pr_draft_modal: None,
            boomerang_goal: String::new(),
            expanded_term_blocks: HashSet::new(),
            d_arena_mode: false,
            d_arena_prov_a: init_arena_a,
            d_arena_prov_b: init_arena_b,
            repo_map_modal: None,
            floating_pet_expanded: snapshot_force_floating_overlay,
            floating_pet_quick_q: String::new(),
            show_dispatch_modal: false,
            d_title: String::new(),
            d_prompt: String::new(),
            d_criteria: String::new(),
            d_files: String::new(),
            d_checks: String::new(),
            d_flagship: false,
            d_compute_profile: ComputeProfile::IsolatedWorktree,
            d_remote_target: String::new(),
            d_ssh_jump_host: String::new(),
            digest_modal: None,
            artifact_reader_modal: None,
            show_intent_launchpad: snap_launchpad,
            launchpad_domain: init_prof.domain,
            custom_prof_input: String::new(),
            right_canvas_mode: init_canvas,
            redline_old_text: init_redline_old,
            redline_new_text: init_redline_new,
            dropped_doc_names: vec![],
            pii_custom_terms_input: String::new(),
            show_pii_popover: false,
            artifact_inline_comments: vec![],
            artifact_comment_target: None,
            artifact_comment_draft: String::new(),
            diff_cache,
            rel_dir: String::new(),
            file_entries,
            preview_file: None,
            annotate_target: None,
            annotate_note: String::new(),
            term_cmd: String::new(),
            recall_query: String::new(),
            recall_hits: Vec::new(),
            outbox_notes: HashMap::new(),
            editing_prov_id: None,
            prov_preset_idx: 0,
            prov_name: first.name.into(),
            prov_base_url: first.base_url.into(),
            prov_api_key: String::new(),
            prov_model: first.default_model.into(),
            prov_fast_model: first.fast_model.into(),
            prov_is_default: true,
            fetched_models: Arc::new(Mutex::new(Vec::new())),
            fetching_models: Arc::new(AtomicBool::new(false)),
            git_commit_msg: String::new(),
            show_worktree_modal: false,
            wt_branch_name: String::new(),
            wt_setup_cmd: String::new(),
            show_companion_adopt,
            show_companion_hall,
            adopt_egg_family: comp_st.family,
            adopt_egg_nickname: comp_st.nickname,
            companion_hall_tab,
            dex_search: String::new(),
            dex_filter_stage: None,
            dex_filter_family: None,
            dex_selected_species: Some(comp_st.species_id.max(1)),
            ascend_next_family: PetFamily::Frost,
            jogress_code_input: String::new(),
            duck_issue_input: String::new(),
            duck_reply: None,
            roadmap_preview_stage: if std::env::var("FOCUSDECK_SNAPSHOT_VFX").ok().as_deref() == Some("1") {
                Some(EvolutionStage::Ascended)
            } else {
                None
            },
            roadmap_branch_filter: None,
            roadmap_fx_preview_until: if std::env::var("FOCUSDECK_SNAPSHOT_VFX").ok().as_deref() == Some("1") {
                9999.0
            } else {
                0.0
            },
            pet_catchphrase_input: comp_st.catchphrase.clone(),
            pet_quiz_feedback: None,
            meta_pos_initialized: false,
            meta_avatar_pos: (0.5, 0.58),
            meta_avatar_target: (0.5, 0.58),
            meta_passport_input: String::new(),
            plugin_search: String::new(),
            plugin_cat_filter: None,
            plugin_show_installed_only: false,
            plugin_show_free_install: std::env::var("FOCUSDECK_SNAPSHOT_PLUGIN_RISK").ok().as_deref() == Some("1"),
            plugin_custom_input: String::new(),
            plugin_pending_risk: if std::env::var("FOCUSDECK_SNAPSHOT_PLUGIN_RISK").ok().as_deref() == Some("1") {
                focusdeck_core::plugin_marketplace::builtin_marketplace_catalog()
                    .into_iter()
                    .find(|x| x.id == "community-auto-shell-runner")
                    .map(|spec| {
                        let audit = focusdeck_core::plugin_marketplace::audit_plugin_security(&spec);
                        let src = spec.homepage.clone();
                        (spec, audit, src)
                    })
            } else {
                None
            },
            plugin_pending_queue: Vec::new(),
            bank_editing_id: None,
            bank_shortcut: String::new(),
            bank_title: String::new(),
            bank_content: String::new(),
            bank_category: BankCategory::Snippet,
            bank_scope_repo: false,
            bank_pinned: false,
            bank_search: String::new(),
            bank_filter_cat: None,
            bank_distill_preview: None,
            bank_var_values: HashMap::new(),
            bank_selected_bundle: Vec::new(),
            bank_rev_open_id: None,
            bank_show_epistemic: snap_brain,
            bank_show_lenses: std::env::var("FOCUSDECK_SNAPSHOT_TAB").ok().as_deref() == Some("lenses"),
            lens_hint_dismissed_key: String::new(),
            compound_title_input: String::new(),
            compound_content_input: String::new(),
            custom_lens_name: String::new(),
            custom_lens_motto: String::new(),
            custom_lens_contract: String::new(),
            ep_retain_input: String::new(),
            ep_retain_type_idx: 2,
            ep_directive_title: String::new(),
            ep_directive_rule: String::new(),
            ep_dry_run_preview: None,
            ep_selected_page_slug: None,
            ep_merge_src_id: String::new(),
            ep_mcp_snippet: None,
            show_hybrid_review_pane: snap_review,
            latest_review_snap: snap_review_data,
            show_expert_strip: false,
            show_composer_attach: false,
            show_composer_lenses: std::env::var("FOCUSDECK_SNAPSHOT_LENS_POPOVER").ok().as_deref() == Some("1"),
            show_composer_vocab: snap_vocab || snap_ai_video,
            vocab_active_slot: focusdeck_core::domain_vocab::VocabSlot::Component,
            vocab_selected_ids: if snap_ai_video {
                vec!["aiv_5s".into(), "aiv_dna".into(), "aiv_i2v".into(), "aiv_neg".into()]
            } else if snap_vocab {
                vec!["fe_bento".into(), "fe_cmdk".into(), "fe_seg".into(), "fe_ref_apple".into()]
            } else {
                Vec::new()
            },
            vocab_target_id: if snap_ai_video { Some("kling_i2v".into()) } else { None },
            vocab_hover_id: None,
            vocab_undo_backup: None,
            vocab_hint_dismissed_key: String::new(),
            anchor_bible_draft: init_anchor_bible,
            anchor_bible_editing: false,
            anchor_bible_prof_id: init_anchor_prof,
            lens_popover_scenario: if std::env::var("FOCUSDECK_SNAPSHOT_LENS_POPOVER").ok().as_deref() == Some("1") {
                Some("debug".into())
            } else {
                None
            },
            lens_popover_hover_id: None,
            lens_popover_quick_compound: false,
            lens_popover_quick_input: String::new(),
            lens_popover_ablation_line: None,
            oracle_target_id: "coordinator".into(),
            oracle_move_cond: MoveCondition::OnSuccess,
            oracle_move_prompt: String::new(),
            oracle_draft_prompt: String::new(),
            oracle_draft_files: String::new(),
            bg_refresh_needed: Arc::new(AtomicBool::new(false)),
            bg_workspace_reset_needed: Arc::new(AtomicBool::new(false)),
            bg_pr_draft_ready: Arc::new(Mutex::new(None)),
            startup_bg_slot,
            frame_cache: UiFrameCache::default(),
            cli_probing: Arc::new(AtomicBool::new(false)),
            pending_rollback_ckpt_id: None,
            cockpit_probe_busy: Arc::new(AtomicBool::new(false)),
            cockpit_cache_at: None,
            cockpit_arena_cache: Arc::new(Mutex::new(HashMap::new())),
            cockpit_drift_cache: Arc::new(Mutex::new(HashMap::new())),
            cockpit_l2_diff_open: init_l2_diff_open,
            cockpit_l2_diff_cache: Arc::new(Mutex::new(init_l2_diff_map)),
            cockpit_l2_diff_loading: Arc::new(Mutex::new(HashSet::new())),
            cockpit_selected_l2_idx: 0,
            cockpit_focus_note_id: None,
            wf_domain_filter: None,
            wf_title: String::new(),
            wf_prompt: String::new(),
            wf_criteria: String::new(),
            wf_checks: String::new(),
            ch_spec_idx: 0,
            ch_name: specs[0].label.into(),
            ch_fields: HashMap::new(),
            ch_two_way: specs[0].supports_two_way,
            notify_only_unread: false,
            notify_show_github: snap_github,
            gh_token_input: String::new(),
            gh_repo_input: String::new(),
            gh_user_input: gh_saved_user,
            gh_search: String::new(),
            gh_bucket_filter: "actionable".into(),
            gh_sync_busy: false,
            gh_sync_rx: None,
            gh_last_auto_poll: None,
            snapshot_out,
            snapshot_frame: 0,
            snapshot_force_floating_overlay,
        }
    }

    /// Refreshes cached SQLite projections ONLY when `store.revision()` changed or TTL elapsed
    /// (turns 20 SQLite SELECTs/frame into 0 SELECTs/frame during smooth idle/hover/typing!).
    pub(crate) fn sync_frame_cache(&mut self, is_busy: bool) {
        let cur_rev = self.orch.store.revision();
        let elapsed_ms = self.frame_cache.refreshed_at.elapsed().as_millis();
        let ttl_ms = if is_busy { 250 } else { 1500 };
        if self.frame_cache.store_rev == cur_rev && elapsed_ms < ttl_ms {
            return;
        }
        self.frame_cache.tasks = self.orch.store.list_tasks();
        self.frame_cache.unread_l2 = self.orch.store.list_outbox(true);
        self.frame_cache.providers = self.orch.store.list_providers();
        self.frame_cache.channels = self.orch.store.list_notify_channels();
        self.frame_cache.roi = self.orch.compute_roi();
        self.frame_cache.active_msgs = self.orch.store.list_messages(COORDINATOR_SESSION_ID, true, 120);
        self.frame_cache.all_msgs = self.orch.store.list_messages(COORDINATOR_SESSION_ID, false, 160);
        self.frame_cache.speed_snap = self.orch.model_speed_snapshot();
        self.frame_cache.comp_state = self.orch.companion_state();
        self.frame_cache.unread_ntf = self.orch.unread_notification_count();
        self.frame_cache.gh_act = self.orch.github_actionable_count();
        self.frame_cache.bank_cnt = self.orch.list_bank_entries().len();
        self.frame_cache.plg_cnt = self.orch.installed_plugins().len();
        self.frame_cache.has_habits = !self.orch.list_habit_candidates().is_empty();
        self.frame_cache.tel = self.orch.get_decoupled_telemetry();
        self.frame_cache.wl_ratio = (self.frame_cache.speed_snap.context_pct as f64) / 100.0;
        self.frame_cache.pet_relay = self.orch.pet_session_relay_brief();
        self.frame_cache.pet_delegation = self.orch.pet_delegation_mode();
        self.frame_cache.store_rev = cur_rev;
        self.frame_cache.refreshed_at = std::time::Instant::now();
    }

    pub(crate) fn set_toast(&self, msg: impl Into<String>) {
        if let Ok(mut t) = self.toast.lock() {
            *t = Some(msg.into());
        }
    }

    pub(crate) fn save_ui_prefs(&self) {
        let _ = self.orch.store.set_meta("ui_dark_mode", if self.dark_mode { "1" } else { "0" });
        let _ = self.orch.store.set_meta("ui_theme_preset", self.theme_preset.id());
        let _ = self.orch.store.set_meta("ui_language", self.ui_lang.code());
        let _ = self.orch.store.set_meta("ui_split_ratio", &format!("{:.3}", self.split_ratio));
        let _ = self.orch.store.set_meta("ui_sidebar_open", if self.sidebar_open { "1" } else { "0" });
        let _ = self.orch.store.set_meta("ui_split_diff_open", if self.split_diff_open { "1" } else { "0" });
        let _ = self.orch.store.set_meta("ui_inspector_open", if self.inspector_open { "1" } else { "0" });
    }

    pub(crate) fn set_ui_language(&mut self, lang: UiLanguage) {
        self.ui_lang = lang;
        let _ = self.orch.store.set_meta("ui_language", lang.code());
    }

    pub(crate) fn apply_theme_preset(&mut self, ctx: &egui::Context, preset: ThemePreset) {
        self.theme_preset = preset;
        self.dark_mode = preset.is_dark();
        self.palette = preset.palette();
        apply_studio_theme(ctx, &self.palette);
        self.save_ui_prefs();
    }

    pub(crate) fn complete_first_run_setup(&mut self) {
        self.show_first_run_setup = false;
        let _ = self.orch.store.set_meta("ui_onboarding_done", "1");
        self.save_ui_prefs();
    }

    pub(crate) fn toggle_theme(&mut self, ctx: &egui::Context) {
        let next = if self.dark_mode {
            ThemePreset::PorcelainMint
        } else {
            ThemePreset::GlacierNight
        };
        self.apply_theme_preset(ctx, next);
    }

    pub(crate) fn open_command_palette(&mut self) {
        self.show_cmd_palette = true;
        self.cmd_palette_query.clear();
        self.cmd_palette_idx = 0;
        self.cmd_palette_just_opened = true;
    }

    pub(crate) fn close_all_composer_popovers(&mut self) {
        self.show_composer_attach = false;
        self.show_composer_lenses = false;
        self.show_composer_vocab = false;
        self.show_pii_popover = false;
    }

    /// Ensures at most one composer popover is open at a time (single source of truth across toolbar, `/` & `Ctrl+P`).
    pub(crate) fn open_exclusive_composer_popover(&mut self, which: &str) {
        let next_attach = which == "attach" && !self.show_composer_attach;
        let next_lenses = which == "lenses" && !self.show_composer_lenses;
        let next_vocab = which == "vocab" && !self.show_composer_vocab;
        let next_pii = which == "pii" && !self.show_pii_popover;
        self.show_composer_attach = next_attach;
        self.show_composer_lenses = next_lenses;
        self.show_composer_vocab = next_vocab;
        self.show_pii_popover = next_pii;
    }

    /// Clears stale per-workspace UI caches when switching repositories or Git worktrees.
    pub(crate) fn reset_workspace_view_state(&mut self) {
        self.rel_dir.clear();
        self.selected_diff_file = None;
        self.preview_file = None;
        self.annotate_target = None;
        self.annotate_note.clear();
        self.collapsed_diff_files.clear();
        self.diff_filter.clear();
        self.latest_review_snap = None;
        self.ep_selected_page_slug = None;
        self.dropped_doc_names.clear();
        self.pending_rollback_ckpt_id = None;
        self.refresh_workspace_views();
    }

    /// Synchronizes right-pane canvas and cleans ephemeral cross-profession UI state on profession switch.
    pub(crate) fn apply_profession_ui_sync(&mut self, canvas: WorkspaceCanvasKind, auto_pii: bool) {
        self.right_canvas_mode = canvas;
        self.show_hybrid_review_pane = false;
        self.vocab_hover_id = None;
        self.vocab_undo_backup = None;
        self.vocab_hint_dismissed_key.clear();
        if auto_pii {
            self.orch.set_pii_shield_enabled(true);
        }
    }

    pub(crate) fn refresh_workspace_views(&mut self) {
        let cwd = self.orch.workspace_dir();
        self.diff_cache = get_workspace_diff(&cwd);
        self.file_entries = list_workspace_entries(&cwd, &self.rel_dir);
        self.worktrees = list_git_worktrees(&cwd);
        self.flat_files = self.orch.list_workspace_files_flat(240);
        self.rules_report = self.orch.evaluate_workspace_rules(&[]);
        self.discovered_repos = self.orch.discover_multi_repos();
        self.local_skills_cache = self.orch.discover_all_local_skills();
        self.cockpit_cache_at = None;
    }

    /// Non-blocking workspace Git/FS/rules refresh off the UI thread (eliminates post-task UI stutter!).
    pub(crate) fn refresh_workspace_views_async(&mut self, ctx: &egui::Context) {
        let orch = Arc::clone(&self.orch);
        let cwd = self.orch.workspace_dir();
        let rel = self.rel_dir.clone();
        let slot = Arc::clone(&self.startup_bg_slot);
        let ctx_c = ctx.clone();
        self.cockpit_cache_at = None;
        self.rt.spawn_blocking(move || {
            let probe = StartupProbeResult {
                diff_cache: get_workspace_diff(&cwd),
                file_entries: list_workspace_entries(&cwd, &rel),
                worktrees: list_git_worktrees(&cwd),
                flat_files: orch.list_workspace_files_flat(240),
                rules_report: orch.evaluate_workspace_rules(&[]),
                ready_sources: orch.detect_ready_startup_sources(),
                discovered_repos: orch.discover_multi_repos(),
                local_skills: orch.discover_all_local_skills(),
            };
            if let Ok(mut s) = slot.lock() {
                *s = Some(probe);
            }
            ctx_c.request_repaint();
        });
    }

    /// Runs a blocking I/O task off the UI thread, posts the resulting toast, optionally flags workspace refresh, and requests repaint.
    pub(crate) fn spawn_bg_io<F>(
        &self,
        ctx: &egui::Context,
        start_toast: Option<String>,
        refresh_workspace_after: bool,
        task: F,
    ) where
        F: FnOnce(Arc<FocusOrchestrator>) -> Option<String> + Send + 'static,
    {
        if let Some(msg) = start_toast {
            self.set_toast(msg);
        }
        let orch = Arc::clone(&self.orch);
        let toast = Arc::clone(&self.toast);
        let refresh = Arc::clone(&self.bg_refresh_needed);
        let ctx_c = ctx.clone();
        self.rt.spawn_blocking(move || {
            let result_toast = task(orch);
            if refresh_workspace_after {
                refresh.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if let Some(msg) = result_toast {
                if let Ok(mut t) = toast.lock() {
                    *t = Some(msg);
                }
            }
            ctx_c.request_repaint();
        });
    }

    /// Executes 0-Token local slash commands typed in the XyzCode composer (`/fork`, `/gc`, `/compact`, `/digest`, `/evolve`, `/mode`, `/term`).
    pub(crate) fn try_run_slash_command(&mut self, raw: &str, ctx: &egui::Context) -> bool {
        let trimmed = raw.trim();
        if !trimmed.starts_with('/') {
            return false;
        }
        let mut parts = trimmed.split_whitespace();
        let cmd = parts.next().unwrap_or("");
        match cmd {
            "/fork" => {
                let turn = parts
                    .next()
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or_else(|| self.orch.store.next_turn(COORDINATOR_SESSION_ID).saturating_sub(1).max(1));
                match self.orch.atomic_fork_at_turn(turn) {
                    Ok(r) => {
                        self.set_toast(r.summary);
                        self.refresh_workspace_views();
                    }
                    Err(e) => self.set_toast(e),
                }
                true
            }
            "/gc" => {
                let r = self.orch.run_checkpoint_flat_gc(12, true);
                self.set_toast(r.summary);
                true
            }
            "/compact" => {
                let n = self.orch.store.soft_compact(COORDINATOR_SESSION_ID, 10);
                self.set_toast(format!("0.6E 软压完成：折叠 {} 条早期消息", n));
                true
            }
            "/digest" => {
                self.digest_modal = Some(self.orch.generate_zero_token_digest());
                true
            }
            "/wrapped" | "/战报" => {
                self.digest_modal = Some(self.orch.build_wrapped_report());
                true
            }
            "/scratch" | "/草稿" => {
                let lbl = parts.collect::<Vec<_>>().join("-");
                let opt = if lbl.trim().is_empty() { None } else { Some(lbl.as_str()) };
                match self.orch.create_and_switch_scratch(opt) {
                    Ok(dir) => {
                        self.reset_workspace_view_state();
                        self.discovered_repos = self.orch.discover_multi_repos();
                        self.set_toast(format!("已进入无项目草稿区：{}（满意可一键升格为 Git 项目）", dir.display()));
                    }
                    Err(e) => self.set_toast(e),
                }
                true
            }
            "/snapshot" | "/截窗" => {
                match focusdeck_core::t3_powerpack::capture_active_window_snapshot(&self.orch.workspace_dir()) {
                    Ok(cap) => {
                        self.pending_images.push(cap.image);
                        let note = format!("[SnapShot · {} — {}]\n", cap.app_name, cap.window_title);
                        self.chat_input.insert_str(0, &note);
                        self.tab = MainTab::Chat;
                        self.set_toast(format!("已截取当前窗口：{} ({})", cap.app_name, cap.window_title));
                    }
                    Err(e) => self.set_toast(format!("截窗失败: {}", e)),
                }
                true
            }
            "/skills" => {
                self.local_skills_cache = self.orch.discover_all_local_skills();
                self.tab = MainTab::Providers;
                self.set_toast(format!("已自动发现 {} 项本机跨生态技能 (SKILL.md)", self.local_skills_cache.len()));
                true
            }
            "/hooks" => {
                let risks = self.orch.audit_git_push_hooks();
                if risks.is_empty() {
                    self.set_toast("Git Push Hook 体检通过：当前仓库未发现可疑本地钩子脚本");
                } else {
                    let names: Vec<String> = risks.iter().map(|r| r.hook_name.clone()).collect();
                    self.set_toast(format!("⚠ 检测到 {} 处本地 Git Hook：{}（推送前请人工复核）", risks.len(), names.join("、")));
                }
                true
            }
            "/mobile" => {
                self.tab = MainTab::Gateway;
                self.set_toast("已在「安全与网关 → 远端加密配对审批桥」为你展示手机拍板 PWA 地址");
                true
            }
            "/update" | "/更新" => {
                self.show_update_modal = true;
                self.trigger_update_check_async(ctx, false);
                true
            }
            "/evolve" => {
                match self.orch.trigger_l5_evolution() {
                    Some(prop) => self.set_toast(format!("已生成 L5 提案「{}」并推入 L2 拍板台", prop.title)),
                    None => self.set_toast("当前护栏处于健康状态"),
                }
                true
            }
            "/mode" => {
                let next = if self.orch.mode() == InteractionMode::Steward {
                    InteractionMode::Direct
                } else {
                    InteractionMode::Steward
                };
                let _ = self.orch.set_mode(next);
                self.set_toast(format!("已切换模式：{:?}", next));
                true
            }
            "/term" => {
                self.left_pane_mode = LeftPaneMode::Terminal;
                true
            }
            "/intent" | "/scene" => {
                self.show_intent_launchpad = !self.show_intent_launchpad;
                true
            }
            "/theme" => {
                self.toggle_theme(ctx);
                true
            }
            "/side" | "/btw" => {
                let q = parts.collect::<Vec<_>>().join(" ");
                self.show_side_drawer = true;
                if !q.trim().is_empty() {
                    self.ask_side_async(q, ctx);
                }
                true
            }
            "/new-part" => {
                let title = parts.collect::<Vec<_>>().join(" ");
                let opt = if title.trim().is_empty() { None } else { Some(title.as_str()) };
                match self.orch.start_new_conversation_part(opt) {
                    Ok(_) => {
                        self.dropped_doc_names.clear();
                        self.set_toast("已开启新分节 (/new-part)：前序对话已平滑折叠，长期记忆与 FTS5 完整保留");
                    }
                    Err(e) => self.set_toast(format!("开启新分节失败: {}", e)),
                }
                true
            }
            "/gateway" => {
                self.tab = MainTab::Gateway;
                true
            }
            "/plugins" | "/plugin" | "/插件" => {
                self.tab = MainTab::Plugins;
                true
            }
            "/vocab" | "/积木" | "/组件" => {
                self.tab = MainTab::Chat;
                self.open_exclusive_composer_popover("vocab");
                true
            }
            "/metaverse" | "/meta" | "/元宇宙" => {
                self.companion_hall_tab = CompanionHallTab::Metaverse;
                self.show_companion_hall = true;
                true
            }
            "/pet" | "/宠物" => {
                if self.orch.companion_state().adopted {
                    self.companion_hall_tab = CompanionHallTab::Partner;
                    self.show_companion_hall = true;
                } else {
                    self.show_companion_adopt = true;
                }
                true
            }
            "/wellness" | "/rest" | "/休息" => {
                let msg = self.orch.take_wellness_break();
                self.set_toast(msg);
                true
            }
            "/review" | "/impact" => {
                let snap = self.orch.run_hybrid_workspace_review();
                self.tab = MainTab::Chat;
                self.split_diff_open = true;
                self.show_hybrid_review_pane = true;
                self.set_toast(format!(
                    "混合审阅完成：{} 亲和分组 · {} 条发现 · 预估 ~{} tok",
                    snap.groups.len(),
                    snap.findings.len(),
                    focusdeck_core::hybrid_review::format_human_tokens(snap.estimate.total_tokens)
                ));
                self.latest_review_snap = Some(snap);
                true
            }
            "/brain" => {
                self.tab = MainTab::Bank;
                self.bank_show_epistemic = true;
                self.bank_show_lenses = false;
                true
            }
            "/lens" | "/lenses" | "/思维" => {
                let arg = parts.collect::<Vec<_>>().join(" ");
                let trimmed = arg.trim();
                if trimmed.is_empty() {
                    self.tab = MainTab::Chat;
                    self.open_exclusive_composer_popover("lenses");
                } else if matches!(trimmed, "off" | "clear" | "关" | "清除") {
                    let _ = self.orch.set_turn_cognitive_lens(None);
                    self.set_toast("已清除本轮思维透镜");
                } else if let Some(l) = focusdeck_core::cognitive_lens::find_lens_by_id(trimmed) {
                    let _ = self.orch.set_turn_cognitive_lens(Some(l.id));
                    self.set_toast(format!("已启用本轮思维透镜：{}（{}）", l.name, l.motto));
                } else {
                    self.set_toast(format!("未识别思维透镜「{}」，可输入 /lens 打开图鉴", trimmed));
                }
                true
            }
            "/第一性" | "/费曼" | "/奥卡姆" | "/金字塔" | "/二八" | "/mvp" | "/盲审" | "/消融" | "/复利" => {
                if let Some(l) = focusdeck_core::cognitive_lens::find_lens_by_id(cmd) {
                    let _ = self.orch.set_turn_cognitive_lens(Some(l.id));
                    self.set_toast(format!("已启用本轮思维透镜：{} — {}", l.name, l.motto));
                }
                true
            }
            "/archeology" => {
                let n = self.orch.epistemic_run_git_archeology(None);
                self.tab = MainTab::Bank;
                self.bank_show_epistemic = true;
                self.bank_show_lenses = false;
                self.set_toast(format!("Git 隐性决策考古完成：沉淀 {} 条约定与踩坑，活体页已刷新", n));
                true
            }
            "/reflect" => {
                let q = parts.collect::<Vec<_>>().join(" ");
                let query = if q.is_empty() { "当前项目核心决策与风险" } else { &q };
                let rep = self.orch.epistemic_reflect(None, query);
                if let Ok(mut list) = self.side_qa.lock() {
                    list.push((format!("/reflect {}", query), rep));
                }
                self.show_side_drawer = true;
                true
            }
            "/rules" => {
                self.rules_report = self.orch.evaluate_workspace_rules(&[]);
                self.tab = MainTab::Gateway;
                self.set_toast(format!(
                    "已扫描仓库规则：发现 {} 条，激活 {} 条 (~{} tok)",
                    self.rules_report.discovered.len(),
                    self.rules_report.active_count,
                    self.rules_report.estimated_tokens
                ));
                true
            }
            "/repomap" => {
                let rmap = self.orch.build_workspace_repo_map();
                self.set_toast(format!(
                    "RepoMap 构建完成：扫描 {} 文件，提取 {} 符号 (~{} tok)",
                    rmap.files_scanned, rmap.symbols_extracted, rmap.estimated_tokens
                ));
                self.repo_map_modal = Some(rmap);
                true
            }
            "/pr" => {
                self.pr_draft_modal = Some(self.orch.generate_workspace_pr_draft());
                true
            }
            "/role" => {
                if let Some(target) = parts.next().map(str::trim).filter(|s| !s.is_empty()) {
                    match self.orch.set_active_role_mode(target) {
                        Ok(m) => self.set_toast(format!("已切换角色模式：{} ({})", m.name, m.tagline)),
                        Err(e) => self.set_toast(e),
                    }
                } else {
                    let cur = self.orch.active_role_mode();
                    let ids: Vec<String> = self.orch.list_role_modes().into_iter().map(|m| m.id).collect();
                    self.set_toast(format!(
                        "当前角色模式：{} · 用法：/role <{}>",
                        cur.name,
                        ids.join(" | ")
                    ));
                }
                true
            }
            "/arena" => {
                self.d_arena_mode = true;
                self.show_dispatch_modal = true;
                true
            }
            "/steps" => {
                let n = parts
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or_else(|| match self.orch.max_agent_steps() {
                        0..=15 => 25,
                        16..=25 => 40,
                        26..=40 => 60,
                        _ => 15,
                    })
                    .clamp(5, 60);
                let _ = self.orch.set_max_agent_steps(n);
                self.set_toast(format!("每轮最大自主工具步数已设置为：{} 步", n));
                true
            }
            _ => false,
        }
    }

    pub(crate) fn ask_side_async(&mut self, question: String, ctx: &egui::Context) {
        let q = question.trim().to_string();
        if q.is_empty() {
            return;
        }
        self.side_busy.store(true, std::sync::atomic::Ordering::SeqCst);
        let orch = Arc::clone(&self.orch);
        let qa = Arc::clone(&self.side_qa);
        let busy = Arc::clone(&self.side_busy);
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let ans = orch.ask_side_question_sync_fallback(&q).await;
            if let Ok(mut list) = qa.lock() {
                list.push((q, ans));
                if list.len() > 20 {
                    list.remove(0);
                }
            }
            busy.store(false, std::sync::atomic::Ordering::SeqCst);
            ctx_c.request_repaint();
        });
    }

    pub(crate) fn trigger_update_check_async(&mut self, ctx: &egui::Context, silent: bool) {
        if self.update_check_busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        if !silent {
            self.set_toast(format!(
                "正在检查 GitHub 最新版本（当前 v{}）…",
                focusdeck_core::updater::CURRENT_APP_VERSION
            ));
        }
        let orch = Arc::clone(&self.orch);
        let avail = Arc::clone(&self.update_available);
        let busy = Arc::clone(&self.update_check_busy);
        let toast = Arc::clone(&self.toast);
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            let outcome = focusdeck_core::updater::check_github_latest_release(None).await;
            match outcome {
                Ok(res) => {
                    let _ = orch.store.set_meta_quiet(
                        focusdeck_core::updater::META_LAST_UPDATE_CHECK_AT,
                        &res.checked_at,
                    );
                    let msg = if res.has_update {
                        format!("发现新版本 {}（当前 v{}），可一键下载校验升级！", res.latest_tag, res.current_version)
                    } else {
                        format!("当前已是最新版本 v{}", res.current_version)
                    };
                    if let Ok(mut s) = avail.lock() {
                        *s = Some(res);
                    }
                    if !silent {
                        if let Ok(mut t) = toast.lock() {
                            *t = Some(msg);
                        }
                    }
                }
                Err(e) => {
                    if !silent {
                        if let Ok(mut t) = toast.lock() {
                            *t = Some(e);
                        }
                    }
                }
            }
            busy.store(false, std::sync::atomic::Ordering::SeqCst);
            ctx_c.request_repaint();
        });
    }

    pub(crate) fn trigger_update_download_async(
        &mut self,
        ctx: &egui::Context,
        check: focusdeck_core::updater::UpdateCheckResult,
    ) {
        if self.update_download_busy.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        self.set_toast(format!("正在下载并 SHA-256 校验 {} 安装包…", check.latest_tag));
        let state_dir = self.orch.state_dir.clone();
        let dl_slot = Arc::clone(&self.update_downloaded);
        let busy = Arc::clone(&self.update_download_busy);
        let toast = Arc::clone(&self.toast);
        let ctx_c = ctx.clone();
        self.rt.spawn(async move {
            match focusdeck_core::updater::download_and_verify_update(&check, &state_dir).await {
                Ok(dl) => {
                    let verify_tag = if dl.checksum_verified { "SHA-256 校验通过 ✓" } else { "已下载完成" };
                    let msg = format!("{} 安装包{}，点击「立即应用并重启」完成升级！", dl.tag, verify_tag);
                    if let Ok(mut s) = dl_slot.lock() {
                        *s = Some(dl);
                    }
                    if let Ok(mut t) = toast.lock() {
                        *t = Some(msg);
                    }
                }
                Err(e) => {
                    if let Ok(mut t) = toast.lock() {
                        *t = Some(e);
                    }
                }
            }
            busy.store(false, std::sync::atomic::Ordering::SeqCst);
            ctx_c.request_repaint();
        });
    }

    pub(crate) fn send_chat_async(&mut self, prompt: String, ctx: &egui::Context) {
        // Ensure chat stream is visible and close all ephemeral composer popovers on send
        self.left_pane_mode = LeftPaneMode::Chat;
        self.close_all_composer_popovers();
        self.vocab_undo_backup = None;
        self.vocab_hint_dismissed_key.clear();
        self.dropped_doc_names.clear();
        if self.orch.coordinator_busy.load(std::sync::atomic::Ordering::SeqCst) {
            self.chat_input = prompt;
            self.set_toast("主控正在生成中，已将指令填入对话输入框，可点「插话」或「+1 预排」");
            return;
        }
        let mut final_prompt = prompt;
        let pastes = std::mem::take(&mut self.pending_large_pastes);
        for lp in pastes {
            final_prompt.push_str(&format!(
                "\n\n---\n[附件 · {} · 本地路径: {}]\n{}\n",
                lp.label,
                lp.saved_path.display(),
                lp.content
            ));
        }
        self.paste_secret_dismissed_len = 0;
        // Immediate <0.5ms pet stance reaction right as the user hits Enter (zero network wait!)
        let _ = self.orch.pet_react_to_command(&final_prompt, false);
        let orch = Arc::clone(&self.orch);
        let images = std::mem::take(&mut self.pending_images);
        let cli = if self.selected_cli.is_empty() {
            None
        } else {
            Some(self.selected_cli.clone())
        };
        let toast = Arc::clone(&self.toast);
        let ctx_clone = ctx.clone();
        self.rt.spawn(async move {
            if let Err(e) = orch
                .send_chat_with_images(&final_prompt, images, cli.as_deref(), None)
                .await
            {
                if let Ok(mut t) = toast.lock() {
                    *t = Some(format!("发送失败: {}", e));
                }
            }
            ctx_clone.request_repaint();
        });
    }
}

